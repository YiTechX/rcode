//! The folder of a task: Git, files, terminal, and choosing a folder.
use super::{fail, ok, Fail, R, S};
use crate::policy::{canon, resolve};
use crate::shell::{Access, End, Proc};
use crate::tools::{clip, show};
use crate::{agent, git, lang, msg, preview, shell, tools, window, App};
use anyhow::{anyhow, bail, Result};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

type Params = Query<HashMap<String, String>>;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/sessions/:id/git", get(git_status).post(git_action))
        .route("/sessions/:id/git/diff", get(git_diff))
        .route("/sessions/:id/git/message", post(commit_message))
        .route("/sessions/:id/git/pr", post(pull_request))
        .route("/sessions/:id/files", get(all_files))
        .route("/sessions/:id/tree", get(tree))
        .route("/sessions/:id/file", get(read_file).post(save_file))
        .route("/sessions/:id/show", post(show_outside))
        .route("/sessions/:id/terminal", post(terminal).delete(stop_terminal))
        .route("/fs", get(browse))
        .route("/fs/mkdir", post(make_folder))
}

// ---------- Git ----------

async fn git_status(State(app): S, Path(id): Path<String>) -> R {
    Ok(Json(git::status(&app.session(&id)?.folder()).await?))
}

async fn git_diff(State(app): S, Path(id): Path<String>, Query(q): Params) -> R {
    let path = q.get("path").map_or("", String::as_str);
    Ok(Json(json!({"diff": git::diff(&app.session(&id)?.folder(), path).await?})))
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum GitAction {
    Init,
    Commit { text: String, files: Vec<String> },
    Discard { path: String },
    Switch { name: String, create: bool },
    Push,
    Pull,
}

/// Runs the action and returns the new status.
async fn git_action(State(app): S, Path(id): Path<String>, Json(a): Json<GitAction>) -> R {
    let s = app.session(&id)?;
    let ws = s.folder();
    match a {
        GitAction::Init => {
            git::git(&ws, &["init", "-q", "-b", "main"]).await?;
        }
        GitAction::Commit { text, files } => git::commit(&ws, &text, &files).await?,
        GitAction::Discard { path } => git::discard(&ws, &path).await?,
        GitAction::Switch { name, create } => git::switch(&ws, &name, create).await?,
        GitAction::Push => git::push(&ws).await?,
        GitAction::Pull => git::pull(&ws).await?,
    }
    app.meta(&s);
    Ok(Json(git::status(&ws).await?))
}

#[derive(Deserialize)]
struct Files {
    #[serde(default)]
    files: Vec<String>,
}

/// Lets the helper model write a commit message for the selected files.
async fn commit_message(State(app): S, Path(id): Path<String>, Json(b): Json<Files>) -> R {
    let s = app.session(&id)?;
    let ws = s.folder();
    let mut diff = String::new();
    for f in &b.files {
        let d = git::diff(&ws, f).await.unwrap_or_else(|e| format!("({e})"));
        diff += &format!("--- {f}\n{}\n", clip(&d, 12_000));
        if diff.len() > 40_000 {
            diff += "[more files]\n";
            break;
        }
    }
    if diff.is_empty() {
        return fail(msg!("Kaydedilecek değişiklik yok", "There is nothing to commit"));
    }
    let log = git::git(&ws, &["log", "-8", "--format=%s"]).await.unwrap_or_default();
    let sys = "You write Git commit messages. Answer with the message only, without quotes or code fences. First line: what changes, in the imperative, at most 72 characters. Add a blank line and a short body only if the reason is not obvious. Follow the language and style of the earlier messages, if there are any.";
    let prompt = format!(
        "Earlier messages:\n{}\n\nLanguage if there are none: {}\n\n<diff>\n{diff}\n</diff>",
        if log.trim().is_empty() { "(none)" } else { log.trim() },
        lang::name(),
    );
    let text = agent::complete(&app, &s, sys, &prompt, &CancellationToken::new()).await?;
    Ok(Json(json!({"text": text.trim_matches(['`', '"', '\n'])})))
}

/// Writes title and text of a pull request and the address where it can be opened.
async fn pull_request(State(app): S, Path(id): Path<String>) -> R {
    let s = app.session(&id)?;
    let ws = s.folder();
    let Some(base) = git::base(&ws).await else {
        return fail(msg!(
            "Ana daldasın. Önce Git sekmesinden yeni bir dal aç.",
            "You are on the main branch. Create a new branch in the Git tab first."
        ));
    };
    let log = git::git(&ws, &["log", "--format=- %s%n%b", &format!("{base}..HEAD")]).await?;
    if log.trim().is_empty() {
        return fail(msg!("Bu dalda henüz kayıt yok", "There are no commits on this branch yet"));
    }
    let diff = git::target(&ws, &base).await?.diff;
    let sys = "You write pull requests. First line: the title, at most 70 characters, without a prefix. Then a blank line and the description in Markdown: what changes for the people who use or maintain this and why, then how it was tested if the commits say so. Short, specific, no filler, no headings unless there are several topics.";
    let prompt = format!(
        "Language: that of the commit messages\n\n<commits>\n{}\n</commits>\n\n<diff>\n{}\n</diff>",
        clip(&log, 8_000),
        clip(&diff, 40_000)
    );
    let text = agent::complete(&app, &s, sys, &prompt, &CancellationToken::new()).await?;
    let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
    let (title, body) = (title.trim_matches(['#', '*', '`', ' ']), body.trim());
    let url = git::pull_request_url(&ws, title, body).await;
    Ok(Json(json!({"title": title, "body": body, "url": url})))
}

// ---------- files ----------

#[derive(Deserialize)]
struct Outside {
    /// A file of the folder; empty for the folder itself.
    #[serde(default)]
    path: String,
    /// In the editor instead of the file manager.
    #[serde(default)]
    editor: bool,
}

/// Opens the folder of a task, or a file in it, outside of RCode.
async fn show_outside(State(app): S, Path(id): Path<String>, Json(b): Json<Outside>) -> R {
    let ws = app.session(&id)?.folder();
    let p = if b.path.is_empty() { ws.clone() } else { inside(&app, &ws, &b.path)? };
    if !p.exists() {
        return fail(msg!("Bu artık yok: {}", "This is gone: {}", p.display()));
    }
    match window::editor().filter(|_| b.editor) {
        Some(e) => e.open(&ws, (p != ws).then_some(p.as_path()))?,
        None => window::reveal(&p)?,
    }
    ok()
}

/// Resolves a path of the file tab. It has to stay inside the workspace.
pub fn inside(app: &App, ws: &std::path::Path, path: &str) -> Result<PathBuf> {
    let ws = canon(ws)?;
    let p = resolve(&ws, path);
    if !p.starts_with(&ws) || p.starts_with(&app.dir) {
        bail!(msg!("Bu yol çalışma klasörünün dışında", "This path is outside the workspace"));
    }
    Ok(p)
}

/// All file names, for mentions with @ and quick opening.
async fn all_files(State(app): S, Path(id): Path<String>) -> R {
    let ws = app.session(&id)?.folder();
    let list = tokio::task::spawn_blocking(move || {
        let files = tools::walk(&ws).build().flatten().filter(|e| e.file_type().is_some_and(|t| t.is_file()));
        files.map(|e| show(&ws, e.path())).take(5000).collect::<Vec<_>>()
    });
    Ok(Json(json!(list.await?)))
}

/// One level of the folder tree.
async fn tree(State(app): S, Path(id): Path<String>, Query(q): Params) -> R {
    let ws = app.session(&id)?.folder();
    let dir = inside(&app, &ws, q.get("path").map_or(".", String::as_str))?;
    let mut list: Vec<(bool, String)> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().into_owned()))
        .filter(|(_, n)| n != ".git")
        .collect();
    list.sort_by_key(|(file, n)| (*file, n.to_lowercase()));
    let more = list.len().saturating_sub(1000);
    let items: Vec<Value> = list.iter().take(1000).map(|(f, n)| json!({"name": n, "dir": !f})).collect();
    Ok(Json(json!({"items": items, "more": more})))
}

