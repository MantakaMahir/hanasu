//! Text rules applied on this computer after transcription: replacement rules
//! from the dictionary, snippets said inside a sentence, Markdown formatting for
//! rich snippets, and suggestions learned from a corrected transcript.

use crate::library::{Replacement, Snippet};

/// Snippets that expand inside a sentence need at least this many words, so a
/// single common word never fires by accident.
pub const INLINE_MIN_WORDS: usize = 2;
pub const MAX_SUGGESTIONS: usize = 5;

/// A whitespace-separated word, with the punctuation around it trimmed off.
struct Token {
    start: usize,
    end: usize,
    core_start: usize,
    core_end: usize,
    key: String,
}

fn is_edge_punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(
            c,
            '।' | '…'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '«'
                | '»'
                | '¿'
                | '¡'
                | '、'
                | '。'
                | '，'
                | '！'
                | '？'
        )
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(index),
            (Some(begin), true) => {
                let chunk = &text[begin..index];
                let trimmed_start = chunk.trim_start_matches(is_edge_punctuation);
                let core = trimmed_start.trim_end_matches(is_edge_punctuation);
                let core_start = begin + chunk.len() - trimmed_start.len();
                tokens.push(Token {
                    start: begin,
                    end: index,
                    core_start,
                    core_end: core_start + core.len(),
                    key: core.to_lowercase(),
                });
                start = None;
            }
            _ => {}
        }
    }
    tokens
}

/// The words of a phrase as they are compared: lowercase, without edge punctuation.
pub fn phrase_key(phrase: &str) -> Vec<String> {
    tokens(phrase).into_iter().map(|token| token.key).collect()
}

/// Whether `key` matches the tokens starting at `index`. Words in the middle of
/// a phrase may not carry punctuation, so "my, address" does not match "my address".
fn matches_at(tokens: &[Token], index: usize, key: &[String]) -> bool {
    if key.is_empty() || key.iter().any(String::is_empty) || index + key.len() > tokens.len() {
        return false;
    }
    let last = key.len() - 1;
    key.iter().enumerate().all(|(offset, word)| {
        let token = &tokens[index + offset];
        token.key == *word
            && (offset == 0 || token.core_start == token.start)
            && (offset == last || token.core_end == token.end)
    })
}

/// Whether the phrase appears in the text as whole words, ignoring case.
pub fn contains_phrase(text: &str, phrase: &str) -> bool {
    let key = phrase_key(phrase);
    let tokens = tokens(text);
    (0..tokens.len()).any(|index| matches_at(&tokens, index, &key))
}

