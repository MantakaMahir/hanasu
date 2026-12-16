//! Import and export of the dictionary, replacement rules, and snippets.
//!
//! Export writes Hanasu's own JSON. Import also reads word lists from other apps:
//! JSON arrays, CSV with or without a header row, and plain text with one word
//! per line.

use crate::library::{
    self, Library, MAX_REPLACEMENTS, MAX_SNIPPETS, MAX_WORDS, Replacement, Snippet,
};
use serde::Serialize;
use serde_json::Value;

pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_NAME: &str = "hanasu-words.json";
const FORMAT: &str = "hanasu-words";

#[derive(Default)]
pub struct Bundle {
    pub dictionary: Vec<String>,
    pub replacements: Vec<Replacement>,
    pub snippets: Vec<Snippet>,
}

#[derive(Serialize)]
struct Export<'a> {
    format: &'static str,
    version: u32,
    dictionary: &'a [String],
    starred: &'a [String],
    replacements: &'a [Replacement],
    snippets: &'a [Snippet],
}

pub fn export(library: &Library) -> Vec<u8> {
    let mut data = serde_json::to_vec_pretty(&Export {
        format: FORMAT,
        version: 1,
        dictionary: &library.dictionary,
        starred: &library.starred,
        replacements: &library.replacements,
        snippets: &library.snippets,
    })
    .unwrap_or_default();
    data.push(b'\n');
    data
}

const WORD_KEYS: &[&str] = &[
    "word",
    "words",
    "term",
    "vocabulary",
    "dictionary",
    "phrase",
];
const TRIGGER_KEYS: &[&str] = &[
    "trigger",
    "shortcut",
    "abbreviation",
    "keyword",
    "cue",
    "spoken",
];
const EXPANSION_KEYS: &[&str] = &[
    "expansion",
    "text",
    "snippet",
    "content",
    "replacement",
    "value",
];

fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "1" | "y"
    )
}

/// Reads a file chosen by the user, guessing the format from its extension.
pub fn parse(extension: &str, data: &[u8]) -> Result<Bundle, &'static str> {
    let text = std::str::from_utf8(data)
        .map_err(|_| "Hanasu can read JSON, CSV, or text files saved as UTF-8.")?;
    let text = text.trim_start_matches('\u{feff}');
    match extension.to_ascii_lowercase().as_str() {
        "json" => parse_json(text),
        "csv" => Ok(parse_csv(text, ',')),
        "tsv" => Ok(parse_csv(text, '\t')),
        _ if text.trim_start().starts_with(['{', '[']) => parse_json(text),
        _ => Ok(parse_lines(text)),
    }
}

fn parse_lines(text: &str) -> Bundle {
    Bundle {
        dictionary: text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(Into::into)
            .collect(),
        ..Bundle::default()
    }
}

fn parse_json(text: &str) -> Result<Bundle, &'static str> {
    let value: Value = serde_json::from_str(text).map_err(|_| "That file isn't valid JSON.")?;
    let mut bundle = Bundle::default();
    let field = |object: &serde_json::Map<String, Value>, keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|key| object.get(*key)?.as_str().map(str::to_owned))
    };
    let add = |item: &Value, bundle: &mut Bundle, kind: Option<&str>| match item {
        Value::String(word) if kind != Some("snippets") && kind != Some("replacements") => {
            bundle.dictionary.push(word.clone());
        }
        Value::Object(object) => {
            if let (Some(from), Some(to)) = (field(object, &["from"]), field(object, &["to"])) {
                bundle.replacements.push(Replacement { from, to });
            } else if let (Some(trigger), Some(expansion)) =
                (field(object, TRIGGER_KEYS), field(object, EXPANSION_KEYS))
            {
                let flag = |key: &str| {
                    object.get(key).is_some_and(|value| {
                        value
                            .as_bool()
                            .unwrap_or_else(|| value.as_str().is_some_and(truthy))
                    })
                };
                bundle.snippets.push(Snippet {
                    trigger,
                    expansion,
                    inline: flag("inline"),
                    rich: flag("rich"),
                });
            } else if let Some(word) = field(object, WORD_KEYS) {
                bundle.dictionary.push(word);
            }
        }
        _ => {}
    };
    match &value {
        Value::Array(items) => items.iter().for_each(|item| add(item, &mut bundle, None)),
        Value::Object(object) => {
            let mut found = false;
            for (key, kind) in [
                ("dictionary", "dictionary"),
                ("words", "dictionary"),
                ("vocabulary", "dictionary"),
                ("replacements", "replacements"),
                ("snippets", "snippets"),
            ] {
                if let Some(Value::Array(items)) = object.get(key) {
                    found = true;
                    items
                        .iter()
                        .for_each(|item| add(item, &mut bundle, Some(kind)));
                }
            }
            if !found {
                add(&value, &mut bundle, None);
            }
        }
        _ => {}
    }
    Ok(bundle)
}

