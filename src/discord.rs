//! "Playing RCode" in Discord. Talks to the Discord client on this computer over its local pipe; no SDK
//! and no network. Off unless the user enters the number of a Discord application. It shows what RCode is doing, the model,
//! the progress and how many files changed: no names of projects or files, and no text of a task.
use crate::session::Msg;
use crate::tools::clip;
use crate::App;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const EVERY: Duration = Duration::from_secs(15);
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;

trait Pipe: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Pipe for T {}

#[cfg(windows)]
async fn connect() -> Option<Box<dyn Pipe>> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let open = |n| ClientOptions::new().open(format!(r"\\.\pipe\discord-ipc-{n}")).ok();
    (0..10).find_map(open).map(|p| Box::new(p) as Box<dyn Pipe>)
}

#[cfg(unix)]
async fn connect() -> Option<Box<dyn Pipe>> {
    let folder = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().find_map(std::env::var_os);
    let folder = std::path::PathBuf::from(folder.unwrap_or_else(|| "/tmp".into()));
    for n in 0..10 {
        if let Ok(s) = tokio::net::UnixStream::connect(folder.join(format!("discord-ipc-{n}"))).await {
            return Some(Box::new(s));
        }
    }
    None
}

/// Sends one message and waits for the answer to it.
async fn ask(pipe: &mut dyn Pipe, kind: u32, body: Value) -> Result<()> {
    let body = body.to_string();
    let mut frame = [kind.to_le_bytes(), (body.len() as u32).to_le_bytes()].concat();
    frame.extend_from_slice(body.as_bytes());
    pipe.write_all(&frame).await?;
    let (kind, length) = (pipe.read_u32_le().await?, pipe.read_u32_le().await?);
    if length > 1 << 20 {
        bail!("Too long");
    }
    let mut answer = vec![0; length as usize];
    pipe.read_exact(&mut answer).await?;
    let answer: Value = serde_json::from_slice(&answer)?;
    if kind != FRAME || answer["evt"] == "ERROR" {
        bail!("Discord refused: {answer}");
    }
    Ok(())
}

const REPO: &str = "https://github.com/YiTechX/rcode";
const LOGO: &str = "https://raw.githubusercontent.com/YiTechX/rcode/main/ui/icon.png";

/// What the agent is busy with, going by its newest tool call.
fn doing(tool: &str) -> String {
    match tool {
        "write_file" | "edit_file" => crate::msg!("Kod yazıyor", "Writing code"),
        "run_command" => crate::msg!("Komut çalıştırıyor", "Running a command"),
        "read_file" | "list_dir" | "search" | "explore" => crate::msg!("Kodu inceliyor", "Reading code"),
        "web_fetch" | "web_search" => crate::msg!("Araştırma yapıyor", "Looking things up"),
        "work" => crate::msg!("İşçi ajanlarla çalışıyor", "Working with helpers"),
        n if n.starts_with("browser_") => crate::msg!("Tarayıcıda geziyor", "Using the browser"),
        _ => crate::msg!("Düşünüyor", "Thinking"),
    }
}

/// The two lines on the profile.
fn lines(app: &App) -> (String, String) {
    let show = app.cfg.read().unwrap().discord_show.clone();
    let on = |what: &str| show.iter().any(|s| s == what);
    let sessions = app.sessions.read().unwrap();
    let mut running: Vec<_> = sessions.values().filter(|s| s.is_running()).collect();
    running.sort_by_key(|s| std::cmp::Reverse(s.data.lock().unwrap().updated));
    let Some(s) = running.first() else {
        return (
            crate::msg!("Yeni bir görev bekliyor", "Waiting for a task"),
            crate::msg!("Rust ile yazılmış kodlama ajanı", "A coding agent written in Rust"),
        );
    };
    let waiting = !s.approvals.lock().unwrap().is_empty();
    let d = s.data.lock().unwrap();
    let newest = d.messages.iter().rev().find_map(|m| match m {
        Msg::Assistant(a) => Some(a.calls.last().map_or("", |c| c.name.as_str())),
        _ => None,
    });
    let what = match waiting {
        _ if !on("doing") => crate::msg!("RCode ile çalışıyor", "Working with RCode"),
        true => crate::msg!("Onay bekliyor", "Waiting for approval"),
        false => doing(newest.unwrap_or("")),
    };
    let mut facts = vec![];
    if on("project") {
        let folder = if d.origin.is_empty() { &d.workspace } else { &d.origin };
        facts.extend(std::path::Path::new(folder).file_name().map(|n| n.to_string_lossy().into_owned()));
    }
    if on("model") {
        facts.push(d.model.clone());
    }
    if on("plan") && !d.plan.is_empty() {
        let done = d.plan.iter().filter(|p| p.state == "done").count();
        facts.push(format!("{} {done}/{}", crate::msg!("plan", "plan"), d.plan.len()));
    }
    if on("files") && !d.changes.is_empty() {
        let n = d.changes.len();
        facts.push(crate::msg!("{n} dosya değişti", "{n} files changed"));
    }
    if on("tasks") && running.len() > 1 {
        let n = running.len();
        facts.push(crate::msg!("{n} görev", "{n} tasks"));
    }
    facts.retain(|f| !f.is_empty());
    (what, clip(&facts.join(" · "), 120))
}

