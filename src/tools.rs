//! Tools the model can call: files, search, commands, web. Browser tools live in `browser.rs`.
//!
//! [`prepare`] checks the arguments and says what the call is about to do, [`crate::policy::decide`]
//! judges that, and [`execute`] runs it.
use crate::config::Config;
use crate::policy::{is_git_internal, resolve, Action, Mode};
use crate::session::{Change, Edit, Msg, Session, Step};
use crate::shell::{self, Access, End, Proc};
use crate::{background, detect, msg, App};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use similar::{ChangeTag, TextDiff};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

// ---------- definitions ----------

/// Every built-in tool. The order and wording stay fixed so that prompt caches keep working.
fn all() -> &'static [Value] {
    static S: OnceLock<Vec<Value>> = OnceLock::new();
    S.get_or_init(|| {
        let t = |name: &str, about: &str, props: Value, required: &[&str]| {
            json!({"name": name, "description": about,
                "parameters": {"type": "object", "properties": props, "required": required}})
        };
        let s = |d: &str| json!({"type": "string", "description": d});
        let i = |d: &str| json!({"type": "integer", "description": d});
        let b = |d: &str| json!({"type": "boolean", "description": d});
        vec![
            t(
                "read_file",
                "Read a text file or an image. Text comes as numbered lines; the number and tab are not part of the file.",
                json!({"path": s("Path relative to the workspace, or absolute"), "offset": i("First line, from 1"), "limit": i("Number of lines, default 400")}),
                &["path"],
            ),
            t(
                "list_dir",
                "List files and folders two levels deep. Respects .gitignore.",
                json!({"path": s("Folder, default is the workspace")}),
                &[],
            ),
            t(
                "search",
                "Search file contents with a regular expression. Respects .gitignore.",
                json!({"pattern": s("Rust regex"), "path": s("Folder or file"), "glob": s("File filter such as *.rs")}),
                &["pattern"],
            ),
            t(
                "explore",
                "Hand a broad question about the code base to a read-only helper and get a short answer with file paths. Use it when answering would take reading many files; it keeps them out of this conversation. Several can run at once.",
                json!({"task": s("Self-contained question")}),
                &["task"],
            ),
            t(
                "work",
                "A helper does a large, separate part (edits, commands). Several run at once; give each its own files.",
                json!({"task": s("The part, and its files")}),
                &["task"],
            ),
            t(
                "remember",
                "Save a preference or fact the user states.",
                json!({"note": s(""), "everywhere": b("All projects")}),
                &["note"],
            ),
            t(
                "skill",
                "Load the instructions of a skill from the <skills> list.",
                json!({"name": s("Name of the skill")}),
                &["name"],
            ),
            t(
                "write_file",
                "Create a file or replace all of its content. For small changes use edit_file.",
                json!({"path": s("Path"), "content": s("Full new content")}),
                &["path", "content"],
            ),
            t(
                "edit_file",
                "Replace exact text in a file. old_text must match exactly and occur once unless replace_all is true. Read the file first.",
                json!({"path": s("Path"), "old_text": s("Exact current text"), "new_text": s("Replacement"), "replace_all": {"type": "boolean"}}),
                &["path", "old_text", "new_text"],
            ),
            t(
                "run_command",
                "Run a shell command in the workspace. No interactive input. Set background to true for servers and watchers that do not exit.",
                json!({"command": s("Command"), "background": {"type": "boolean"}, "timeout": i("Seconds")}),
                &["command"],
            ),
            t(
                "update_plan",
                "Show the user a short task list for work with several steps. Send the whole list each time and keep one step active.",
                json!({"steps": {"type": "array", "items": {"type": "object", "properties": {"text": {"type": "string"}, "state": {"type": "string", "enum": ["pending", "active", "done"]}}, "required": ["text", "state"]}}}),
                &["steps"],
            ),
            t(
                "ask_user",
                "Ask the user one question and wait for the answer. Only for decisions you cannot settle from the code or with a sensible default.",
                json!({"question": s("Question"), "options": {"type": "array", "items": {"type": "string"}, "description": "2 to 4 short answers to choose from"}}),
                &["question"],
            ),
            t(
                "web_search",
                "Search the web. Returns titles, addresses and short extracts.",
                json!({"query": s("Query")}),
                &["query"],
            ),
            t(
                "web_fetch",
                "Read a web page as text. Much cheaper than the browser; use it for documentation and articles.",
                json!({"url": s("http or https address"), "offset": i("Character to continue from")}),
                &["url"],
            ),
            t(
                "browser_open",
                "Open a URL or a local HTML file in the browser and return the page text, its interactive elements and console errors.",
                json!({"url": s("URL, or a file path such as index.html"), "mobile": b("Use a phone-sized screen")}),
                &["url"],
            ),
            t(
                "browser_read",
                "Read the current page again: text, numbered interactive elements and new console errors.",
                json!({}),
                &[],
            ),
            t(
                "browser_click",
                "Click an element by its number from the latest page read. On a canvas or map, click a point of the latest screenshot instead.",
                json!({"ref": i("Element number"), "x": {"type": "integer"}, "y": {"type": "integer"}}),
                &[],
            ),
            t(
                "browser_type",
                "Replace the text of an input by its number, or pick an option of a select by its text.",
                json!({"ref": i("Element number"), "text": s("Text"), "submit": b("Press Enter afterwards")}),
                &["ref", "text"],
            ),
            t(
                "browser_key",
                "Press a key such as Escape, Tab, ArrowUp, Space or a.",
                json!({"key": s("Key name"), "times": i("Repeat, default 1")}),
                &["key"],
            ),
            t(
                "browser_scroll",
                "Scroll the page.",
                json!({"direction": {"type": "string", "enum": ["up", "down", "top", "bottom"]}}),
                &["direction"],
            ),
            t("browser_screenshot", "Take a screenshot to check how the page looks.", json!({}), &[]),
            t(
                "browser_eval",
                "Run JavaScript in the page and return the result as JSON.",
                json!({"code": s("An expression; may be async")}),
                &["code"],
            ),
        ]
    })
}

