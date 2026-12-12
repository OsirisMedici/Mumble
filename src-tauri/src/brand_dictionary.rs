//! Opt-in, user-editable contextual brand dictionary.
//! Matches exact user-defined brands and aliases with optional sentence-level
//! context and literal exclusion words, while protecting code, URLs, emails,
//! quoted text, and spoken email addresses.
use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;
use tauri::AppHandle;

pub const MAX_BRAND_ENTRIES: usize = 200;
pub const MAX_BRAND_FIELD_CHARS: usize = 80;
pub const MAX_BRAND_TERMS_PER_FIELD: usize = 20;

static PROTECTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)```.*?```|`[^`]*`|https?://\S+|www\.\S+|[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}|"(?:[^"\\]|\\.)*"|“[^”]*”"#).unwrap()
});
static PROTECTED_LINKS_AND_EMAILS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https?://\S+|www\.\S+|[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").unwrap()
});
static SPOKEN_ADDRESS_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:@|attherate|at\s+the\s+rate|at(?:\s+sign|\s+the)?)\s*[a-z0-9-]+(?:\s*(?:\.|\bdot\b|\bperiod\b)\s*[a-z0-9-]+)+|^\s+(?:dot|period)\s+[a-z]{2,}\b").unwrap()
});

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BrandEntry {
    pub id: String,
    pub brand: String,
    pub aliases: Vec<String>,
    pub context_words: Vec<String>,
    pub exclude_words: Vec<String>,
}

fn normalized(term: &str) -> String {
    term.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn clean_term(term: &str) -> String {
    term.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_list(items: &[String]) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for raw in items {
        let item = clean_term(raw);
        if item.is_empty() {
            continue;
        }
        if item.chars().count() > MAX_BRAND_FIELD_CHARS {
            return Err(format!(
                "Brand terms must be at most {MAX_BRAND_FIELD_CHARS} characters."
            ));
        }
        let key = item.to_lowercase();
        if seen.insert(key) {
            cleaned.push(item);
        }
    }
    if cleaned.len() > MAX_BRAND_TERMS_PER_FIELD {
        return Err(format!(
            "Each brand rule supports at most {MAX_BRAND_TERMS_PER_FIELD} terms per list."
        ));
    }
    Ok(cleaned)
}

pub fn sanitize_entries(entries: Vec<BrandEntry>) -> Result<Vec<BrandEntry>, String> {
    if entries.len() > MAX_BRAND_ENTRIES {
        return Err(format!(
            "Brand dictionary supports at most {MAX_BRAND_ENTRIES} entries."
        ));
    }
    let mut result = Vec::with_capacity(entries.len());
    let mut used_ids = HashSet::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let brand = clean_term(&entry.brand);
        if brand.is_empty() {
            return Err("Each brand rule must include a brand spelling.".into());
        }
        if brand.chars().count() > MAX_BRAND_FIELD_CHARS {
            return Err(format!(
                "Brand names must be at most {MAX_BRAND_FIELD_CHARS} characters."
            ));
        }
        let brand_key = brand.to_lowercase();
        let aliases: Vec<String> = clean_list(&entry.aliases)?
            .into_iter()
            .filter(|alias| alias.to_lowercase() != brand_key)
            .collect();
        let context_words = clean_list(&entry.context_words)?;
        let exclude_words = clean_list(&entry.exclude_words)?;
        let raw_id = entry.id.trim();
        let mut id = if raw_id.is_empty() || raw_id.chars().count() > MAX_BRAND_FIELD_CHARS {
            format!("brand-{}", index + 1)
        } else {
            raw_id.to_string()
        };
        while !used_ids.insert(id.clone()) {
            id.push_str("-x");
        }
        result.push(BrandEntry {
            id,
            brand,
            aliases,
            context_words,
            exclude_words,
        });
    }
    Ok(result)
}

/// Avoid sending user-configured contextual brand names or aliases through the
/// older context-free fuzzy matcher or Whisper decode hint list when enabled.
pub fn owns_custom_word(word: &str, entries: &[BrandEntry]) -> bool {
    let needle = normalized(word);
    if needle.is_empty() {
        return false;
    }
    entries.iter().any(|entry| {
        normalized(&entry.brand) == needle
            || entry
                .aliases
                .iter()
                .any(|alias| normalized(alias) == needle)
    })
}

pub fn legacy_custom_words(words: &[String], enabled: bool, entries: &[BrandEntry]) -> Vec<String> {
    words
        .iter()
        .filter(|word| !enabled || !owns_custom_word(word, entries))
        .cloned()
        .collect()
}

fn segment_bounds(text: &str, start: usize, end: usize) -> (usize, usize) {
    let boundary: &[char] = &['.', '!', '?', ';', '\n'];
    let left = text[..start].rfind(boundary).map_or(0, |p| p + 1);
    let right = text[end..].find(boundary).map_or(text.len(), |p| end + p);
    (left, right)
}

fn phrase_pattern(term: &str) -> String {
    term.split_whitespace()
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(r"[ \t]+")
}

fn whole_phrase_regex(terms: &[String]) -> Option<Regex> {
    let mut parts: Vec<String> = terms
        .iter()
        .map(|t| clean_term(t))
        .filter(|t| !t.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|a| std::cmp::Reverse(a.len()));
    let body = parts
        .iter()
        .map(|p| phrase_pattern(p))
        .collect::<Vec<_>>()
        .join("|");
    Regex::new(&format!(r"(?i)\b(?:{body})\b")).ok()
}

fn is_identifier_or_protected(
    text: &str,
    start: usize,
    end: usize,
    protected: &[regex::Match<'_>],
) -> bool {
    let mut suffix = text[end..].chars();
    let identifier_suffix = match suffix.next() {
        Some('.') => suffix
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_'),
        Some(c) => "_/@\\-".contains(c),
        None => false,
    };
    protected.iter().any(|p| p.start() < end && start < p.end())
        || text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| "._/@\\-".contains(c))
        || identifier_suffix
        || SPOKEN_ADDRESS_AFTER.is_match(&text[end..])
}

struct Candidate<'a> {
    brand: &'a str,
    is_alias: bool,
    context_re: Option<Regex>,
    exclude_re: Option<Regex>,
}

pub fn format(text: &str, enabled: bool, entries: &[BrandEntry]) -> String {
    if !enabled || entries.is_empty() || text.is_empty() {
        return text.to_string();
    }

    let mut term_map: BTreeMap<String, Vec<Candidate<'_>>> = BTreeMap::new();
    let mut all_terms: Vec<String> = Vec::new();
    let mut seen_terms = HashSet::new();

    for entry in entries {
        let brand = entry.brand.trim();
        if brand.is_empty() {
            continue;
        }
        let context_re = whole_phrase_regex(&entry.context_words);
        let exclude_re = whole_phrase_regex(&entry.exclude_words);

        let brand_key = normalized(brand);
        if seen_terms.insert(brand_key.clone()) {
            all_terms.push(brand.to_string());
        }
        term_map.entry(brand_key).or_default().push(Candidate {
            brand,
            is_alias: false,
            context_re: None,
            exclude_re: exclude_re.clone(),
        });

        for alias in &entry.aliases {
            let clean = clean_term(alias);
            let key = normalized(&clean);
            if key.is_empty() || key == normalized(brand) {
                continue;
            }
            if seen_terms.insert(key.clone()) {
                all_terms.push(clean);
            }
            term_map.entry(key).or_default().push(Candidate {
                brand,
                is_alias: true,
                context_re: context_re.clone(),
                exclude_re: exclude_re.clone(),
            });
        }
    }

    let Some(terms_re) = whole_phrase_regex(&all_terms) else {
        return text.to_string();
    };

    let protected: Vec<_> = PROTECTED.find_iter(text).collect();
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;

    for m in terms_re.find_iter(text) {
        if is_identifier_or_protected(text, m.start(), m.end(), &protected) {
            continue;
        }
        let key = normalized(m.as_str());
        let Some(candidates) = term_map.get(&key) else {
            continue;
        };
        let (left, right) = segment_bounds(text, m.start(), m.end());
        let segment = &text[left..right];
        let segment_without_match = format!("{}{}", &text[left..m.start()], &text[m.end()..right]);

        let matched: Vec<&str> = candidates
            .iter()
            .filter(|c| {
                if c.exclude_re.as_ref().is_some_and(|re| re.is_match(segment)) {
                    return false;
                }
                if !c.is_alias {
                    return true;
                }
                c.context_re
                    .as_ref()
                    .is_none_or(|re| re.is_match(&segment_without_match))
            })
            .map(|c| c.brand)
            .collect();

        // Only replace when every matching rule agrees on the same target brand.
        if let Some(first) = matched.first() {
            if matched.iter().all(|b| b == first) && m.as_str() != *first {
                result.push_str(&text[cursor..m.start()]);
                result.push_str(first);
                cursor = m.end();
            }
        }
    }

    result.push_str(&text[cursor..]);
    result
}

fn count_term(text: &str, term: &str) -> usize {
    let Some(re) = whole_phrase_regex(&[term.to_string()]) else {
        return 0;
    };
    re.find_iter(text).count()
}

/// Guard against a cleanup model inventing a configured brand or converting an
/// unresolved ordinary alias (such as "blanket" or "canvas") into a brand,
/// while still allowing explicit retractions ("from Blinkit, sorry, Zomato").
pub fn cleanup_preserves_dictionary(
    prepared: &str,
    candidate: &str,
    entries: &[BrandEntry],
) -> bool {
    let candidate_lower = candidate.to_lowercase();
    let preserves_links = PROTECTED_LINKS_AND_EMAILS.find_iter(prepared).all(|m| {
        let span = m.as_str();
        if span.contains('@') {
            candidate_lower.contains(&span.to_lowercase())
        } else {
            candidate.contains(span)
        }
    });
    if !preserves_links {
        return false;
    }

    for entry in entries {
        if entry.brand.trim().is_empty() {
            continue;
        }
        let brand_before = count_term(prepared, &entry.brand);
        let brand_after = count_term(candidate, &entry.brand);
        if brand_after > brand_before {
            return false;
        }
    }
    true
}

#[tauri::command]
#[specta::specta]
pub fn set_brand_dictionary_enabled(app: AppHandle, enabled: bool) {
    let mut settings = crate::settings::get_settings(&app);
    settings.brand_dictionary_enabled = enabled;
    crate::settings::write_settings(&app, settings);
}

#[tauri::command]
#[specta::specta]
pub fn set_brand_dictionary_entries(
    app: AppHandle,
    entries: Vec<BrandEntry>,
) -> Result<Vec<BrandEntry>, String> {
    let sanitized = sanitize_entries(entries)?;
    let mut settings = crate::settings::get_settings(&app);
    settings.brand_dictionary_entries = sanitized.clone();
    crate::settings::write_settings(&app, settings);
    Ok(sanitized)
}

#[tauri::command]
#[specta::specta]
pub fn preview_brand_dictionary(app: AppHandle, text: String) -> Result<String, String> {
    if text.trim().is_empty() || text.chars().count() > 2000 {
        return Err("Enter between 1 and 2000 characters.".into());
    }
    let settings = crate::settings::get_settings(&app);
    Ok(format(
        &text,
        settings.brand_dictionary_enabled,
        &settings.brand_dictionary_entries,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<BrandEntry> {
        vec![
            BrandEntry {
                id: "blinkit".into(),
                brand: "Blinkit".into(),
                aliases: vec![
                    "blink it".into(),
                    "blinket".into(),
                    "plinkit".into(),
                    "blanket".into(),
                ],
                context_words: vec!["groceries".into(), "grocery".into(), "milk".into()],
                exclude_words: vec!["soft".into(), "warm".into(), "bed".into()],
            },
            BrandEntry {
                id: "canva".into(),
                brand: "Canva".into(),
                aliases: vec!["carva".into(), "canvas".into()],
                context_words: vec!["instagram".into(), "poster".into(), "design".into()],
                exclude_words: vec![
                    "paint".into(),
                    "painting".into(),
                    "resize".into(),
                    "html".into(),
                    "class".into(),
                    "school".into(),
                ],
            },
            BrandEntry {
                id: "zomato".into(),
                brand: "Zomato".into(),
                aliases: vec!["somato".into(), "tomato".into()],
                context_words: vec!["dinner".into(), "lunch".into(), "food".into()],
                exclude_words: vec!["soup".into(), "sauce".into(), "salad".into()],
            },
            BrandEntry {
                id: "linear".into(),
                brand: "Linear".into(),
                aliases: vec!["lenear".into()],
                context_words: vec![],
                exclude_words: vec![],
            },
        ]
    }

    #[test]
    fn replaces_aliases_only_when_context_matches_and_exclusions_do_not() {
        let entries = sample_entries();
        for (input, expected) in [
            (
                "Order groceries from blanket",
                "Order groceries from Blinkit",
            ),
            (
                "Order groceries from blink it",
                "Order groceries from Blinkit",
            ),
            ("Bring me a blanket", "Bring me a blanket"),
            (
                "Create an Instagram post in canvas",
                "Create an Instagram post in Canva",
            ),
            ("Paint on the canvas", "Paint on the canvas"),
            (
                "Create a painting using canvas",
                "Create a painting using canvas",
            ),
            (
                "Create an Instagram post in canvas and paint on canvas",
                "Create an Instagram post in canvas and paint on canvas",
            ),
            ("Order dinner from tomato", "Order dinner from Zomato"),
            (
                "Order tomato soup for dinner",
                "Order tomato soup for dinner",
            ),
            ("Open lenear for bugs", "Open Linear for bugs"),
            ("Check canva and blinkit", "Check Canva and Blinkit"),
        ] {
            let output = format(input, true, &entries);
            assert_eq!(output, expected, "{input}");
            assert_eq!(format(&output, true, &entries), output);
            assert_eq!(format(input, false, &entries), input);
        }
    }

    #[test]
    fn handles_mixed_sentences_and_protected_spans() {
        let entries = sample_entries();
        assert_eq!(
            format(
                "Create an Instagram post in canvas. Paint on the canvas.",
                true,
                &entries
            ),
            "Create an Instagram post in Canva. Paint on the canvas."
        );
        for protected in [
            "Say \"Order groceries from blanket\"",
            "Use `lenear` in code",
            "https://canvas.com/lenear",
            "lenear@example.com",
            "Create an Instagram post in canvas.js",
            "somato at example dot com",
            "carva dot com",
        ] {
            assert_eq!(format(protected, true, &entries), protected);
        }
    }

    #[test]
    fn guard_blocks_invented_brands_but_allows_explicit_retractions() {
        let entries = sample_entries();
        assert!(!cleanup_preserves_dictionary(
            "Bring a blanket",
            "Bring Blinkit",
            &entries
        ));
        assert!(!cleanup_preserves_dictionary(
            "Bring a blanket",
            "Bring a blanket from Blinkit",
            &entries
        ));
        assert!(!cleanup_preserves_dictionary(
            "Paint on the canvas",
            "Paint on Canva",
            &entries
        ));
        assert!(cleanup_preserves_dictionary(
            "Order groceries from Blinkit, sorry, Zomato",
            "Order groceries from Zomato.",
            &entries
        ));
        assert!(cleanup_preserves_dictionary(
            "Email Alex@Example.com",
            "Email alex@example.com.",
            &entries
        ));
    }

    #[test]
    fn validates_and_deduplicates_user_entries_safely() {
        let entries = sanitize_entries(vec![BrandEntry {
            id: "".into(),
            brand: "  C++ (Core)  ".into(),
            aliases: vec![
                "c plus plus".into(),
                "C PLUS PLUS".into(),
                "c++ (core)".into(),
            ],
            context_words: vec!["compiler".into(), "  ".into()],
            exclude_words: vec![],
        }])
        .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "brand-1");
        assert_eq!(entries[0].brand, "C++ (Core)");
        assert_eq!(entries[0].aliases, vec!["c plus plus"]);
        assert_eq!(
            format("Use c plus plus compiler", true, &entries),
            "Use C++ (Core) compiler"
        );
        assert!(sanitize_entries(vec![BrandEntry::default()]).is_err());
    }

    #[test]
    fn owns_custom_word_tracks_configured_entries_dynamically() {
        let entries = sample_entries();
        assert!(owns_custom_word(" Blink It ", &entries));
        assert!(owns_custom_word("Linear", &entries));
        assert!(!owns_custom_word("AcmeAnalytics", &entries));
        assert!(!owns_custom_word("Blinkit", &[]));
    }
}
