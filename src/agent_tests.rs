//! The whole loop against a provider that answers from a script.
use crate::agent::{compact_now, send};
use crate::config::{Config, Kind, Project, Provider};
use crate::policy::{canon, Mode};
use crate::session::{rewind, Data, Decision, Msg, Session};
use crate::shell::{self, Access, Proc};
use crate::{background, preview, tools, App};
use axum::extract::State;
use axum::routing::post;
use axum::Json;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Answers in order; every request is kept.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<Value>>,
    seen: Mutex<Vec<Value>>,
}

async fn answer(State(s): State<Arc<Script>>, Json(b): Json<Value>) -> (axum::http::StatusCode, String) {
    s.seen.lock().unwrap().push(b);
    let next = s.answers.lock().unwrap().pop_front().unwrap_or(json!({"content": "done"}));
    if let Some(code) = next["fail"].as_u64() {
        let code = axum::http::StatusCode::from_u16(code as u16).unwrap();
        let message = next["why"].as_str().unwrap_or("no such model");
        return (code, json!({"error": {"message": message}}).to_string());
    }
    if next["breaks"].is_object() {
        let e = if next["error"].is_null() { json!({"message": "cut"}) } else { next["error"].clone() };
        let (v, e) = (json!({"choices": [{"delta": next["breaks"]}]}), json!({"error": e}));
        return (axum::http::StatusCode::OK, format!("data: {v}\n\ndata: {e}\n\n"));
    }
    let v = json!({"choices": [{"delta": next}], "usage": {"prompt_tokens": 10, "completion_tokens": 5}});
    (axum::http::StatusCode::OK, format!("data: {v}\n\ndata: [DONE]\n\n"))
}

fn say(text: &str) -> Value {
    json!({"content": text})
}
fn call(id: &str, name: &str, args: Value) -> Value {
    calls(&[(id, name, args)])
}
fn calls(list: &[(&str, &str, Value)]) -> Value {
    let one = |(i, (id, name, a)): (usize, &(&str, &str, Value))| json!({"index": i, "id": id, "function": {"name": name, "arguments": a.to_string()}});
    json!({"tool_calls": list.iter().enumerate().map(one).collect::<Vec<_>>()})
}

struct Stage {
    _keep: tempfile::TempDir,
    root: PathBuf,
    app: Arc<App>,
    s: Arc<Session>,
    script: Arc<Script>,
}

impl Stage {
    async fn new(mode: Mode, answers: Vec<Value>) -> Stage {
        Stage::with_window(0, mode, answers).await
    }

    /// `port` is that of the window; zero for none.
    async fn with_window(port: u16, mode: Mode, answers: Vec<Value>) -> Stage {
        let keep = tempfile::tempdir().unwrap();
        let root = canon(keep.path()).unwrap();
        for d in ["home/sessions", "ws"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let script = Arc::new(Script { answers: Mutex::new(answers.into()), ..Default::default() });
        let router =
            axum::Router::new().route("/v1/chat/completions", post(answer)).with_state(script.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
        let p = |id: &str| Provider {
            id: id.into(),
            name: id.into(),
            base_url: base_url.clone(),
            context: 100_000,
            ..Default::default()
        };
        let cfg = Config { providers: vec![p("p"), p("q")], ..Default::default() };
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let app = Arc::new(App::new(root.join("home"), cfg, http, "t".into(), port));
        preview::start(&app).await.unwrap();
        let workspace = root.join("ws").to_string_lossy().to_string();
        let (id, provider, model) = ("s".into(), "p".into(), "m".into());
        let s = app.insert(Session::new(Data { id, workspace, mode, provider, model, ..Default::default() }));
        Stage { _keep: keep, root, app, s, script }
    }

    async fn send(&self, text: &str) {
        send(&self.app, &self.s, text, vec![], vec![]).await.unwrap();
    }
    async fn run(&self, text: &str) {
        self.send(text).await;
        self.end().await;
    }
    async fn end(&self) {
        until(|| !self.s.is_running()).await;
    }
    async fn decide(&self, id: &str, d: Decision) {
        until(|| self.s.approvals.lock().unwrap().contains_key(id)).await;
        let (_, tx) = self.s.approvals.lock().unwrap().remove(id).unwrap();
        assert!(tx.send(d).is_ok());
    }
    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.root.join("ws").join(name), text).unwrap();
    }
    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join("ws").join(name)).ok()
    }
    /// Success and text of every tool result so far.
    fn results(&self) -> Vec<(bool, String)> {
        let d = self.s.data.lock().unwrap();
        let one = |m: &Msg| if let Msg::Tool(t) = m { Some((t.ok, t.content.clone())) } else { None };
        d.messages.iter().filter_map(one).collect()
    }
    fn notes(&self) -> Vec<(bool, String)> {
        let d = self.s.data.lock().unwrap();
        let one = |m: &Msg| if let Msg::Note { text, ok, .. } = m { Some((*ok, text.clone())) } else { None };
        d.messages.iter().filter_map(one).collect()
    }
    /// Text of the newest message.
    fn last(&self) -> String {
        let v = json!(self.s.data.lock().unwrap().messages.last());
        v["text"].as_str().unwrap_or("").into()
    }
    fn requests(&self) -> usize {
        self.script.seen.lock().unwrap().len()
    }
    /// The request with this number, as text.
    fn request(&self, n: usize) -> String {
        self.script.seen.lock().unwrap()[n].to_string()
    }
    fn configure(&self, f: impl FnOnce(&mut Config)) {
        f(&mut self.app.cfg.write().unwrap());
    }
    fn project(&self, p: Project) {
        let ws = self.root.join("ws").to_string_lossy().to_string();
        self.configure(|c| {
            c.projects.insert(ws, p);
        });
    }
}

