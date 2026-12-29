//! Settings: providers, MCP servers, project rules, skills and usage.
use super::{fail, ok, R, S};
use crate::config::{Config, McpServer, Project, Provider};
use crate::policy::canon;
use crate::{
    browser, commands, git, lang, llm, mcp, msg, phone, server, shell, skills, update, usage, window, App,
};
use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/state", get(state))
        .route("/config", post(set_config))
        .route("/open", post(open_link))
        .route("/providers", post(save_provider))
        .route("/providers/found", get(found_providers))
        .route("/providers/test", post(test_provider))
        .route("/providers/try", post(try_provider))
        .route("/providers/:id", delete(delete_provider))
        .route("/mcp", post(save_mcp))
        .route("/mcp/remove", post(delete_mcp))
        .route("/project", post(save_project))
        .route("/commands", get(list_commands))
        .route("/skills", get(list_skills).post(save_skill))
        .route("/skills/offered", post(offered_skills))
        .route("/skills/install", post(install_skill))
        .route("/skills/:name", get(show_skill).delete(delete_skill))
        .route("/usage", get(show_usage))
        .route("/update", get(update_status).post(update_now))
        .route("/look", get(look))
        .route("/look/allow", post(allow_look))
        .route("/look/reset", post(reset_look))
        .route("/phone", get(phone_status).post(phone_switch))
}

/// Changes the settings and saves them. If saving fails nothing changes.
fn update<T>(app: &App, change: impl FnOnce(&mut Config) -> Result<T>) -> Result<(T, Value)> {
    let mut cfg = app.cfg.write().unwrap();
    let mut new = cfg.clone();
    let r = change(&mut new)?;
    new.save(&app.dir)?;
    *cfg = new;
    Ok((r, cfg.public()))
}

/// Everything the interface needs at the start.
async fn state(State(app): S, h: HeaderMap) -> R {
    let cfg = app.cfg.read().unwrap().clone();
    let browser_lang = h.get("accept-language").and_then(|v| v.to_str().ok()).unwrap_or("");
    lang::set(if cfg.lang.is_empty() { browser_lang } else { &cfg.lang });
    let mut tasks: Vec<Value> = app.sessions.read().unwrap().values().map(|s| app.view(s.meta())).collect();
    tasks.sort_by_key(|v| std::cmp::Reverse(v["updated"].as_u64()));
    let folders: Vec<Value> = cfg
        .workspaces
        .iter()
        .filter(|w| std::path::Path::new(w).is_dir())
        .map(|w| json!({"path": w, "branch": git::branch_name(w.as_ref())}))
        .collect();
    Ok(Json(json!({
        "config": cfg.public(),
        "sessions": tasks,
        "folders": folders,
        "lang": lang::pick("tr", "en"),
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "sandbox": shell::sandbox_available(),
        "browser": browser::find(&cfg.browser_path).map(|p| p.display().to_string()),
        "editor": window::editor().map(|e| e.name),
        "dir": app.dir,
        "home": crate::config::home(),
    })))
}

async fn set_config(State(app): S, Json(patch): Json<Value>) -> R {
    // These have their own checks and are changed through their own requests.
    const NOT_HERE: &[&str] = &["providers", "mcp", "workspaces", "projects"];
    let (_, public) = update(&app, |c| {
        let mut v = serde_json::to_value(&*c)?;
        for (k, x) in patch.as_object().into_iter().flatten().filter(|(k, _)| !NOT_HERE.contains(&k.as_str()))
        {
            v[k] = x.clone();
        }
        *c = serde_json::from_value(v)?;
        c.max_steps = c.max_steps.clamp(1, 1000);
        c.max_cost = c.max_cost.max(0.0);
        c.command_timeout = c.command_timeout.clamp(1, 3600);
        c.max_tokens = c.max_tokens.clamp(500, 1_000_000);
        Ok(())
    })?;
    if let Some(l) = public["lang"].as_str().filter(|l| !l.is_empty()) {
        lang::set(l);
    }
    Ok(Json(public))
}