/// Group a tool belongs to in the settings; empty for tools that are always on.
fn group(name: &str) -> &'static str {
    match name {
        "explore" | "work" => "explore",
        "ask_user" => "ask",
        n if n.starts_with("web_") => "web",
        n if n.starts_with("browser_") => "browser",
        _ => "",
    }
}

/// Definitions of the tools that are switched on.
pub fn schema(cfg: &Config) -> Vec<Value> {
    let on = |t: &&Value| {
        let n = t["name"].as_str().unwrap_or("");
        !cfg.off.iter().any(|g| g == group(n)) && (n != "web_search" || !cfg.search_kind.is_empty())
    };
    all().iter().filter(on).cloned().collect()
}

/// Definitions for the read-only helper behind `explore`.
pub fn reading_schema() -> Vec<Value> {
    all().iter().filter(|t| READING.iter().any(|n| t["name"] == *n)).cloned().collect()
}
/// Definitions for the helpers behind `work`: they cannot start helpers of their own.
pub fn working_schema() -> Vec<Value> {
    all().iter().filter(|t| WORKING.iter().any(|n| t["name"] == *n)).cloned().collect()
}
pub const WORKING: &[&str] = &["read_file", "list_dir", "search", "write_file", "edit_file", "run_command"];
pub const READING: &[&str] = &["read_file", "list_dir", "search"];

/// Tools without side effects in the workspace; neighbouring calls of these run at the same time.
pub fn parallel(name: &str) -> bool {
    READING.contains(&name) || matches!(name, "skill" | "explore" | "work" | "web_fetch" | "web_search")
}

// ---------- before running ----------

