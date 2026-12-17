//! Questions asked across meetings, kept as chats in `<data>/meetings/chats.json`.

use super::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const KEEP: usize = 50;
const SAVE_ERROR: &str = "Hanasu couldn't save this chat. Check that your disk has free space.";

#[derive(Clone, Serialize, Deserialize)]
pub struct Turn {
    pub question: String,
    pub text: String,
    #[serde(default)]
    pub failed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Chat {
    /// When the chat began, in milliseconds since 1970.
    pub id: u64,
    pub turns: Vec<Turn>,
}

pub fn load(data_dir: &Path) -> Vec<Chat> {
    fs::read(store::root(data_dir).join("chats.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, chats: &[Chat]) -> Result<(), &'static str> {
    let root = store::root(data_dir);
    fs::create_dir_all(&root).map_err(|_| SAVE_ERROR)?;
    let mut file = tempfile::NamedTempFile::new_in(&root).map_err(|_| SAVE_ERROR)?;
    serde_json::to_writer(&mut file, chats).map_err(|_| SAVE_ERROR)?;
    file.as_file().sync_all().map_err(|_| SAVE_ERROR)?;
    file.persist(root.join("chats.json"))
        .map_err(|_| SAVE_ERROR)?;
    Ok(())
}

/// Adds an answer to its chat and moves that chat to the top.
pub fn add(chats: &mut Vec<Chat>, id: u64, turn: Turn) {
    let mut chat = chats
        .iter()
        .position(|chat| chat.id == id)
        .map_or_else(|| Chat { id, turns: vec![] }, |index| chats.remove(index));
    chat.turns.push(turn);
    chats.insert(0, chat);
    chats.truncate(KEEP);
}

/// The last few exchanges, so a follow-up such as “and who does that?” makes sense.
pub fn earlier(chats: &[Chat], id: u64) -> String {
    let Some(chat) = chats.iter().find(|chat| chat.id == id) else {
        return String::new();
    };
    let turns: Vec<&Turn> = chat.turns.iter().filter(|turn| !turn.failed).collect();
    turns[turns.len().saturating_sub(3)..]
        .iter()
        .map(|turn| {
            let answer: String = turn.text.chars().take(800).collect();
            format!("User: {}\nYou: {answer}\n", turn.question)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(question: &str, failed: bool) -> Turn {
        Turn {
            question: question.into(),
            text: format!("about {question}"),
            failed,
        }
    }

    #[test]
    fn chats_are_saved_with_the_latest_first() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).is_empty());
        let mut chats = Vec::new();
        for id in 0..60 {
            add(&mut chats, id, turn("price", false));
        }
        add(&mut chats, 30, turn("date", false));
        save(dir.path(), &chats).unwrap();
        let chats = load(dir.path());
        assert_eq!((chats.len(), chats[0].id), (KEEP, 30));
        assert_eq!(chats[0].turns.len(), 2);
        assert!(store::load_all(dir.path()).is_empty());
    }

    #[test]
    fn a_follow_up_sees_the_last_answers_that_worked() {
        let mut chats = Vec::new();
        for question in ["one", "two", "three", "four"] {
            add(&mut chats, 1, turn(question, question == "four"));
        }
        let text = earlier(&chats, 1);
        assert!(text.starts_with("User: one\nYou: about one\n"));
        assert!(!text.contains("four"));
        assert!(earlier(&chats, 2).is_empty());
    }
}
