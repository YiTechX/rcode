//! A task: its saved data and its state while running.
use crate::config::write_private;
use crate::policy::Mode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// One tool call requested by the model. `args` is the raw JSON text.
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: String,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct UserMsg {
    /// What the user typed; shown in the conversation.
    pub text: String,
    /// Added for the model only: project instructions, the expanded slash command, attachments.
    pub note: String,
    pub images: Vec<String>,
    /// Name of the slash command, if this came from one.
    pub cmd: String,
    /// Names of the attachments that came with it.
    pub attached: Vec<String>,
    /// Written by RCode itself, such as the output of a failed check.
    pub auto: bool,
    /// Creation time in milliseconds; also identifies the message.
    pub at: u64,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct AssistantMsg {
    pub text: String,
    pub think: String,
    pub calls: Vec<Call>,
    /// What the provider wants back unchanged, such as signed thoughts: the content blocks of an Anthropic
    /// answer, or the extra fields of any other.
    pub raw: Option<Value>,
    /// Provider that wrote it.
    pub by: String,
    pub at: u64,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct ToolMsg {
    pub call: String,
    pub name: String,
    pub content: String,
    pub ok: bool,
    pub meta: Value,
    pub image: Option<String>,
    pub ms: u64,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Msg {
    User(UserMsg),
    Assistant(AssistantMsg),
    Tool(ToolMsg),
    /// The conversation was summarised here. The model only sees what follows.
    Summary {
        text: String,
        at: u64,
    },
    Error {
        text: String,
        at: u64,
    },
    /// Information for the user; never sent to the model.
    Note {
        text: String,
        ok: bool,
        at: u64,
    },
}

/// A file changed by RCode.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Change {
    /// Content before the task touched it; `None` if there was no file.
    pub before: Option<String>,
    /// Content RCode wrote last.
    pub after: String,
}

/// Content of a file before the first edit that followed a user message. Used to go back to that message.
#[derive(Clone, Serialize, Deserialize)]
pub struct Edit {
    /// `at` of the user message.
    pub turn: u64,
    pub path: String,
    pub before: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Step {
    pub text: String,
    pub state: String,
}

/// Everything that is written to `sessions/<id>.json`.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Data {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub mode: Mode,
    pub provider: String,
    pub model: String,
    pub created: u64,
    pub updated: u64,
    pub pinned: bool,
    pub messages: Vec<Msg>,
    pub changes: BTreeMap<String, Change>,
    pub log: Vec<Edit>,
    pub plan: Vec<Step>,
    /// Input and output tokens used so far.
    pub tokens: (u64, u64),
    /// Context size of the last request.
    pub context: u64,
    /// Set when the task works in its own Git worktree: the folder it was split from.
    pub origin: String,
}

pub enum Decision {
    Once,
    /// Do not ask again in this task.
    Always,
    Deny(String),
    /// Answer to a question the model asked.
    Answer(String),
}

pub struct Session {
    pub data: Mutex<Data>,
    pub running: Mutex<Option<CancellationToken>>,
    /// Open approval cards by tool call id.
    pub approvals: Mutex<HashMap<String, (Value, oneshot::Sender<Decision>)>>,
    pub grants: Mutex<HashSet<String>>,
    /// Latest picture of the page this task has open.
    pub shot: Mutex<Option<Value>>,
    /// Notes saved with /remember since the last message.
    pub fresh_notes: Mutex<Vec<String>>,
    /// The current run may not change anything, whatever the mode of the task is.
    pub read_only: AtomicBool,
    /// Whether the messages are in memory. At start only titles are kept.
    pub loaded: AtomicBool,
}

impl Session {
    pub fn new(d: Data) -> Self {
        Session {
            data: Mutex::new(d),
            running: Default::default(),
            approvals: Default::default(),
            grants: Default::default(),
            shot: Default::default(),
            fresh_notes: Default::default(),
            read_only: false.into(),
            loaded: true.into(),
        }
    }

    pub fn id(&self) -> String {
        self.data.lock().unwrap().id.clone()
    }

    pub fn folder(&self) -> std::path::PathBuf {
        self.data.lock().unwrap().workspace.clone().into()
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().unwrap().is_some()
    }

    /// Mode that applies right now.
    pub fn mode(&self) -> Mode {
        if self.read_only.load(Ordering::Relaxed) {
            Mode::Plan
        } else {
            self.data.lock().unwrap().mode
        }
    }

    /// Drops the messages from memory. They are read again by [`Session::load`].
    pub fn unload(&self) {
        let mut d = self.data.lock().unwrap();
        d.messages = Vec::new();
        d.log = Vec::new();
        for c in d.changes.values_mut() {
            *c = Change::default();
        }
        *self.shot.lock().unwrap() = None;
        self.loaded.store(false, Ordering::Release);
    }

    pub fn load(&self, dir: &Path) -> anyhow::Result<()> {
        let mut d = self.data.lock().unwrap();
        if self.loaded.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut n: Data = serde_json::from_slice(&std::fs::read(file(dir, &d.id))?)?;
        heal(&mut n.messages);
        *d = n;
        self.loaded.store(true, Ordering::Release);
        Ok(())
    }

    pub fn save(&self, dir: &Path) {
        if !self.loaded.load(Ordering::Acquire) {
            return;
        }
        let (id, bytes) = {
            let d = self.data.lock().unwrap();
            (d.id.clone(), serde_json::to_vec(&*d))
        };
        let r = bytes.map_err(anyhow::Error::from).and_then(|b| write_private(&file(dir, &id), &b));
        if let Err(e) = r {
            eprintln!("could not save task {id}: {e}");
        }
    }

    /// What the task list needs.
    pub fn meta(&self) -> Value {
        let waiting = !self.approvals.lock().unwrap().is_empty();
        let running = self.is_running();
        let d = self.data.lock().unwrap();
        json!({
            "id": d.id, "title": d.title, "workspace": d.workspace, "origin": d.origin, "mode": d.mode,
            "provider": d.provider, "model": d.model, "created": d.created, "updated": d.updated,
            "pinned": d.pinned, "tokens": d.tokens, "context": d.context, "running": running,
            "waiting": waiting, "plan": d.plan, "changes": d.changes.len(),
        })
    }

    pub fn full(&self) -> Value {
        let mut v = self.meta();
        v["messages"] = self.data.lock().unwrap().messages.iter().map(public).collect();
        v["approvals"] = self.approvals.lock().unwrap().values().map(|a| a.0.clone()).collect();
        v["shot"] = self.shot.lock().unwrap().as_ref().map(shot_info).unwrap_or_default();
        v
    }
}

fn file(dir: &Path, id: &str) -> std::path::PathBuf {
    dir.join("sessions").join(format!("{id}.json"))
}

/// The picture itself stays out of the event queue; the interface asks for it separately.
pub fn shot_info(v: &Value) -> Value {
    json!({"url": v["url"], "title": v["title"], "cursor": v["cursor"], "w": v["w"], "h": v["h"], "n": v["n"]})
}

/// A message without the parts the interface has no use for.
pub fn public(m: &Msg) -> Value {
    let mut v = serde_json::to_value(m).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove("raw");
        o.remove("note");
        if let Msg::Tool(t) = m {
            o.insert("image".into(), t.image.is_some().into());
        }
    }
    v
}

pub fn load_all(dir: &Path) -> Vec<Session> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir.join("sessions")).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        match std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Data>(&b).ok()) {
            Some(d) => {
                let s = Session::new(d);
                s.unload();
                out.push(s);
            }
            None => eprintln!("skipped, could not read: {}", p.display()),
        }
    }
    out
}