pub struct Prepared {
    pub action: Action,
    pub title: String,
    /// Command, diff or address shown on the approval card.
    pub detail: String,
    /// Key remembered by "always allow in this task".
    pub grant: String,
}

#[derive(Default)]
pub struct Output {
    pub text: String,
    pub meta: Value,
    pub image: Option<String>,
}

impl Output {
    fn new(text: impl Into<String>, meta: Value) -> Output {
        Output { text: text.into(), meta, image: None }
    }
}

pub fn arg<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str().ok_or_else(|| anyhow!("Missing string argument: {k}"))
}

/// Resolves an address. For a local file its path is returned too.
pub fn browser_url(ws: &Path, u: &str) -> Result<(String, Option<PathBuf>)> {
    let u = u.trim();
    // "index.html?level=2#top" is a file, followed by something for its scripts.
    let (name, extra) = match u.find(['?', '#']) {
        Some(i) if u.starts_with("file:") || !resolve(ws, u).is_file() => u.split_at(i),
        _ => (u, ""),
    };
    let file = if name.starts_with("file:") {
        Some(reqwest::Url::parse(name)?.to_file_path().map_err(|_| anyhow!("Invalid file URL"))?)
    } else if !name.contains("://") && resolve(ws, name).is_file() {
        Some(PathBuf::from(name))
    } else {
        None
    };
    if let Some(f) = file {
        let p = resolve(ws, &f.to_string_lossy());
        if !p.is_file() {
            bail!("File not found: {}", p.display());
        }
        let url = reqwest::Url::from_file_path(&p).map_err(|_| anyhow!("Invalid path"))?;
        return Ok((format!("{url}{extra}"), Some(p)));
    }
    let local = ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| u.starts_with(h));
    let full = match (u.contains("://"), local) {
        (true, _) => u.to_string(),
        (_, true) => format!("http://{u}"),
        _ => format!("https://{u}"),
    };
    let p = reqwest::Url::parse(&full).context("Invalid URL")?;
    if !matches!(p.scheme(), "http" | "https") {
        bail!("Only http, https and file URLs are allowed");
    }
    Ok((p.to_string(), None))
}

