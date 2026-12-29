//! Following and steering tasks from a phone in the same network.
//!
//! Off until the user switches it on, and off again at the next start. It has its own small server,
//! secret and page, and can do only this: list tasks, read one, send a message, answer a question and
//! stop. Settings, files and the terminal are not reachable. The connection is not encrypted, so the
//! window says to use it in a network of one's own only.
use crate::session::Decision;
use crate::{agent, msg, App};
use anyhow::{anyhow, Context, Result};
use axum::extract::{Path, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

pub struct Phone {
    token: String,
    url: String,
    stop: CancellationToken,
}

/// The address of this computer in the local network. Nothing is sent to find it out.
fn local_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() => Some(a),
        _ => None,
    }
}

pub fn status(app: &App) -> Value {
    match &*app.phone.lock().unwrap() {
        Some(p) => json!({"url": p.url, "qr": qr(&p.url)}),
        None => json!({"url": null}),
    }
}

pub fn stop(app: &App) {
    if let Some(p) = app.phone.lock().unwrap().take() {
        p.stop.cancel();
    }
}

pub async fn start(app: &Arc<App>) -> Result<()> {
    if app.phone.lock().unwrap().is_some() {
        return Ok(());
    }
    let address = local_address().context(msg!(
        "Bu bilgisayar bir ağa bağlı görünmüyor",
        "This computer does not seem to be in a network"
    ))?;
    let listener = match TcpListener::bind((address, 4518)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind((address, 0)).await?,
    };
    let token = uuid::Uuid::new_v4().simple().to_string();
    // After the #, so that the secret is in no request line and no log.
    let url = format!("http://{}/#{token}", listener.local_addr()?);
    let stop = CancellationToken::new();
    let done = stop.clone();
    let router = router(app.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).with_graceful_shutdown(done.cancelled_owned()).await;
    });
    *app.phone.lock().unwrap() = Some(Phone { token, url, stop });
    Ok(())
}

fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/tasks", get(tasks))
        .route("/tasks/:id", get(task))
        .route("/tasks/:id/send", post(send))
        .route("/tasks/:id/stop", post(halt))
        .route("/tasks/:id/answer", post(answer))
        .layer(middleware::from_fn_with_state(app.clone(), guard));
    let file = |kind: &'static str, text: &'static str| {
        get(move || async move {
            let headers = [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, "no-store"),
                (header::CONTENT_SECURITY_POLICY, "default-src 'self'; frame-ancestors 'none'"),
                (header::REFERRER_POLICY, "no-referrer"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ];
            (headers, text)
        })
    };
    Router::new()
        .route("/", file("text/html; charset=utf-8", include_str!("../ui/phone/index.html")))
        .route("/phone.js", file("text/javascript", include_str!("../ui/phone/phone.js")))
        .route("/phone.css", file("text/css", include_str!("../ui/phone/phone.css")))
        .nest("/api", api)
        .with_state(app)
}