async fn until(f: impl Fn() -> bool) {
    let wait = async {
        while !f() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    // The first PowerShell on a busy Windows machine can take a long time to start.
    tokio::time::timeout(Duration::from_secs(if cfg!(windows) { 90 } else { 20 }), wait)
        .await
        .expect("took too long");
}

// ---------- tools and permissions ----------

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn turbo_writes_edits_and_runs() {
    let t = Stage::new(
        Mode::Turbo,
        vec![
            call("1", "write_file", json!({"path": "a/b.txt", "content": "one\ntwo\n"})),
            call("2", "edit_file", json!({"path": "a/b.txt", "old_text": "two", "new_text": "üç"})),
            call("3", "run_command", json!({"command": "cat a/b.txt && exit 3"})),
        ],
    )
    .await;
    t.send("go").await;
    assert!(send(&t.app, &t.s, "again", vec![], vec![]).await.is_err(), "one run at a time");
    t.end().await;
    let r = t.results();
    assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), [true, true, false], "{r:?}");
    assert!(r[2].1.starts_with("exit code 3") && r[2].1.contains("üç"), "{}", r[2].1);
    assert_eq!(t.requests(), 4);
    let d = t.s.data.lock().unwrap();
    let c = d.changes.values().next().unwrap();
    assert!(c.before.is_none() && c.after == "one\nüç\n");
    assert_eq!(d.tokens, (40, 20));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forgotten_plan_is_mentioned() {
    let plan =
        |id: &str, state: &str| call(id, "update_plan", json!({"steps": [{"text": "read", "state": state}]}));
    let mut script = vec![plan("p", "active")];
    script.extend((0..9).map(|i| call(&format!("r{i}"), "read_file", json!({"path": "a"}))));
    script.push(plan("q", "done"));
    script.extend((10..20).map(|i| call(&format!("r{i}"), "read_file", json!({"path": "a"}))));
    let t = Stage::new(Mode::Turbo, script).await;
    t.write("a", "text");
    t.run("go").await;
    let r = t.results();
    let with: Vec<_> = (0..r.len()).filter(|i| r[*i].1.contains("update_plan")).collect();
    assert_eq!(with, [8], "once after eight rounds, and never for a finished plan");
}