fn activity((details, state): &(String, String), since: u64, show: &[String]) -> Value {
    let mut v = json!({
        "cmd": "SET_ACTIVITY",
        "nonce": uuid::Uuid::new_v4().to_string(),
        "args": {"pid": std::process::id(), "activity": {
            "details": details,
            "state": state,
            "timestamps": {"start": since},
            "assets": {"large_image": LOGO, "large_text": concat!("RCode ", env!("CARGO_PKG_VERSION"))},
            "buttons": [
                {"label": crate::msg!("RCode'u indir", "Get RCode"), "url": format!("{REPO}/releases/latest")},
                {"label": "GitHub", "url": REPO},
            ],
        }},
    });
    let a = v["args"]["activity"].as_object_mut().unwrap();
    for (name, key) in [("time", "timestamps"), ("logo", "assets"), ("buttons", "buttons")] {
        if !show.iter().any(|s| s == name) {
            a.remove(key);
        }
    }
    // Discord refuses an empty line.
    if state.is_empty() {
        a.remove("state");
    }
    v
}

/// The open connection, the application it is for, and what it shows now.
struct Open {
    id: String,
    pipe: Box<dyn Pipe>,
    shown: Value,
}

pub async fn watch(app: Arc<App>) {
    let since = crate::session::now();
    let mut open: Option<Open> = None;
    loop {
        let (id, show) = {
            let c = app.cfg.read().unwrap();
            (c.discord_app.trim().to_string(), c.discord_show.clone())
        };
        // Closing the pipe takes the status away.
        if open.as_ref().is_some_and(|o| o.id != id) {
            open = None;
        }
        if open.is_none() && !id.is_empty() {
            if let Some(mut pipe) = connect().await {
                let hello = json!({"v": 1, "client_id": id});
                let greeted = tokio::time::timeout(EVERY, ask(&mut *pipe, HANDSHAKE, hello)).await;
                if matches!(greeted, Ok(Ok(()))) {
                    open = Some(Open { id, pipe, shown: Value::Null });
                }
            }
        }
        if let Some(o) = &mut open {
            let mut next = activity(&lines(&app), since, &show);
            let now = next["args"]["activity"].clone();
            if o.shown != now {
                next["nonce"] = json!(uuid::Uuid::new_v4().to_string());
                match tokio::time::timeout(EVERY, ask(&mut *o.pipe, FRAME, next)).await {
                    Ok(Ok(())) => o.shown = now,
                    _ => open = None,
                }
            }
        }
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn speaks_the_frames_discord_expects() {
        let (mut ours, mut theirs) = tokio::io::duplex(4096);
        let discord = tokio::spawn(async move {
            let (kind, length) = (theirs.read_u32_le().await.unwrap(), theirs.read_u32_le().await.unwrap());
            let mut body = vec![0; length as usize];
            theirs.read_exact(&mut body).await.unwrap();
            let answer = b"{\"evt\":null}";
            theirs.write_u32_le(FRAME).await.unwrap();
            theirs.write_u32_le(answer.len() as u32).await.unwrap();
            theirs.write_all(answer).await.unwrap();
            (kind, serde_json::from_slice::<Value>(&body).unwrap())
        });
        ask(&mut ours, FRAME, activity(&("a".into(), "b".into()), 5, &["time".into()])).await.unwrap();
        let (kind, sent) = discord.await.unwrap();
        assert_eq!(kind, FRAME);
        assert_eq!(sent["args"]["activity"]["timestamps"]["start"], 5);
    }
}
