//! Skills: instructions for one kind of work that are loaded only when they are needed.
//!
//! The first message of a task lists the name and description of every skill. The model fetches the
//! text with the `skill` tool when one fits, and the user can start one with `/name`. The format is the
//! one other agents use too: a folder with a `SKILL.md` that begins with `name` and `description`.
use crate::commands::{fold, front_matter, is_builtin};
use crate::lang::pick;
use crate::tools::clip;
use crate::{msg, App};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Name, text for the interface in Turkish and English, and the file.
type Builtin = (&'static str, (&'static str, &'static str), &'static str);

macro_rules! builtin {
    ($($name:literal: $tr:literal, $en:literal;)*) => {
        &[$(($name, ($tr, $en), include_str!(concat!("../skills/", $name, "/SKILL.md")))),*]
    };
}

const BUILTIN: &[Builtin] = builtin! {
    "browser-use": "Web sitelerinde gezer, form doldurur, veri toplar", "Works through websites, fills in forms, collects data";
    "frontend-design": "Şablon gibi durmayan sayfa ve arayüz tasarlar", "Designs pages and interfaces that do not look like a template";
    "threejs": "Tarayıcıda 3B sahne ve oyun yapar", "Builds 3D scenes and games for the browser";
    "debugging": "Zor hataların asıl nedenini bulur", "Finds the real cause of stubborn bugs";
    "security-review": "Kodda güvenlik açığı arar, hiçbir şeyi değiştirmez", "Looks for security holes and changes nothing";
    "documents": "Word, Excel, PowerPoint ve PDF okur, hazırlar", "Reads and writes Word, Excel, PowerPoint and PDF files";
    "skill-creator": "Sık yaptığın bir işi beceriye çevirir", "Turns work you do often into a skill";
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    /// Made in the settings, in RCode's own folder.
    Own,
    Project,
    /// In the home folder, where other agents keep theirs.
    Shared,
    Builtin,
}

pub struct Skill {
    pub name: String,
    /// Tells the model when to use it.
    when: String,
    /// Short text for the interface.
    about: String,
    text: String,
    source: Source,
    folder: Option<PathBuf>,
    /// Only the user may start it, so the model does not hear about it.
    manual: bool,
    pub read_only: bool,
}

impl Skill {
    fn parse(name: &str, file: &str, source: Source) -> Skill {
        let (keys, text) = front_matter(file);
        let key = |k: &str| keys.iter().find(|(n, _)| n == k).map_or("", |(_, v)| v.as_str());
        let first = text.lines().map(|l| l.trim_start_matches('#').trim()).find(|l| !l.is_empty());
        let when = if key("description").is_empty() { first.unwrap_or("") } else { key("description") };
        Skill {
            name: if valid_name(key("name")) { key("name") } else { name }.into(),
            when: when.into(),
            about: when.into(),
            source,
            folder: None,
            manual: key("disable-model-invocation") == "true",
            read_only: key("read-only") == "true",
            text,
        }
    }

