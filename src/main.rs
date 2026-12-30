//! RCode: a coding agent that runs on your computer, with your own model provider.
//!
//! Start reading at [`agent`], which holds the loop. [`policy`] decides what needs permission,
//! [`tools`] does the work, [`llm`] talks to providers, and [`server`] with [`api`] serve the interface.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod agent;
#[cfg(test)]
mod agent_tests;
mod api;
mod app;
mod background;
mod browser;
mod cli;
mod commands;
mod config;
mod detect;
mod discord;
mod git;
mod lang;
mod llm;
mod mcp;
mod phone;
mod policy;
mod preview;
mod projects;
mod server;
mod session;
mod shell;
mod skills;
mod tools;
mod update;
mod usage;
mod web;
mod window;

pub use app::App;

use anyhow::Result;
use config::Config;
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

/// Browser and MCP servers are closed after this long without use; they need far more memory than RCode.
const IDLE: Duration = Duration::from_secs(180);

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> ExitCode {
    #[cfg(windows)]
    let console = attach_console();
    let Err(e) = start().await else { return ExitCode::SUCCESS };
    eprintln!("{e:#}");
    #[cfg(windows)]
    if !console {
        show_error(&format!("{e:#}"));
    }
    ExitCode::FAILURE
}

async fn start() -> Result<()> {
    // glibc keeps a memory pool per thread; two are enough and lower the idle footprint.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: called once, before any other thread allocates much.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    lang::set(&system_language());
    let Some(options) = cli::parse(std::env::args().skip(1))? else { return Ok(()) };

    let dir = config::data_dir();
    std::fs::create_dir_all(dir.join("sessions"))?;
    let dir = policy::canon(&dir)?;
    let mut cfg = Config::load(&dir)?;
    if !cfg.lang.is_empty() {
        lang::set(&cfg.lang);
    }
    let headless = options.prompt.is_some();
    if let Some(w) = options.folder.as_ref().filter(|_| !headless) {
        cfg.remember(&w.to_string_lossy());
        cfg.save(&dir)?;
    }
    // Without a window nobody connects.
    let listener = if headless { None } else { Some(listen(options.port).await?) };
    let port = match &listener {
        Some(l) => l.local_addr()?.port(),
        None => 0,
    };
    let given = std::env::var("RCODE_TOKEN").ok().filter(|t| t.len() >= 16);
    let token = given.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    let app = Arc::new(App::new(dir, cfg, llm::client(), token, port));
    tokio::spawn(housekeeping(app.clone()));
    preview::start(&app).await?;
    if listener.is_some() {
        tokio::spawn(update::watch(app.clone()));
        tokio::spawn(discord::watch(app.clone()));
    }

    let Some(listener) = listener else {
        let prompt = options.prompt.clone().unwrap_or_default();
        return cli::run(app, options, prompt).await;
    };
    for s in session::load_all(&app.dir) {
        app.sessions.write().unwrap().insert(s.id(), Arc::new(s));
    }
    // After the #, so that the secret never reaches a log or a Referer header.
    let url = format!("http://127.0.0.1:{port}/#{}", app.token);
    println!("RCode {}\n{url}", env!("CARGO_PKG_VERSION"));
    if options.open {
        window::open(&app, &url);
    }
    let router = server::router(app.clone());
    tokio::select! {
        r = axum::serve(listener, router) => r?,
        _ = tokio::signal::ctrl_c() => {}
        _ = terminated() => {}
        _ = window_closed(&app), if options.open => {}
    }
    shut_down(&app).await;
    Ok(())
}

async fn listen(port: u16) -> std::io::Result<TcpListener> {
    match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => Ok(l),
        // Taken, probably by another RCode window: any free port will do.
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await,
    }
}

/// Closes what nobody has used for a while.
async fn housekeeping(app: Arc<App>) {
    let mut last_run = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if app.sessions.read().unwrap().values().any(|s| s.is_running()) {
            last_run = Instant::now();
            continue;
        }
        if last_run.elapsed() > IDLE {
            if let Ok(mut m) = app.mcp.try_lock() {
                m.clear();
            }
        }
        if let Ok(mut b) = app.browser.try_lock() {
            if b.as_ref().is_some_and(|b| b.used.elapsed() > b.patience(IDLE)) {
                b.take().expect("checked above").close().await;
            }
        }
    }
}

/// Returns some time after the last window was closed. Running tasks are allowed to finish.
async fn window_closed(app: &App) {
    let (mut seen, mut last) = (false, Instant::now());
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let open = app.clients.load(Ordering::Relaxed) > 0;
        seen |= open;
        if open || app.sessions.read().unwrap().values().any(|s| s.is_running()) {
            last = Instant::now();
        }
        if seen && last.elapsed() > Duration::from_secs(20) {
            return;
        }
    }
}

async fn shut_down(app: &App) {
    let background = background::running(app, None);
    let terminals: Vec<u32> = app.terminals.lock().unwrap().values().copied().collect();
    for pid in background.into_iter().chain(terminals) {
        shell::kill_tree(pid);
    }
    for s in app.sessions.read().unwrap().values().filter(|s| s.is_running()) {
        if let Some(c) = &*s.running.lock().unwrap() {
            c.cancel();
        }
        s.save(&app.dir);
    }
    app.mcp.lock().await.clear();
    if let Ok(Some(b)) = app.browser.try_lock().map(|mut b| b.take()) {
        b.close().await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[cfg(unix)]
async fn terminated() {
    use tokio::signal::unix::{signal, SignalKind};
    match signal(SignalKind::terminate()) {
        Ok(mut s) => {
            s.recv().await;
        }
        Err(_) => std::future::pending().await,
    }
}
#[cfg(not(unix))]
async fn terminated() {
    std::future::pending().await
}

#[cfg(windows)]
fn system_language() -> String {
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: takes nothing and returns a number. The low ten bits are the language; 0x1f is Turkish.
    let id = unsafe { GetUserDefaultUILanguage() };
    if id & 0x3ff == 0x1f { "tr" } else { "en" }.into()
}
#[cfg(not(windows))]
fn system_language() -> String {
    let get = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    get("LC_ALL").or(get("LC_MESSAGES")).or(get("LANG")).unwrap_or_default()
}

/// The program has no console of its own on Windows. If it was started from one, print there.
/// Returns whether there is one.
#[cfg(windows)]
fn attach_console() -> bool {
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    // SAFETY: fails harmlessly if there is no parent console.
    unsafe { AttachConsole(u32::MAX) != 0 }
}

/// Without a console an error at the start would go unnoticed.
#[cfg(windows)]
fn show_error(text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(owner: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("RCode"));
    // SAFETY: both texts end with a zero and live until the box is closed. 0x10 is the error sign.
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10);
    }
}