async fn guard(State(app): State<Arc<App>>, rq: Request, next: Next) -> Response {
    let sent = rq.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let sent = sent.and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    let right = app.phone.lock().unwrap().as_ref().is_some_and(|p| {
        p.token.len() == sent.len() && p.token.bytes().zip(sent.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
    });
    match right {
        true => next.run(rq).await,
        false => StatusCode::UNAUTHORIZED.into_response(),
    }
}

struct Fail(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Fail {
    fn from(e: E) -> Self {
        Fail(e.into())
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        (StatusCode::BAD_REQUEST, Json(json!({"error": format!("{:#}", self.0)}))).into_response()
    }
}

type Shared = State<Arc<App>>;
type Answer = std::result::Result<Json<Value>, Fail>;

async fn tasks(State(app): Shared) -> Answer {
    let mut all: Vec<Value> = app.sessions.read().unwrap().values().map(|s| s.meta()).collect();
    all.retain(|t| t["title"] != "" || t["running"] == true);
    all.sort_by_key(|t| std::cmp::Reverse(t["updated"].as_u64()));
    all.truncate(30);
    Ok(Json(all.into()))
}

/// The last messages as text, and what waits for an answer.
async fn task(State(app): Shared, Path(id): Path<String>) -> Answer {
    let s = app.session(&id)?;
    let full = s.full();
    let messages = full["messages"].as_array().cloned().unwrap_or_default();
    let shown: Vec<Value> = messages
        .iter()
        .rev()
        .filter_map(|m| {
            let (who, text) = match m["role"].as_str()? {
                "user" if m["auto"] != true => ("me", m["text"].as_str()?),
                "assistant" => ("agent", m["text"].as_str()?),
                "tool" => ("step", m["name"].as_str()?),
                _ => return None,
            };
            (!text.is_empty()).then(|| json!({"who": who, "text": crate::tools::clip(text, 4000)}))
        })
        .take(40)
        .collect();
    let shown: Vec<Value> = shown.into_iter().rev().collect();
    Ok(Json(
        json!({"title": full["title"], "running": full["running"], "messages": shown, "waiting": full["approvals"]}),
    ))
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

async fn send(State(app): Shared, Path(id): Path<String>, Json(b): Json<Text>) -> Answer {
    if b.text.trim().is_empty() {
        return Err(Fail(anyhow!(msg!("Mesaj boş", "The message is empty"))));
    }
    agent::send(&app, &app.session(&id)?, &b.text, vec![], vec![]).await?;
    Ok(Json(json!({})))
}

async fn halt(State(app): Shared, Path(id): Path<String>) -> Answer {
    if let Some(c) = &*app.session(&id)?.running.lock().unwrap() {
        c.cancel();
    }
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Choice {
    id: String,
    /// Only this once: rules that last are set at the computer.
    allow: bool,
    #[serde(default)]
    text: String,
}

async fn answer(State(app): Shared, Path(id): Path<String>, Json(b): Json<Choice>) -> Answer {
    let s = app.session(&id)?;
    let Some((card, tx)) = s.approvals.lock().unwrap().remove(&b.id) else {
        return Err(Fail(anyhow!(msg!("Bu onay artık geçerli değil", "This request is no longer open"))));
    };
    let decision = match (card["tool"] == "ask_user", b.allow) {
        (true, true) => Decision::Answer(b.text),
        (false, true) => Decision::Once,
        (_, false) => Decision::Deny(b.text),
    };
    let _ = tx.send(decision);
    Ok(Json(json!({})))
}

/// The address as a square that a camera reads.
fn qr(text: &str) -> String {
    use base64::Engine;
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else { return String::new() };
    let n = code.size();
    let mut dots = String::new();
    for y in 0..n {
        for x in 0..n {
            if code.get_module(x, y) {
                dots += &format!("M{x} {y}h1v1h-1z");
            }
        }
    }
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='-3 -3 {0} {0}' shape-rendering='crispEdges'>\
         <path fill='#fff' d='M-3-3h{0}v{0}h-{0}z'/><path d='{dots}'/></svg>",
        n + 6
    );
    format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[tokio::test]
    async fn only_the_secret_opens_it_and_it_can_do_little() {
        let t = tempfile::tempdir().unwrap();
        let app = Arc::new(App::new(
            t.path().into(),
            Config::default(),
            reqwest::Client::new(),
            "window".into(),
            1,
        ));
        *app.phone.lock().unwrap() =
            Some(Phone { token: "secret".into(), url: String::new(), stop: CancellationToken::new() });
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let r = router(app.clone());
        tokio::spawn(async { axum::serve(l, r).await });
        let http = reqwest::Client::new();
        let code = |path: &str, token: &str| {
            let rq = http.get(format!("{at}{path}")).bearer_auth(token).send();
            async move { rq.await.unwrap().status().as_u16() }
        };
        assert_eq!(code("/", "").await, 200);
        assert_eq!(code("/api/tasks", "secret").await, 200);
        // Neither no secret nor the one of the window.
        assert_eq!(code("/api/tasks", "").await, 401);
        assert_eq!(code("/api/tasks", "window").await, 401);
        // Nothing of the window is served here.
        assert_eq!(code("/api/state", "secret").await, 404);
        stop(&app);
        assert_eq!(code("/api/tasks", "secret").await, 401);
    }

    #[test]
    fn the_square_is_a_picture() {
        assert!(qr("http://192.168.1.2:4518/#abc").starts_with("data:image/svg+xml;base64,"));
    }
}
