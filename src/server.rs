//! Local web server. It listens on 127.0.0.1 only, and every API request has to pass [`guard`].
use crate::{api, msg, App};
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{DefaultBodyLimit, Query, Request, State, WebSocketUpgrade};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// Address, content type and bytes of every file of the interface.
macro_rules! files {
    ($($path:literal $kind:literal),* $(,)?) => {
        &[$((concat!("/", $path), $kind, include_bytes!(concat!("../ui/", $path)))),*]
    };
}

const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

const FILES: &[(&str, &str, &[u8])] = files! {
    "icon.svg" "image/svg+xml",
    "icon.png" "image/png",
    "fonts/inter.woff2" "font/woff2",
    "fonts/inter-ext.woff2" "font/woff2",
    "fonts/mono.woff2" "font/woff2",
    "fonts/mono-ext.woff2" "font/woff2",
};

macro_rules! texts {
    ($kind:expr, $dir:literal: $($name:literal)*) => {
        &[$((concat!("/", $dir, "/", $name), $kind, include_bytes!(concat!("../ui/", $dir, "/", $name)))),*]
    };
}

const SCRIPTS: &[(&str, &str, &[u8])] = texts!(JS, "js":
    "api.js" "changes.js" "commands.js" "composer.js" "dialogs.js" "dom.js" "files.js" "follow.js" "git.js"
    "browser.js" "card.js" "connect.js" "home.js" "i18n.js" "main.js" "markdown.js" "palette.js" "phone.js" "panel.js" "pills.js"
    "preview.js" "services.js" "settings.js" "share.js" "shell.js" "sidebar.js" "state.js" "stream.js" "terminal.js" "thread.js" "look.js" "pet.js" "update.js" "usage.js"
);
const STYLES: &[(&str, &str, &[u8])] =
    texts!(CSS, "css": "base.css" "layout.css" "home.css" "thread.css" "panel.css" "sheets.css" "motion.css");

/// Model output is shown in the page, so scripts and requests to anywhere else are switched off. Only
/// the live preview, which has an origin of its own, may appear in a frame.
fn policy(app: &App) -> HeaderValue {
    let p = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         font-src 'self'; media-src 'self'; connect-src 'self'; frame-src http://*.localhost:{}; frame-ancestors 'none'; \
         base-uri 'none'; form-action 'none'",
        app.previews.port()
    );
    HeaderValue::from_str(&p).expect("plain text")
}

pub fn router(app: Arc<App>) -> Router {
    let api = api::router()
        .route("/ws", get(events))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(DefaultBodyLimit::max(40 << 20));
    let page = || async { file("text/html; charset=utf-8", include_bytes!("../ui/index.html")) };
    let mut r = Router::new().route("/", get(page)).nest("/api", api);
    r = r.route("/custom.css", get(look_css)).route("/custom.js", get(look_js));
    for (path, kind, bytes) in [FILES, SCRIPTS, STYLES].concat() {
        r = r.route(path, get(move || async move { file(kind, bytes) }));
    }
    r.layer(middleware::map_response_with_state(policy(&app), secure)).with_state(app)
}

/// The user's own style sheet and script. They are outside the settings folder, so that the agent can
/// write them.
pub fn look_file(name: &str) -> Option<std::path::PathBuf> {
    crate::config::home().map(|h| h.join("RCode-tema").join(name))
}

pub fn look_text(name: &str) -> String {
    look_file(name).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default()
}

pub fn checksum(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn own(kind: &'static str, text: String) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-store")], text).into_response()
}

async fn look_css() -> Response {
    own("text/css", look_text("custom.css"))
}

/// Only the script the user has seen and allowed is ever handed out.
async fn look_js(State(app): State<Arc<App>>) -> Response {
    let js = look_text("custom.js");
    let allowed = app.cfg.read().unwrap().look_script == checksum(js.as_bytes());
    own("text/javascript", if allowed { js } else { String::new() })
}

fn file(kind: &'static str, bytes: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-cache")], bytes).into_response()
}

async fn secure(State(policy): State<HeaderValue>, mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, policy);
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    r
}

/// Keeps other programs' web pages out: the secret must match, and Host and Origin must be ours.
/// The Host check stops DNS rebinding; the Origin check stops requests from other sites.
async fn guard(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    rq: Request,
    next: Next,
) -> Response {
    let hosts = [format!("127.0.0.1:{}", app.port), format!("localhost:{}", app.port)];
    let get = |k: header::HeaderName| h.get(k).and_then(|v| v.to_str().ok());
    let host_ok = get(header::HOST).is_some_and(|v| hosts.iter().any(|x| x == v));
    let origin_ok = get(header::ORIGIN).is_none_or(|o| hosts.iter().any(|x| o == format!("http://{x}")));
    // Images and the event stream cannot send headers; they use the address instead.
    let sent = get(header::AUTHORIZATION).and_then(|v| v.strip_prefix("Bearer "));
    let sent = sent.or(q.get("token").map(String::as_str)).unwrap_or("");
    if host_ok && origin_ok && same(sent, &app.token) {
        return next.run(rq).await;
    }
    let text = msg!("Oturum geçersiz. RCode'u yeniden aç.", "The session is not valid. Open RCode again.");
    api::Fail(StatusCode::UNAUTHORIZED, text).into_response()
}

/// Comparison that takes the same time wherever the texts differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

async fn events(State(app): State<Arc<App>>, up: WebSocketUpgrade) -> Response {
    up.on_upgrade(move |socket| async move {
        app.clients.fetch_add(1, Ordering::Relaxed);
        pump(&app, socket).await;
        app.clients.fetch_sub(1, Ordering::Relaxed);
    })
}

/// Passes events on until the window closes.
async fn pump(app: &App, mut socket: WebSocket) {
    use tokio::sync::broadcast::error::RecvError;
    let mut rx = app.tx.subscribe();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    loop {
        let m = tokio::select! {
            r = rx.recv() => match r {
                Ok(t) => Message::Text(t.to_string()),
                // The window fell behind and missed events; it loads everything again.
                Err(RecvError::Lagged(_)) => Message::Text(r#"{"t":"resync"}"#.into()),
                Err(RecvError::Closed) => return,
            },
            i = socket.recv() => match i {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => continue,
            },
            _ = ping.tick() => Message::Ping(vec![]),
        };
        if socket.send(m).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handler that is set as a property swallows the key press when it returns false, and
    /// `field.onkeydown = e => e.key === 'Enter' && go()` does so for every key but Enter.
    /// `onEnter` and `addEventListener` do not have this problem.
    #[test]
    fn no_handler_swallows_keys() {
        let risky = regex::Regex::new(r"\.on[a-z]+ = (\w+|\([^)]*\)) => [^{].*(&&|\|\|)").unwrap();
        assert!(risky.is_match("key.onkeydown = e => e.key === 'Enter' && connect();"));
        for (name, _, bytes) in SCRIPTS {
            for (i, l) in std::str::from_utf8(bytes).unwrap().lines().enumerate() {
                assert!(!risky.is_match(l), "{name}:{}: {}", i + 1, l.trim());
            }
        }
    }
}