/// Checks the arguments and describes the call for the permission engine and the approval card.
/// `page_host` and `target` say where a click would go.
pub fn prepare(
    app: &App,
    ws: &Path,
    name: &str,
    a: &Value,
    page_host: &str,
    target: &str,
) -> Result<Prepared> {
    const OWN: &str = "RCode's own settings folder is off limits";
    let reading = READING.contains(&name);
    let path = |k: &str| -> Result<(PathBuf, bool)> {
        let p = resolve(ws, a[k].as_str().unwrap_or("."));
        // Files that belong to the user's own skills may be read.
        let skill = reading && p.starts_with(crate::skills::own_folder(app));
        // The folder that holds the API keys is closed to tools in every mode.
        if p.starts_with(&app.dir) && !ws.starts_with(&app.dir) && !skill {
            bail!(OWN);
        }
        let inside = p.starts_with(ws) || skill;
        Ok((p, inside))
    };
    let new =
        |action, title: String, detail: String, grant: String| Prepared { action, title, detail, grant };
    let browser = msg!("Tarayıcı", "Browser");
    Ok(match name {
        "read_file" | "list_dir" | "search" => {
            if name == "read_file" {
                arg(a, "path")?;
            }
            let (p, inside) = path("path")?;
            new(
                Action::Read { inside },
                p.display().to_string(),
                String::new(),
                format!("read:{}", p.display()),
            )
        }
        "write_file" | "edit_file" => {
            arg(a, "path")?;
            let (p, inside) = path("path")?;
            let (before, after) = new_content(&p, name, a)?;
            let git = is_git_internal(ws, &p);
            let grant = if inside && !git { "write".into() } else { format!("write:{}", p.display()) };
            let action = if git { Action::WriteGit } else { Action::Write { inside } };
            new(action, show(ws, &p), diff(before.as_deref().unwrap_or(""), &after).0, grant)
        }
        "run_command" => {
            let c = arg(a, "command")?;
            let action = match background::own(c) {
                Some(_) => Action::Free,
                None => Action::Command { cmd: c.into() },
            };
            new(action, msg!("Komut", "Command"), c.into(), format!("cmd:{c}"))
        }
        "browser_open" => {
            let (u, f) = browser_url(ws, arg(a, "url")?)?;
            if f.as_ref().is_some_and(|f| f.starts_with(&app.dir)) {
                bail!(OWN);
            }
            let host = reqwest::Url::parse(&u)?.host_str().unwrap_or("file").to_string();
            let file_inside = f.map(|f| f.starts_with(ws));
            new(Action::Navigate { file_inside }, browser, u, format!("web:{host}"))
        }
        "web_fetch" => {
            let (u, f) = browser_url(ws, arg(a, "url")?)?;
            if f.is_some() {
                bail!("Use read_file for local files");
            }
            let host = reqwest::Url::parse(&u)?.host_str().unwrap_or("").to_string();
            new(
                Action::Navigate { file_inside: None },
                msg!("Web sayfası", "Web page"),
                u,
                format!("web:{host}"),
            )
        }
        "web_search" => {
            let q = arg(a, "query")?;
            new(
                Action::Navigate { file_inside: None },
                msg!("Web araması", "Web search"),
                q.into(),
                "search".into(),
            )
        }
        "remember" => {
            let note = arg(a, "note")?;
            let title = msg!("Hafızaya yazılacak", "Saves to memory");
            new(Action::Remember, title, note.into(), "remember".into())
        }
        "browser_click" => {
            let d = format!("{}: {target} ({page_host})", msg!("Tıkla", "Click"));
            new(Action::Interact, browser, d, format!("web:{page_host}"))
        }
        "browser_type" => {
            let d = format!("{}: \"{}\" ({page_host})", msg!("Yaz", "Type"), arg(a, "text")?);
            new(Action::Interact, browser, d, format!("web:{page_host}"))
        }
        "browser_key" => {
            let d = format!("{}: {} ({page_host})", msg!("Tuş", "Key"), arg(a, "key")?);
            new(Action::Interact, browser, d, format!("web:{page_host}"))
        }
        "browser_eval" => {
            let c = arg(a, "code")?;
            let title = msg!("Sayfada JavaScript", "JavaScript in the page");
            new(Action::Interact, title, c.into(), format!("js:{page_host}:{c}"))
        }
        "browser_read" | "browser_scroll" | "browser_screenshot" | "update_plan" | "explore" | "ask_user"
        | "work" | "skill" => new(Action::Free, name.into(), String::new(), String::new()),
        n if n.starts_with("mcp__") => {
            let title = n.splitn(3, "__").skip(1).collect::<Vec<_>>().join(" / ");
            new(Action::External, title, serde_json::to_string_pretty(a)?, format!("mcp:{n}"))
        }
        _ => bail!("Unknown tool: {name}"),
    })
}

// ---------- files ----------

/// Path as shown to people and to the model: relative to the workspace, with forward slashes.
pub fn show(ws: &Path, p: &Path) -> String {
    p.strip_prefix(ws).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

pub fn read_text(p: &Path) -> Result<Option<String>> {
    match std::fs::metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(m) if m.is_dir() => bail!("{} is a folder", p.display()),
        Ok(m) if m.len() > 8_000_000 => bail!("File is too large ({} bytes)", m.len()),
        Ok(_) => {}
    }
    let text = String::from_utf8(std::fs::read(p)?);
    text.map(Some).map_err(|_| anyhow!("{} is not a UTF-8 text file", p.display()))
}

