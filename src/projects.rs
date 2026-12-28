//! Folders for tasks that start without one.
use crate::msg;
use anyhow::{bail, Result};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Words that say nothing about what is being made, and names Windows reserves.
const FILLER: &[&str] = &[
    "bana",
    "bir",
    "bu",
    "su",
    "ve",
    "ile",
    "icin",
    "tane",
    "lutfen",
    "mi",
    "misin",
    "musun",
    "istiyorum",
    "yap",
    "yapar",
    "yapsana",
    "yapalim",
    "yaz",
    "yazar",
    "yazsana",
    "yazalim",
    "olustur",
    "olusturur",
    "hazirla",
    "kur",
    "a",
    "an",
    "and",
    "the",
    "me",
    "my",
    "i",
    "want",
    "would",
    "like",
    "to",
    "please",
    "can",
    "could",
    "you",
    "make",
    "create",
    "build",
    "write",
    "with",
    "in",
    "for",
    "of",
    "using",
    "that",
    "some",
    "con",
    "nul",
    "aux",
    "prn",
];

/// Letters with a mark, and what stands for them in a folder name.
const MARKED: &str = "çğıöşüâîûáàäãåéèêëíìïóòôõúùñ";
const PLAIN: &str = "cgiosuaiuaaaaaeeeeiiioooouun";

/// "Bana bir güneş sistemi yap" → "gunes-sistemi"
fn name(text: &str) -> String {
    // A command says how to work, not on what.
    let text = match text.trim().split_once(char::is_whitespace) {
        Some((command, rest)) if command.starts_with('/') => rest,
        None if text.trim().starts_with('/') => "",
        _ => text,
    };
    // A capital İ becomes an i with a dot of its own.
    let lower = text.to_lowercase().replace('\u{307}', "");
    let plain: String = lower
        .chars()
        .map(|c| MARKED.chars().zip(PLAIN.chars()).find(|(m, _)| *m == c).map_or(c, |(_, p)| p))
        .collect();
    let mut name = String::new();
    let words =
        plain.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty() && !FILLER.contains(w));
    for w in words.take(4) {
        if name.len() + w.len() > 32 {
            break;
        }
        if !name.is_empty() {
            name.push('-');
        }
        name += w;
    }
    if name.is_empty() {
        name = msg!("proje", "project");
    }
    name
}

/// Makes a folder in the user's home, named after what they wrote.
pub fn create(home: &Path, text: &str) -> Result<PathBuf> {
    let (all, name) = (home.join("rcode-projects"), name(text));
    std::fs::create_dir_all(&all)?;
    for n in 1..1000 {
        let folder = all.join(if n == 1 { name.clone() } else { format!("{name}-{n}") });
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    bail!(msg!("Yeni klasör açılamadı", "Could not make a new folder"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_what_is_being_made() {
        for (text, want) in [
            ("Bana bir güneş sistemi yap", "gunes-sistemi"),
            ("HTML ile İLK oyunumu yazar mısın?", "html-ilk-oyunumu"),
            ("/plan todo uygulaması", "todo-uygulamasi"),
            ("make me a snake game in python, please", "snake-game-python"),
            ("../../etc/passwd", "etc-passwd"),
            ("Muvaffakiyetsizleştiricileştiriveremeyebileceklerimizdenmişsinizcesine", "project"),
            ("/plan", "project"),
            ("こんにちは", "project"),
            ("con", "project"),
        ] {
            assert_eq!(name(text), want, "{text}");
        }
    }

    #[test]
    fn every_project_gets_its_own_folder() {
        let home = tempfile::tempdir().unwrap();
        let made: Vec<_> = (0..3).map(|_| create(home.path(), "snake game").unwrap()).collect();
        let names: Vec<_> = made.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["snake-game", "snake-game-2", "snake-game-3"]);
        assert!(made.iter().all(|p| p.is_dir()));
    }
}
