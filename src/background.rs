//! Commands that keep running, such as servers: what they print, where they can be reached, how they ended.
use crate::session::Session;
use crate::shell::{self, Proc};
use crate::tools::{clip, Output};
use crate::{preview, App};
use anyhow::{bail, Result};
use serde_json::json;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Bytes of output kept per process.
const KEEP: usize = 24_000;
/// Ended processes whose last words are still kept.
const KEEP_ENDED: usize = 6;

/// How a process ended: its exit code, if it has one.
type End = Option<i32>;

#[derive(Default)]
pub struct Process {
    /// Id of the task it belongs to.
    pub task: String,
    pub cmd: String,
    pub out: String,
    /// How much of `out` the model has seen.
    read: usize,
    /// Address of the page it serves. Known once it has answered there.
    pub url: Option<String>,
    pub ended: Option<End>,
    pub stopped_by_user: bool,
    /// Started by the user, and the model has not heard of it yet.
    unknown: bool,
    /// The model knows that it ended.
    told: bool,
    /// The model knows the address.
    placed: bool,
}

impl Process {
    fn add(&mut self, text: &str) {
        self.out.push_str(text);
        if self.out.len() > KEEP {
            let mut cut = self.out.len() - KEEP / 2;
            while !self.out.is_char_boundary(cut) {
                cut += 1;
            }
            self.out.drain(..cut);
            self.read = self.read.saturating_sub(cut);
        }
    }

    fn state(&self) -> String {
        match self.ended {
            None => "It is still running.".into(),
            Some(_) if self.stopped_by_user => "The user stopped it.".into(),
            Some(Some(code)) => format!("It ended with exit code {code}."),
            Some(None) => "It was stopped.".into(),
        }
    }

    /// Where the page is, unless the model has been told.
    fn place(&mut self, app: &App) -> Option<String> {
        let url = self.url.as_ref().filter(|_| !std::mem::replace(&mut self.placed, true))?;
        Some(match app.port {
            0 => format!(" It serves {url}."),
            _ => format!(" It serves {url}, which the user sees live in the preview on the right."),
        })
    }

    /// Output the model has not seen yet.
    fn fresh(&mut self, max: usize) -> String {
        let new = shell::squeeze(&self.out[self.read..], max);
        self.read = self.out.len();
        if new.trim().is_empty() {
            "(no new output)".into()
        } else {
            new
        }
    }
}

/// Finds the address in what a server prints when it starts.
fn address(text: &str) -> Option<String> {
    static R: OnceLock<[regex::Regex; 2]> = OnceLock::new();
    let [full, port] = R.get_or_init(|| {
        [
            r#"http://(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])(:\d+)?(/[^\s"'<>)\]]*)?"#,
            r"(?i)\b(?:port|listening on|running on|started on)\b[^\d\n]{0,12}(\d{4,5})\b",
        ]
        .map(|r| regex::Regex::new(r).expect("regex"))
    });
    if let Some(c) = full.captures(text) {
        let part = |i| c.get(i).map_or("", |m| m.as_str());
        return Some(format!(
            "http://localhost{}{}",
            part(1),
            part(2).trim_end_matches(['.', ',', ';', ':'])
        ));
    }
    let n: u16 = port.captures(text)?[1].parse().ok()?;
    Some(format!("http://localhost:{n}"))
}

