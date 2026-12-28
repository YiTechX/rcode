//! Tasks: creating, sending, approving, going back.
use super::{fail, ok, Fail, R, S};
use crate::config::Config;
use crate::policy::{canon, Mode};
use crate::session::{self, now, Data, Decision, Msg, Session};
use crate::tools::{clip, show};
use crate::{agent, git, msg, projects, tools, App};
use anyhow::{bail, Result};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/search", get(search))
        .route("/sessions", post(create))
        .route("/sessions/:id", get(read).patch(change).delete(delete))
        .route("/sessions/:id/send", post(send))
        .route("/sessions/:id/stop", post(stop))
        .route("/sessions/:id/approve", post(approve))
        .route("/sessions/:id/compact", post(compact))
        .route("/sessions/:id/remember", post(remember))
        .route("/sessions/:id/rewind", post(rewind))
        .route("/sessions/:id/merge", post(merge))
        .route("/sessions/:id/context", get(context))
        .route("/sessions/:id/changes", get(changes))
        .route("/sessions/:id/revert", post(revert))
        .route("/sessions/:id/shot", get(shot))
        .route("/sessions/:id/image/:call", get(image))
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn idle(s: &Session) -> Result<()> {
    if s.is_running() {
        bail!(msg!("Önce görevi durdur", "Stop the task first"));
    }
    Ok(())
}

// ---------- the task itself ----------

#[derive(Deserialize)]
struct Create {
    /// Empty for a new project, which then gets a folder named after `name`.
    workspace: String,
    #[serde(default)]
    name: String,
    mode: Option<Mode>,
    provider: Option<String>,
    model: Option<String>,
    /// Work in a separate copy of the repository, on a branch of its own.
    #[serde(default)]
    worktree: bool,
}

/// Folders a task may work in. The one with the API keys must stay out of reach.
fn check_workspace(app: &App, path: &str) -> Result<std::path::PathBuf> {
    let Ok(ws) = canon(path.as_ref()) else { bail!(msg!("Klasör bulunamadı", "Folder not found")) };
    if !ws.is_dir() {
        bail!(msg!("Bu bir klasör değil", "This is not a folder"));
    }
    if ws.parent().is_none() {
        bail!(msg!("Disk kökü çalışma klasörü olamaz", "The root of a disk cannot be a workspace"));
    }
    let home = crate::config::home().as_deref() == Some(ws.as_path());
    if ws.starts_with(&app.dir) || app.dir.starts_with(&ws) && !home {
        bail!(msg!(
            "RCode'un ayar klasörünü içeren bir klasör seçilemez",
            "A folder that contains RCode's own settings cannot be used"
        ));
    }
    Ok(ws)
}

async fn create(State(app): S, Json(b): Json<Create>) -> R {
    let from = if b.workspace.is_empty() {
        let Some(home) = crate::config::home() else {
            return fail(msg!("Önce bir klasör seç", "Choose a folder first"));
        };
        check_workspace(&app, &projects::create(&home, &b.name)?.to_string_lossy())?
    } else {
        check_workspace(&app, &b.workspace)?
    };
    let (ws, origin) = if b.worktree {
        let (folder, _) = git::add_worktree(&from).await?;
        (folder.to_string_lossy().into(), from.to_string_lossy().to_string())
    } else {
        (from.to_string_lossy().to_string(), String::new())
    };
    let d = {
        let mut c = app.cfg.write().unwrap();
        let mut new: Config = c.clone();
        new.remember(&from.to_string_lossy());
        new.save(&app.dir)?;
        *c = new;
        Data {
            id: new_id(),
            workspace: ws,
            origin,
            mode: b.mode.unwrap_or(c.mode),
            provider: b.provider.unwrap_or(c.provider.clone()),
            model: b.model.unwrap_or(c.model.clone()),
            created: now(),
            updated: now(),
            ..Default::default()
        }
    };
    let s = app.insert(Session::new(d));
    Ok(Json(app.view(s.full())))
}

async fn read(State(app): S, Path(id): Path<String>) -> R {
    Ok(Json(app.view(app.session(&id)?.full())))
}

#[derive(Deserialize)]
struct Patch {
    title: Option<String>,
    mode: Option<Mode>,
    provider: Option<String>,
    model: Option<String>,
    pinned: Option<bool>,
}

async fn change(State(app): S, Path(id): Path<String>, Json(b): Json<Patch>) -> R {
    let s = app.session(&id)?;
    {
        let mut d = s.data.lock().unwrap();
        if let Some(t) = b.title.filter(|t| !t.trim().is_empty()) {
            d.title = clip(t.trim(), 80);
        }
        d.mode = b.mode.unwrap_or(d.mode);
        d.pinned = b.pinned.unwrap_or(d.pinned);
        if let Some(p) = b.provider {
            d.provider = p;
        }
        if let Some(m) = b.model {
            d.model = m;
        }
    }
    s.save(&app.dir);
    app.meta(&s);
    ok()
}

