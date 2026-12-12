//! Read-only Accessibility access. No keystroke hook and no text-field writes.
//! Only a verified insertion into the originally focused, non-secure field is
//! watched, for at most 60 seconds. All field text stays in transient memory.
use super::{remember, status, GENERATION};
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::AppHandle;

type Ref = *const c_void;
#[repr(C)]
#[derive(Default)]
struct Range {
    location: isize,
    length: isize,
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateSystemWide() -> Ref;
    fn AXUIElementCopyAttributeValue(element: Ref, attribute: Ref, value: *mut Ref) -> i32;
    fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> i32;
    fn AXValueGetValue(value: Ref, kind: u32, out: *mut c_void) -> bool;
    fn AXValueGetType(value: Ref) -> u32;
    fn AXValueGetTypeID() -> usize;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(value: Ref);
    fn CFEqual(a: Ref, b: Ref) -> bool;
    fn CFGetTypeID(value: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
    fn CFStringGetLength(value: Ref) -> isize;
    fn CFStringGetCString(value: Ref, buffer: *mut c_char, size: isize, encoding: u32) -> bool;
    fn CFNumberGetValue(value: Ref, kind: isize, out: *mut c_void) -> bool;
}

struct Owned(Ref);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}
fn attribute(element: Ref, name: &str) -> Option<Owned> {
    let name = CString::new(name).ok()?;
    // SAFETY: names are NUL-terminated UTF-8; Copy/Create returns owned CF refs.
    unsafe {
        let key = Owned(CFStringCreateWithCString(
            ptr::null(),
            name.as_ptr(),
            0x08000100,
        ));
        if key.0.is_null() {
            return None;
        }
        let mut out = ptr::null();
        (AXUIElementCopyAttributeValue(element, key.0, &mut out) == 0 && !out.is_null())
            .then_some(Owned(out))
    }
}
fn string(value: &Owned) -> Option<String> {
    unsafe {
        if CFGetTypeID(value.0) != CFStringGetTypeID() {
            return None;
        }
        let length = CFStringGetLength(value.0);
        if !(0..=16000).contains(&length) {
            return None;
        }
        let mut bytes = vec![0u8; (length as usize) * 4 + 1];
        if !CFStringGetCString(
            value.0,
            bytes.as_mut_ptr().cast(),
            bytes.len() as isize,
            0x08000100,
        ) {
            return None;
        }
        let end = bytes.iter().position(|b| *b == 0)?;
        String::from_utf8(bytes[..end].to_vec()).ok()
    }
}
fn text_attr(element: Ref, name: &str) -> Option<String> {
    string(&attribute(element, name)?)
}
fn selection(element: Ref) -> Option<Range> {
    let value = attribute(element, "AXSelectedTextRange")?;
    let mut range = Range::default();
    unsafe {
        if CFGetTypeID(value.0) != AXValueGetTypeID() || AXValueGetType(value.0) != 4 {
            return None;
        }
        if !AXValueGetValue(value.0, 4, (&mut range as *mut Range).cast()) {
            return None;
        }
    }
    (range.location >= 0 && range.length >= 0).then_some(range)
}
fn field_text(element: Ref) -> Option<String> {
    let role = text_attr(element, "AXRole")?;
    if !matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") {
        return None;
    }
    if text_attr(element, "AXSubrole").is_some_and(|r| r == "AXSecureTextField") {
        return None;
    }
    // Avoid fetching documents of unbounded length when this attribute exists.
    if let Some(size) = attribute(element, "AXNumberOfCharacters") {
        let mut number: i64 = 0;
        unsafe {
            if CFGetTypeID(size.0) != CFNumberGetTypeID()
                || !CFNumberGetValue(size.0, 4, (&mut number as *mut i64).cast())
                || !(0..=16000).contains(&number)
            {
                return None;
            }
        }
    }
    text_attr(element, "AXValue")
}
fn utf16_boundary(text: &str, offset: isize) -> Option<usize> {
    if offset < 0 {
        return None;
    }
    let mut consumed = 0;
    for (byte, c) in text.char_indices() {
        if consumed == offset as usize {
            return Some(byte);
        }
        consumed += c.len_utf16();
    }
    (consumed == offset as usize).then_some(text.len())
}