async fn read_file(State(app): S, Path(id): Path<String>, Query(q): Params) -> R {
    let ws = app.session(&id)?.folder();
    let p = inside(&app, &ws, q.get("path").map_or("", String::as_str))?;
    let size = std::fs::metadata(&p)?.len();
    if let Some(kind) = tools::image_type(&p).filter(|_| size < 10_000_000) {
        return Ok(Json(json!({"image": tools::data_url(kind, &std::fs::read(&p)?), "size": size})));
    }
    if let Some(sort) = super::share::media(preview::kind(&p)) {
        return Ok(Json(json!({"media": sort, "size": size})));
    }
    if size > 1_000_000 {
        return Ok(Json(json!({"big": true, "size": size})));
    }
    Ok(Json(match String::from_utf8(std::fs::read(&p)?) {
        Ok(t) if !t.contains('\0') => json!({"text": t, "size": size}),
        _ => json!({"binary": true, "size": size}),
    }))
}

#[derive(Deserialize)]
struct SaveFile {
    path: String,
    text: String,
    /// Content the edit started from, to notice changes made in the meantime.
    base: String,
}

async fn save_file(State(app): S, Path(id): Path<String>, Json(b): Json<SaveFile>) -> R {
    let p = inside(&app, &app.session(&id)?.folder(), &b.path)?;
    if std::fs::read_to_string(&p)? != b.base {
        let text = msg!(
            "Dosya sen düzenlerken değişmiş. Yeniden açıp tekrar dene.",
            "The file was changed while you were editing. Open it again and retry."
        );
        return Err(Fail(StatusCode::CONFLICT, text));
    }
    std::fs::write(&p, b.text)?;
    ok()
}