#[derive(Deserialize)]
struct Link {
    url: String,
}

/// Opens a page in the user's own browser, where they are signed in. The window of RCode has a
/// profile of its own.
async fn open_link(Json(b): Json<Link>) -> R {
    match reqwest::Url::parse(&b.url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => window::link(u.as_str())?,
        _ => return fail(msg!("Bu adres açılamıyor", "This address cannot be opened")),
    }
    ok()
}

// ---------- providers ----------

/// Keys other tools may have left in the environment. Each is only ever sent to its own service.
const KNOWN_KEYS: &[(&str, &str)] = &[
    ("ANTHROPIC_API_KEY", "api.anthropic.com"),
    ("OPENAI_API_KEY", "api.openai.com"),
    ("GEMINI_API_KEY", "generativelanguage.googleapis.com"),
    ("GOOGLE_API_KEY", "generativelanguage.googleapis.com"),
    ("OPENROUTER_API_KEY", "openrouter.ai"),
    ("DEEPSEEK_API_KEY", "api.deepseek.com"),
    ("XAI_API_KEY", "api.x.ai"),
    ("ZAI_API_KEY", "api.z.ai"),
    ("MOONSHOT_API_KEY", "api.moonshot.ai"),
];

/// Fills in a key the interface does not know: that of an environment variable (`env:NAME`), or the
/// saved one if the field is empty. Both only for the server they belong to, so that changing the
/// address cannot send a key to someone else.
fn complete_key(app: &App, p: &mut Provider) {
    if let Some(name) = p.api_key.trim().strip_prefix("env:") {
        let own = KNOWN_KEYS.iter().any(|(n, host)| *n == name && *host == p.host());
        p.api_key = own.then(|| std::env::var(name).ok()).flatten().unwrap_or_default();
        return;
    }
    let origin = |u: &str| reqwest::Url::parse(u).ok().map(|u| u.origin());
    if !p.api_key.trim().is_empty() {
        return;
    }
    if let Some(o) = app.provider(&p.id).filter(|o| origin(&o.base_url) == origin(&p.base_url)) {
        p.api_key = o.api_key;
    }
}

fn is_local(host: &str) -> bool {
    let near = ["127.", "192.168.", "10."].iter().any(|n| host.starts_with(n));
    near || host == "localhost" || host == "[::1]" || host.ends_with(".local")
}

/// Accepts what people copy: without `https://`, or with the path of one request at the end.
fn tidy_address(url: &str) -> String {
    let mut u = url.trim().trim_end_matches('/').to_string();
    for end in ["/chat/completions", "/completions", "/messages", "/responses", "/models"] {
        u = u.strip_suffix(end).unwrap_or(&u).trim_end_matches('/').to_string();
    }
    if !u.is_empty() && !u.contains("://") {
        let host = u.split(['/', ':']).next().unwrap_or("");
        u = format!("{}://{u}", if is_local(host) { "http" } else { "https" });
    }
    u
}

fn check_provider(p: &Provider) -> Result<()> {
    if p.name.trim().is_empty() {
        anyhow::bail!(msg!("Hizmete bir ad ver", "Give the service a name"));
    }
    let Ok(u) = reqwest::Url::parse(p.base_url.trim()) else {
        anyhow::bail!(msg!(
            "Bu adres geçerli değil. Örnek: https://api.example.com/v1",
            "This address is not valid. Example: https://api.example.com/v1"
        ))
    };
    match u.scheme() {
        "https" => Ok(()),
        "http" if is_local(u.host_str().unwrap_or("")) || p.api_key.is_empty() => Ok(()),
        _ => anyhow::bail!(msg!(
            "Anahtar şifresiz bağlantıyla gönderilemez. https ile başlayan bir adres kullan.",
            "The key cannot be sent over an unencrypted connection. Use an address that starts with https."
        )),
    }
}