pub struct Observation {
    system: Owned,
    field: Owned,
    prefix: String,
    suffix: String,
    expected: String,
    generation: u64,
}
// SAFETY: AXUIElement references are CF objects usable from worker threads.
// Ownership moves into exactly one worker; they are never shared or mutated.
unsafe impl Send for Observation {}

impl Observation {
    pub fn begin(app: &AppHandle, expected: &str) -> Option<Self> {
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let settings = crate::settings::get_settings(app);
        if !settings.correction_learning_enabled {
            return None;
        }
        if settings.auto_submit
            || matches!(
                settings.paste_method,
                crate::settings::PasteMethod::None | crate::settings::PasteMethod::ExternalScript
            )
            || expected.trim().is_empty()
            || expected.len() > 8000
            || crate::secure_input::is_enabled_now()
        {
            status(app, "unavailable");
            return None;
        }
        let capture = || -> Option<Self> {
            let system = Owned(unsafe { AXUIElementCreateSystemWide() });
            if system.0.is_null() {
                return None;
            }
            unsafe {
                AXUIElementSetMessagingTimeout(system.0, 0.15);
            }
            let field = attribute(system.0, "AXFocusedUIElement")?;
            unsafe {
                AXUIElementSetMessagingTimeout(field.0, 0.15);
            }
            let before = field_text(field.0)?;
            let range = selection(field.0)?;
            let start = utf16_boundary(&before, range.location)?;
            let end = utf16_boundary(&before, range.location.checked_add(range.length)?)?;
            Some(Self {
                system,
                field,
                prefix: before[..start].into(),
                suffix: before[end..].into(),
                expected: expected.into(),
                generation,
            })
        };
        let result = capture();
        if result.is_none() {
            status(app, "unavailable");
        }
        result
    }

    fn current(&self) -> Option<(String, bool)> {
        if crate::secure_input::is_enabled_now() {
            return None;
        }
        let focused = attribute(self.system.0, "AXFocusedUIElement")?;
        if !unsafe { CFEqual(focused.0, self.field.0) } {
            return None;
        }
        let whole = field_text(self.field.0)?;
        let inserted = inserted_text(&whole, &self.prefix, &self.suffix)?;
        let collapsed = selection(self.field.0)?.length == 0;
        Some((inserted.to_string(), collapsed))
    }

    pub fn start(self, app: AppHandle) {
        std::thread::spawn(move || {
            let began = Instant::now();
            let mut verified = false;
            let mut last = self.expected.clone();
            let mut changed_at = Instant::now();
            status(&app, "checking");
            while began.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(250));
                if GENERATION.load(Ordering::SeqCst) != self.generation {
                    return;
                }
                let Some((current, collapsed)) = self.current() else {
                    status(&app, "idle");
                    return;
                };
                if !verified {
                    if current == self.expected {
                        verified = true;
                        status(&app, "watching");
                    } else if began.elapsed() > Duration::from_secs(3) {
                        status(&app, "unavailable");
                        return;
                    }
                    continue;
                }
                if current != last {
                    last = current;
                    changed_at = Instant::now();
                }
                if last != self.expected
                    && collapsed
                    && changed_at.elapsed() >= Duration::from_secs(2)
                {
                    // If the user simply kept typing after the pasted text, keep
                    // watching in case they still go back and fix a word.
                    if last.starts_with(&self.expected) {
                        continue;
                    }
                    remember(&app, &self.expected, &last, self.generation);
                    return;
                }
            }
            status(&app, "idle");
        });
    }
}

fn inserted_text<'a>(whole: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    whole.strip_prefix(prefix)?.strip_suffix(suffix)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_selection_handles_emoji_and_rejects_split_surrogates() {
        assert_eq!(utf16_boundary("🙂abc", 2), Some(4));
        assert_eq!(utf16_boundary("🙂abc", 1), None);
        assert_eq!(utf16_boundary("🙂abc", 5), Some(7));
        assert_eq!(utf16_boundary("🙂abc", 6), None);
    }
    #[test]
    fn never_learns_outside_the_inserted_range() {
        assert_eq!(
            inserted_text("Before corrected after", "Before ", " after"),
            Some("corrected")
        );
        assert_eq!(
            inserted_text("Changed corrected after", "Before ", " after"),
            None
        );
        assert_eq!(
            inserted_text("Before corrected changed", "Before ", " after"),
            None
        );
    }
}