// ---------- terminal ----------

#[derive(Deserialize)]
struct Terminal {
    cmd: String,
    /// Folder the terminal is in; empty for the workspace.
    #[serde(default)]
    cwd: String,
}

/// Runs a command typed by the user, with the user's own rights. Output arrives as events.
async fn terminal(State(app): S, Path(id): Path<String>, Json(b): Json<Terminal>) -> R {
    let ws = app.session(&id)?.folder();
    let cwd = canon(&if b.cwd.is_empty() { ws.clone() } else { b.cwd.into() })?;
    let cmd = b.cmd.trim().to_string();
    // Every command runs in a shell of its own, so changing the folder is handled here.
    if let Some(to) = cmd.strip_prefix("cd").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
        if !to.contains(['&', ';', '|']) {
            let to = to.trim().trim_matches(['"', '\'']);
            let home = || crate::config::home().ok_or_else(|| anyhow!("no home folder"));
            let dir = if to.is_empty() || to == "~" { home()? } else { resolve(&cwd, to) };
            if !dir.is_dir() {
                return fail(msg!("Klasör yok: {to}", "No such folder: {to}"));
            }
            return Ok(Json(json!({"cwd": dir})));
        }
    }
    if app.terminals.lock().unwrap().contains_key(&id) {
        return fail(msg!("Önceki komut hâlâ çalışıyor", "The previous command is still running"));
    }
    let mut p = Proc::spawn(shell::build(&app, &ws, &cwd, &cmd, Access::Full))?;
    app.terminals.lock().unwrap().insert(id.clone(), p.pid);
    tokio::spawn(async move {
        let mut on = |s: String| app.emit(json!({"t": "term", "sid": id, "chunk": s}));
        let never = CancellationToken::new();
        let end = p.wait(Duration::from_secs(24 * 3600), &never, &mut on).await;
        app.terminals.lock().unwrap().remove(&id);
        let code = match end {
            Ok(End::Exit(c)) => c,
            _ => None,
        };
        app.emit(json!({"t": "term", "sid": id, "end": true, "code": code}));
    });
    Ok(Json(json!({"cwd": cwd, "running": true})))
}

async fn stop_terminal(State(app): S, Path(id): Path<String>) -> R {
    if let Some(pid) = app.terminals.lock().unwrap().get(&id) {
        shell::kill_tree(*pid);
    }
    ok()
}

// ---------- choosing a folder ----------

async fn browse(Query(q): Params) -> R {
    let asked = q.get("path").filter(|p| !p.is_empty()).map(PathBuf::from);
    let Ok(p) = canon(&asked.or_else(crate::config::home).unwrap_or_default()) else {
        return fail(msg!("Klasör bulunamadı", "Folder not found"));
    };
    let mut dirs: Vec<String> = std::fs::read_dir(&p)?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    dirs.sort_by_key(|n| n.to_lowercase());
    let drives: Vec<String> = match cfg!(windows) {
        true => (b'A'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .filter(|d| std::path::Path::new(d).exists())
            .collect(),
        false => vec![],
    };
    Ok(Json(json!({
        "path": p, "parent": p.parent(), "dirs": dirs, "drives": drives,
        "sep": std::path::MAIN_SEPARATOR_STR, "branch": git::branch_name(&p),
    })))
}

#[derive(Deserialize)]
struct MakeFolder {
    parent: String,
    name: String,
}

async fn make_folder(Json(b): Json<MakeFolder>) -> R {
    let n = b.name.trim();
    if n.is_empty() || n.starts_with('.') || n.contains(['/', '\\', ':']) {
        return fail(msg!("Klasör adı geçersiz", "Invalid folder name"));
    }
    let p = canon(b.parent.as_ref())?.join(n);
    std::fs::create_dir(&p)?;
    Ok(Json(json!({"path": p})))
}