enum Rule<'a> {
    Text(&'a str),
    Snippet(&'a Snippet),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    /// Formatted text for apps that accept it, when a rich snippet was used.
    pub html: Option<String>,
}

/// Applies replacement rules and inline snippets as whole phrases, longest first.
pub fn expand(text: &str, snippets: &[Snippet], replacements: &[Replacement]) -> Expanded {
    let mut rules: Vec<(Vec<String>, Rule<'_>)> = snippets
        .iter()
        .filter(|snippet| snippet.inline)
        .map(|snippet| (phrase_key(&snippet.trigger), Rule::Snippet(snippet)))
        .filter(|(key, _)| key.len() >= INLINE_MIN_WORDS)
        .chain(
            replacements
                .iter()
                .map(|rule| (phrase_key(&rule.from), Rule::Text(rule.to.as_str()))),
        )
        .collect();
    if rules.is_empty() {
        return Expanded {
            text: text.into(),
            html: None,
        };
    }
    rules.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
    let tokens = tokens(text);
    let mut plain = String::new();
    let mut html = String::new();
    let mut rich = false;
    let mut cursor = 0;
    let mut index = 0;
    while index < tokens.len() {
        let Some((key, rule)) = rules
            .iter()
            .find(|(key, _)| matches_at(&tokens, index, key))
        else {
            index += 1;
            continue;
        };
        let start = tokens[index].core_start;
        let before = &text[cursor..start];
        plain.push_str(before);
        html.push_str(&escape_lines(before));
        match rule {
            Rule::Text(replacement) => {
                plain.push_str(replacement);
                html.push_str(&escape_lines(replacement));
            }
            Rule::Snippet(snippet) => {
                let output = snippet_output(snippet);
                plain.push_str(&output.text);
                match output.html {
                    Some(formatted) => {
                        rich = true;
                        html.push_str(&formatted);
                    }
                    None => html.push_str(&escape_lines(&output.text)),
                }
            }
        }
        cursor = tokens[index + key.len() - 1].core_end;
        index += key.len();
    }
    let rest = &text[cursor..];
    plain.push_str(rest);
    html.push_str(&escape_lines(rest));
    Expanded {
        text: plain,
        html: rich.then_some(html),
    }
}

/// The text a snippet inserts, with HTML when it is a rich snippet.
pub fn snippet_output(snippet: &Snippet) -> Expanded {
    if snippet.rich {
        let rendered = markdown(&snippet.expansion);
        Expanded {
            text: rendered.text,
            html: Some(rendered.html),
        }
    } else {
        Expanded {
            text: snippet.expansion.clone(),
            html: None,
        }
    }
}

pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn escape_lines(text: &str) -> String {
    escape(&text.replace("\r\n", "\n")).replace('\n', "<br>")
}

/// A Markdown snippet as plain text and as HTML.
#[derive(Debug, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub html: String,
}

enum Block {
    Paragraph(Vec<String>),
    List { ordered: bool, items: Vec<String> },
}

fn list_item(line: &str) -> Option<(bool, &str)> {
    let trimmed = line.trim_start();
    for bullet in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = trimmed.strip_prefix(bullet) {
            return Some((false, rest.trim()));
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        let rest = &trimmed[digits..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((true, rest.trim()));
        }
    }
    None
}

/// Renders the Markdown that snippets support: **bold**, *italic*, [links](https://…),
/// and lists that start with "- " or "1. ". A single paragraph has no `<p>` around
/// it, so it can sit inside a sentence.
pub fn markdown(source: &str) -> Rendered {
    let mut blocks: Vec<Block> = Vec::new();
    let mut paragraph_open = false;
    for line in source.replace("\r\n", "\n").lines() {
        if line.trim().is_empty() {
            paragraph_open = false;
            continue;
        }
        if let Some((ordered, item)) = list_item(line) {
            paragraph_open = false;
            match blocks.last_mut() {
                Some(Block::List {
                    ordered: same,
                    items,
                }) if *same == ordered => items.push(item.into()),
                _ => blocks.push(Block::List {
                    ordered,
                    items: vec![item.into()],
                }),
            }
            continue;
        }
        match blocks.last_mut() {
            Some(Block::Paragraph(lines)) if paragraph_open => lines.push(line.trim().into()),
            _ => blocks.push(Block::Paragraph(vec![line.trim().into()])),
        }
        paragraph_open = true;
    }
    let single = matches!(blocks.as_slice(), [Block::Paragraph(_)]);
    let mut text_blocks = Vec::new();
    let mut html = String::new();
    for block in &blocks {
        match block {
            Block::Paragraph(lines) => {
                let rendered: Vec<_> = lines.iter().map(|line| inline(line)).collect();
                text_blocks.push(
                    rendered
                        .iter()
                        .map(|line| line.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                let body = rendered
                    .iter()
                    .map(|line| line.html.as_str())
                    .collect::<Vec<_>>()
                    .join("<br>");
                if single {
                    html.push_str(&body);
                } else {
                    html.push_str(&format!("<p>{body}</p>"));
                }
            }
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                html.push_str(&format!("<{tag}>"));
                let mut lines = Vec::new();
                for (number, item) in items.iter().enumerate() {
                    let rendered = inline(item);
                    html.push_str(&format!("<li>{}</li>", rendered.html));
                    lines.push(if *ordered {
                        format!("{}. {}", number + 1, rendered.text)
                    } else {
                        format!("- {}", rendered.text)
                    });
                }
                html.push_str(&format!("</{tag}>"));
                text_blocks.push(lines.join("\n"));
            }
        }
    }
    Rendered {
        text: text_blocks.join("\n\n"),
        html,
    }
}

fn safe_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Formats one line: bold, italic, links, and backslash escapes.
fn inline(source: &str) -> Rendered {
    let mut text = String::new();
    let mut html = String::new();
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        if c == '\\'
            && let Some(next) = rest[1..].chars().next()
            && next.is_ascii_punctuation()
        {
            text.push(next);
            html.push_str(&escape(&next.to_string()));
            rest = &rest[1 + next.len_utf8()..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            let inner = inline(&after[..end]);
            text.push_str(&inner.text);
            html.push_str(&format!("<strong>{}</strong>", inner.html));
            rest = &after[end + 2..];
            continue;
        }
        if c == '*'
            && let Some(after) = rest.strip_prefix('*')
            && !after.starts_with([' ', '*'])
            && let Some(end) = after.find('*')
            && end > 0
            && !after[..end].ends_with(' ')
        {
            let inner = inline(&after[..end]);
            text.push_str(&inner.text);
            html.push_str(&format!("<em>{}</em>", inner.html));
            rest = &after[end + 1..];
            continue;
        }
        if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            let url = rest[close + 2..close + 2 + end].trim();
            if !label.is_empty() && !label.contains(['[', ']']) && safe_link(url) {
                let inner = inline(label);
                if inner.text == url {
                    text.push_str(url);
                } else {
                    text.push_str(&format!("{} ({url})", inner.text));
                }
                html.push_str(&format!("<a href=\"{}\">{}</a>", escape(url), inner.html));
                rest = &rest[close + 3 + end..];
                continue;
            }
        }
        text.push(c);
        html.push_str(&escape(&c.to_string()));
        rest = &rest[c.len_utf8()..];
    }
    Rendered { text, html }
}

/// The text Windows expects for its "HTML Format" clipboard entry: a header with
/// byte offsets, then a document that marks the fragment to paste.
#[cfg(any(windows, test))]
pub fn windows_html_clipboard(fragment: &str) -> Vec<u8> {
    const HEADER: &str = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
    let prefix = "<html><head><meta charset=\"utf-8\"></head><body><!--StartFragment-->";
    let suffix = "<!--EndFragment--></body></html>";
    let start_html = HEADER.len();
    let start_fragment = start_html + prefix.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + suffix.len();
    let mut data = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n{prefix}{fragment}{suffix}"
    )
    .into_bytes();
    data.push(0);
    data
}