/// Prepares what the interface sent for a request or for saving.
fn accept_provider(app: &App, p: &mut Provider) -> Result<()> {
    p.base_url = tidy_address(&p.base_url);
    if p.name.trim().is_empty() {
        p.name = p.host();
    }
    complete_key(app, p);
    p.api_key = p.api_key.trim().into();
    check_provider(p)
}

async fn save_provider(State(app): S, Json(mut p): Json<Provider>) -> R {
    accept_provider(&app, &mut p)?;
    if p.id.is_empty() {
        p.id = uuid::Uuid::new_v4().simple().to_string()[..12].into();
    }
    let (id, public) = update(&app, |c| {
        let (id, first) = (p.id.clone(), p.models.first().cloned().unwrap_or_default());
        match c.providers.iter_mut().find(|x| x.id == id) {
            Some(x) => *x = p,
            None => c.providers.push(p),
        }
        if c.provider.is_empty() || c.model.is_empty() {
            (c.provider, c.model) = (id.clone(), first);
        }
        Ok(id)
    })?;
    Ok(Json(json!({"id": id, "config": public})))
}

/// Connects and lists the models. The address in the answer is the one that worked.
async fn test_provider(State(app): S, Json(mut p): Json<Provider>) -> R {
    accept_provider(&app, &mut p)?;
    let first = llm::models(&app.http, &p).await;
    let (models, info) = match first {
        Err(e) if !p.base_url.ends_with("/v1") => {
            // The usual mistake: the address without its last part.
            let long = Provider { base_url: p.url("v1"), ..p.clone() };
            let Ok(found) = llm::models(&app.http, &long).await else { return Err(e.into()) };
            p = long;
            found
        }
        r => r?,
    };
    Ok(Json(json!({"models": models, "info": info, "base_url": p.base_url, "name": p.name})))
}

#[derive(Deserialize)]
struct Try {
    model: String,
    #[serde(flatten)]
    provider: Provider,
}

/// Asks the model for one word, with a tool in reach. A list of models says nothing about credit or
/// about what an account may use; this does.
async fn try_provider(State(app): S, Json(mut b): Json<Try>) -> R {
    accept_provider(&app, &mut b.provider)?;
    let started = std::time::Instant::now();
    llm::knock(&app.http, &b.provider, &b.model).await?;
    Ok(Json(json!({"ms": started.elapsed().as_millis() as u64})))
}

/// Servers that run on this computer, and keys that are in the environment (their last letters only).
async fn found_providers(State(app): S) -> R {
    let ask = |base_url: &'static str| {
        let p = Provider { base_url: base_url.into(), ..Default::default() };
        let http = app.http.clone();
        async move {
            let r = tokio::time::timeout(Duration::from_millis(1200), llm::models(&http, &p)).await;
            Some(json!({"base_url": base_url, "models": r.ok()?.ok()?.0}))
        }
    };
    let (a, b) = tokio::join!(ask("http://127.0.0.1:11434/v1"), ask("http://127.0.0.1:1234/v1"));
    let local: Vec<Value> = [a, b].into_iter().flatten().collect();
    let keys: Vec<Value> = KNOWN_KEYS
        .iter()
        .filter_map(|(name, host)| {
            let key = std::env::var(name).ok().filter(|k| k.len() > 12)?;
            let hint: String = key.chars().skip(key.chars().count() - 4).collect();
            Some(json!({"name": name, "host": host, "hint": hint}))
        })
        .collect();
    Ok(Json(json!({"local": local, "keys": keys})))
}

async fn delete_provider(State(app): S, Path(id): Path<String>) -> R {
    let (_, public) = update(&app, |c| {
        c.providers.retain(|p| p.id != id);
        if c.provider == id {
            let next = c.providers.first().cloned().unwrap_or_default();
            c.model = next.models.first().cloned().unwrap_or_default();
            c.provider = next.id;
        }
        for r in [&mut c.helper, &mut c.fallback] {
            if r.0 == id {
                *r = Default::default();
            }
        }
        Ok(())
    })?;
    Ok(Json(public))
}

