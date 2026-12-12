//! Opt-in, local corrections learned only from the most recent paste target.
//! This is a contextual text dictionary, not acoustic-model training.
use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::StoreExt;

#[cfg(target_os = "macos")]
mod macos;

const LIMIT: usize = 200;
const MAX_PHRASE_WORDS: usize = 3;
static GENERATION: AtomicU64 = AtomicU64::new(0);
static STORE_LOCK: Mutex<()> = Mutex::new(());
static STATUS: Mutex<&str> = Mutex::new("idle");
static WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+(?:['’-][\p{L}\p{N}]+)*").unwrap());
static PROTECTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)```.*?```|`[^`]*`|https?://\S+|www\.\S+|[\w.%+\-]+@[\w.\-]+\.[A-Za-z]{2,}|"(?:[^"\\]|\\.)*"|“[^”]*”"#).unwrap()
});

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct LearnedCorrection {
    pub id: String,
    pub heard: String,
    pub corrected: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

#[derive(Serialize, Type)]
pub struct CorrectionMemory {
    pub supported: bool,
    pub status: String,
    pub entries: Vec<LearnedCorrection>,
}

fn entries(app: &AppHandle) -> Vec<LearnedCorrection> {
    app.store(crate::portable::store_path("correction_memory.json"))
        .ok()
        .and_then(|store| store.get("entries"))
        .and_then(|value| serde_json::from_value::<Vec<LearnedCorrection>>(value).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(valid_entry)
        .take(LIMIT)
        .collect()
}

fn save(app: &AppHandle, entries: &[LearnedCorrection]) -> Result<(), String> {
    let store = app
        .store(crate::portable::store_path("correction_memory.json"))
        .map_err(|_| "Could not open correction memory".to_string())?;
    store.set("entries", serde_json::to_value(entries).unwrap());
    store
        .save()
        .map_err(|_| "Could not save correction memory".to_string())
}

fn status(app: &AppHandle, value: &'static str) {
    if let Ok(mut current) = STATUS.lock() {
        *current = value;
    }
    let _ = app.emit("correction-memory-changed", ());
}

#[tauri::command]
#[specta::specta]
pub fn get_correction_memory(app: AppHandle) -> CorrectionMemory {
    CorrectionMemory {
        supported: cfg!(target_os = "macos"),
        status: STATUS.lock().map(|s| s.to_string()).unwrap_or_default(),
        entries: entries(&app),
    }
}

#[tauri::command]
#[specta::specta]
pub fn set_correction_learning_enabled(app: AppHandle, enabled: bool) -> Result<(), String> {
    if enabled && !cfg!(target_os = "macos") {
        return Err("Automatic correction learning is currently available on macOS".into());
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let mut settings = crate::settings::get_settings(&app);
    settings.correction_learning_enabled = enabled;
    crate::settings::write_settings(&app, settings);
    status(&app, "idle");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn remove_learned_correction(app: AppHandle, id: String) -> Result<(), String> {
    // Stop any pending observation so it cannot immediately recreate this entry.
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let _guard = STORE_LOCK.lock().map_err(|_| "Correction memory is busy")?;
    let mut values = entries(&app);
    values.retain(|entry| entry.id != id);
    save(&app, &values)?;
    status(&app, "idle");
    Ok(())
}

/// Uses the production paste and observation path, without audio or a model.
#[tauri::command]
#[specta::specta]
pub async fn practice_correction_learning(app: AppHandle) -> Result<(), String> {
    let settings = crate::settings::get_settings(&app);
    if !settings.correction_learning_enabled || settings.auto_submit {
        return Err("Enable correction learning and turn off auto-submit to practice".into());
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let text = apply(&handle, "Order groceries from Plinket.");
        let _ = tx.send(crate::clipboard::paste(text, handle));
    })
    .map_err(|_| "Could not start practice".to_string())?;
    rx.await
        .map_err(|_| "Practice was interrupted".to_string())?
}

fn is_function_word(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "a" | "an"
            | "the"
            | "and"
            | "or"
            | "but"
            | "not"
            | "no"
            | "never"
            | "don't"
            | "do"
            | "does"
            | "did"
            | "is"
            | "am"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "has"
            | "have"
            | "had"
            | "i"
            | "you"
            | "he"
            | "she"
            | "it"
            | "we"
            | "they"
            | "my"
            | "your"
            | "his"
            | "her"
            | "our"
            | "their"
            | "to"
            | "of"
            | "in"
            | "on"
            | "at"
            | "from"
            | "for"
            | "with"
    )
}

fn is_number_word(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "zero"
            | "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "ten"
            | "eleven"
            | "twelve"
            | "thirteen"
            | "fourteen"
            | "fifteen"
            | "sixteen"
            | "seventeen"
            | "eighteen"
            | "nineteen"
            | "twenty"
            | "thirty"
            | "forty"
            | "fifty"
            | "sixty"
            | "seventy"
            | "eighty"
            | "ninety"
            | "hundred"
            | "thousand"
            | "million"
            | "billion"
            | "lakh"
            | "crore"
            | "first"
            | "second"
            | "third"
            | "fourth"
            | "fifth"
            | "sixth"
            | "seventh"
            | "eighth"
            | "ninth"
            | "tenth"
    )
}

fn lexical_token(word: &str) -> bool {
    (1..=48).contains(&word.chars().count())
        && word.chars().all(|c| c.is_alphabetic() || "'’-".contains(c))
        && !is_number_word(word)
}

fn lexical_phrase(phrase: &str) -> bool {
    let words: Vec<_> = phrase.split_whitespace().collect();
    if !(1..=MAX_PHRASE_WORDS).contains(&words.len()) {
        return false;
    }
    if words.len() == 1 {
        let word = words[0];
        word.chars().count() >= 2 && lexical_token(word) && !is_function_word(word)
    } else {
        phrase.chars().count() <= 96
            && words.iter().all(|w| lexical_token(w))
            && words
                .iter()
                .any(|w| w.chars().count() >= 2 && !is_function_word(w))
    }
}

fn valid_entry(entry: &LearnedCorrection) -> bool {
    lexical_phrase(&entry.heard)
        && lexical_phrase(&entry.corrected)
        && entry.heard != entry.corrected
        && entry.before.len() <= 2
        && entry.after.len() <= 2
        && entry
            .before
            .iter()
            .chain(&entry.after)
            .all(|w| w.len() <= 64)
        && entry
            .before
            .iter()
            .chain(&entry.after)
            .any(|w| !is_function_word(w))
}

fn protected(text: &str, start: usize, end: usize) -> bool {
    PROTECTED
        .find_iter(text)
        .any(|m| m.start() < end && start < m.end())
        || text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| "._/@\\-".contains(c))
        || text[end..]
            .chars()
            .next()
            .is_some_and(|c| "_/@\\-".contains(c))
        || text[end..].starts_with('.')
            && text[end + 1..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
}

fn context(text: &str, start: usize, end: usize) -> (Vec<String>, Vec<String>) {
    let boundary: &[char] = &['.', '!', '?', ';', '\n'];
    let left = text[..start].rfind(boundary).map_or(0, |i| i + 1);
    let right = text[end..].find(boundary).map_or(text.len(), |i| end + i);
    let all_before: Vec<_> = WORDS
        .find_iter(&text[left..start])
        .map(|w| w.as_str().to_lowercase())
        .collect();
    let mut before: Vec<_> = all_before.into_iter().rev().take(2).collect();
    before.reverse();
    let after = WORDS
        .find_iter(&text[end..right])
        .take(2)
        .map(|w| w.as_str().to_lowercase())
        .collect();
    (before, after)
}

/// Reject sentence rewrites, insertions, deletions, numbers, addresses and code.
/// Supports up to 3 independent single-word replacements on same-length edits,
/// or a single localized multi-word phrase correction (1..=3 words on each side,
/// such as "blink it" -> "Blinkit" or "chokran" -> "Chalk and Crayon").
#[cfg(any(target_os = "macos", test))]
fn learn(original: &str, edited: &str) -> Vec<LearnedCorrection> {
    let old: Vec<_> = WORDS.find_iter(original).collect();
    let new: Vec<_> = WORDS.find_iter(edited).collect();
    if old.is_empty() || new.is_empty() || original.len() > 8000 || edited.len() > 8000 {
        return vec![];
    }

    if old.len() == new.len() {
        let gaps = |text: &str, words: &[regex::Match<'_>]| -> Vec<String> {
            let mut cursor = 0;
            let mut result = vec![];
            for word in words {
                result.push(text[cursor..word.start()].to_string());
                cursor = word.end();
            }
            result.push(text[cursor..].to_string());
            result
        };
        if gaps(original, &old) == gaps(edited, &new) {
            let changes: Vec<_> = old
                .iter()
                .zip(&new)
                .filter(|(a, b)| a.as_str() != b.as_str())
                .collect();
            if changes.is_empty() || changes.len() > 3 {
                return vec![];
            }
            if changes.iter().any(|(a, b)| {
                !lexical_phrase(a.as_str())
                    || !lexical_phrase(b.as_str())
                    || protected(original, a.start(), a.end())
                    || protected(edited, b.start(), b.end())
            }) {
                return vec![];
            }
            return changes
                .into_iter()
                .filter_map(|(a, b)| {
                    let (before, after) = context(original, a.start(), a.end());
                    let entry = LearnedCorrection {
                        id: String::new(),
                        heard: a.as_str().into(),
                        corrected: b.as_str().into(),
                        before,
                        after,
                    };
                    valid_entry(&entry).then_some(entry)
                })
                .collect();
        }
    }

    // Localized phrase edit (e.g., "blink it" -> "Blinkit").
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix].as_str() == new[prefix].as_str() {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len().saturating_sub(prefix)
        && suffix < new.len().saturating_sub(prefix)
        && old[old.len() - 1 - suffix].as_str() == new[new.len() - 1 - suffix].as_str()
    {
        suffix += 1;
    }
    let old_end = old.len() - suffix;
    let new_end = new.len() - suffix;
    let old_span_len = old_end.saturating_sub(prefix);
    let new_span_len = new_end.saturating_sub(prefix);
    if !(1..=MAX_PHRASE_WORDS).contains(&old_span_len)
        || !(1..=MAX_PHRASE_WORDS).contains(&new_span_len)
    {
        return vec![];
    }

    let old_start_byte = old[prefix].start();
    let old_end_byte = old[old_end - 1].end();
    let new_start_byte = new[prefix].start();
    let new_end_byte = new[new_end - 1].end();

    // Everything outside the replaced phrase must match byte-for-byte.
    if original[..old_start_byte] != edited[..new_start_byte]
        || original[old_end_byte..] != edited[new_end_byte..]
    {
        return vec![];
    }
    let heard = &original[old_start_byte..old_end_byte];
    let corrected = &edited[new_start_byte..new_end_byte];
    // Reject punctuation changes inside the phrase span.
    if !heard
        .chars()
        .all(|c| c.is_alphabetic() || c == ' ' || "'’-".contains(c))
        || !corrected
            .chars()
            .all(|c| c.is_alphabetic() || c == ' ' || "'’-".contains(c))
    {
        return vec![];
    }
    if protected(original, old_start_byte, old_end_byte)
        || protected(edited, new_start_byte, new_end_byte)
    {
        return vec![];
    }
    let heard_norm = heard.split_whitespace().collect::<Vec<_>>().join(" ");
    let corrected_norm = corrected.split_whitespace().collect::<Vec<_>>().join(" ");
    // Multi-word <-> single-word edits must either introduce a capitalized
    // proper noun/brand or be a close split/merge of the same word (e.g.,
    // "on boarding" -> "onboarding"), preventing prose rewrites like
    // "old" -> "some nice" from being learned.
    let heard_compact: String = heard_norm
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let corrected_compact: String = corrected_norm
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let introduces_proper_name = corrected_norm
        .split_whitespace()
        .any(|w| w.chars().next().is_some_and(char::is_uppercase));
    let close_split_or_merge =
        strsim::normalized_levenshtein(&heard_compact, &corrected_compact) >= 0.65;
    if !introduces_proper_name && !close_split_or_merge {
        return vec![];
    }
    let (before, after) = context(original, old_start_byte, old_end_byte);
    let entry = LearnedCorrection {
        id: String::new(),
        heard: heard_norm,
        corrected: corrected_norm,
        before,
        after,
    };
    valid_entry(&entry).then_some(entry).into_iter().collect()
}

fn heard_words(entry: &LearnedCorrection) -> Vec<String> {
    entry
        .heard
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .collect()
}

fn apply_entries(text: &str, entries: &[LearnedCorrection]) -> String {
    let words: Vec<_> = WORDS.find_iter(text).collect();
    if words.is_empty() || entries.is_empty() {
        return text.to_string();
    }
    let lower_words: Vec<String> = words.iter().map(|w| w.as_str().to_lowercase()).collect();
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut i = 0;

    while i < words.len() {
        let mut matched: Option<(usize, &str)> = None;
        for span_len in (1..=MAX_PHRASE_WORDS).rev() {
            if i + span_len > words.len() {
                continue;
            }
            let start = words[i].start();
            let end = words[i + span_len - 1].end();
            // Multi-word matches require only whitespace between matched tokens.
            let internal_whitespace_only = (i..i + span_len - 1).all(|k| {
                text[words[k].end()..words[k + 1].start()]
                    .chars()
                    .all(|c| c == ' ' || c == '\t')
            });
            if !internal_whitespace_only || protected(text, start, end) {
                continue;
            }
            let slice = &lower_words[i..i + span_len];
            let (before, after) = context(text, start, end);
            let replacements: Vec<_> = entries
                .iter()
                .filter(|e| {
                    valid_entry(e)
                        && heard_words(e) == slice
                        && (e.before.is_empty() || before.ends_with(&e.before))
                        && (e.after.is_empty() || after.starts_with(&e.after))
                })
                .collect();
            if let Some(entry) = replacements
                .first()
                .filter(|first| replacements.iter().all(|e| e.corrected == first.corrected))
            {
                matched = Some((span_len, entry.corrected.as_str()));
                break;
            }
        }
        if let Some((span_len, replacement)) = matched {
            let start = words[i].start();
            let end = words[i + span_len - 1].end();
            result.push_str(&text[cursor..start]);
            result.push_str(replacement);
            cursor = end;
            i += span_len;
        } else {
            i += 1;
        }
    }
    result.push_str(&text[cursor..]);
    result
}

pub fn apply(app: &AppHandle, text: &str) -> String {
    if !crate::settings::get_settings(app).correction_learning_enabled {
        return text.to_string();
    }
    apply_entries(text, &entries(app))
}

#[cfg(target_os = "macos")]
fn remember(app: &AppHandle, original: &str, edited: &str, generation: u64) {
    let learned = learn(original.trim(), edited.trim());
    if learned.is_empty() {
        status(app, "skipped");
        return;
    }
    let Ok(_guard) = STORE_LOCK.lock() else {
        return;
    };
    if GENERATION.load(Ordering::SeqCst) != generation {
        return;
    }
    let mut values = entries(app);
    for mut entry in learned {
        values.retain(|e| {
            !(e.heard.to_lowercase() == entry.heard.to_lowercase()
                && e.before == entry.before
                && e.after == entry.after)
        });
        entry.id = format!(
            "{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            values.len()
        );
        values.insert(0, entry);
    }
    values.truncate(LIMIT);
    status(
        app,
        if save(app, &values).is_ok() {
            "learned"
        } else {
            "error"
        },
    );
}

#[cfg(target_os = "macos")]
pub use macos::Observation;
#[cfg(not(target_os = "macos"))]
pub struct Observation;
#[cfg(not(target_os = "macos"))]
impl Observation {
    pub fn begin(_: &AppHandle, _: &str) -> Option<Self> {
        None
    }
    pub fn start(self, _: AppHandle) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learns_spelling_and_reuses_only_matching_context() {
        let e = learn(
            "Order groceries from Plinket.",
            "Order groceries from Blinkit.",
        );
        assert_eq!(e.len(), 1);
        assert_eq!(
            apply_entries("Please order groceries from plinket!", &e),
            "Please order groceries from Blinkit!"
        );
        assert_eq!(apply_entries("Open Plinket.", &e), "Open Plinket.");
    }
    #[test]
    fn learns_multi_word_and_unicode_corrections() {
        let split_to_single = learn(
            "Order groceries from blink it.",
            "Order groceries from Blinkit.",
        );
        assert_eq!(split_to_single.len(), 1);
        assert_eq!(split_to_single[0].heard, "blink it");
        assert_eq!(split_to_single[0].corrected, "Blinkit");
        assert_eq!(
            apply_entries(
                "Please order groceries from Blink It now.",
                &split_to_single
            ),
            "Please order groceries from Blinkit now."
        );
        assert_eq!(
            apply_entries("Just blink it twice.", &split_to_single),
            "Just blink it twice."
        );

        let single_to_multi = learn("Open chokran now.", "Open Chalk and Crayon now.");
        assert_eq!(single_to_multi.len(), 1);
        assert_eq!(
            apply_entries("Open CHOKRAN now.", &single_to_multi),
            "Open Chalk and Crayon now."
        );

        let unicode = learn("Meet Café owner.", "Meet Kafe owner.");
        assert_eq!(unicode.len(), 1);
        assert_eq!(
            apply_entries("Meet café owner.", &unicode),
            "Meet Kafe owner."
        );
    }
    #[test]
    fn ordinary_words_keep_their_meaning() {
        let e = learn(
            "Order groceries from blanket.",
            "Order groceries from Blinkit.",
        );
        assert_eq!(
            apply_entries("Buy a soft blanket. Order groceries from blanket.", &e),
            "Buy a soft blanket. Order groceries from Blinkit."
        );
        let e = learn("Create a post in canvas.", "Create a post in Canva.");
        assert_eq!(
            apply_entries("Paint on the canvas. Create a post in canvas.", &e),
            "Paint on the canvas. Create a post in Canva."
        );
    }
    #[test]
    fn rejects_rewrites_private_identifiers_and_grammar_edits() {
        for (a, b) in [
            ("Send to jane@gmail.com.", "Send to john@gmail.com."),
            ("Open `Plinket` now.", "Open `Blinkit` now."),
            ("Say \"Plinket\" now.", "Say \"Blinkit\" now."),
            ("Open https://Plinket.com.", "Open https://Blinkit.com."),
            ("Buy 12 books.", "Buy 13 books."),
            ("Buy twenty books.", "Buy thirty books."),
            ("She has a dog.", "She have a cat."),
            ("She has books.", "She have books."),
            ("Buy old books.", "Buy some nice books."),
            ("Open Plinket now.", "Open Blinkit, now."),
            ("Plinket", "Blinkit"),
        ] {
            assert!(learn(a, b).is_empty(), "{a}");
        }
    }
    #[test]
    fn protections_also_apply_on_future_dictation() {
        let e = learn("Open Plinket now.", "Open Blinkit now.");
        for text in [
            "Open `Plinket` now.",
            "Open \"Plinket\" now.",
            "Open Plinket@gmail.com now.",
            "Open https://Plinket.com now.",
            "Open Plinket_app now.",
        ] {
            assert_eq!(apply_entries(text, &e), text);
        }
    }
    #[test]
    fn conflicting_contexts_do_not_guess_or_chain() {
        let mut e = learn("Order from Plinket now.", "Order from Blinkit now.");
        e.extend(learn("Order from Plinket now.", "Order from Blanket now."));
        assert_eq!(
            apply_entries("Order from Plinket now.", &e),
            "Order from Plinket now."
        );
    }
    #[test]
    fn unicode_and_multiple_corrections_are_bounded() {
        let e = learn(
            "🙂 Order from Plinket and Sriggy.",
            "🙂 Order from Blinkit and Swiggy.",
        );
        assert_eq!(e.len(), 2);
        assert_eq!(
            apply_entries("🙂 Order from Plinket and Sriggy.", &e),
            "🙂 Order from Blinkit and Swiggy."
        );
        assert!(learn("Aaa Bbb Ccc Ddd.", "Eee Fff Ggg Hhh.").is_empty());
    }
}