/// Waits until a page answers at the address. A database or an API prints a port too, but has nothing to
/// look at.
async fn look(app: Arc<App>, s: Arc<Session>, pid: u32, url: String) {
    for _ in 0..120 {
        match preview::probe(&url).await {
            preview::Found::Nobody => {}
            preview::Found::Other => return,
            preview::Found::Page => {
                if let Some(p) = app.background.lock().unwrap().get_mut(&pid) {
                    p.url = Some(url);
                }
                return app.meta(&s);
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        if app.background.lock().unwrap().get(&pid).is_none_or(|p| p.ended.is_some()) {
            return;
        }
    }
}

/// Who started a process, and from where its server can be reached.
#[derive(Clone, Copy, PartialEq)]
pub enum By {
    User,
    Model,
    /// Nobody outside the sandbox can reach a server in it.
    Sandbox,
}

/// Looks after a process from now on. `text` is what it has printed so far.
pub fn keep(app: &Arc<App>, s: &Arc<Session>, cmd: &str, p: Proc, text: String, by: By) {
    let pid = p.pid;
    let mut process =
        Process { task: s.id(), cmd: cmd.into(), unknown: by == By::User, ..Default::default() };
    process.add(&text);
    process.read = process.out.len();
    app.background.lock().unwrap().insert(pid, process);
    app.meta(s);
    let (app, s) = (app.clone(), s.clone());
    tokio::spawn(async move {
        let mut looking = by == By::Sandbox;
        let mut on = |chunk: &str| {
            let found = {
                let mut all = app.background.lock().unwrap();
                let Some(p) = all.get_mut(&pid) else { return };
                p.add(chunk);
                if looking {
                    None
                } else {
                    address(&p.out)
                }
            };
            if let Some(url) = found {
                looking = true;
                tokio::spawn(look(app.clone(), s.clone(), pid, url));
            }
        };
        on("");
        let end = p.follow(&mut on).await;
        {
            let mut all = app.background.lock().unwrap();
            if let Some(p) = all.get_mut(&pid) {
                p.ended = Some(end);
                p.url = None;
            }
            let ended: Vec<u32> = all.iter().filter(|(_, p)| p.ended.is_some()).map(|(id, _)| *id).collect();
            for old in ended.iter().filter(|id| **id != pid).take(ended.len().saturating_sub(KEEP_ENDED)) {
                all.remove(old);
            }
        }
        app.meta(&s);
    });
}

/// Processes that are still running, all of them or those of one task.
pub fn running(app: &App, task: Option<&str>) -> Vec<u32> {
    let all = app.background.lock().unwrap();
    let mine = |p: &Process| p.ended.is_none() && task.is_none_or(|t| p.task == t);
    all.iter().filter(|(_, p)| mine(p)).map(|(pid, _)| *pid).collect()
}

/// What the model has to know: processes of this task that the user started, or that ended, since it was
/// last told.
pub fn news(app: &App, task: &str) -> String {
    let mut all = app.background.lock().unwrap();
    let mut out = String::new();
    for (pid, p) in all.iter_mut().filter(|(_, p)| p.task == task) {
        let cmd = clip(&p.cmd, 200);
        if p.ended.is_some() && !p.told {
            p.told = true;
            out += &format!("\n\n[Background process {pid} (`{cmd}`): {}\n{}]", p.state(), p.fresh(2_000));
        } else if p.ended.is_none() && p.unknown {
            let at = p.place(app).unwrap_or_default();
            out += &format!("\n\n[The user has started `{cmd}`.{at} {}]", hint(*pid));
        } else if let Some(at) = p.place(app) {
            out += &format!("\n\n[Background process {pid} (`{cmd}`) is ready.{at}]");
        }
        p.unknown = false;
    }
    out
}

// ---------- commands for the model ----------

/// `output 123` and `stop 123` are carried out by RCode itself. The model hears about them when it starts
/// a process, so they cost nothing in tasks that have none.
pub fn own(cmd: &str) -> Option<(&str, u32)> {
    let (verb, pid) = cmd.trim().split_once(' ')?;
    matches!(verb, "output" | "stop").then_some((verb, pid.trim().parse().ok()?))
}

/// What the model is told about a process it has just started. Most servers are up within a moment.
pub async fn started(app: &App, pid: u32) -> String {
    let mut at = None;
    for _ in 0..15 {
        at = app.background.lock().unwrap().get_mut(&pid).and_then(|p| p.place(app));
        if at.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    hint(pid) + &at.unwrap_or_default()
}

fn hint(pid: u32) -> String {
    format!("Running in the background, pid {pid}. Run the command `output {pid}` to read what it prints later, and `stop {pid}` to end it. Send each of them alone.")
}

pub async fn command(app: &App, task: &str, verb: &str, pid: u32) -> Result<Output> {
    let mine =
        |app: &App| app.background.lock().unwrap().get(&pid).map(|p| p.task == task && p.ended.is_none());
    if app.background.lock().unwrap().get(&pid).is_none_or(|p| p.task != task) {
        bail!("There is no background process {pid} in this task");
    }
    if verb == "stop" && mine(app) == Some(true) {
        shell::kill_tree(pid);
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if mine(app) != Some(true) {
                break;
            }
        }
    }
    let mut all = app.background.lock().unwrap();
    let Some(p) = all.get_mut(&pid) else { bail!("The process is gone") };
    p.told |= p.ended.is_some();
    let text = format!("{}\n{}", p.state(), p.fresh(8_000));
    let meta = json!({"exit": 0, "state": if p.ended.is_some() { "done" } else { "background" }, "pid": pid});
    Ok(Output { text, meta, image: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_addresses() {
        for (text, want) in [
            ("  ➜  Local:   http://localhost:5173/\n  ➜  Network: use --host", "http://localhost:5173/"),
            ("Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...", "http://localhost:8000/"),
            ("* Running on http://127.0.0.1:5000", "http://localhost:5000"),
            ("Open http://[::1]:3000/app.", "http://localhost:3000/app"),
            ("Server listening on port 3000", "http://localhost:3000"),
            ("Sunucu hazır, port: 4000", "http://localhost:4000"),
        ] {
            assert_eq!(address(text).as_deref(), Some(want), "{text}");
        }
        for text in
            ["Debugger listening on ws://127.0.0.1:9229/abc", "https://example.com:8080", "took 5000 ms"]
        {
            assert_eq!(address(text), None, "{text}");
        }
    }

    #[test]
    fn knows_its_own_commands() {
        assert_eq!(own(" output 12 "), Some(("output", 12)));
        assert_eq!(own("stop 7"), Some(("stop", 7)));
        assert!(own("stop").is_none() && own("stop web").is_none() && own("output 1 | tail").is_none());
    }

    #[test]
    fn keeps_the_end_of_the_output() {
        let mut p = Process { out: "ü".repeat(KEEP / 2), read: KEEP - 2, ..Default::default() };
        p.add("sonuncu");
        assert!(p.out.len() <= KEEP / 2 + 8 && p.out.ends_with("üsonuncu"));
        assert_eq!(p.fresh(100), "üsonuncu");
        assert_eq!(p.fresh(100), "(no new output)");
    }
}
