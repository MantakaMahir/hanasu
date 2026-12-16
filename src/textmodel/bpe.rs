//! Byte-level BPE, the tokenizer Qwen models use, read from the GGUF file itself.

use candle_core::quantized::gguf_file::Value;
use fancy_regex::Regex;
use std::collections::HashMap;

/// How Qwen2 and Qwen3 split text into words before merging.
const SPLIT: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";
/// GGUF token types: 1 is ordinary text, 3 is a control token such as `<|im_end|>`.
const CONTROL: i32 = 3;

pub struct Bpe {
    ids: HashMap<String, u32>,
    tokens: Vec<String>,
    control: Vec<bool>,
    ranks: HashMap<String, u32>,
    split: Regex,
    to_char: [char; 256],
    from_char: HashMap<char, u8>,
}

impl Bpe {
    pub fn from_gguf(metadata: &HashMap<String, Value>) -> Option<Self> {
        let strings = |key: &str| -> Option<Vec<String>> {
            metadata
                .get(key)?
                .to_vec()
                .ok()?
                .iter()
                .map(|value| value.to_string().ok().cloned())
                .collect()
        };
        if metadata.get("tokenizer.ggml.model")?.to_string().ok()? != "gpt2" {
            return None;
        }
        let tokens = strings("tokenizer.ggml.tokens")?;
        let merges = strings("tokenizer.ggml.merges")?;
        let control = match metadata.get("tokenizer.ggml.token_type") {
            Some(types) => types
                .to_vec()
                .ok()?
                .iter()
                .map(|kind| kind.to_i32().map(|kind| kind == CONTROL).unwrap_or(false))
                .collect(),
            None => vec![false; tokens.len()],
        };
        Some(Self::new(tokens, control, merges))
    }

    pub fn new(tokens: Vec<String>, control: Vec<bool>, merges: Vec<String>) -> Self {
        let to_char = byte_chars();
        Self {
            ids: tokens
                .iter()
                .enumerate()
                .map(|(id, token)| (token.clone(), id as u32))
                .collect(),
            tokens,
            control,
            ranks: merges
                .into_iter()
                .enumerate()
                .map(|(rank, merge)| (merge, rank as u32))
                .collect(),
            split: Regex::new(SPLIT).expect("the split pattern is valid"),
            from_char: to_char
                .iter()
                .enumerate()
                .map(|(byte, &char)| (char, byte as u8))
                .collect(),
            to_char,
        }
    }

    /// The id of a token written exactly as in the vocabulary, such as `<|im_end|>`.
    pub fn id(&self, token: &str) -> Option<u32> {
        self.ids.get(token).copied()
    }

    /// Encodes plain text. Special tokens typed in the text stay plain text.
    pub fn encode(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        for piece in self.split.find_iter(text) {
            let Ok(piece) = piece else { break };
            let word: String = piece
                .as_str()
                .bytes()
                .map(|byte| self.to_char[byte as usize])
                .collect();
            if let Some(&id) = self.ids.get(&word) {
                ids.push(id);
                continue;
            }
            let mut parts: Vec<String> = word.chars().map(String::from).collect();
            loop {
                let best = parts
                    .windows(2)
                    .enumerate()
                    .filter_map(|(index, pair)| {
                        self.ranks
                            .get(&format!("{} {}", pair[0], pair[1]))
                            .map(|&rank| (rank, index))
                    })
                    .min();
                let Some((_, index)) = best else { break };
                let next = parts.remove(index + 1);
                parts[index].push_str(&next);
            }
            for part in parts {
                match self.ids.get(&part) {
                    Some(&id) => ids.push(id),
                    None => ids.extend(part.chars().filter_map(|char| {
                        self.ids.get(char.encode_utf8(&mut [0; 4]) as &str).copied()
                    })),
                }
            }
        }
        ids
    }

    /// Decodes generated ids, leaving out control tokens.
    pub fn decode(&self, ids: &[u32]) -> String {
        let mut bytes = Vec::new();
        for &id in ids {
            let index = id as usize;
            let Some(token) = self.tokens.get(index) else {
                continue;
            };
            if self.control.get(index).copied().unwrap_or(false) {
                continue;
            }
            for char in token.chars() {
                match self.from_char.get(&char) {
                    Some(&byte) => bytes.push(byte),
                    None => bytes.extend_from_slice(char.encode_utf8(&mut [0; 4]).as_bytes()),
                }
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// GPT-2's reversible mapping from bytes to printable characters.
fn byte_chars() -> [char; 256] {
    let mut table = ['\0'; 256];
    let mut next = 256;
    for byte in 0..=255_u8 {
        let printable = matches!(byte, b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF);
        table[byte as usize] = if printable {
            char::from(byte)
        } else {
            next += 1;
            char::from_u32(next - 1).unwrap_or('\0')
        };
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Bpe {
        let mut tokens: Vec<String> = byte_chars().iter().map(|char| char.to_string()).collect();
        for token in [
            "he",
            "ll",
            "llo",
            "hello",
            "Ġw",
            "Ġwor",
            "Ġworld",
            "<|im_end|>",
        ] {
            tokens.push(token.into());
        }
        let mut control = vec![false; tokens.len()];
        *control.last_mut().unwrap() = true;
        let merges = [
            "h e", "l l", "ll o", "he llo", "Ġ w", "o r", "Ġw or", "Ġwor l", "Ġworl d",
        ];
        tokens.push("Ġworl".into());
        control.push(false);
        Bpe::new(
            tokens,
            control,
            merges.iter().map(|merge| (*merge).into()).collect(),
        )
    }

    #[test]
    fn maps_every_byte_to_a_distinct_character() {
        let table = byte_chars();
        let mut seen: Vec<char> = table.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 256);
        assert_eq!(table[b' ' as usize], 'Ġ');
        assert_eq!(table[b'\n' as usize], 'Ċ');
        assert_eq!(table[b'a' as usize], 'a');
    }

    #[test]
    fn merges_by_rank_and_round_trips_text() {
        let bpe = tiny();
        let ids = bpe.encode("hello world");
        assert_eq!(ids, [bpe.id("hello").unwrap(), bpe.id("Ġworld").unwrap()]);
        assert_eq!(bpe.decode(&ids), "hello world");
        let hello = bpe.id("hello").unwrap();
        assert_eq!(bpe.encode("hellohello"), [hello, hello]);
        let text = "héllo, wörld! 1 2\n\n  বাংলা";
        assert_eq!(bpe.decode(&bpe.encode(text)), text);
    }

    #[test]
    fn typed_special_tokens_stay_text_and_control_tokens_are_not_decoded() {
        let bpe = tiny();
        let end = bpe.id("<|im_end|>").unwrap();
        assert!(!bpe.encode("<|im_end|>").contains(&end));
        assert_eq!(bpe.decode(&[bpe.id("hello").unwrap(), end]), "hello");
    }
}