/// Finds tasks whose conversation contains the text. Files are read one at a time to keep memory low.
pub fn search(dir: &Path, query: &str) -> Vec<Value> {
    let q = query.to_lowercase();
    let mut out = vec![];
    for e in std::fs::read_dir(dir.join("sessions")).into_iter().flatten().flatten() {
        let Some(d) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Data>(&b).ok())
        else {
            continue;
        };
        let hit = d.messages.iter().rev().find_map(|m| {
            let t = match m {
                Msg::User(u) if !u.auto => &u.text,
                Msg::Assistant(a) => &a.text,
                _ => return None,
            };
            t.lines().find(|l| l.to_lowercase().contains(&q)).map(|l| l.trim().to_string())
        });
        if let Some(line) = hit {
            let at = line.to_lowercase().find(&q).unwrap_or(0);
            let skip = line.char_indices().take_while(|(i, _)| *i < at).count().saturating_sub(30);
            let part: String = line.chars().skip(skip).take(120).collect();
            out.push(json!({"id": d.id, "line": part, "updated": d.updated}));
        }
        if out.len() >= 30 {
            break;
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v["updated"].as_u64()));
    out
}

/// Answers tool calls that never got a result; providers reject a history with open calls.
pub fn heal(msgs: &mut Vec<Msg>) {
    let mut i = 0;
    while i < msgs.len() {
        let Msg::Assistant(a) = &msgs[i] else {
            i += 1;
            continue;
        };
        let calls = a.calls.clone();
        let mut j = i + 1;
        let mut have = HashSet::new();
        while let Some(Msg::Tool(t)) = msgs.get(j) {
            have.insert(t.call.clone());
            j += 1;
        }
        for c in calls.into_iter().filter(|c| !have.contains(&c.id)) {
            let t = ToolMsg {
                call: c.id,
                name: c.name,
                content: "Interrupted before completion.".into(),
                meta: json!({"stopped": true}),
                ..Default::default()
            };
            msgs.insert(j, Msg::Tool(t));
            j += 1;
        }
        i = j;
    }
}