    /// What the model gets when it opens the skill.
    pub fn content(&self) -> String {
        let more = self.folder.iter().flat_map(std::fs::read_dir).flatten().flatten().count() > 1;
        match &self.folder {
            Some(f) if more => format!("{}\n\nThe files of this skill are in {}", self.text, f.display()),
            _ => self.text.clone(),
        }
    }
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 60 && n.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

pub fn own_folder(app: &App) -> PathBuf {
    app.dir.join("skills")
}

/// Every skill there is. If two have the same name the first counts: the user's own, then those of
/// the project, those of other agents, and the built-in ones.
fn all(app: &App, ws: &Path) -> Vec<Skill> {
    let home = crate::config::home().unwrap_or_default();
    let places = [
        (own_folder(app), Source::Own),
        (ws.join(".rcode/skills"), Source::Project),
        (ws.join(".agents/skills"), Source::Project),
        (ws.join(".claude/skills"), Source::Project),
        (home.join(".agents/skills"), Source::Shared),
        (home.join(".claude/skills"), Source::Shared),
    ];
    let mut out: Vec<Skill> = vec![];
    let mut add = |s: Skill| {
        if !out.iter().any(|o| fold(&o.name) == fold(&s.name)) {
            out.push(s);
        }
    };
    for (place, source) in places {
        let mut folders: Vec<PathBuf> =
            std::fs::read_dir(place).into_iter().flatten().flatten().map(|e| e.path()).collect();
        folders.sort();
        for f in folders.into_iter().take(100) {
            let Ok(file) = std::fs::read_to_string(f.join("SKILL.md")) else { continue };
            let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
            add(Skill { folder: Some(f), ..Skill::parse(&name, &file, source) });
        }
    }
    for (name, about, file) in BUILTIN {
        add(Skill { about: pick(about.0, about.1).into(), ..Skill::parse(name, file, Source::Builtin) });
    }
    out
}

/// The skills that are switched on.
fn active(app: &App, ws: &Path) -> Vec<Skill> {
    let off = app.cfg.read().unwrap().skills_off.clone();
    all(app, ws).into_iter().filter(|s| !off.contains(&s.name)).collect()
}

pub fn find(app: &App, ws: &Path, name: &str) -> Option<Skill> {
    active(app, ws).into_iter().find(|s| fold(&s.name) == fold(name))
}

/// Text for the `skill` tool.
pub fn load(app: &App, ws: &Path, name: &str) -> Result<String> {
    find(app, ws, name).map(|s| s.content()).ok_or_else(|| anyhow!("There is no skill called {name}"))
}

/// List for the first message of a task; empty if there is nothing to list.
pub fn note(app: &App, ws: &Path) -> String {
    let line = |s: &Skill| format!("- {}: {}\n", s.name, clip(&s.when, 300));
    let list: String = active(app, ws).iter().filter(|s| !s.manual).take(40).map(line).collect();
    if list.is_empty() {
        return list;
    }
    format!("\n\n<skills>\nInstructions for certain kinds of work. If one fits the task, load it with the skill tool before you start.\n{list}</skills>")
}

// ---------- for the interface ----------

/// Skills as slash commands.
pub fn commands(app: &App, ws: &Path) -> Vec<Value> {
    let one = |s: Skill| json!({"id": s.name, "name": s.name, "alias": "", "args": pick("[iş]", "[task]"), "about": s.about, "skill": true});
    active(app, ws).into_iter().map(one).collect()
}

/// All skills with their state, for the settings.
pub fn list(app: &App, ws: &Path) -> Value {
    let off = app.cfg.read().unwrap().skills_off.clone();
    let one = |s: Skill| json!({"name": s.name, "about": s.about, "source": s.source, "on": !off.contains(&s.name)});
    all(app, ws).into_iter().map(one).collect()
}

/// One skill with its text.
pub fn show(app: &App, ws: &Path, name: &str) -> Result<Value> {
    let s = all(app, ws).into_iter().find(|s| s.name == name);
    let s = s.ok_or_else(|| anyhow!(msg!("Beceri bulunamadı: {name}", "Skill not found: {name}")))?;
    Ok(
        json!({"name": s.name, "about": s.about, "when": s.when, "text": s.text, "manual": s.manual, "source": s.source,
        "folder": s.folder}),
    )
}

/// Saves a skill of the user. `old` is its name before the change, empty for a new one.
pub fn save(app: &App, old: &str, name: &str, when: &str, text: &str, manual: bool) -> Result<()> {
    if !valid_name(name) || !old.is_empty() && !valid_name(old) {
        bail!(msg!(
            "Adda yalnızca harf, rakam ve tire olabilir",
            "The name can only have letters, digits and dashes"
        ));
    }
    if is_builtin(name) {
        bail!(msg!(
            "/{name} hazır bir komut, başka ad seç",
            "/{name} is a built-in command, choose another name"
        ));
    }
    if text.trim().is_empty() || when.trim().is_empty() {
        bail!(msg!("Ne zaman kullanılacağını ve ne yapılacağını yaz", "Write when to use it and what to do"));
    }
    let folder = |n: &str| own_folder(app).join(n);
    if name != old && folder(name).exists() {
        bail!(msg!("Bu adda bir beceri var", "There is already a skill with this name"));
    }
    if !old.is_empty() && name != old {
        std::fs::rename(folder(old), folder(name))?;
    }
    std::fs::create_dir_all(folder(name))?;
    let when = when.split_whitespace().collect::<Vec<_>>().join(" ").replace('"', "'");
    let manual = if manual { "disable-model-invocation: true\n" } else { "" };
    let file = format!("---\nname: {name}\ndescription: \"{when}\"\n{manual}---\n\n{}\n", text.trim());
    Ok(std::fs::write(folder(name).join("SKILL.md"), file)?)
}

/// Deletes a skill of the user. Other files in its folder stay.
pub fn delete(app: &App, name: &str) -> Result<()> {
    if !valid_name(name) {
        bail!(msg!("Beceri bulunamadı: {name}", "Skill not found: {name}"));
    }
    let folder = own_folder(app).join(name);
    std::fs::remove_file(folder.join("SKILL.md"))?;
    // Fails if there is something else in it, which is what we want.
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app(dir: &Path) -> App {
        App::new(dir.into(), Config::default(), reqwest::Client::new(), String::new(), 0)
    }

    #[test]
    fn built_in_skills_are_complete_and_cheap() {
        for (name, about, file) in BUILTIN {
            let s = Skill::parse("folder", file, Source::Builtin);
            assert_eq!(s.name, *name);
            assert!(s.when.len() > 60 && s.when.chars().count() <= 300, "{name}: {}", s.when.len());
            assert!(s.text.len() > 800 && s.text.len() < 9_000, "{name}: {}", s.text.len());
            assert!(!about.0.is_empty() && !about.1.is_empty() && !is_builtin(name));
        }
    }

    #[test]
    fn own_skills_are_saved_renamed_and_deleted() {
        let (d, w) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = app(d.path());
        assert!(save(&a, "", "no spaces", "when", "text", false).is_err());
        assert!(save(&a, "", "plan", "when", "text", false).is_err());
        save(&a, "", "release", "When \"releasing\"\nsomething", "Do it with $ARGUMENTS", false).unwrap();
        assert!(save(&a, "", "release", "x", "y", false).is_err());
        assert!(note(&a, w.path()).contains("- release: When 'releasing' something\n"));
        std::fs::write(d.path().join("skills/release/extra.sh"), "").unwrap();
        save(&a, "release", "ship", "x", "y", true).unwrap();
        assert!(find(&a, w.path(), "release").is_none());
        assert!(load(&a, w.path(), "SHIP").unwrap().contains("The files of this skill are in"));
        // The model does not hear about skills only the user may start.
        assert!(!note(&a, w.path()).contains("ship"));
        delete(&a, "ship").unwrap();
        assert!(d.path().join("skills/ship/extra.sh").exists() && find(&a, w.path(), "ship").is_none());
        assert!(delete(&a, "../ship").is_err());
    }

    #[test]
    fn a_project_brings_its_own_and_can_be_switched_off() {
        let (d, w) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = app(d.path());
        let f = w.path().join(".claude/skills/threejs");
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(
            f.join("SKILL.md"),
            "---\nname: threejs\ndescription: >-\n  Ours,\n  not theirs\n---\nBody",
        )
        .unwrap();
        assert!(note(&a, w.path()).contains("- threejs: Ours, not theirs\n"));
        a.cfg.write().unwrap().skills_off = vec!["threejs".into()];
        assert!(!note(&a, w.path()).contains("threejs"));
        assert!(load(&a, w.path(), "threejs").is_err());
    }
}