// ---------- MCP ----------

#[derive(Deserialize)]
struct SaveMcp {
    /// Name before the change; empty for a new server.
    #[serde(default)]
    old: String,
    #[serde(flatten)]
    server: McpServer,
}

async fn save_mcp(State(app): S, Json(b): Json<SaveMcp>) -> R {
    let mut m = b.server;
    m.name = m.name.trim().into();
    if m.name.is_empty() || m.command.trim().is_empty() {
        return fail(msg!("Ad ve komut gerekli", "A name and a command are needed"));
    }
    let list = app.cfg.read().unwrap().mcp.clone();
    if m.name != b.old && list.iter().any(|x| x.name == m.name) {
        return fail(msg!("Bu adda bir sunucu var", "There is already a server with this name"));
    }
    // An empty value means "keep the saved one", but never for another address.
    if let Some(o) = list.iter().find(|x| x.name == b.old) {
        let same = !mcp::is_remote(&m.command) || o.command == m.command;
        for (k, v) in m.env.iter_mut().filter(|(_, v)| v.is_empty() && same) {
            *v = o.env.get(k).cloned().unwrap_or_default();
        }
    }
    let tools = if m.enabled { mcp::Client::start(&m, &app.http).await?.tools.len() } else { 0 };
    app.mcp.lock().await.remove(&b.old);
    let (_, public) = update(&app, |c| {
        match c.mcp.iter_mut().find(|x| x.name == b.old) {
            Some(x) => *x = m,
            None => c.mcp.push(m),
        }
        Ok(())
    })?;
    Ok(Json(json!({"tools": tools, "config": public})))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn delete_mcp(State(app): S, Json(b): Json<Name>) -> R {
    app.mcp.lock().await.remove(&b.name);
    let (_, public) = update(&app, |c| {
        c.mcp.retain(|m| m.name != b.name);
        Ok(())
    })?;
    Ok(Json(public))
}

// ---------- project ----------

#[derive(Deserialize)]
struct SaveProject {
    workspace: String,
    #[serde(flatten)]
    project: Project,
}

async fn save_project(State(app): S, Json(b): Json<SaveProject>) -> R {
    let ws = canon(b.workspace.as_ref())?.to_string_lossy().to_string();
    let mut p = b.project;
    for list in [&mut p.allow, &mut p.deny] {
        list.retain(|r| !r.trim().is_empty());
    }
    let empty =
        p.notes.trim().is_empty() && p.check.trim().is_empty() && p.allow.is_empty() && p.deny.is_empty();
    let (_, public) = update(&app, |c| {
        if empty {
            c.projects.remove(&ws);
        } else {
            c.projects.insert(ws, p);
        }
        Ok(())
    })?;
    Ok(Json(public))
}

// ---------- commands, skills and usage ----------

type Folder = Query<HashMap<String, String>>;
fn ws(q: &Folder) -> &std::path::Path {
    q.get("ws").map_or("", String::as_str).as_ref()
}

async fn list_commands(State(app): S, q: Folder) -> R {
    Ok(Json(commands::list(&app, ws(&q))))
}

async fn list_skills(State(app): S, q: Folder) -> R {
    Ok(Json(skills::list(&app, ws(&q))))
}

async fn show_skill(State(app): S, Path(name): Path<String>, q: Folder) -> R {
    Ok(Json(skills::show(&app, ws(&q), &name)?))
}

#[derive(Deserialize)]
struct SaveSkill {
    /// Name before the change; empty for a new skill.
    #[serde(default)]
    old: String,
    name: String,
    when: String,
    text: String,
    #[serde(default)]
    manual: bool,
}

async fn save_skill(State(app): S, Json(b): Json<SaveSkill>) -> R {
    skills::save(&app, &b.old, b.name.trim(), &b.when, &b.text, b.manual)?;
    ok()
}

#[derive(Deserialize)]
struct FromGithub {
    link: String,
    #[serde(default)]
    path: String,
}

async fn offered_skills(State(app): S, Json(b): Json<FromGithub>) -> R {
    Ok(Json(skills::offered(&app, &b.link).await?.into()))
}

async fn install_skill(State(app): S, Json(b): Json<FromGithub>) -> R {
    skills::install(&app, &b.link, &b.path).await?;
    ok()
}

async fn delete_skill(State(app): S, Path(name): Path<String>) -> R {
    skills::delete(&app, &name)?;
    ok()
}

async fn update_status(State(app): S) -> R {
    Ok(Json(update::status(&app)))
}

#[derive(Deserialize)]
struct UpdateNow {
    #[serde(default)]
    install: bool,
}

async fn update_now(State(app): S, Json(b): Json<UpdateNow>) -> R {
    update::check(&app, b.install).await?;
    Ok(Json(update::status(&app)))
}

async fn phone_status(State(app): S) -> R {
    Ok(Json(phone::status(&app)))
}

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

async fn phone_switch(State(app): S, Json(b): Json<Switch>) -> R {
    match b.on {
        true => phone::start(&app).await?,
        false => phone::stop(&app),
    }
    Ok(Json(phone::status(&app)))
}

async fn look(State(app): S) -> R {
    let (css, js) = (server::look_text("custom.css"), server::look_text("custom.js"));
    let hash = server::checksum(js.as_bytes());
    let allowed = !js.is_empty() && app.cfg.read().unwrap().look_script == hash;
    Ok(Json(json!({"css": css, "js": js, "hash": hash, "allowed": allowed})))
}

#[derive(Deserialize)]
struct Allow {
    hash: String,
}

/// The user has seen the script with this checksum and wants it to run.
async fn allow_look(State(app): S, Json(b): Json<Allow>) -> R {
    let mut c = app.cfg.write().unwrap();
    let mut new = c.clone();
    new.look_script = b.hash;
    new.save(&app.dir)?;
    *c = new;
    Ok(Json(json!({})))
}

/// Puts the own files aside; they are not thrown away.
async fn reset_look() -> R {
    for name in ["custom.css", "custom.js"] {
        if let Some(f) = server::look_file(name).filter(|f| f.exists()) {
            let mut aside = f.clone().into_os_string();
            aside.push(".bak");
            std::fs::rename(&f, aside)?;
        }
    }
    Ok(Json(json!({})))
}

async fn show_usage(State(app): S) -> R {
    Ok(Json(serde_json::to_value(usage::load(&app.dir))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_addresses_as_people_copy_them() {
        for (typed, meant) in [
            ("https://api.example.com/v1/", "https://api.example.com/v1"),
            ("https://api.example.com/v1/chat/completions", "https://api.example.com/v1"),
            (" api.example.com ", "https://api.example.com"),
            ("localhost:8080/v1", "http://localhost:8080/v1"),
            ("192.168.1.5:1234", "http://192.168.1.5:1234"),
        ] {
            assert_eq!(tidy_address(typed), meant);
        }
    }

    #[test]
    fn keys_only_go_where_they_belong() {
        let p = |url: &str, key: &str| Provider {
            name: "x".into(),
            base_url: url.into(),
            api_key: key.into(),
            ..Default::default()
        };
        assert!(check_provider(&p("http://example.com/v1", "k")).is_err());
        assert!(check_provider(&p("http://127.0.0.1:1/v1", "k")).is_ok());
        assert!(check_provider(&p("http://example.com/v1", "")).is_ok());
        let http = reqwest::Client::new();
        let app = App::new(Default::default(), Config::default(), http, String::new(), 0);
        // The tests run without this variable being changed: PATH is set everywhere, but is no key.
        let mut a = p("https://api.openai.com/v1", "env:PATH");
        complete_key(&app, &mut a);
        assert_eq!(a.api_key, "");
    }
}