/// Content before and after a write or an edit.
fn new_content(p: &Path, name: &str, a: &Value) -> Result<(Option<String>, String)> {
    let before = read_text(p)?;
    if name == "write_file" {
        return Ok((before, arg(a, "content")?.to_string()));
    }
    let cur = before.clone().ok_or_else(|| anyhow!("File does not exist: {}", p.display()))?;
    let (mut old, mut new) = (arg(a, "old_text")?.to_string(), arg(a, "new_text")?.to_string());
    if old.is_empty() {
        bail!("old_text is empty");
    }
    // Models write \n; keep Windows line endings as they are.
    if !cur.contains(&old) && cur.contains("\r\n") {
        let crlf = |s: &str| s.replace("\r\n", "\n").replace('\n', "\r\n");
        (old, new) = (crlf(&old), crlf(&new));
    }
    let n = cur.matches(&old).count();
    if n == 0 {
        bail!("old_text was not found. Read the file again and copy the text exactly.");
    }
    if n > 1 && !a["replace_all"].as_bool().unwrap_or(false) {
        bail!("old_text occurs {n} times. Add surrounding lines or set replace_all.");
    }
    Ok((before, cur.replace(&old, &new)))
}

/// Unified diff with the number of added and removed lines.
pub fn diff(a: &str, b: &str) -> (String, usize, usize) {
    let d = TextDiff::configure().timeout(Duration::from_millis(500)).diff_lines(a, b);
    let (mut add, mut del) = (0, 0);
    for c in d.iter_all_changes() {
        match c.tag() {
            ChangeTag::Insert => add += 1,
            ChangeTag::Delete => del += 1,
            ChangeTag::Equal => {}
        }
    }
    let mut s = d.unified_diff().context_radius(3).to_string();
    if s.len() > 60_000 {
        let mut n = 60_000;
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.truncate(n);
        s.push_str("\n…");
    }
    (s, add, del)
}