#[tokio::test(flavor = "multi_thread")]
async fn safe_mode_asks_and_respects_the_answer() {
    let write = |id: &str, p: &str| call(id, "write_file", json!({"path": p, "content": "1"}));
    let t = Stage::new(Mode::Safe, vec![write("1", "x"), write("2", "y"), write("3", "y")]).await;
    t.send("go").await;
    until(|| t.s.approvals.lock().unwrap().contains_key("1")).await;
    assert!(t.read("x").is_none(), "nothing happens before the answer");
    t.decide("1", Decision::Deny("use another name".into())).await;
    t.decide("2", Decision::Always).await;
    t.end().await; // the third call needs no answer any more
    assert!(t.read("x").is_none() && t.read("y").is_some());
    assert!(t.request(1).contains("use another name"));
    assert_eq!(t.results().iter().map(|r| r.0).collect::<Vec<_>>(), [false, true, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn project_rules_beat_the_mode() {
    let run = |id: &str, c: &str| call(id, "run_command", json!({"command": c}));
    let t = Stage::new(Mode::Safe, vec![run("1", "echo hi > made"), run("2", "git push -f")]).await;
    t.project(Project {
        allow: vec!["echo hi > made".into()],
        deny: vec!["git push*".into()],
        ..Default::default()
    });
    t.run("go").await;
    t.s.data.lock().unwrap().mode = Mode::Full;
    t.script.answers.lock().unwrap().push_back(run("3", "cd . && git push"));
    t.run("again").await;
    let r = t.results();
    assert!(r[0].0 && !r[1].0 && !r[2].0, "{r:?}");
    assert!(r[1].1.contains("project rules") && r[2].1.contains("project rules"));
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_runs_side_by_side_and_keeps_its_order() {
    let read = |id: &'static str, p: &str| (id, "read_file", json!({"path": p}));
    let t = Stage::new(
        Mode::Plan,
        vec![calls(&[
            read("1", "a"),
            read("2", "missing"),
            read("3", "b"),
            ("4", "write_file", json!({"path": "c", "content": "x"})),
        ])],
    )
    .await;
    t.write("a", "first");
    t.write("b", "second");
    t.run("look").await;
    let order: Vec<String> = {
        let d = t.s.data.lock().unwrap();
        let one = |m: &Msg| if let Msg::Tool(t) = m { Some(t.call.clone()) } else { None };
        d.messages.iter().filter_map(one).collect()
    };
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(sorted, ["1", "2", "3", "4"]);
    assert_eq!(order[3], "4", "a write waits for the reads before it");
    let text = t.request(1);
    assert!(text.contains("first") && text.contains("second") && text.contains("plan mode"));
    assert!(t.read("c").is_none());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_the_command_and_keeps_the_history_valid() {
    let two = calls(&[
        ("1", "run_command", json!({"command": "sleep 30"})),
        ("2", "run_command", json!({"command": "sleep 30"})),
    ]);
    let t = Stage::new(Mode::Full, vec![two]).await;
    let mut rx = t.app.tx.subscribe();
    t.send("go").await;
    while !rx.recv().await.unwrap().contains(r#""t":"tool""#) {}
    t.s.running.lock().unwrap().as_ref().unwrap().cancel();
    t.end().await;
    assert_eq!(t.results().len(), 2, "every call has a result");
    t.run("go on").await;
    assert_eq!(t.requests(), 2);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn servers_keep_running_and_the_model_hears_of_them() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cmd = format!("echo http://localhost:{}; sleep 60", l.local_addr().unwrap().port());
    let page = axum::Router::new().fallback(|| async { axum::response::Html("<p>") });
    tokio::spawn(async move { axum::serve(l, page).await });
    let first = call("1", "run_command", json!({"command": cmd, "background": true}));
    let t = Stage::new(Mode::Turbo, vec![first]).await;
    t.run("go").await;
    let running = || background::running(&t.app, Some("s"));
    let one = running()[0];
    assert!(t.results()[0].1.contains(&format!("`stop {one}`")), "{:?}", t.results());
    until(|| t.app.background.lock().unwrap()[&one].url.is_some()).await;

    let next = |verb: &str| call(verb, "run_command", json!({"command": format!("{verb} {one}")}));
    t.script.answers.lock().unwrap().extend([next("output"), next("stop"), next("stop")]);
    t.run("again").await;
    let r = t.results();
    assert_eq!(r[1].1, "It is still running.\n(no new output)");
    assert_eq!(r[2].1, "It was stopped.\n(no new output)");
    assert!(running().is_empty() && r.len() == 4);

    // What the user does on their own comes with the next message, and only once.
    let ws = t.root.join("ws");
    let p = Proc::spawn(shell::build(&t.app, &ws, &ws, &cmd, Access::Full)).unwrap();
    let two = p.pid;
    background::keep(&t.app, &t.s, &cmd, p, String::new(), background::By::User);
    until(|| t.app.background.lock().unwrap()[&two].url.is_some()).await;
    let heard = |what: &str| t.request(t.requests() - 1).matches(what).count();
    t.run("look").await;
    assert_eq!(heard("The user has started"), 1);
    t.app.background.lock().unwrap().get_mut(&two).unwrap().stopped_by_user = true;
    shell::kill_tree(two);
    until(|| running().is_empty()).await;
    t.run("and now").await;
    assert_eq!(heard("The user stopped it"), 1);
    t.run("well").await;
    assert_eq!((heard("The user has started"), heard("The user stopped it")), (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_folder_is_never_readable() {
    let t = Stage::new(Mode::Full, vec![]).await;
    t.app.cfg.read().unwrap().save(&t.app.dir).unwrap();
    let ws = t.root.join("ws");
    for p in [t.root.join("home/config.json"), ws.join("../home/config.json")] {
        for tool in ["read_file", "search", "list_dir"] {
            let r = tools::prepare(&t.app, &ws, tool, &json!({"path": p, "pattern": "x"}), "", "");
            assert!(r.is_err(), "{tool} {}", p.display());
        }
    }
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn the_sandbox_blocks_the_outside_and_the_network() {
    if !crate::shell::sandbox_available() {
        eprintln!("skipped: bwrap is not available");
        return;
    }
    let cmd = "echo ok > in.txt; echo x > ../out.txt; cat ../home/config.json; echo eth=$(grep -c eth /proc/net/dev)";
    let t = Stage::new(Mode::Sandbox, vec![call("1", "run_command", json!({"command": cmd}))]).await;
    t.app.cfg.read().unwrap().save(&t.app.dir).unwrap();
    t.run("go").await;
    let r = t.results();
    assert!(t.read("in.txt").is_some(), "{r:?}");
    assert!(!t.root.join("out.txt").exists());
    assert!(!r[0].1.contains("base_url"), "the settings leaked");
    assert!(r[0].1.contains("eth=0"), "the network is visible: {r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_arguments_are_explained_to_the_model() {
    let cut = json!({"tool_calls": [{"index": 0, "id": "1", "function": {"name": "write_file", "arguments": "{\"path\": \"a"}}]});
    let t = Stage::new(Mode::Full, vec![cut, call("2", "no_such_tool", json!({}))]).await;
    t.run("go").await;
    let r = t.results();
    assert!(r[0].1.contains("not valid JSON") && r[1].1.contains("Unknown tool"), "{r:?}");
    assert_eq!(t.requests(), 3);
}

const PAGE: &str = r#"<!doctype html><title>Shop</title><body>
<label>Name <input name="who"></label>
<select aria-label="Size"><option>Small</option><option value="l">Large one</option></select>
<button onclick="alert('Hello ' + document.querySelector('input').value + document.querySelector('select').value)">Greet</button>
<button onclick="this.innerText = confirm('Sure?') ? 'deleted' : 'kept'">Delete</button>
<my-card></my-card>
<a href="next.html" target="_blank">Next</a>
<script>
class Card extends HTMLElement {
  connectedCallback() {
    const r = this.attachShadow({ mode: 'open' });
    r.innerHTML = '<button>Inside</button><p></p>';
    r.querySelector('button').onclick = () => setTimeout(() => (r.querySelector('p').innerText = 'late text'), 200);
  }
}
customElements.define('my-card', Card);
</script>"#;

/// Uses the real browser of this computer; skipped if there is none.
#[tokio::test(flavor = "multi_thread")]
async fn the_browser_copes_with_real_pages() {
    if crate::browser::find("").is_none() {
        eprintln!("skipped: no browser found");
        return;
    }
    let t = Stage::new(Mode::Full, vec![]).await;
    t.write("shop.html", PAGE);
    t.write("next.html", "<title>Second</title><h1>Arrived</h1><script>onclick = e => (document.querySelector('h1').innerText = [e.clientX, e.clientY]); nope()</script>");
    let ws = t.root.join("ws");
    let run = |name: &'static str, a: Value| {
        let (app, s, ws) = (t.app.clone(), t.s.clone(), ws.clone());
        async move { crate::browser::run(&app, &s, &ws, name, &a).await.map(|o| o.text) }
    };
    assert!(run("browser_click", json!({"ref": 1})).await.is_err(), "nothing is open yet");
    let first = run("browser_open", json!({"url": "shop.html"})).await.unwrap();
    // Number of the element whose line contains the text.
    let find = |page: &str, what: &str| -> u64 {
        let l = page.lines().find(|l| l.starts_with('[') && l.contains(what));
        let l = l.unwrap_or_else(|| panic!("{what} is missing in {page}"));
        l[1..l.find(']').unwrap()].parse().unwrap()
    };
    assert!(first.contains("options: Small | Large one"), "{first}");
    run("browser_type", json!({"ref": find(&first, "Name"), "text": "Ada "})).await.unwrap();
    run("browser_type", json!({"ref": find(&first, "Size"), "text": "large"})).await.unwrap();
    let wrong = run("browser_type", json!({"ref": find(&first, "Size"), "text": "huge"})).await;
    assert!(wrong.unwrap_err().to_string().contains("Large one"));
    let greet = json!({"ref": find(&first, "Greet")});
    assert_eq!(crate::browser::target(&t.s, &greet), "Greet", "the approval card names the button");
    let hello = run("browser_click", greet).await.unwrap();
    assert!(hello.contains("Hello Ada l"), "{hello}");
    let kept = run("browser_click", json!({"ref": find(&hello, "Delete")})).await.unwrap();
    assert!(kept.contains("Sure?") && kept.contains("\"kept\""), "{kept}");
    let late = run("browser_click", json!({"ref": find(&kept, "Inside")})).await.unwrap();
    assert!(late.contains("late text"), "{late}");
    let next = run("browser_click", json!({"ref": find(&late, "Next")})).await.unwrap();
    assert!(next.contains("Arrived") && next.contains("nope is not defined"), "{next}");
    let point = run("browser_click", json!({"ref": 0, "x": 300, "y": 200})).await.unwrap();
    assert!(point.contains("300,200"), "{point}");
    assert!(run("browser_click", json!({"x": 5000, "y": 1})).await.is_err());
    let b = t.app.browser.lock().await.take().unwrap();
    b.close().await;
}

// ---------- commands and skills ----------

#[tokio::test(flavor = "multi_thread")]
async fn planning_cannot_write_even_with_full_access() {
    let w = call("1", "write_file", json!({"path": "x", "content": "1"}));
    let t = Stage::new(Mode::Full, vec![w.clone(), say("the plan")]).await;
    t.run("/plan add a login page").await;
    assert!(t.read("x").is_none());
    assert_eq!(t.s.data.lock().unwrap().title, "add a login page");
    assert_eq!(t.s.mode(), Mode::Full, "only that run was read-only");
    t.script.answers.lock().unwrap().push_back(w);
    t.run("do it").await;
    assert!(t.read("x").is_some());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn fixing_goes_on_until_the_command_passes() {
    let w = |id: &str, text: &str| call(id, "write_file", json!({"path": "out", "content": text}));
    let t = Stage::new(Mode::Full, vec![w("1", "no"), say("done"), w("2", "yes"), say("really done")]).await;
    t.run("/fix grep -q yes out").await;
    let notes = t.notes();
    assert!(notes.last().unwrap().0 && notes.last().unwrap().1.contains("grep -q yes out"), "{notes:?}");
    // Before the first request, after "done", and after "really done".
    assert_eq!(t.requests(), 4);
    assert!(t.request(0).contains("grep -q yes out` failed (exit code"));
    assert!(t.request(2).contains("exit code 1"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_never_passes_ends_the_run() {
    let t = Stage::new(Mode::Full, vec![]).await;
    t.run("/fix exit 1").await;
    assert_eq!(t.requests(), 5);
    assert!(!t.notes().last().unwrap().0);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_check_of_a_project_runs_only_after_changes() {
    let t = Stage::new(
        Mode::Turbo,
        vec![say("hello"), call("1", "write_file", json!({"path": "x", "content": "1"})), say("done")],
    )
    .await;
    t.project(Project { check: "echo run >> log".into(), ..Default::default() });
    t.run("hi").await;
    assert!(t.read("log").is_none());
    t.run("write x").await;
    assert_eq!(t.read("log").unwrap(), "run\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_goal_is_judged_by_a_second_look() {
    let t = Stage::new(
        Mode::Full,
        vec![say("finished"), say("NOT DONE: x is missing"), say("now finished"), say("DONE")],
    )
    .await;
    t.run("/goal x exists").await;
    assert_eq!(t.requests(), 4);
    assert!(t.request(2).contains("x is missing"));
    assert!(t.notes().last().unwrap().0);
}

#[tokio::test(flavor = "multi_thread")]
async fn skills_load_by_name_or_by_command() {
    let t =
        Stage::new(Mode::Plan, vec![call("1", "skill", json!({"name": "debugging"})), say("ok"), say("ok")])
            .await;
    t.run("why does it crash").await;
    assert!(
        t.request(0).contains("<skills>") && !t.request(0).contains("# "),
        "only names and one line each"
    );
    assert!(t.results()[0].0 && t.results()[0].1.contains('#'));
    t.run("/debugging the login page").await;
    assert!(t.request(2).contains("<skill name=\\\"debugging\\\">"));
    t.run("/no-such-thing please").await;
    assert!(t.request(3).contains("/no-such-thing please"), "unknown commands are plain text");
}

// ---------- models ----------

#[tokio::test(flavor = "multi_thread")]
async fn another_model_takes_over() {
    let t = Stage::new(Mode::Safe, vec![json!({"fail": 404}), say("from the other one")]).await;
    t.configure(|c| c.fallback = ("q".into(), "spare".into()));
    t.run("hi").await;
    assert!(t.request(0).contains(r#""model":"m""#) && t.request(1).contains(r#""model":"spare""#));
    assert!(t.notes()[0].1.contains("spare"));
    let by = match t.s.data.lock().unwrap().messages.last() {
        Some(Msg::Assistant(a)) => a.by.clone(),
        m => panic!("{m:?}"),
    };
    assert_eq!(by, "q");
}

#[tokio::test(flavor = "multi_thread")]
async fn thoughts_and_signatures_go_back_to_their_provider() {
    let mut first = call("1", "list_dir", json!({"path": "."}));
    first["reasoning_content"] = "I should look.".into();
    first["tool_calls"][0]["extra_content"] = json!({"google": {"thought_signature": "SIG"}});
    // The second answer has no thoughts, which some servers refuse to take back.
    let refused = json!({"fail": 400, "why": "The reasoning_content must be passed back to the API"});
    let t = Stage::new(Mode::Turbo, vec![first, call("2", "list_dir", json!({"path": "."})), refused]).await;
    t.run("a").await;
    assert!(t.request(1).contains(r#""reasoning_content":"I should look.""#), "{}", t.request(1));
    assert!(t.request(1).contains("SIG"));
    assert_eq!((t.request(2).contains(r#""reasoning_content":" ""#), t.requests()), (false, 4));
    assert!(t.request(3).contains(r#""reasoning_content":" ""#), "{}", t.request(3));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_another_model_the_error_is_shown() {
    let t = Stage::new(Mode::Safe, vec![json!({"fail": 404})]).await;
    t.run("hi").await;
    let d = t.s.data.lock().unwrap();
    assert!(matches!(d.messages.last(), Some(Msg::Error { text, .. }) if text.contains("no such model")));
}

#[tokio::test(flavor = "multi_thread")]
async fn questions_reach_the_user() {
    let ask = json!({"question": "Which one?", "options": ["a", "b"]});
    let t = Stage::new(Mode::Full, vec![call("1", "ask_user", ask)]).await;
    t.send("go").await;
    t.decide("1", Decision::Answer("b".into())).await;
    t.end().await;
    assert_eq!(t.results(), [(true, "b".into())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn exploring_stays_out_of_the_conversation() {
    let t = Stage::new(
        Mode::Safe,
        vec![
            call("1", "explore", json!({"task": "where is the secret"})),
            // From here on the helper is asked.
            calls(&[
                ("a", "read_file", json!({"path": "deep"})),
                ("b", "read_file", json!({"path": "../home/config.json"})),
                ("c", "write_file", json!({"path": "x", "content": "1"})),
            ]),
            say("deep:1 holds it"),
            say("found"),
        ],
    )
    .await;
    t.write("deep", "a long file");
    t.run("find it").await;
    assert!(t.request(2).contains("a long file") && t.request(2).contains("Unknown tool: write_file"));
    assert_eq!(t.results(), [(true, "deep:1 holds it".into())]);
    assert!(!t.request(3).contains("a long file"));
    assert!(t.read("x").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_works_asks_like_the_agent_itself() {
    let t = Stage::new(
        Mode::Safe,
        vec![
            call("1", "work", json!({"task": "write x"})),
            // From here on the helper is asked.
            calls(&[
                ("a", "write_file", json!({"path": "x", "content": "1"})),
                ("b", "work", json!({"task": "more"})),
            ]),
            say("wrote x"),
            say("done"),
        ],
    )
    .await;
    t.send("go").await;
    until(|| t.s.approvals.lock().unwrap().contains_key("1-a")).await;
    assert!(t.read("x").is_none(), "nothing happens before the answer");
    t.decide("1-a", Decision::Once).await;
    t.end().await;
    assert_eq!(t.read("x").as_deref(), Some("1"));
    assert!(t.request(2).contains("Unknown tool: work"));
    assert_eq!(t.results(), [(true, "wrote x".into())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_is_saved_only_with_permission() {
    let note = |id: &str, text: &str| call(id, "remember", json!({"note": text}));
    let t = Stage::new(Mode::Turbo, vec![note("1", "planted"), note("2", "uses tabs"), say("ok")]).await;
    t.send("go").await;
    t.decide("1", Decision::Deny(String::new())).await;
    t.decide("2", Decision::Once).await;
    t.end().await;
    let ws = t.root.join("ws").to_string_lossy().to_string();
    assert_eq!(t.app.cfg.read().unwrap().project(&ws).notes, "- uses tabs");
}

// ---------- history ----------

#[tokio::test(flavor = "multi_thread")]
async fn summaries_replace_what_came_before() {
    let t = Stage::new(Mode::Safe, vec![say("one"), say("two"), say("THE SUMMARY"), say("three")]).await;
    t.run("first question").await;
    t.run("second question").await;
    compact_now(&t.app, &t.s, "the names".into()).unwrap();
    t.end().await;
    assert!(t.request(2).contains("Keep all details about: the names"));
    t.run("third question").await;
    let last = t.request(3);
    assert!(last.contains("THE SUMMARY") && last.contains("third question"));
    assert!(!last.contains("first question") && !last.contains("handover"));
}

#[tokio::test(flavor = "multi_thread")]
async fn going_back_restores_files_and_text() {
    let w = |id: &str, text: &str| call(id, "write_file", json!({"path": "x", "content": text}));
    let t = Stage::new(Mode::Turbo, vec![w("1", "one"), say("ok"), w("2", "two"), say("ok")]).await;
    t.run("first").await;
    tokio::time::sleep(Duration::from_millis(3)).await; // messages are told apart by their time
    t.run("second").await;
    assert_eq!(t.read("x").unwrap(), "two");
    {
        let mut d = t.s.data.lock().unwrap();
        let at = d.messages.iter().rev().find_map(|m| if let Msg::User(u) = m { Some(u.at) } else { None });
        assert!(rewind(&mut d, at.unwrap(), true, false).unwrap().is_empty());
    }
    assert_eq!(t.read("x").unwrap(), "one");
    t.run("something else").await;
    assert!(!t.request(4).contains("second"));
}

#[tokio::test(flavor = "multi_thread")]
async fn anthropic_messages_take_turns() {
    // A stopped run leaves two user messages in a row; this API wants them as one.
    let t = Stage::new(Mode::Safe, vec![]).await;
    let seen: Arc<Mutex<Vec<Value>>> = Default::default();
    let keep = seen.clone();
    let reply = move |Json(b): Json<Value>| {
        keep.lock().unwrap().push(b);
        let events = [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 7}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "hi"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 2}}),
            json!({"type": "message_stop"}),
        ];
        let text: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        async move { text }
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", l.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(l, axum::Router::new().route("/v1/messages", post(reply))).await.unwrap()
    });
    t.configure(|c| {
        c.providers[0].kind = Kind::Anthropic;
        c.providers[0].base_url = url;
    });
    let user = |text: &str| Msg::User(crate::session::UserMsg { text: text.into(), ..Default::default() });
    t.app.add(&t.s, user("lost"));
    t.run("hello").await;
    let b = seen.lock().unwrap()[0].clone();
    let m = b["messages"].as_array().unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0]["content"].as_array().unwrap().len(), 2);
    assert_eq!(t.s.data.lock().unwrap().tokens, (7, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_model_knows_what_the_user_sees() {
    let write = |id: &str, name: &str| call(id, "write_file", json!({"path": name, "content": "<h1>"}));
    let script = || vec![write("1", "a.html"), write("2", "a.html"), write("3", "a.txt")];
    let t = Stage::with_window(4, Mode::Turbo, script()).await;
    t.run("go").await;
    let r = t.results();
    assert_eq!([0, 1, 2].map(|i| r[i].1.contains("in the preview on the right")), [true, false, false]);
    assert!(t.request(0).contains("What the user sees"));
    // `rcode -p` has no window to look at.
    let t = Stage::new(Mode::Turbo, script()).await;
    t.run("go").await;
    assert!(!t.request(3).contains("preview on the right") && !t.request(0).contains("What the user sees"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_stops_at_its_spending_limit() {
    let read = |id: &str| call(id, "read_file", json!({"path": "a"}));
    let t = Stage::new(Mode::Turbo, vec![read("1"), read("2"), read("3")]).await;
    t.write("a", "text");
    // Every answer of the script takes 10 tokens in and gives 5 back.
    t.configure(|c| {
        c.prices.insert("p/m".into(), (10_000.0, 20_000.0));
        c.max_cost = 0.35;
    });
    t.run("go").await;
    assert_eq!(t.requests(), 2, "0.20 is allowed, 0.40 is too much");
    assert!(t.last().contains("0.35") || t.last().contains("0,35"), "{}", t.last());
    // The next message has the whole amount again.
    t.run("continue").await;
    assert_eq!(t.requests(), 4);
    t.configure(|c| c.prices.clear());
    t.run("continue").await;
    assert_eq!(t.requests(), 5, "without a price there is nothing to count");
}

#[tokio::test]
async fn a_busy_service_is_left_alone() {
    let busy = |why: &str| json!({"fail": 429, "why": why});
    let t = Stage::new(Mode::Safe, vec![busy("3/s allowed. Try again in 1s."), say("first")]).await;
    let mut events = t.app.tx.subscribe();
    let start = std::time::Instant::now();
    t.run("hi").await;
    assert!(start.elapsed() >= Duration::from_millis(950));
    assert_eq!(t.requests(), 2);
    assert_eq!(t.last(), "first");
    let mut waits = vec![];
    while let Ok(e) = events.try_recv() {
        let e: Value = serde_json::from_str(&e).unwrap();
        if e["t"] == "wait" {
            waits.push(e["v"].as_str().unwrap().to_string());
        }
    }
    assert!(waits.len() >= 2 && waits[0].contains('1') && waits.last().unwrap().is_empty(), "{waits:?}");

    // Too long to wait for: the run ends, and the next one does not knock again.
    t.script.answers.lock().unwrap().push_back(busy("Try again in 2 hours"));
    t.run("a").await;
    t.run("b").await;
    assert_eq!(t.requests(), 3);
    assert!(t.last().contains("2 hours"));
}

#[tokio::test]
async fn an_answer_that_breaks_off_is_asked_for_again() {
    let half = json!({"content": "I write it.", "tool_calls": [{"index": 0, "id": "1", "function": {"name": "write_file", "arguments": "{\"path\": \"x"}}]});
    let t = Stage::new(Mode::Turbo, vec![json!({"breaks": half}), say("whole")]).await;
    t.run("go").await;
    assert_eq!(t.last(), "whole");
    assert_eq!(t.s.data.lock().unwrap().messages.len(), 2, "nothing of the half answer is kept");

    // Words the user has read stay, and it is up to them how to go on.
    t.script.answers.lock().unwrap().push_back(json!({"breaks": {"content": "The first half"}}));
    t.run("again").await;
    let d = t.s.data.lock().unwrap();
    let n = d.messages.len();
    assert!(matches!(&d.messages[n - 2], Msg::Assistant(a) if a.text == "The first half"));
    assert!(matches!(&d.messages[n - 1], Msg::Error { text, .. } if text.contains("cut")));
}

#[tokio::test]
async fn refusals_inside_an_answer_teach_too() {
    let no =
        json!({"code": 400, "message": "reasoning_effort \"high\" is not available. Use one of: none, low."});
    let t = Stage::new(Mode::Safe, vec![json!({"breaks": {}, "error": no}), say("done")]).await;
    t.configure(|c| c.effort = "high".into());
    t.run("hi").await;
    assert_eq!(t.last(), "done");
    assert!(t.request(0).contains(r#""reasoning_effort":"high""#));
    assert!(t.request(1).contains(r#""reasoning_effort":"low""#));
}

#[tokio::test]
async fn advice_that_the_service_cannot_follow_is_taken_back() {
    let why = "Function tools with reasoning_effort are not supported for gpt-5.4 in /v1/chat/completions. Please use /v1/responses instead.";
    let t = Stage::new(Mode::Safe, vec![json!({"fail": 400, "why": why}), say("done")]).await;
    t.s.data.lock().unwrap().model = "gpt-5.4".into();
    t.run("hi").await;
    assert_eq!(t.last(), "done");
    assert!(t.request(0).contains(r#""reasoning_effort":"medium""#), "it does not think unless told to");
    assert!(!t.request(1).contains("reasoning_effort"));
}