/// Removes a user message and everything after it. With `files`, files RCode changed since then
/// get their earlier content back. If one of them was changed by someone else in the meantime
/// nothing happens and their paths are returned, unless `force` is set.
pub fn rewind(d: &mut Data, at: u64, files: bool, force: bool) -> anyhow::Result<Vec<String>> {
    let i = d
        .messages
        .iter()
        .position(|m| matches!(m, Msg::User(u) if u.at == at && !u.auto))
        .ok_or_else(|| anyhow::anyhow!(crate::msg!("İleti bulunamadı", "Message not found")))?;
    if files {
        let mut todo: BTreeMap<String, Option<String>> = BTreeMap::new();
        for e in d.log.iter().filter(|e| e.turn >= at && d.changes.contains_key(&e.path)) {
            todo.entry(e.path.clone()).or_insert(e.before.clone());
        }
        let now = |p: &str| std::fs::read_to_string(p).ok();
        let touched: Vec<String> = todo
            .keys()
            .filter(|p| now(p).as_deref() != Some(d.changes[*p].after.as_str()))
            .cloned()
            .collect();
        if !touched.is_empty() && !force {
            return Ok(touched);
        }
        for (p, before) in todo {
            restore(Path::new(&p), before.as_deref())?;
            let c = d.changes.get_mut(&p).expect("filtered above");
            if c.before == before {
                d.changes.remove(&p);
            } else {
                c.after = before.unwrap_or_default();
            }
        }
        d.log.retain(|e| e.turn < at);
    }
    d.messages.truncate(i);
    d.context = 0;
    d.plan.clear();
    Ok(vec![])
}

/// Writes earlier content back; `None` means the file did not exist.
pub fn restore(p: &Path, content: Option<&str>) -> std::io::Result<()> {
    match content {
        Some(t) => {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(p, t)
        }
        None if p.exists() => std::fs::remove_file(p),
        None => Ok(()),
    }
}

