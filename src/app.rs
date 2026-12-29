//! State shared by everything that runs.
use crate::config::{Config, ModelRef, Provider};
use crate::session::{public, Msg, Session};
use crate::{background, browser, git, mcp, msg, preview};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub struct App {
    /// Settings folder.
    pub dir: PathBuf,
    pub cfg: RwLock<Config>,
    pub sessions: RwLock<HashMap<String, Arc<Session>>>,
    /// Events for the interface, as JSON text.
    pub tx: tokio::sync::broadcast::Sender<Arc<str>>,
    pub http: reqwest::Client,
    pub browser: tokio::sync::Mutex<Option<browser::Browser>>,
    /// Commands that keep running, by pid.
    pub background: Mutex<HashMap<u32, background::Process>>,
    pub previews: preview::Previews,
    /// Commands started by the user in the terminal tab, by task id.
    pub terminals: Mutex<HashMap<String, u32>>,
    pub mcp: tokio::sync::Mutex<HashMap<String, Arc<mcp::Client>>>,
    /// Held while the usage file is updated.
    pub usage: Mutex<()>,
    /// Secret every request must carry.
    pub token: String,
    /// Port of the window; zero if there is none, as with `rcode -p`.
    pub port: u16,
    /// Open windows.
    pub clients: AtomicUsize,
    pub update: Mutex<crate::update::Status>,
    /// The server for a phone, while it is switched on.
    pub phone: Mutex<Option<crate::phone::Phone>>,
}

impl App {
    pub fn new(dir: PathBuf, cfg: Config, http: reqwest::Client, token: String, port: u16) -> App {
        App {
            dir,
            cfg: RwLock::new(cfg),
            sessions: Default::default(),
            tx: tokio::sync::broadcast::channel(512).0,
            http,
            browser: Default::default(),
            background: Default::default(),
            previews: Default::default(),
            terminals: Default::default(),
            mcp: Default::default(),
            usage: Default::default(),
            update: Default::default(),
            phone: Default::default(),
            token,
            port,
            clients: Default::default(),
        }
    }

    pub fn emit(&self, v: Value) {
        let _ = self.tx.send(v.to_string().into());
    }

    /// Adds a note to the memory of the project, or to the instructions that go with every project.
    pub fn remember(&self, s: &crate::session::Session, note: &str, everywhere: bool) -> anyhow::Result<()> {
        let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
        if note.is_empty() {
            anyhow::bail!(crate::msg!("Hatırlanacak notu yaz", "Write what to remember"));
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
        let mut c = self.cfg.write().unwrap();
        let mut new = c.clone();
        let text = match everywhere {
            true => &mut new.instructions,
            false => &mut new.projects.entry(ws).or_default().notes,
        };
        if !text.lines().any(|l| l.trim_start_matches("- ") == note) {
            *text = format!("{}\n- {note}", text.trim_end()).trim_start().into();
            new.save(&self.dir)?;
            *c = new;
            s.fresh_notes.lock().unwrap().push(note);
            self.emit(json!({"t": "config", "config": c.public()}));
        }
        Ok(())
    }

    /// Short message in the corner of the window.
    pub fn notice(&self, text: String) {
        self.emit(json!({"t": "notice", "v": text}));
    }

    pub fn provider(&self, id: &str) -> Option<Provider> {
        self.cfg.read().unwrap().providers.iter().find(|p| p.id == id).cloned()
    }

    /// Provider and model for side jobs: the helper model, or the model of the task.
    pub fn helper(&self, s: &Session) -> Result<(Provider, String)> {
        let own: ModelRef = {
            let d = s.data.lock().unwrap();
            (d.provider.clone(), d.model.clone())
        };
        let set = self.cfg.read().unwrap().helper.clone();
        for (id, model) in [set, own] {
            if let Some(p) = self.provider(&id).filter(|_| !model.is_empty()) {
                return Ok((p, model));
            }
        }
        Err(anyhow!(msg!("Önce Ayarlar'dan bir sağlayıcı ekle.", "Add a provider in Settings first.")))
    }

    /// A task with its messages in memory. Other tasks nobody uses are dropped from memory.
    // The write lock is needed although the map stays the same, see below.
    #[allow(clippy::readonly_write_lock)]
    pub fn session(&self, id: &str) -> Result<Arc<Session>> {
        let map = self.sessions.write().unwrap();
        let s = map.get(id).cloned();
        let s = s.ok_or_else(|| anyhow!(msg!("Görev bulunamadı", "Task not found")))?;
        // With the write lock held, a count of one means that only the map refers to the task.
        // Every change is on disk already.
        for (k, o) in map.iter() {
            if k != id && Arc::strong_count(o) == 1 && o.loaded.load(Ordering::Acquire) {
                o.unload();
            }
        }
        s.load(&self.dir)?;
        Ok(s)
    }

    /// Puts a new task into the list and saves it.
    pub fn insert(&self, s: Session) -> Arc<Session> {
        let s = Arc::new(s);
        self.sessions.write().unwrap().insert(s.id(), s.clone());
        s.save(&self.dir);
        self.meta(&s);
        s
    }

    /// Tells the interface about a message that is already stored.
    pub fn push(&self, s: &Session, m: &Msg) {
        self.emit(json!({"t": "msg", "sid": s.id(), "msg": public(m)}));
    }

    /// Stores a message and tells the interface. Takes the lock of `s.data`.
    pub fn add(&self, s: &Session, m: Msg) {
        s.data.lock().unwrap().messages.push(m.clone());
        self.push(s, &m);
    }

    pub fn meta(&self, s: &Session) {
        self.emit(json!({"t": "meta", "session": self.view(s.meta())}));
    }

    /// Adds what only the app knows: background processes and the Git branch.
    pub fn view(&self, mut v: Value) -> Value {
        let list = self.background.lock().unwrap();
        v["bg"] = list
            .iter()
            .filter(|(_, b)| v["id"] == b.task && b.ended.is_none())
            .map(|(pid, b)| json!({"pid": pid, "cmd": b.cmd, "url": b.url}))
            .collect();
        v["branch"] = json!(v["workspace"].as_str().and_then(|w| git::branch_name(w.as_ref())));
        v
    }
}