/// Splits CSV into rows, following quotes and doubled quotes.
fn csv_rows(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == separator {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|field| !field.trim().is_empty()));
    rows
}

fn parse_csv(text: &str, separator: char) -> Bundle {
    let mut rows = csv_rows(text, separator).into_iter();
    let mut bundle = Bundle::default();
    let Some(first) = rows.next() else {
        return bundle;
    };
    let header: Vec<String> = first
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let column = |names: &[&str]| {
        header
            .iter()
            .position(|name| names.contains(&name.as_str()))
    };
    let (word, trigger, expansion, from, to) = (
        column(WORD_KEYS),
        column(TRIGGER_KEYS),
        column(EXPANSION_KEYS),
        column(&["from"]),
        column(&["to"]),
    );
    let (inline, rich) = (column(&["inline"]), column(&["rich"]));
    let has_header = [word, trigger, expansion, from, to]
        .iter()
        .any(Option::is_some);
    let get = |row: &[String], index: Option<usize>| {
        index
            .and_then(|index| row.get(index))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    if !has_header {
        // Without a header, one column is a word list and two are trigger and text.
        for row in std::iter::once(first).chain(rows) {
            match row.as_slice() {
                [word] => bundle.dictionary.push(word.trim().into()),
                [trigger, expansion, ..] if expansion.trim().is_empty() => {
                    bundle.dictionary.push(trigger.trim().into());
                }
                [trigger, expansion, ..] => bundle.snippets.push(Snippet {
                    trigger: trigger.trim().into(),
                    expansion: expansion.clone(),
                    ..Snippet::default()
                }),
                [] => {}
            }
        }
        return bundle;
    }
    for row in rows {
        if let (Some(from), Some(to)) = (get(&row, from), get(&row, to)) {
            bundle.replacements.push(Replacement { from, to });
        }
        if trigger.is_some()
            && let (Some(trigger), Some(expansion)) = (get(&row, trigger), get(&row, expansion))
        {
            bundle.snippets.push(Snippet {
                trigger,
                expansion,
                inline: get(&row, inline).is_some_and(|value| truthy(&value)),
                rich: get(&row, rich).is_some_and(|value| truthy(&value)),
            });
        } else if let Some(word) = get(&row, word).filter(|_| trigger.is_none()) {
            bundle.dictionary.push(word);
        }
    }
    bundle
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub words: usize,
    pub snippets: usize,
    pub replacements: usize,
    /// Entries left out as duplicates, invalid, or over a limit.
    pub skipped: usize,
}

impl Merged {
    pub fn message(&self) -> String {
        let count = |number: usize, one: &str, many: &str| {
            format!("{number} {}", if number == 1 { one } else { many })
        };
        let mut message = format!(
            "Imported {}, {}, and {}.",
            count(self.words, "word", "words"),
            count(self.snippets, "snippet", "snippets"),
            count(self.replacements, "replacement", "replacements"),
        );
        if self.skipped > 0 {
            message.push_str(&format!(
                " Skipped {} that were already saved, incomplete, or over the limit.",
                count(self.skipped, "entry", "entries")
            ));
        }
        message
    }
}

/// Adds new entries, keeping what is already saved when a word or trigger repeats.
pub fn merge(library: &mut Library, bundle: Bundle) -> Merged {
    let mut merged = Merged::default();
    for word in bundle.dictionary {
        match library::validate_word(&word) {
            Ok(word)
                if library.dictionary.len() < MAX_WORDS
                    && !library
                        .dictionary
                        .iter()
                        .any(|saved| saved.to_lowercase() == word.to_lowercase()) =>
            {
                library.dictionary.push(word.into());
                merged.words += 1;
            }
            _ => merged.skipped += 1,
        }
    }
    for snippet in bundle.snippets {
        match library::validate_snippet(snippet) {
            Ok(snippet)
                if library.snippets.len() < MAX_SNIPPETS
                    && !library.snippets.iter().any(|saved| {
                        library::normalized_trigger(&saved.trigger)
                            == library::normalized_trigger(&snippet.trigger)
                    }) =>
            {
                library.snippets.push(snippet);
                merged.snippets += 1;
            }
            _ => merged.skipped += 1,
        }
    }
    for rule in bundle.replacements {
        match library::validate_replacement(rule) {
            Ok(rule)
                if library.replacements.len() < MAX_REPLACEMENTS
                    && !library.replacements.iter().any(|saved| {
                        crate::words::phrase_key(&saved.from)
                            == crate::words::phrase_key(&rule.from)
                    }) =>
            {
                library.replacements.push(rule);
                merged.replacements += 1;
            }
            _ => merged.skipped += 1,
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_round_trips_through_import() {
        let mut library = Library::default();
        library.dictionary = vec!["Nabila".into(), "Shadhin".into()];
        library.replacements = vec![Replacement {
            from: "hana sue".into(),
            to: "Hanasu".into(),
        }];
        library.snippets = vec![Snippet {
            trigger: "my address".into(),
            expansion: "**12** Lake Road".into(),
            inline: true,
            rich: true,
        }];
        let data = export(&library);
        let mut restored = Library::default();
        let merged = merge(&mut restored, parse("json", &data).unwrap());
        assert_eq!(
            merged,
            Merged {
                words: 2,
                snippets: 1,
                replacements: 1,
                skipped: 0
            }
        );
        assert!(restored.snippets[0].inline && restored.snippets[0].rich);
        // Importing again adds nothing.
        let again = merge(&mut restored, parse("json", &data).unwrap());
        assert_eq!(again.skipped, 4);
        assert_eq!(restored.dictionary.len(), 2);
    }

    #[test]
    fn reads_csv_with_and_without_headers() {
        let bundle = parse(
            "csv",
            "\u{feff}Shortcut,Text,Rich\r\nsig,\"Best,\nAna \"\"A\"\"\",yes\r\n,,\r\n".as_bytes(),
        )
        .unwrap();
        assert_eq!(bundle.snippets.len(), 1);
        assert_eq!(bundle.snippets[0].trigger, "sig");
        assert_eq!(bundle.snippets[0].expansion, "Best,\nAna \"A\"");
        assert!(bundle.snippets[0].rich);

        let bundle = parse("csv", b"Nabila\nShadhin\nmy email,me@example.test\n").unwrap();
        assert_eq!(bundle.dictionary, ["Nabila", "Shadhin"]);
        assert_eq!(bundle.snippets[0].expansion, "me@example.test");

        let bundle = parse("csv", b"from,to\nhana sue,Hanasu\n").unwrap();
        assert_eq!(bundle.replacements[0].to, "Hanasu");
    }

    #[test]
    fn reads_plain_lists_and_other_json_shapes() {
        let bundle = parse("txt", "# words\nবাংলা\n\nShadhin\n".as_bytes()).unwrap();
        assert_eq!(bundle.dictionary, ["বাংলা", "Shadhin"]);
        let bundle = parse(
            "json",
            br#"[{"phrase":"Nabila"},{"keyword":"brb","text":"be right back"},"Gotiq"]"#,
        )
        .unwrap();
        assert_eq!(bundle.dictionary, ["Nabila", "Gotiq"]);
        assert_eq!(bundle.snippets[0].trigger, "brb");
        assert!(parse("json", b"{nope").is_err());
        assert!(parse("txt", &[0xff, 0xfe]).is_err());
    }

    #[test]
    fn merge_respects_limits_and_skips_invalid_entries() {
        let mut library = Library::default();
        let bundle = Bundle {
            dictionary: (0..60).map(|index| format!("word {index}")).collect(),
            snippets: vec![Snippet {
                trigger: "sig".into(),
                expansion: "Ana".into(),
                inline: true,
                rich: false,
            }],
            replacements: vec![Replacement {
                from: "".into(),
                to: "x".into(),
            }],
        };
        let merged = merge(&mut library, bundle);
        assert_eq!(merged.words, MAX_WORDS);
        assert_eq!(merged.skipped, 10 + 1 + 1);
        assert!(
            merged
                .message()
                .starts_with("Imported 50 words, 0 snippets, and 0 replacements.")
        );
    }
}