async fn delete(State(app): S, Path(id): Path<String>) -> R {
    let s = app.session(&id)?;
    idle(&s)?;
    app.sessions.write().unwrap().remove(&id);
    // The id comes from the list of tasks, so it cannot point anywhere else.
    std::fs::remove_file(app.dir.join("sessions").join(format!("{id}.json")))?;
    app.emit(json!({"t": "gone", "sid": id}));
    ok()
}

async fn search(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let text = q.get("q").cloned().unwrap_or_default();
    if text.trim().chars().count() < 2 {
        return Ok(Json(json!([])));
    }
    let dir = app.dir.clone();
    let hits = tokio::task::spawn_blocking(move || session::search(&dir, text.trim())).await?;
    Ok(Json(json!(hits)))
}

// ---------- running ----------

#[derive(Deserialize)]
struct Send {
    text: String,
    #[serde(default)]
    images: Vec<String>,
    #[serde(default)]
    attachments: Vec<agent::Attachment>,
}

async fn send(State(app): S, Path(id): Path<String>, Json(b): Json<Send>) -> R {
    if b.text.trim().is_empty() && b.images.is_empty() && b.attachments.is_empty() {
        return fail(msg!("Mesaj boş", "The message is empty"));
    }
    if b.images.iter().any(|i| !i.starts_with("data:image/")) {
        return fail(msg!("Yalnızca görüntü eklenebilir", "Only images can be added"));
    }
    agent::send(&app, &app.session(&id)?, &b.text, b.images, b.attachments).await?;
    ok()
}

async fn stop(State(app): S, Path(id): Path<String>) -> R {
    let s = app.session(&id)?;
    if let Some(c) = &*s.running.lock().unwrap() {
        c.cancel();
    }
    ok()
}

#[derive(Deserialize)]
struct Approve {
    id: String,
    decision: String,
    #[serde(default)]
    note: String,
    /// For the decision `project`: the rule to add.
    #[serde(default)]
    rule: String,
}

async fn approve(State(app): S, Path(id): Path<String>, Json(b): Json<Approve>) -> R {
    let s = app.session(&id)?;
    let d = match b.decision.as_str() {
        "once" | "project" => Decision::Once,
        "always" => Decision::Always,
        "deny" => Decision::Deny(b.note),
        "answer" => Decision::Answer(b.note),
        _ => return fail(msg!("Geçersiz karar", "Invalid decision")),
    };
    let Some((_, tx)) = s.approvals.lock().unwrap().remove(&b.id) else {
        return fail(msg!("Bu onay artık geçerli değil", "This request is no longer open"));
    };
    if b.decision == "project" && !b.rule.trim().is_empty() {
        let ws = s.data.lock().unwrap().workspace.clone();
        let mut c = app.cfg.write().unwrap();
        let mut new = c.clone();
        let allow = &mut new.projects.entry(ws).or_default().allow;
        if !allow.contains(&b.rule) {
            allow.push(b.rule);
        }
        new.save(&app.dir)?;
        *c = new;
        app.emit(json!({"t": "config", "config": c.public()}));
    }
    let _ = tx.send(d);
    ok()
}

#[derive(Deserialize)]
struct Text {
    #[serde(default)]
    text: String,
}

async fn compact(State(app): S, Path(id): Path<String>, Json(b): Json<Text>) -> R {
    agent::compact_now(&app, &app.session(&id)?, b.text)?;
    ok()
}

/// Saves a note for the project; the running conversation hears about it with the next message.
async fn remember(State(app): S, Path(id): Path<String>, Json(b): Json<Text>) -> R {
    let s = app.session(&id)?;
    let note = b.text.trim().to_string();
    if note.is_empty() {
        return fail(msg!("Hatırlanacak notu yaz", "Write what to remember"));
    }
    let ws = {
        let d = s.data.lock().unwrap();
        // A separate copy shares the notes of the project it was made from.
        if d.origin.is_empty() {
            d.workspace.clone()
        } else {
            d.origin.clone()
        }
    };
    let mut c = app.cfg.write().unwrap();
    let mut new = c.clone();
    let notes = &mut new.projects.entry(ws).or_default().notes;
    *notes = format!("{}\n- {note}", notes.trim_end()).trim_start().into();
    new.save(&app.dir)?;
    *c = new;
    s.fresh_notes.lock().unwrap().push(note);
    app.emit(json!({"t": "config", "config": c.public()}));
    ok()
}

// ---------- history ----------

#[derive(Deserialize)]
struct Rewind {
    /// Time of the user message to go back to. It is removed as well.
    at: u64,
    files: bool,
    #[serde(default)]
    force: bool,
}

