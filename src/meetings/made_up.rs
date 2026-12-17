//! Removes lines that speech models invent when nobody is talking: the closing words of
//! videos they learned from, a list of dictionary words, or one phrase over and over.
//! A line that people do say, such as “thank you”, goes only when its audio isn't clear speech.

use super::store::words;
use super::wav::PER_MS;

/// Clear speech is this loud, and this many times louder than the background.
const CLEAR: f32 = 0.02;
const ABOVE_NOISE: f32 = 5.0;
/// A phrase said this often in a row is the model repeating itself.
const LOOP: usize = 5;
/// Subtitle credits are short: a name or two after these words.
const CREDIT_CHARS: usize = 80;

/// What models write over silence. Compared without capitals and punctuation.
const STOCK: &[&str] = &[
    "you",
    "thank you",
    "thank you very much",
    "thank you so much",
    "thanks",
    "thanks for watching",
    "thank you for watching",
    "thanks for listening",
    "thank you bye",
    "bye",
    "bye bye",
    "see you next time",
    "please subscribe",
    "like and subscribe",
    "gracias",
    "muchas gracias",
    "gracias por ver",
    "gracias por ver el video",
    "gracias por ver el vídeo",
    "suscríbete",
    "suscríbete al canal",
    "ご視聴ありがとうございました",
    "продолжение следует",
];

/// Nobody says these in a meeting.
const CREDITS: &[&str] = &[
    "subtitles by ",
    "subtitled by ",
    "captions by ",
    "captioned by ",
    "captioning by ",
    "untertitel der ",
    "untertitel von ",
    "untertitel im auftrag ",
    "untertitelung des ",
    "sous-titres réalisés ",
    "sous-titrage ",
    "sottotitoli creati ",
    "sottotitoli a cura ",
    "subtítulos realizados ",
    "subtítulos por ",
    "legendas pela ",
    "legendas por ",
    "ondertiteling door ",
    "ondertiteling van ",
    "napisy wykonane ",
    "napisy stworzone ",
    "редактор субтитров ",
    "субтитры сделал ",
    "субтитры создавал ",
    "字幕由",
    "字幕提供",
];

/// The line without what the model made up, or `None` when nothing is left of it.
pub fn remove(text: &str, samples: &[i16], dictionary: &[String]) -> Option<String> {
    let text = one_of_each(text.trim());
    let lower = text.to_lowercase();
    if lower.chars().count() <= CREDIT_CHARS
        && CREDITS.iter().any(|credit| lower.starts_with(credit))
    {
        return None;
    }
    let said = words(&text);
    if said.is_empty() {
        return None;
    }
    let listed = reads_dictionary(&said, dictionary);
    let invented = listed >= 4
        || ((listed >= 2 || STOCK.contains(&said.join(" ").as_str())) && !clear_speech(samples));
    (!invented).then_some(text)
}

/// How many words the line has, when it is only a stretch of the dictionary in its own order.
fn reads_dictionary(said: &[String], dictionary: &[String]) -> usize {
    let listed: Vec<String> = dictionary.iter().flat_map(|entry| words(entry)).collect();
    if listed.windows(said.len()).any(|stretch| stretch == said) {
        said.len()
    } else {
        0
    }
}

/// Keeps one copy of a phrase that fills the whole line five times or more.
fn one_of_each(text: &str) -> String {
    let said: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<Vec<String>> = said.iter().map(|word| words(word)).collect();
    for length in 1..=said.len() / LOOP {
        // The last copy may be cut off.
        if (length..said.len()).all(|index| plain[index] == plain[index - length]) {
            let repeats = said.len() / length;
            if length > 1 || repeats > 2 * LOOP {
                return said[..length].join(" ");
            }
            break;
        }
    }
    text.to_owned()
}

/// Whether the loudest moment stands out from the background like a voice does.
fn clear_speech(samples: &[i16]) -> bool {
    let mut levels: Vec<f32> = samples
        .chunks(100 * PER_MS as usize)
        .map(super::chunks::rms)
        .collect();
    levels.sort_by(f32::total_cmp);
    let (Some(&loudest), Some(&noise)) = (levels.last(), levels.get(levels.len() / 10)) else {
        return false;
    };
    loudest >= CLEAR && loudest >= noise * ABOVE_NOISE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(level: f32) -> Vec<i16> {
        (0..32_000)
            .map(|index| {
                let level = if index < 16_000 { 0.001 } else { level };
                ((index as f32 * 0.2).sin() * level * 32_767.0) as i16
            })
            .collect()
    }

    fn kept(text: &str, level: f32) -> Option<String> {
        let dictionary = ["Hanasu", "Acme Cloud", "Nabila Rahman"].map(String::from);
        remove(text, &audio(level), &dictionary)
    }

    #[test]
    fn stock_lines_go_only_without_clear_speech() {
        assert_eq!(kept("Thank you.", 0.01), None);
        assert_eq!(kept("Thank you.", 0.2).as_deref(), Some("Thank you."));
        assert_eq!(
            kept("Thank you for the numbers.", 0.01).as_deref(),
            Some("Thank you for the numbers.")
        );
    }

    #[test]
    fn subtitle_credits_always_go() {
        assert_eq!(kept("Subtitles by the Amara.org community", 0.2), None);
        assert_eq!(kept("Редактор субтитров А.Семкин", 0.2), None);
        assert!(kept("Subtitles are late again", 0.2).is_some());
    }

    #[test]
    fn a_dictionary_read_back_goes_but_names_stay() {
        assert_eq!(kept("Hanasu, Acme Cloud, Nabila Rahman", 0.2), None);
        assert_eq!(kept("Acme Cloud.", 0.01), None);
        assert!(kept("Acme Cloud.", 0.2).is_some());
        assert!(kept("Nabila", 0.01).is_some());
        assert!(kept("Nabila Rahman uses Hanasu", 0.2).is_some());
    }

    #[test]
    fn a_phrase_in_a_loop_is_kept_once() {
        let looped = "I think so. ".repeat(7);
        assert_eq!(kept(&looped, 0.2).as_deref(), Some("I think so."));
        assert_eq!(
            kept("no no no no no no", 0.2).as_deref(),
            Some("no no no no no no")
        );
        assert_eq!(kept(&"you ".repeat(40), 0.01), None);
        assert_eq!(kept("   ", 0.2), None);
    }
}