/// A correction the user made in a transcript, offered as a dictionary entry or rule.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct Suggestion {
    pub from: String,
    pub to: String,
}

/// Compares a transcript with the user's corrected version and returns the words
/// that changed, at most three words on each side.
pub fn suggestions(old: &str, new: &str) -> Vec<Suggestion> {
    let words = |text: &str| -> Vec<String> {
        tokens(text)
            .into_iter()
            .map(|token| text[token.core_start..token.core_end].to_owned())
            .filter(|word| !word.is_empty())
            .collect()
    };
    let (old, new) = (words(old), words(new));
    if old.is_empty() || new.is_empty() || old.len() * new.len() > 1_000_000 {
        return Vec::new();
    }
    // Longest common subsequence, filled from the end so the walk goes forward.
    let width = new.len() + 1;
    let mut table = vec![0_u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i * width + j] = if old[i] == new[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut found: Vec<Suggestion> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut removed: Vec<&str> = Vec::new();
    let mut added: Vec<&str> = Vec::new();
    let mut flush = |removed: &mut Vec<&str>, added: &mut Vec<&str>| {
        if !removed.is_empty()
            && !added.is_empty()
            && removed.len() <= 3
            && added.len() <= 3
            && found.len() < MAX_SUGGESTIONS
        {
            let suggestion = Suggestion {
                from: removed.join(" "),
                to: added.join(" "),
            };
            if suggestion.to.chars().any(char::is_alphanumeric) && !found.contains(&suggestion) {
                found.push(suggestion);
            }
        }
        removed.clear();
        added.clear();
    };
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            flush(&mut removed, &mut added);
            i += 1;
            j += 1;
        } else if j < new.len()
            && (i == old.len() || table[i * width + j + 1] >= table[(i + 1) * width + j])
        {
            added.push(&new[j]);
            j += 1;
        } else {
            removed.push(&old[i]);
            i += 1;
        }
    }
    flush(&mut removed, &mut added);
    found
}