/// MIME type of an image the models accept, judged by the file name.
pub fn image_type(p: &Path) -> Option<&'static str> {
    Some(match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

pub fn data_url(kind: &str, bytes: &[u8]) -> String {
    use base64::Engine;
    format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

pub fn walk(p: &Path) -> ignore::WalkBuilder {
    const SKIP: &[&str] = &[".git", "node_modules", "target", "__pycache__", ".venv"];
    let mut w = ignore::WalkBuilder::new(p);
    w.hidden(false).require_git(false);
    w.filter_entry(|e| !e.file_name().to_str().is_some_and(|n| SKIP.contains(&n)));
    w
}

/// First `n` characters, with an ellipsis if something was cut.
pub fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.into()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

// ---------- running ----------

pub struct Cx<'a> {
    pub app: &'a Arc<App>,
    pub session: &'a Arc<Session>,
    pub ws: &'a Path,
    /// Id of the tool call, for live output.
    pub call: &'a str,
    pub mode: Mode,
    pub cancel: &'a CancellationToken,
}

pub async fn execute(cx: &Cx<'_>, name: &str, a: &Value) -> Result<Output> {
    match name {
        "read_file" => read_file(cx, a),
        "list_dir" => list_dir(cx, a),
        "search" => search(cx, a).await,
        "write_file" | "edit_file" => write(cx, name, a),
        "skill" => Ok(Output::new(crate::skills::load(cx.app, cx.ws, arg(a, "name")?)?, Value::Null)),
        "run_command" => command(cx, a).await,
        "remember" => {
            let everywhere = a["everywhere"].as_bool().unwrap_or(false);
            cx.app.remember(cx.session, arg(a, "note")?, everywhere)?;
            Ok(Output::new(String::from("Saved"), Value::Null))
        }
        "update_plan" => {
            let steps: Vec<Step> = serde_json::from_value(a["steps"].clone())
                .context("steps must be a list of {text, state}")?;
            cx.session.data.lock().unwrap().plan = steps;
            Ok(Output::new("Plan updated", Value::Null))
        }
        _ => {
            let run = async {
                match name {
                    "web_fetch" => {
                        let (url, _) = browser_url(cx.ws, arg(a, "url")?)?;
                        let offset = a["offset"].as_u64().unwrap_or(0) as usize;
                        Ok(Output::new(crate::web::fetch(cx.app, &url, offset).await?, Value::Null))
                    }
                    "web_search" => {
                        Ok(Output::new(crate::web::search(cx.app, arg(a, "query")?).await?, Value::Null))
                    }
                    n if n.starts_with("mcp__") => {
                        let c = cx.app.mcp_find(n).await;
                        c.ok_or_else(|| anyhow!("This tool is not available now"))?.run(n, a).await
                    }
                    n if n.starts_with("browser_") => {
                        crate::browser::run(cx.app, cx.session, cx.ws, n, a).await
                    }
                    _ => bail!("Unknown tool: {name}"),
                }
            };
            tokio::select! { r = run => r, _ = cx.cancel.cancelled() => bail!("Stopped by the user") }
        }
    }
}

fn read_file(cx: &Cx, a: &Value) -> Result<Output> {
    let p = resolve(cx.ws, arg(a, "path")?);
    if let Some(kind) = image_type(&p) {
        let b = std::fs::read(&p).with_context(|| format!("Could not read {}", p.display()))?;
        if b.len() > 5_000_000 {
            bail!("The image is too large ({} bytes, at most 5 MB)", b.len());
        }
        let (provider, model) = {
            let d = cx.session.data.lock().unwrap();
            (d.provider.clone(), d.model.clone())
        };
        if !cx.app.provider(&provider).is_some_and(|p| p.sees(&model)) {
            bail!("This is an image of {} bytes. The current model cannot see images.", b.len());
        }
        let text = format!("Image, {} bytes", b.len());
        return Ok(Output { text, meta: Value::Null, image: Some(data_url(kind, &b)) });
    }
    let t = read_text(&p)?.ok_or_else(|| anyhow!("File does not exist: {}", p.display()))?;
    let first = a["offset"].as_u64().unwrap_or(1).max(1) as usize;
    let count = a["limit"].as_u64().unwrap_or(400).clamp(1, 2000) as usize;
    let total = t.lines().count();
    let mut o = String::new();
    for (i, l) in t.lines().enumerate().skip(first - 1).take(count) {
        o += &format!("{}\t{}\n", i + 1, clip(l, 600));
        if o.len() > 40_000 {
            o += "[output limit reached, use offset]\n";
            break;
        }
    }
    if first - 1 + count < total {
        o += &format!("[{total} lines in total, continue with offset {}]\n", first + count);
    }
    if o.is_empty() {
        o = format!("[no lines here, the file has {total} lines]");
    }
    Ok(Output::new(o, json!({"lines": total})))
}

fn list_dir(cx: &Cx, a: &Value) -> Result<Output> {
    let p = resolve(cx.ws, a["path"].as_str().unwrap_or("."));
    if !p.is_dir() {
        bail!("Not a folder: {}", p.display());
    }
    let entries = walk(&p).max_depth(Some(2)).build().flatten().filter(|e| e.depth() > 0);
    let name = |e: ignore::DirEntry| show(&p, e.path()) + if e.path().is_dir() { "/" } else { "" };
    let mut v: Vec<String> = entries.map(name).take(400).collect();
    v.sort();
    let text = if v.is_empty() { "(empty folder)".into() } else { v.join("\n") };
    Ok(Output::new(text, json!({"count": v.len()})))
}

async fn search(cx: &Cx<'_>, a: &Value) -> Result<Output> {
    const MAX: usize = 80;
    let re = regex::RegexBuilder::new(arg(a, "pattern")?).size_limit(5_000_000).build()?;
    let root = resolve(cx.ws, a["path"].as_str().unwrap_or("."));
    let mut files = walk(&root);
    if let Some(g) = a["glob"].as_str().filter(|g| !g.is_empty()) {
        files.overrides(ignore::overrides::OverrideBuilder::new(&root).add(g)?.build()?);
    }
    let (ws, cancel) = (cx.ws.to_path_buf(), cx.cancel.clone());
    let (out, n) = tokio::task::spawn_blocking(move || {
        let (mut out, mut n) = (String::new(), 0);
        for e in files.build().flatten().filter(|e| e.file_type().is_some_and(|t| t.is_file())) {
            if n >= MAX || cancel.is_cancelled() {
                break;
            }
            if e.metadata().map_or(true, |m| m.len() > 2_000_000) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(e.path()) else { continue };
            for (i, l) in t.lines().enumerate().filter(|(_, l)| re.is_match(l)) {
                out += &format!("{}:{}: {}\n", show(&ws, e.path()), i + 1, clip(l.trim(), 240));
                n += 1;
                if n >= MAX {
                    out += &format!("[first {MAX} matches; narrow the pattern for more]\n");
                    break;
                }
            }
        }
        (out, n)
    })
    .await?;
    Ok(Output::new(if n == 0 { "No matches".into() } else { out }, json!({"count": n})))
}

fn write(cx: &Cx, name: &str, a: &Value) -> Result<Output> {
    let p = resolve(cx.ws, arg(a, "path")?);
    let (before, after) = new_content(&p, name, a)?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&p, &after).with_context(|| format!("Could not write {}", p.display()))?;
    let (df, add, del) = diff(before.as_deref().unwrap_or(""), &after);
    let created = before.is_none();
    let (path, rel) = (p.to_string_lossy().to_string(), show(cx.ws, &p));
    // A project that has to be started shows its page when its server answers.
    let shown = created
        && cx.app.port != 0
        && Path::new(&rel).is_relative()
        && detect::is_page(&rel, &after)
        && detect::starts(cx.ws).is_empty();
    {
        let mut d = cx.session.data.lock().unwrap();
        // Remember the content before the first edit of this turn, for going back to the message.
        let turn = d.messages.iter().rev().find_map(|m| match m {
            Msg::User(u) if !u.auto => Some(u.at),
            _ => None,
        });
        let turn = turn.unwrap_or(0);
        if !d.log.iter().any(|e| e.turn == turn && e.path == path) {
            d.log.push(Edit { turn, path: path.clone(), before: before.clone() });
        }
        d.changes.entry(path).or_insert(Change { before, after: String::new() }).after = after;
    }
    let mut text = format!("{} {rel} (+{add} -{del})", if created { "Created" } else { "Updated" });
    if shown {
        text += "\nThe user sees this page live in the preview on the right.";
    }
    Ok(Output::new(text, json!({"diff": df, "add": add, "del": del, "path": rel, "created": created})))
}

