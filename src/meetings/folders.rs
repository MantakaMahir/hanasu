//! Folders for meetings, kept in `<data>/meetings/folders.json`. A meeting names its folder.

use super::store;
use serde::{Deserialize, Serialize};
use std::path::Path;

const MOST: usize = 100;
const FILE: &str = "folders.json";
const SAVE_ERROR: &str = "Hanasu couldn't save this folder. Check that your disk has free space.";

/// The dashboard has a style for each color and an icon for each name.
const COLORS: [&str; 8] = [
    "gray", "violet", "blue", "teal", "green", "yellow", "orange", "red",
];
const ICONS: [&str; 10] = [
    "folder", "people", "star", "home", "book", "message", "pen", "clock", "terminal", "speed",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub color: String,
    pub icon: String,
}

pub fn load(data_dir: &Path) -> Vec<Folder> {
    store::read_json(data_dir, FILE)
}

/// Adds a folder, or changes the one with this ID, and returns its ID.
pub fn put(
    data_dir: &Path,
    folders: &mut Vec<Folder>,
    id: Option<u64>,
    name: &str,
    color: &str,
    icon: &str,
) -> Result<u64, &'static str> {
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() {
        return Err("Give the folder a name.");
    }
    let taken = folders
        .iter()
        .any(|folder| Some(folder.id) != id && folder.name.to_lowercase() == name.to_lowercase());
    if taken {
        return Err("You already have a folder with that name.");
    }
    let known = |list: &[&str], choice: &str| {
        let found = list.iter().find(|item| **item == choice);
        (*found.unwrap_or(&list[0])).to_owned()
    };
    let mut changed = folders.clone();
    let folder = Folder {
        id: id.unwrap_or_else(|| folders.iter().map(|folder| folder.id).max().unwrap_or(0) + 1),
        name,
        color: known(&COLORS, color),
        icon: known(&ICONS, icon),
    };
    let saved = folder.id;
    match changed.iter().position(|item| item.id == folder.id) {
        Some(index) => changed[index] = folder,
        None if id.is_some() => return Err("That folder no longer exists."),
        None if changed.len() >= MOST => return Err("You can have up to 100 folders."),
        None => changed.push(folder),
    }
    changed.sort_by_key(|folder| folder.name.to_lowercase());
    store::write_json(data_dir, FILE, &changed).map_err(|_| SAVE_ERROR)?;
    *folders = changed;
    Ok(saved)
}

pub fn remove(data_dir: &Path, folders: &mut Vec<Folder>, id: u64) -> Result<(), &'static str> {
    let mut changed = folders.clone();
    changed.retain(|folder| folder.id != id);
    store::write_json(data_dir, FILE, &changed).map_err(|_| SAVE_ERROR)?;
    *folders = changed;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_once_and_saved_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mut folders = load(path);
        let work = put(path, &mut folders, None, " Work ", "blue", "star").unwrap();
        let home = put(path, &mut folders, None, "Home", "nope", "nope").unwrap();
        assert!(put(path, &mut folders, None, "work", "blue", "star").is_err());
        assert!(put(path, &mut folders, None, "  ", "blue", "star").is_err());
        assert!(put(path, &mut folders, Some(99), "Other", "blue", "star").is_err());
        put(path, &mut folders, Some(work), "Clients", "red", "people").unwrap();
        assert_eq!(load(path), folders);
        let names: Vec<_> = folders
            .iter()
            .map(|folder| (folder.id, folder.name.as_str(), folder.color.as_str()))
            .collect();
        assert_eq!(names, [(work, "Clients", "red"), (home, "Home", "gray")]);
        remove(path, &mut folders, work).unwrap();
        assert_eq!(load(path).len(), 1);
    }
}
