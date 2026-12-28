//! What a task has to look at: the live preview, and processes that keep running.
use super::{fail, ok, Fail, R, S};
use crate::preview::{local, page, Source};
use crate::shell::{self, Access, Proc};
use crate::{background, detect, msg, tools, App};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/sessions/:id/preview", get(offers).post(open))
        .route("/sessions/:id/preview/wait", get(wait))
        .route("/sessions/:id/run", post(run))
        .route("/sessions/:id/process/:pid", get(output))
        .route("/sessions/:id/kill", post(kill))
}

/// Pages in the folder, and commands that start the project.
async fn offers(State(app): S, Path(id): Path<String>) -> R {
    let ws = app.session(&id)?.folder();
    let found = tokio::task::spawn_blocking(move || (detect::pages(&ws), detect::starts(&ws)));
    let (pages, starts) = found.await?;
    Ok(Json(json!({"pages": pages, "starts": starts})))
}

#[derive(Deserialize)]
struct Open {
    /// A file of the folder, an address on this computer, or just a port.
    what: String,
}

/// Turns what the user typed into an address on this computer. Nothing if it names a file.
fn address(what: &str) -> Option<String> {
    let port = what.strip_prefix(':').unwrap_or(what);
    if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("http://localhost:{port}/"));
    }
    let host = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"]
        .iter()
        .any(|h| what.strip_prefix(h).is_some_and(|r| r.is_empty() || r.starts_with([':', '/'])));
    match what.contains("://") {
        true => Some(what.into()),
        false => host.then(|| format!("http://{what}")),
    }
}

/// Makes something visible and returns the address for the frame.
async fn open(State(app): S, Path(id): Path<String>, Json(b): Json<Open>) -> R {
    let ws = app.session(&id)?.folder();
    let what = b.what.trim();
    if let Some(url) = address(what) {
        let Ok(uri) = url.split('#').next().unwrap_or("").parse::<Uri>() else {
            return fail(msg!("Adres geçersiz: {what}", "Invalid address: {what}"));
        };
        let origin = app.previews.open(Source::Server(local(&app, &uri)?));
        let path = uri.path_and_query().map_or("/", |p| p.as_str());
        let after = url.split_once('#').map(|(_, a)| format!("#{a}")).unwrap_or_default();
        return Ok(Json(json!({"origin": origin, "path": format!("{path}{after}"), "server": true})));
    }
    let what = what.trim_start_matches(['/', '\\']);
    let (_, file) = tools::browser_url(&ws, what).unwrap_or_default();
    let extra = what.find(['?', '#']).filter(|_| !ws.join(what).is_file()).map_or("", |i| &what[i..]);
    let file = file.or_else(|| Some(ws.join(what).join("index.html")).filter(|p| p.is_file()));
    let shown = file.and_then(|f| page(&app, &ws, &f, extra));
    let Some(url) = shown else {
        let what = if what.is_empty() { "index.html" } else { what };
        return fail(msg!(
            "Bu klasörde böyle bir sayfa yok: {what}",
            "There is no such page in this folder: {what}"
        ));
    };
    let start = url.find('/').and_then(|i| url[i + 2..].find('/').map(|j| i + 2 + j)).unwrap_or(url.len());
    Ok(Json(json!({"origin": url[..start], "path": url[start..], "server": false})))
}

/// Answers when a file has changed that the page uses, or after a while without a change.
async fn wait(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let site = app.previews.site(q.get("origin").map_or("", String::as_str));
    let Some((_, site)) = site else { return Err(Fail(StatusCode::NOT_FOUND, String::new())) };
    Ok(Json(json!({"changed": site.change().await})))
}

// ---------- processes ----------

#[derive(Deserialize)]
struct Run {
    cmd: String,
}

/// Starts a command that keeps running, for the user and with their own rights.
async fn run(State(app): S, Path(id): Path<String>, Json(b): Json<Run>) -> R {
    let s = app.session(&id)?;
    let ws: PathBuf = s.folder();
    let cmd = b.cmd.trim();
    let running = {
        let all = app.background.lock().unwrap();
        all.iter().find(|(_, p)| p.task == id && p.cmd == cmd && p.ended.is_none()).map(|(pid, _)| *pid)
    };
    if let Some(pid) = running {
        return Ok(Json(json!({"pid": pid})));
    }
    let mut c = shell::build(&app, &ws, &ws, cmd, Access::Full);
    // The page opens here, not in a new window of the browser.
    c.env("BROWSER", "none");
    let p = Proc::spawn(c)?;
    let pid = p.pid;
    background::keep(&app, &s, cmd, p, String::new(), background::By::User);
    Ok(Json(json!({"pid": pid})))
}

async fn output(State(app): S, Path((id, pid)): Path<(String, u32)>) -> R {
    let all = app.background.lock().unwrap();
    let Some(p) = all.get(&pid).filter(|p| p.task == id) else {
        return fail(msg!("Bu işlem artık yok", "This process is gone"));
    };
    Ok(Json(
        json!({"cmd": p.cmd, "out": p.out, "url": p.url, "ended": p.ended.is_some(), "code": p.ended.flatten()}),
    ))
}

#[derive(Deserialize)]
struct Kill {
    pid: u32,
}

async fn kill(State(app): S, Path(id): Path<String>, Json(b): Json<Kill>) -> R {
    match app.background.lock().unwrap().get_mut(&b.pid) {
        // Only processes this task started can be stopped.
        Some(p) if p.task == id && p.ended.is_none() => p.stopped_by_user = true,
        _ => return fail(msg!("Süreç zaten kapanmış", "The process has already ended")),
    }
    shell::kill_tree(b.pid);
    ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for (typed, want) in [
            ("5173", Some("http://localhost:5173/")),
            (":8000", Some("http://localhost:8000/")),
            ("localhost:3000/a?b#c", Some("http://localhost:3000/a?b#c")),
            ("127.0.0.1:80", Some("http://127.0.0.1:80")),
            ("http://localhost:1/", Some("http://localhost:1/")),
            ("index.html", None),
            ("localhosts.html", None),
            ("404.html", None),
            ("", None),
        ] {
            assert_eq!(address(typed).as_deref(), want, "{typed}");
        }
    }
}
