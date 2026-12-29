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
    "customize": "RCode'un görünümünü değiştirir: renkler, tema, evcil hayvan", "Changes how RCode looks: colours, theme, a pet";
    "browser-use": "Web sitelerinde gezer, form doldurur, veri toplar", "Works through websites, fills in forms, collects data";
    "frontend-design": "Şablon gibi durmayan sayfa ve arayüz tasarlar", "Designs pages and interfaces that do not look like a template";
    "threejs": "Tarayıcıda 3B sahne ve oyun yapar", "Builds 3D scenes and games for the browser";
    "threejs-video": "Three.js sahnesinden akıcı MP4 çıkarır", "Renders a Three.js scene to a smooth MP4";
    "game": "Oyun yapar: hareket, çarpışma, bölüm, ses", "Makes games: movement, collisions, levels, sound";
    "video": "Video, GIF ve ses hazırlar, keser, dönüştürür", "Makes, cuts and converts video, GIF and sound";
    "discord-bot": "Discord botu yapar, bozuk olanı onarır", "Builds and repairs Discord bots";
    "publish": "Siteni veya uygulamanı yayına alır", "Puts your site or app online";
    "github": "PR, issue, CI hatası ve sürüm işlerini yapar", "Handles pull requests, issues, failed CI and releases";
    "data": "Veriyi inceler, soruları yanıtlar, grafik çizer", "Analyses data, answers questions, draws charts";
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

// ---------- from GitHub ----------

/// A folder in a public repository, taken from a link as people copy it.
#[derive(Debug, PartialEq)]
struct Place {
    repo: String,
    branch: String,
    path: String,
}

impl Place {
    fn parse(link: &str) -> Option<Place> {
        let l = link.trim().trim_start_matches("https://").trim_start_matches("http://");
        let l = l.trim_start_matches("www.").trim_start_matches("github.com/");
        let parts: Vec<&str> = l.split(['?', '#']).next()?.split('/').filter(|p| !p.is_empty()).collect();
        let name = |n: &str| {
            n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !n.starts_with('.')
        };
        let (owner, repo) = (*parts.first()?, parts.get(1)?.trim_end_matches(".git"));
        if !name(owner) || !name(repo) || repo.is_empty() {
            return None;
        }
        let (branch, path) = match parts.get(2..) {
            Some(["tree" | "blob", branch, path @ ..]) => (*branch, path.join("/")),
            Some([]) | None => ("HEAD", String::new()),
            _ => return None,
        };
        let path = path.trim_end_matches("SKILL.md").trim_end_matches('/').to_string();
        Some(Place { repo: format!("{owner}/{repo}"), branch: branch.into(), path })
    }

