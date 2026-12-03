//! Conservative, opt-in corrections for named brands.
//! These are exact aliases, never global phonetic replacements.
use regex::Regex;
use std::sync::LazyLock;
use tauri::AppHandle;

static TERMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:painter[ \t]+tomato|otter[ \t]+(?:groceries|dinner)|(?:blink[ \t]+me|plinkme)[ \t]+(?:a[ \t]+)?blanket|blink[ \t]+it|blinkit|blinket|plinkit|blanket|amazon|swiggy|swaggy|sriggy|somato|sumato|tomato|zomato|carva|canva|canvas|chokran|chalk|crayon)\b").unwrap()
});
static PROTECTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)```.*?```|`[^`]*`|https?://\S+|www\.\S+|[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}|"(?:[^"\\]|\\.)*"|“[^”]*”"#).unwrap()
});
static GROCERY_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:order(?:ed|ing)?|otter|buy(?:ing)?|bought|get|getting|got)\b[^.!?;\n]{0,65}\b(?:groceries|grocery|vegetables|milk|essentials)\b[^.!?;\n]{0,25}\b(?:from|via|using|through)\s+$").unwrap()
});
static GROCERY_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s+grocery(?:\s+delivery)?\s+app\b").unwrap());

static FOOD_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:order(?:ed|ing)?|otter)\s+(?:food|dinner|lunch|breakfast|takeaway|takeout)\s+(?:from|on|via|using|through)\s+(?:(?:zomato|somato|sumato|tomato|swiggy|swaggy|sriggy)\s+(?:and|or)\s+)?$").unwrap()
});
static PAINT_COMMAND_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:canva|then)\s+$").unwrap());
static PAINT_CANVAS_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s+on\s+(?:the\s+|a\s+)?canvas\b").unwrap());
static PRODUCE_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:soup|sauce|juice|puree|paste|farm|plants?|seeds?)\b").unwrap()
});
static GROCERY_REQUEST_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:order(?:ed|ing)?|otter)\s+groceries\s+from\s+(?:blinkit|blinket|plinkit|blanket|blink\s+it)\s+and\s+$").unwrap()
});
static DELIVERY_FROM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+from\s+(?:blinkit|blinket|plinkit|blanket|somato|sumato|zomato|swiggy|swaggy|amazon)\b").unwrap()
});
static DESIGN_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:create[ds]?|creating|make|making|made|design(?:ed|ing)?|edit(?:ing)?|update|updating)\b[^.!?;\n]{0,65}\b(?:instagram|social\s+media)\b[^.!?;\n]{0,30}\b(?:in|using|with)\s+$").unwrap()
});
static DESIGN_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:graphic\s+design|design)\s+(?:app|software|platform)\b").unwrap()
});
static LITERAL_CANVAS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:paint(?:ed|ing)?|brush|fabric|cloth|tent|bag|easel|cotton|linen|blank|resize|resizing|dimensions|resolution|html|javascript|element|lms|learning|classroom|class|classes|course|school|student|teacher|lesson|assignment)\b").unwrap()
});
static APP_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:open|launch|install|download|update|restart|quit)\s+(?:(?:the|both)\s+)?(?:(?:chalk|crayon)\s+and\s+)?$").unwrap()
});
static APP_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s+(?:app|software|application|editor)\b").unwrap());
static GUARDED_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:blankets?|canvas(?:es)?|tomato(?:es)?|blinkit|amazon|swiggy|zomato|canva|chalk|crayons?)\b",
    )
    .unwrap()
});
static SPOKEN_ADDRESS_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:@|attherate|at\s+the\s+rate|at(?:\s+sign)?)\s*[a-z0-9-]+(?:\s*(?:\.|\bdot\b|\bperiod\b)\s*[a-z0-9-]+)+|^\s+(?:dot|period)\s+[a-z]{2,}\b").unwrap()
});

fn normalized(term: &str) -> String {
    term.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Avoid sending these names through the older context-free fuzzy matcher or
/// decode hint list when this dictionary is enabled.
pub fn owns_custom_word(word: &str) -> bool {
    matches!(
        normalized(word).as_str(),
        "blinkit"
            | "blinket"
            | "plinkit"
            | "blink it"
            | "blanket"
            | "amazon"
            | "swiggy"
            | "sumato"
            | "sriggy"
            | "swaggy"
            | "tomato"
            | "somato"
            | "zomato"
            | "carva"
            | "canva"
            | "canvas"
            | "chalk"
            | "crayon"
            | "chalk and crayon"
            | "chokran"
    )
}

pub fn legacy_custom_words(words: &[String], enabled: bool) -> Vec<String> {
    words
        .iter()
        .filter(|word| !enabled || !owns_custom_word(word))
        .cloned()
        .collect()
}

fn segment_bounds(text: &str, start: usize, end: usize) -> (usize, usize) {
    let boundary: &[char] = &['.', '!', '?', ';', '\n'];
    let left = text[..start].rfind(boundary).map_or(0, |p| p + 1);
    let right = text[end..].find(boundary).map_or(text.len(), |p| end + p);
    (left, right)
}

pub fn format(text: &str, enabled: bool) -> String {
    if !enabled {
        return text.to_string();
    }
    let protected: Vec<_> = PROTECTED.find_iter(text).collect();
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    for term in TERMS.find_iter(text) {
        let mut suffix = text[term.end()..].chars();
        let identifier_suffix = match suffix.next() {
            Some('.') => suffix
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_'),
            Some(c) => "_/@\\-".contains(c),
            None => false,
        };
        if protected
            .iter()
            .any(|p| p.start() < term.end() && term.start() < p.end())
            || text[..term.start()]
                .chars()
                .next_back()
                .is_some_and(|c| "._/@\\-".contains(c))
            || identifier_suffix
        {
            continue;
        }
        let (left, right) = segment_bounds(text, term.start(), term.end());
        let before = &text[left..term.start()];
        let after = &text[term.end()..right];
        if SPOKEN_ADDRESS_AFTER.is_match(&text[term.end()..]) {
            continue;
        }
        let target = match normalized(term.as_str()).as_str() {
            "blinkit" => Some("Blinkit"),
            "amazon" => Some("Amazon"),
            "swiggy" => Some("Swiggy"),
            "somato" | "sumato" | "zomato" => Some("Zomato"),
            "tomato" if FOOD_BEFORE.is_match(before) && !PRODUCE_AFTER.is_match(after) => {
                Some("Zomato")
            }
            "swaggy" | "sriggy" if FOOD_BEFORE.is_match(before) => Some("Swiggy"),
            "painter tomato"
                if (before.trim().is_empty() || PAINT_COMMAND_BEFORE.is_match(before))
                    && PAINT_CANVAS_AFTER.is_match(after) =>
            {
                Some("paint a tomato")
            }
            "otter groceries" if before.trim().is_empty() && DELIVERY_FROM.is_match(after) => {
                Some("Order groceries")
            }
            "otter dinner" if before.trim().is_empty() && DELIVERY_FROM.is_match(after) => {
                Some("Order dinner")
            }
            "blink me blanket" | "blink me a blanket" | "plinkme blanket" | "plinkme a blanket"
                if GROCERY_REQUEST_BEFORE.is_match(before) =>
            {
                Some("bring me a blanket")
            }
            "carva" | "canva" => Some("Canva"),
            "chokran" => Some("Chalk and Crayon"),
            "blanket" | "blink it" | "blinket" | "plinkit"
                if GROCERY_BEFORE.is_match(before) || GROCERY_AFTER.is_match(after) =>
            {
                Some("Blinkit")
            }
            "canvas"
                if !LITERAL_CANVAS.is_match(&text[left..right])
                    && (DESIGN_BEFORE.is_match(before) || DESIGN_AFTER.is_match(after)) =>
            {
                Some("Canva")
            }
            "chalk" if APP_BEFORE.is_match(before) || APP_AFTER.is_match(after) => Some("Chalk"),
            "crayon" if APP_BEFORE.is_match(before) || APP_AFTER.is_match(after) => Some("Crayon"),
            _ => None,
        };
        if let Some(target) = target {
            result.push_str(&text[cursor..term.start()]);
            result.push_str(target);
            cursor = term.end();
        }
    }
    result.push_str(&text[cursor..]);
    result
}

fn guarded_counts(text: &str) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for word in GUARDED_WORDS.find_iter(text) {
        let lower = word.as_str().to_ascii_lowercase();
        let key = match lower.as_str() {
            "blankets" => "blanket",
            "canvases" => "canvas",
            "crayons" => "crayon",
            "tomatoes" => "tomato",
            other => other,
        };
        *counts.entry(key.to_string()).or_default() += 1;
    }
    counts
}

/// A cleanup model may fix grammar, but cannot change unresolved ordinary words
/// into brands, invent a listed brand, or remove the resolved brand names.
pub fn cleanup_preserves_dictionary(prepared: &str, candidate: &str) -> bool {
    guarded_counts(prepared) == guarded_counts(candidate)
        && PROTECTED
            .find_iter(prepared)
            .all(|p| candidate.contains(p.as_str()))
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
pub fn preview_brand_dictionary(app: AppHandle, text: String) -> Result<String, String> {
    if text.trim().is_empty() || text.chars().count() > 2000 {
        return Err("Enter between 1 and 2000 characters.".into());
    }
    Ok(format(
        &text,
        crate::settings::get_settings(&app).brand_dictionary_enabled,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_the_requested_names_with_clear_context() {
        for (input, expected) in [
            (
                "Order groceries from blanket",
                "Order groceries from Blinkit",
            ),
            (
                "Order groceries from blink it",
                "Order groceries from Blinkit",
            ),
            ("Use the blanket grocery app", "Use the Blinkit grocery app"),
            ("Order dinner on Somato", "Order dinner on Zomato"),
            (
                "Create an Instagram post in canvas",
                "Create an Instagram post in Canva",
            ),
            ("Create a poster in Carva", "Create a poster in Canva"),
            ("Open chalk and crayon", "Open Chalk and Crayon"),
            (
                "I use chokran for design work",
                "I use Chalk and Crayon for design work",
            ),
            (
                "amazon, swiggy, blinkit, zomato, canva",
                "Amazon, Swiggy, Blinkit, Zomato, Canva",
            ),
        ] {
            assert_eq!(format(input, true), expected, "{input}");
        }
    }

    #[test]
    fn corrects_observed_voice_variants_only_in_supported_contexts() {
        for (input, expected) in [
            (
                "order groceries from blinket and bring me a blanket.",
                "order groceries from Blinkit and bring me a blanket.",
            ),
            (
                "Otter groceries from Plinkit and Plinkme blanket.",
                "Order groceries from Blinkit and bring me a blanket.",
            ),
            (
                "Order groceries from Blinkit and blink me blanket",
                "Order groceries from Blinkit and bring me a blanket",
            ),
            (
                "Otter dinner from Sumato in Swiggy.",
                "Order dinner from Zomato in Swiggy.",
            ),
            (
                "Order dinner from tomato and Swaggy",
                "Order dinner from Zomato and Swiggy",
            ),
            ("Order dinner from tomato", "Order dinner from Zomato"),
            ("Buy a tomato from Amazon", "Buy a tomato from Amazon"),
            ("Make dinner from tomato", "Make dinner from tomato"),
            (
                "Order dinner from tomato soup",
                "Order dinner from tomato soup",
            ),
            (
                "Order dinner from the tomato farm",
                "Order dinner from the tomato farm",
            ),
            (
                "The otter swam past a blanket",
                "The otter swam past a blanket",
            ),
            ("Blink me a blanket", "Blink me a blanket"),
            ("That outfit is swaggy", "That outfit is swaggy"),
            ("tomato", "tomato"),
            ("blinket", "blinket"),
            (
                "say \"Order dinner from tomato\"",
                "say \"Order dinner from tomato\"",
            ),
            ("tomato at example dot com", "tomato at example dot com"),
        ] {
            let result = format(input, true);
            assert_eq!(result, expected, "{input}");
            assert_eq!(format(&result, true), result, "idempotence: {input}");
            assert_eq!(format(input, false), input);
        }
    }

    #[test]
    fn repairs_sriggy_and_painter_only_with_delivery_or_art_context() {
        for (input, expected) in [
            ("Order dinner from Zomato and sriggy", "Order dinner from Zomato and Swiggy"),
            ("Order dinner from sriggy", "Order dinner from Swiggy"),
            ("Dinner from Zomato and sriggy", "Dinner from Zomato and sriggy"),
            ("I met Sriggy yesterday", "I met Sriggy yesterday"),
            ("Create an Instagram post in Canva Painter Tomato on the Canvas then resize the canvas", "Create an Instagram post in Canva paint a tomato on the Canvas then resize the canvas"),
            ("Painter Tomato on the canvas", "paint a tomato on the canvas"),
            ("The painter Tomato signed the canvas", "The painter Tomato signed the canvas"),
            ("I hired a painter Tomato on the canvas is the title", "I hired a painter Tomato on the canvas is the title"),
            ("Painter Tomato is a character", "Painter Tomato is a character"),
            ("Use `Painter Tomato on the Canvas` literally", "Use `Painter Tomato on the Canvas` literally"),
            ("sriggy@example.com", "sriggy@example.com"),
        ] {
            let output = format(input, true);
            assert_eq!(output, expected, "{input}");
            assert_eq!(format(&output, true), output);
            assert_eq!(format(input, false), input);
        }
    }

    #[test]
    fn preserves_ordinary_and_ambiguous_uses_exactly() {
        for input in [
            "Bring me a blanket",
            "Buy a blanket from Amazon",
            "Put the groceries on the blanket",
            "Paint on the canvas",
            "Resize the canvas",
            "The canvas is blank",
            "Open Canvas",
            "Upload the presentation to Canvas for class",
            "Create a painting using canvas",
            "Create a presentation in Canvas for class",
            "Create a template using canvas",
            "Create an Instagram post in Canvas for a school assignment",
            "Use a blanket to get groceries",
            "Use chalk and crayon to draw on paper",
            "a blanket and a canvas",
            "blink it twice",
        ] {
            assert_eq!(format(input, true), input, "{input}");
        }
    }

    #[test]
    fn handles_mixed_mentions_without_global_replacement() {
        assert_eq!(
            format("Order groceries from blanket and bring a blanket", true),
            "Order groceries from Blinkit and bring a blanket"
        );
        assert_eq!(
            format(
                "Create an Instagram post in canvas. Paint on the canvas.",
                true
            ),
            "Create an Instagram post in Canva. Paint on the canvas."
        );
        assert_eq!(
            format(
                "Create an Instagram post in canvas and paint on canvas",
                true
            ),
            "Create an Instagram post in canvas and paint on canvas"
        );
    }

    #[test]
    fn preserves_quotes_urls_addresses_and_identifiers() {
        for input in [
            "Say \"Order groceries from blanket\"",
            "Use `canvas` in code",
            "https://canvas.com/blanket",
            "canvas@example.com",
            "Open canvas.png",
            "Create an Instagram post in canvas.js",
            "somato at example dot com",
            "carva dot com",
        ] {
            assert_eq!(format(input, true), input);
        }
    }

    #[test]
    fn model_guard_blocks_wrong_common_word_and_brand_rewrites() {
        for (source, wrong) in [
            ("Bring a blanket", "Bring Blinkit"),
            ("Paint on the canvas", "Paint on Canva"),
            (
                "Order groceries from Blinkit and bring a blanket",
                "Order groceries from Blinkit and bring Blinkit",
            ),
            ("Bring a blanket", "Bring a blanket from Blinkit"),
        ] {
            assert!(!cleanup_preserves_dictionary(source, wrong));
        }
        assert!(cleanup_preserves_dictionary(
            "I needs two canvases",
            "I need two canvases."
        ));
        assert!(cleanup_preserves_dictionary(
            "Order groceries from Blinkit",
            "Order groceries from Blinkit."
        ));
    }

    #[test]
    fn disabled_is_exact_and_enabled_is_idempotent() {
        let input = "Order groceries from blanket and paint on canvas";
        assert_eq!(format(input, false), input);
        let first = format(input, true);
        assert_eq!(format(&first, true), first);
        assert!(owns_custom_word(" Blink It "));
        assert!(!owns_custom_word("AcmeAnalytics"));
    }
}