async fn rewind(State(app): S, Path(id): Path<String>, Json(b): Json<Rewind>) -> R {
    let s = app.session(&id)?;
    idle(&s)?;
    let (conflicts, sent) = {
        let mut d = s.data.lock().unwrap();
        let sent = d.messages.iter().find_map(|m| match m {
            Msg::User(u) if u.at == b.at => Some(json!({"text": u.text, "images": u.images})),
            _ => None,
        });
        let c = session::rewind(&mut d, b.at, b.files, b.force)?;
        let c: Vec<String> = c.iter().map(|p| show(d.workspace.as_ref(), p.as_ref())).collect();
        (c, sent)
    };
    if conflicts.is_empty() {
        s.save(&app.dir);
        app.meta(&s);
    }
    Ok(Json(json!({"conflicts": conflicts, "message": sent})))
}

/// Brings the work of a separate copy back into the original folder.
async fn merge(State(app): S, Path(id): Path<String>) -> R {
    let s = app.session(&id)?;
    idle(&s)?;
    let (ws, origin) = {
        let d = s.data.lock().unwrap();
        (d.workspace.clone(), d.origin.clone())
    };
    if origin.is_empty() {
        return fail(msg!(
            "Bu görev ayrı bir kopyada çalışmıyor",
            "This task does not work in a separate copy"
        ));
    }
    let branch = git::merge_worktree(ws.as_ref(), origin.as_ref()).await?;
    {
        let mut d = s.data.lock().unwrap();
        d.workspace = std::mem::take(&mut d.origin);
        // These paths point into the folder that is gone now.
        d.changes.clear();
        d.log.clear();
    }
    s.save(&app.dir);
    app.meta(&s);
    Ok(Json(json!({"branch": branch})))
}

async fn context(State(app): S, Path(id): Path<String>) -> R {
    Ok(Json(agent::context_parts(&app, &*app.session(&id)?)))
}

// ---------- changed files ----------

async fn changes(State(app): S, Path(id): Path<String>) -> R {
    let s = app.session(&id)?;
    let (ws, list) = {
        let d = s.data.lock().unwrap();
        (d.workspace.clone(), d.changes.clone())
    };
    let one = |(p, c): (&String, &session::Change)| {
        let cur = std::fs::read_to_string(p).ok();
        if cur == c.before {
            return None;
        }
        let (diff, add, del) = tools::diff(c.before.as_deref().unwrap_or(""), cur.as_deref().unwrap_or(""));
        Some(json!({
            "path": p, "name": show(ws.as_ref(), p.as_ref()), "diff": diff, "add": add, "del": del,
            "created": c.before.is_none(), "deleted": cur.is_none(),
        }))
    };
    Ok(Json(list.iter().filter_map(one).collect()))
}

#[derive(Deserialize)]
struct Revert {
    path: String,
    #[serde(default)]
    force: bool,
}

async fn revert(State(app): S, Path(id): Path<String>, Json(b): Json<Revert>) -> R {
    let s = app.session(&id)?;
    idle(&s)?;
    let Some(c) = s.data.lock().unwrap().changes.get(&b.path).cloned() else {
        return fail(msg!("Değişiklik bulunamadı", "Change not found"));
    };
    let cur = std::fs::read_to_string(&b.path).ok();
    if !b.force && cur.as_deref() != Some(c.after.as_str()) {
        let text = msg!(
            "Dosya RCode'dan sonra da değişmiş. Geri alırsan o değişiklikler de kaybolur.",
            "The file was changed again after RCode. Undoing it loses those changes too."
        );
        return Err(Fail(StatusCode::CONFLICT, text));
    }
    session::restore(b.path.as_ref(), c.before.as_deref())?;
    s.data.lock().unwrap().changes.remove(&b.path);
    s.save(&app.dir);
    app.meta(&s);
    ok()
}

// ---------- pictures ----------

/// Turns a stored `data:` address back into an image.
fn picture(url: Option<&str>) -> Response {
    use base64::Engine;
    let parts = url.and_then(|u| u.strip_prefix("data:")?.split_once(";base64,"));
    let decoded =
        parts.and_then(|(k, d)| Some((k, base64::engine::general_purpose::STANDARD.decode(d).ok()?)));
    match decoded {
        Some((kind, bytes)) if kind.starts_with("image/") && kind != "image/svg+xml" => {
            let h = [(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=3600")];
            (h, bytes).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn shot(State(app): S, Path(id): Path<String>) -> Result<Response, Fail> {
    let s = app.session(&id)?;
    let shot = s.shot.lock().unwrap();
    Ok(picture(shot.as_ref().and_then(|v: &Value| v["image"].as_str())))
}

async fn image(State(app): S, Path((id, call)): Path<(String, String)>) -> Result<Response, Fail> {
    let s = app.session(&id)?;
    let d = s.data.lock().unwrap();
    let find = |m: &Msg| match m {
        Msg::Tool(t) if t.call == call => t.image.clone(),
        _ => None,
    };
    Ok(picture(d.messages.iter().find_map(find).as_deref()))
}