    /// All files below the path, with their sizes.
    async fn files(&self, app: &App, api: &str) -> Result<Vec<(String, u64)>> {
        let url = format!("{api}/repos/{}/git/trees/{}?recursive=1", self.repo, encode(&self.branch));
        let tree: Value = serde_json::from_slice(&download(app, &url).await?)?;
        let blobs = tree["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["type"] == "blob" && e["mode"] != "120000");
        let all =
            blobs.filter_map(|e| Some((e["path"].as_str()?.to_string(), e["size"].as_u64().unwrap_or(0))));
        Ok(all.filter(|(p, _)| self.path.is_empty() || p.starts_with(&format!("{}/", self.path))).collect())
    }

    fn raw(&self, raw: &str, file: &str) -> String {
        format!("{raw}/{}/{}/{}", self.repo, encode(&self.branch), encode(file))
    }
}

fn encode(path: &str) -> String {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    const KEEP: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.');
    utf8_percent_encode(path, KEEP).to_string()
}

async fn download(app: &App, url: &str) -> Result<Vec<u8>> {
    let r = app
        .http
        .get(url)
        .header("User-Agent", "rcode")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await?;
    match r.status().as_u16() {
        200 => Ok(r.bytes().await?.to_vec()),
        404 => bail!(msg!(
            "GitHub'da bulunamadı. Depo herkese açık mı?",
            "Not found on GitHub. Is the repository public?"
        )),
        403 | 429 => bail!(msg!(
            "GitHub şu an çok istek aldı, biraz sonra dene",
            "GitHub gets too many requests, try again later"
        )),
        s => bail!("GitHub: {s}"),
    }
}

const API: &str = "https://api.github.com";
const RAW: &str = "https://raw.githubusercontent.com";

fn place(link: &str) -> Result<Place> {
    Place::parse(link).ok_or_else(|| anyhow!(msg!("Bu bir GitHub linki değil", "This is not a GitHub link")))
}

/// The skills behind a link, with what they say about themselves.
pub async fn offered(app: &App, link: &str) -> Result<Vec<Value>> {
    offered_at(app, link, API, RAW).await
}

async fn offered_at(app: &App, link: &str, api: &str, raw: &str) -> Result<Vec<Value>> {
    let place = place(link)?;
    let files = place.files(app, api).await?;
    let found =
        files.iter().filter(|(p, n)| (p == "SKILL.md" || p.ends_with("/SKILL.md")) && *n < 200_000).take(60);
    let one = |file: &str| {
        let (url, folder) =
            (place.raw(raw, file), file.trim_end_matches("SKILL.md").trim_end_matches('/').to_string());
        let name = folder
            .rsplit('/')
            .next()
            .filter(|n| !n.is_empty())
            .or(place.repo.split('/').nth(1))
            .unwrap_or("")
            .to_string();
        async move {
            let text = String::from_utf8(download(app, &url).await.ok()?).ok()?;
            let s = Skill::parse(&name, &text, Source::Own);
            let there = own_folder(app).join(&s.name).join("SKILL.md").exists();
            Some(json!({"name": s.name, "about": clip(&s.when, 300), "path": folder, "there": there}))
        }
    };
    let list = futures_util::future::join_all(found.map(|(p, _)| one(p))).await;
    let list: Vec<Value> = list.into_iter().flatten().collect();
    if list.is_empty() {
        bail!(msg!("Bu linkte beceri (SKILL.md) yok", "There is no skill (SKILL.md) behind this link"));
    }
    Ok(list)
}

/// Copies one skill with its files into the user's own folder.
pub async fn install(app: &App, link: &str, path: &str) -> Result<()> {
    install_at(app, link, path, API, RAW).await
}

async fn install_at(app: &App, link: &str, path: &str, api: &str, raw: &str) -> Result<()> {
    let place = Place { path: path.into(), ..place(link)? };
    let files = place.files(app, api).await?;
    if files.len() > 200 || files.iter().map(|f| f.1).sum::<u64>() > 10_000_000 {
        bail!(msg!(
            "Bu beceri çok büyük (en fazla 200 dosya, 10 MB)",
            "This skill is too large (at most 200 files, 10 MB)"
        ));
    }
    let mut parts = vec![];
    for (file, _) in &files {
        let rel = file.strip_prefix(path).unwrap_or(file).trim_start_matches('/');
        // Names that could lead out of the folder, also on Windows.
        if rel
            .split('/')
            .any(|p| p.is_empty() || p.trim_matches(['.', ' ']).is_empty() || p.contains(['\\', ':', '\0']))
        {
            bail!("Bad file name: {rel}");
        }
        parts.push((rel, download(app, &place.raw(raw, file)).await?));
    }
    let main = parts.iter().find(|(p, _)| *p == "SKILL.md").ok_or_else(|| anyhow!("SKILL.md"))?;
    let last =
        path.rsplit('/').next().filter(|n| !n.is_empty()).or(place.repo.split('/').nth(1)).unwrap_or("");
    let name = Skill::parse(last, &String::from_utf8_lossy(&main.1), Source::Own).name;
    if !valid_name(&name) || is_builtin(&name) {
        bail!(msg!("Bu ad kullanılamıyor: {name}", "This name cannot be used: {name}"));
    }
    let folder = own_folder(app).join(&name);
    if folder.join("SKILL.md").exists() {
        bail!(msg!("Bu adda bir beceri var", "There is already a skill with this name"));
    }
    // SKILL.md comes last, so that a skill that is only half there does not count as one.
    parts.sort_by_key(|(p, _)| *p == "SKILL.md");
    for (rel, bytes) in parts {
        let to = folder.join(rel);
        std::fs::create_dir_all(to.parent().unwrap_or(&folder))?;
        std::fs::write(to, bytes)?;
    }
    Ok(())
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
    fn links_as_people_copy_them() {
        let p = |repo: &str, branch: &str, path: &str| {
            Some(Place { repo: repo.into(), branch: branch.into(), path: path.into() })
        };
        assert_eq!(Place::parse(" https://github.com/a/b "), p("a/b", "HEAD", ""));
        assert_eq!(Place::parse("a/b.git"), p("a/b", "HEAD", ""));
        assert_eq!(
            Place::parse("https://github.com/a/b/tree/main/skills/pdf/"),
            p("a/b", "main", "skills/pdf")
        );
        assert_eq!(Place::parse("github.com/a/b/blob/main/x/SKILL.md?plain=1"), p("a/b", "main", "x"));
        for bad in ["", "a", "https://example.com/", "github.com/a/b/issues/3", "../b"] {
            assert_eq!(Place::parse(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn skills_come_from_github() {
        use axum::{routing::get, Json, Router};
        let e = |p: &str| json!({"type": "blob", "mode": "100644", "size": 9, "path": p});
        let tree = json!({"tree": [e("README.md"), e("s/pdf/SKILL.md"), e("s/pdf/bin/a.py"), e("s/pdfs/SKILL.md"), e("bad/SKILL.md"), e("bad/x\\..\\y")]});
        let file = |p: axum::extract::Path<String>| async move {
            format!("---\nname: my-{}\ndescription: Does it\n---\nText", p.rsplit('/').nth(1).unwrap_or(""))
        };
        let site = Router::new()
            .route("/repos/a/b/git/trees/HEAD", get(move || async { Json(tree) }))
            .route("/a/b/HEAD/*p", get(file));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async { axum::serve(l, site).await });
        let (d, w) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = app(d.path());
        assert_eq!(offered_at(&a, "a/b", &at, &at).await.unwrap().len(), 3);
        install_at(&a, "a/b", "s/pdf", &at, &at).await.unwrap();
        assert!(
            note(&a, w.path()).contains("- my-pdf: Does it\n")
                && d.path().join("skills/my-pdf/bin/a.py").exists()
        );
        assert!(!d.path().join("skills/my-pdfs").exists());
        assert!(install_at(&a, "a/b", "s/pdf", &at, &at).await.is_err());
        assert!(
            install_at(&a, "a/b", "bad", &at, &at).await.is_err() && !d.path().join("skills/my-bad").exists()
        );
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
        assert!(!note(&a, w.path()).contains("- threejs:"));
        assert!(load(&a, w.path(), "threejs").is_err());
    }
}