/// Text that is safe to paste into a terminal: one line, so nothing runs until the person
/// presses Enter, and no control characters, which terminals act on.
pub fn terminal_line(text: &str) -> String {
    let mut line = text
        .split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.ends_with(' ') {
        line.push(' ');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_get_one_line_without_control_characters() {
        assert_eq!(terminal_line("fix the login bug"), "fix the login bug");
        assert_eq!(
            terminal_line("First.\r\n\r\nSecond.\n- a\n"),
            "First. Second. - a"
        );
        assert_eq!(terminal_line("keep  both spaces "), "keep  both spaces ");
        // Ends a bracketed paste, then presses Enter.
        assert_eq!(
            terminal_line("ls\u{1b}[201~\rrm -rf x\u{2028}y\u{9b}z"),
            "ls [201~ rm -rf x y z"
        );
    }

    fn snippet(trigger: &str, expansion: &str, inline: bool, rich: bool) -> Snippet {
        Snippet {
            trigger: trigger.into(),
            expansion: expansion.into(),
            inline,
            rich,
        }
    }

    fn rule(from: &str, to: &str) -> Replacement {
        Replacement {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn replacements_match_whole_words_without_case() {
        let rules = [rule("hanasu", "Hanasu"), rule("chat gpt", "ChatGPT")];
        assert_eq!(
            expand("I use HANASU and chat GPT, not hanasus.", &[], &rules).text,
            "I use Hanasu and ChatGPT, not hanasus."
        );
        assert_eq!(
            expand("Ask chat, GPT later.", &[], &rules).text,
            "Ask chat, GPT later."
        );
    }

    #[test]
    fn inline_snippets_need_opt_in_and_two_words() {
        let snippets = [
            snippet("my address", "12 Lake Road", true, false),
            snippet("my email", "me@example.test", false, false),
            snippet("sig", "Best, Ana", true, false),
        ];
        let result = expand(
            "Send it to my address. Also my email and sig.",
            &snippets,
            &[],
        );
        assert_eq!(
            result.text,
            "Send it to 12 Lake Road. Also my email and sig."
        );
        assert_eq!(result.html, None);
    }

    #[test]
    fn longer_phrases_win_and_text_outside_matches_is_kept() {
        let snippets = [
            snippet("my home address", "1 Home St", true, false),
            snippet("my home", "the house", true, false),
        ];
        assert_eq!(
            expand("“My home address” please", &snippets, &[]).text,
            "“1 Home St” please"
        );
        assert_eq!(
            expand("বাংলা my home!", &snippets, &[]).text,
            "বাংলা the house!"
        );
    }

    #[test]
    fn rich_inline_snippets_produce_html_for_the_whole_text() {
        let snippets = [snippet("sign off", "**Ana** <ops>", true, true)];
        let result = expand("Thanks & sign off\nbye", &snippets, &[]);
        assert_eq!(result.text, "Thanks & Ana <ops>\nbye");
        assert_eq!(
            result.html.as_deref(),
            Some("Thanks &amp; <strong>Ana</strong> &lt;ops&gt;<br>bye")
        );
    }

    #[test]
    fn markdown_supports_bold_italic_links_and_lists() {
        let rendered = markdown(
            "Hi **team**, see *this* [doc](https://example.test/a?b=1&c=2).\n\n- one\n- two\n1. first\n2. second",
        );
        assert_eq!(
            rendered.html,
            "<p>Hi <strong>team</strong>, see <em>this</em> <a href=\"https://example.test/a?b=1&amp;c=2\">doc</a>.</p><ul><li>one</li><li>two</li></ul><ol><li>first</li><li>second</li></ol>"
        );
        assert_eq!(
            rendered.text,
            "Hi team, see this doc (https://example.test/a?b=1&c=2).\n\n- one\n- two\n\n1. first\n2. second"
        );
    }

    #[test]
    fn markdown_keeps_unsafe_links_and_stray_marks_as_text() {
        let rendered = markdown("[x](javascript:alert(1)) 2 * 3 * 4 and \\*kept\\*");
        assert_eq!(
            rendered.text,
            "[x](javascript:alert(1)) 2 * 3 * 4 and *kept*"
        );
        assert!(!rendered.html.contains("<a"));
        assert!(!rendered.html.contains("<em>"));
        assert_eq!(markdown("one line").html, "one line");
        assert_eq!(markdown("a\nb").html, "a<br>b");
    }

    #[test]
    fn windows_clipboard_offsets_point_at_the_fragment() {
        let data = windows_html_clipboard("<b>বাংলা</b>");
        let text = std::str::from_utf8(&data[..data.len() - 1]).unwrap();
        let offset = |name: &str| -> usize {
            let start = text.find(name).unwrap() + name.len();
            text[start..start + 10].parse().unwrap()
        };
        assert_eq!(
            &text[offset("StartFragment:")..offset("EndFragment:")],
            "<b>বাংলা</b>"
        );
        assert!(text[offset("StartHTML:")..].starts_with("<html>"));
        assert_eq!(offset("EndHTML:"), text.len());
        assert_eq!(data.last(), Some(&0));
    }

    #[test]
    fn suggestions_pair_changed_words() {
        assert_eq!(
            suggestions(
                "I met nabila at hana sue today.",
                "I met Nabila at Hanasu today!"
            ),
            [
                Suggestion {
                    from: "nabila".into(),
                    to: "Nabila".into()
                },
                Suggestion {
                    from: "hana sue".into(),
                    to: "Hanasu".into()
                },
            ]
        );
        assert!(suggestions("same text", "same text.").is_empty());
        assert!(suggestions("one two", "one two three").is_empty());
    }

    #[test]
    fn phrases_are_found_as_whole_words() {
        assert!(contains_phrase("Talk to Nabila, please", "nabila"));
        assert!(!contains_phrase("Nabilas", "nabila"));
        assert!(contains_phrase("open the Hanasu app", "Hanasu app"));
    }
}