/// How commands run in a mode. Without a working sandbox, Sandbox mode has asked the user instead.
pub fn access(mode: Mode) -> Access {
    match mode {
        Mode::Sandbox if shell::sandbox_available() => Access::Sandbox,
        Mode::Full => Access::Full,
        _ => Access::Normal,
    }
}

async fn command(cx: &Cx<'_>, a: &Value) -> Result<Output> {
    let cmd = arg(a, "command")?;
    if let Some((verb, pid)) = background::own(cmd) {
        return background::command(cx.app, &cx.session.id(), verb, pid).await;
    }
    let background = a["background"].as_bool().unwrap_or(false);
    let limit = a["timeout"].as_u64().unwrap_or(cx.app.cfg.read().unwrap().command_timeout).clamp(1, 3600);
    let access = access(cx.mode);
    let sandbox = access == Access::Sandbox;
    let mut p = Proc::spawn(shell::build(cx.app, cx.ws, cx.ws, cmd, access))?;
    let (sid, pid) = (cx.session.id(), p.pid);
    let mut on = |s: String| cx.app.emit(json!({"t": "cmd", "sid": sid, "call": cx.call, "chunk": s}));
    // A background command gets a moment to fail before it is left alone.
    let wait = Duration::from_secs(if background { 3 } else { limit });
    let end = p.wait(wait, cx.cancel, &mut on).await?;
    let all = p.text();
    let mut text = shell::squeeze(&all, 10_000);
    let meta = |code: Option<i32>, state: &str| json!({"exit": code, "state": state, "sandbox": sandbox, "pid": pid});
    match end {
        End::Cancelled => bail!("Stopped by the user"),
        End::Timeout if background => {
            let by = if sandbox { background::By::Sandbox } else { background::By::Model };
            background::keep(cx.app, cx.session, cmd, p, all, by);
            let note = background::started(cx.app, pid).await;
            Ok(Output::new(format!("{note}\n{text}"), meta(None, "background")))
        }
        End::Timeout => {
            shell::kill_tree(pid);
            bail!("Timed out after {limit} seconds and was stopped. Use background for long running processes.\n{text}")
        }
        End::Exit(code) => {
            if text.is_empty() {
                text = "(no output)".into();
            }
            if sandbox && code != Some(0) {
                text += "\n[ran in the sandbox: no network, writes only inside the workspace]";
            }
            let shown = code.map_or("signal".into(), |c| c.to_string());
            Ok(Output::new(format!("exit code {shown}\n{text}"), meta(code, "done")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_can_be_switched_off() {
        let names = |c: &Config| {
            schema(c).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        let all_on = names(&Config { search_kind: "brave".into(), ..Default::default() });
        assert_eq!(all_on.len(), all().len());
        assert!(!names(&Config::default()).contains(&"web_search".into()));
        let off = ["browser", "web", "explore", "ask"].map(String::from).to_vec();
        let left = names(&Config { off, ..Default::default() });
        assert_eq!(
            left,
            [
                "read_file",
                "list_dir",
                "search",
                "remember",
                "skill",
                "write_file",
                "edit_file",
                "run_command",
                "update_plan"
            ]
        );
        assert_eq!(reading_schema().len(), 3);
    }

    #[test]
    fn definitions_stay_small() {
        // Sent with every request, so growth here costs every user on every step.
        let n = serde_json::to_string(&schema(&Config::default())).unwrap().len();
        assert!(n < 6_500, "{n} characters");
    }

    #[test]
    fn edits_keep_line_endings_and_refuse_doubt() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a");
        std::fs::write(&p, "a\r\nb\r\na\r\n").unwrap();
        let edit = |old: &str, all: bool| {
            new_content(&p, "edit_file", &json!({"old_text": old, "new_text": "x\ny", "replace_all": all}))
        };
        assert_eq!(edit("b\na", false).unwrap().1, "a\r\nx\r\ny\r\n");
        assert!(edit("a", false).is_err() && edit("zz", false).is_err() && edit("", false).is_err());
        assert_eq!(edit("a", true).unwrap().1.matches("x\ny").count(), 2);
    }

    #[test]
    fn addresses() {
        let t = tempfile::tempdir().unwrap();
        let ws = crate::policy::canon(t.path()).unwrap();
        std::fs::write(ws.join("i.html"), "").unwrap();
        assert!(browser_url(&ws, "i.html").unwrap().1.is_some());
        let (url, file) = browser_url(&ws, "i.html?level=2#top").unwrap();
        assert!(url.starts_with("file://") && url.ends_with("/i.html?level=2#top"));
        assert_eq!(file.unwrap(), ws.join("i.html"));
        assert_eq!(browser_url(&ws, &url).unwrap().0, url);
        assert_eq!(browser_url(&ws, "localhost:3000").unwrap().0, "http://localhost:3000/");
        assert_eq!(browser_url(&ws, "example.com/a").unwrap().0, "https://example.com/a");
        assert!(browser_url(&ws, "javascript://x").is_err());
    }
}