/// Today's date as YYYY-MM-DD, in UTC.
pub fn today() -> String {
    // Days to civil date, after Howard Hinnant's algorithm.
    let z = (now() / 86_400_000) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The part of the conversation the model sees.
pub fn window(m: &[Msg]) -> &[Msg] {
    &m[m.iter().rposition(|m| matches!(m, Msg::Summary { .. })).unwrap_or(0)..]
}

/// Shortens old tool output in place. It waits until there is enough to gain: changing the history
/// on every step would make the provider's prompt cache useless.
pub fn prune(msgs: &mut [Msg], keep_last: usize, min_gain: usize) -> bool {
    const KEEP: usize = 300;
    let from = msgs.iter().rposition(|m| matches!(m, Msg::Summary { .. })).unwrap_or(0);
    let mut old: Vec<&mut ToolMsg> =
        msgs[from..].iter_mut().filter_map(|m| if let Msg::Tool(t) = m { Some(t) } else { None }).collect();
    // Instructions of a skill stay valid for the whole task.
    old.retain(|t| t.name != "skill");
    old.truncate(old.len().saturating_sub(keep_last));
    let len = |t: &ToolMsg| t.content.chars().count();
    let gain: usize = old.iter().map(|t| len(t).saturating_sub(KEEP * 2)).sum();
    if gain < min_gain {
        return false;
    }
    for t in old {
        if len(t) > KEEP * 2 {
            let head: String = t.content.chars().take(KEEP).collect();
            t.content = format!("{head}\n[older output shortened; run the tool again if you need it]");
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(n: usize) -> Msg {
        let content = "ş".repeat(n);
        Msg::Tool(ToolMsg {
            call: "a".into(),
            content,
            ok: true,
            image: Some("x".into()),
            ..Default::default()
        })
    }
    fn user(text: &str, at: u64) -> Msg {
        Msg::User(UserMsg { text: text.into(), at, ..Default::default() })
    }

    #[test]
    fn prune_waits_for_enough_gain() {
        let len = |m: &Msg| if let Msg::Tool(t) = m { t.content.chars().count() } else { 0 };
        let mut m = vec![tool(5000), tool(5000), tool(5000)];
        assert!(!prune(&mut m, 2, 9_000));
        assert!(prune(&mut m, 2, 4_000));
        assert!(len(&m[0]) < 400 && len(&m[1]) == 5000 && len(&m[2]) == 5000);
        assert!(!prune(&mut m, 2, 1));
        assert_eq!(public(&m[0])["image"], true);
    }

    #[test]
    fn unload_and_load_round_trip() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("sessions")).unwrap();
        let s = Session::new(Data { id: "x".into(), messages: vec![tool(9)], ..Default::default() });
        s.save(t.path());
        s.unload();
        s.save(t.path()); // the empty state must not reach the disk
        assert!(s.data.lock().unwrap().messages.is_empty());
        s.load(t.path()).unwrap();
        assert_eq!(s.data.lock().unwrap().messages.len(), 1);
    }

    #[test]
    fn heal_fills_missing_results() {
        let c = |i: &str| Call { id: i.into(), name: "x".into(), args: "{}".into() };
        let a = AssistantMsg { calls: vec![c("a"), c("b")], ..Default::default() };
        let mut m = vec![Msg::Assistant(a), tool(1), user("next", 0)];
        heal(&mut m);
        assert!(matches!(&m[2], Msg::Tool(t) if t.call == "b"));
        assert!(matches!(&m[3], Msg::User(_)));
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn rewind_restores_files_of_later_turns() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n).to_string_lossy().to_string();
        std::fs::write(p("a"), "3").unwrap();
        std::fs::write(p("new"), "n").unwrap();
        let edit = |turn, path: &str, before: Option<&str>| Edit {
            turn,
            path: p(path),
            before: before.map(Into::into),
        };
        let mut d = Data {
            messages: vec![user("one", 1), user("two", 2), user("three", 3)],
            log: vec![
                edit(1, "a", Some("0")),
                edit(2, "a", Some("1")),
                edit(3, "a", Some("2")),
                edit(3, "new", None),
            ],
            ..Default::default()
        };
        d.changes.insert(p("a"), Change { before: Some("0".into()), after: "3".into() });
        d.changes.insert(p("new"), Change { before: None, after: "n".into() });
        assert!(rewind(&mut d.clone(), 9, true, false).is_err());

        std::fs::write(p("new"), "edited by hand").unwrap();
        assert_eq!(rewind(&mut d, 2, true, false).unwrap(), [p("new")]);
        assert_eq!(d.messages.len(), 3);
        std::fs::write(p("new"), "n").unwrap();

        assert!(rewind(&mut d, 2, true, false).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(p("a")).unwrap(), "1");
        assert!(!t.path().join("new").exists());
        assert_eq!((d.messages.len(), d.changes.len(), d.log.len()), (1, 1, 1));

        rewind(&mut d, 1, true, false).unwrap();
        assert_eq!(std::fs::read_to_string(p("a")).unwrap(), "0");
        assert!(d.changes.is_empty() && d.messages.is_empty());
    }

    #[test]
    fn search_reads_conversations() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("sessions")).unwrap();
        let s = Session::new(Data {
            id: "x".into(),
            messages: vec![user("Fix the Login page", 1)],
            ..Default::default()
        });
        s.save(t.path());
        assert_eq!(search(t.path(), "login")[0]["line"], "Fix the Login page");
        assert!(search(t.path(), "logout").is_empty());
    }

    #[test]
    fn reads_the_first_file_format() {
        let old = r#"{"id":"a","title":"t","workspace":"/w","mode":"safe","provider":"p","model":"m","created":1,"updated":2,
            "messages":[{"role":"user","text":"hi","at":5},{"role":"tool","call":"c","name":"n","content":"x","ok":true}]}"#;
        let d: Data = serde_json::from_str(old).unwrap();
        assert!(matches!(&d.messages[0], Msg::User(u) if u.at == 5 && !u.auto));
        assert_eq!(d.messages.len(), 2);
    }
}
