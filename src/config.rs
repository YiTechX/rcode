//! Persistent settings. API keys live only in this file; the interface receives a masked copy.
use crate::policy::Mode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Wire format a provider speaks.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Openai,
    Anthropic,
}

fn yes() -> bool {
    true
}
fn default_context() -> u64 {
    128_000
}

/// What a provider told us about a model. Zero means unknown.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct ModelInfo {
    pub context: u64,
    /// Dollars per million tokens.
    pub input: f64,
    pub output: f64,
    /// Whether the model accepts images.
    pub vision: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Provider {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub info: BTreeMap<String, ModelInfo>,
    /// Whether images are sent to models the provider says nothing about.
    #[serde(default)]
    pub vision: bool,
    /// Context window used for models the provider gave no size for.
    #[serde(default = "default_context")]
    pub context: u64,
}

impl Provider {
    pub fn masked(&self) -> Value {
        let n = self.api_key.chars().count();
        let hint: String = if n > 10 { self.api_key.chars().skip(n - 4).collect() } else { String::new() };
        json!({
            "id": self.id, "name": self.name, "kind": self.kind, "base_url": self.base_url,
            "models": self.models, "info": self.info, "vision": self.vision, "context": self.context,
            "has_key": n > 0, "key_hint": hint,
        })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url.trim().trim_end_matches('/'), path)
    }

    pub fn host(&self) -> String {
        let url = reqwest::Url::parse(self.base_url.trim()).ok();
        url.and_then(|u| Some(u.host_str()?.to_string())).unwrap_or_default()
    }

    pub fn context_of(&self, model: &str) -> u64 {
        self.info.get(model).map(|i| i.context).filter(|c| *c > 0).unwrap_or(self.context)
    }

    pub fn sees(&self, model: &str) -> bool {
        self.info.get(model).and_then(|i| i.vision).unwrap_or(self.vision)
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct McpServer {
    pub name: String,
    /// A command line, or an http(s) address for a remote server.
    pub command: String,
    /// Environment variables; request headers for a remote server.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// Settings for one workspace. They are kept here and not in the repository,
/// so that a project you downloaded cannot grant itself permissions.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Project {
    /// Notes given to the model with every new task.
    pub notes: String,
    /// Command that runs after a task changed files; a failure goes back to the model.
    pub check: String,
    /// Commands that run without asking, and commands that never run. A trailing `*` matches any arguments.
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

/// A provider id and a model id. Both are empty when unset.
pub type ModelRef = (String, String);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub providers: Vec<Provider>,
    pub provider: String,
    pub model: String,
    /// Model for side jobs such as exploring and commit messages. Unset: the model of the task.
    pub helper: ModelRef,
    /// Model to use when the chosen one does not answer.
    pub fallback: ModelRef,
    /// Prices typed in by the user, in dollars per million input and output tokens.
    pub prices: BTreeMap<String, (f64, f64)>,
    pub mode: Mode,
    pub effort: String,
    pub max_steps: usize,
    /// Dollars a message may cost before the agent stops. Zero for no limit.
    pub max_cost: f64,
    pub max_tokens: u64,
    pub command_timeout: u64,
    /// Shorten old tool output and summarise long conversations early.
    pub saver: bool,
    pub instructions: String,
    pub mcp: Vec<McpServer>,
    /// Tool groups that are turned off: browser, web, explore, ask.
    pub off: Vec<String>,
    /// Names of skills that are turned off.
    pub skills_off: Vec<String>,
    /// brave, tavily, searxng, or empty for no web search.
    pub search_kind: String,
    pub search_key: String,
    pub search_url: String,
    pub browser_path: String,
    pub browser_headless: bool,
    /// Open the window in the browser the user already has running. Saves most of its memory, but
    /// extensions of that browser can see the page.
    pub share_browser: bool,
    pub theme: String,
    /// tr, en, or empty to follow the system.
    pub lang: String,
    pub notify: bool,
    pub sound: bool,
    /// Ask GitHub for new versions of RCode.
    pub update_check: bool,
    /// Install them without asking; they apply at the next start.
    pub auto_update: bool,
    /// Checksum of the own script of the window that the user has allowed to run.
    pub look_script: String,
    /// Number of the Discord application under whose name RCode shows as activity; empty: not at all.
    pub discord_app: String,
    /// The companion in the side bar; empty: none.
    pub pet: String,
    /// What the Discord status shows, of `doing`, `model`, `plan`, `files`, `tasks`, `project`, `time`,
    /// `logo` and `buttons`.
    pub discord_show: Vec<String>,
    pub workspaces: Vec<String>,
    pub projects: BTreeMap<String, Project>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            providers: vec![],
            provider: String::new(),
            model: String::new(),
            helper: Default::default(),
            fallback: Default::default(),
            prices: Default::default(),
            mode: Mode::Safe,
            effort: String::new(),
            max_steps: 60,
            max_cost: 0.0,
            max_tokens: 32_000,
            command_timeout: 120,
            saver: true,
            instructions: String::new(),
            mcp: vec![],
            off: vec![],
            skills_off: vec![],
            search_kind: String::new(),
            search_key: String::new(),
            search_url: String::new(),
            browser_path: String::new(),
            browser_headless: true,
            share_browser: false,
            theme: "dark".into(),
            lang: String::new(),
            notify: false,
            sound: false,
            update_check: true,
            auto_update: true,
            look_script: String::new(),
            discord_app: String::new(),
            pet: String::new(),
            // The name of the project only when the user wants it.
            discord_show: ["doing", "model", "plan", "files", "tasks", "time", "logo", "buttons"]
                .map(String::from)
                .into(),
            workspaces: vec![],
            projects: Default::default(),
        }
    }
}

impl Config {
    /// Dollars per million input and output tokens. Zero if nobody knows.
    pub fn price(&self, p: &Provider, model: &str) -> (f64, f64) {
        let own = self.prices.get(&format!("{}/{model}", p.id)).copied();
        own.or_else(|| p.info.get(model).map(|i| (i.input, i.output))).unwrap_or_default()
    }

    pub fn load(dir: &Path) -> anyhow::Result<Config> {
        match std::fs::read_to_string(dir.join("config.json")) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| {
                anyhow::anyhow!(crate::msg!(
                    "config.json okunamadı ({e}). Dosyayı düzelt veya başka yere taşı.",
                    "config.json could not be read ({e}). Fix the file or move it away."
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        write_private(&dir.join("config.json"), &serde_json::to_vec_pretty(self)?)
    }

    /// The settings without any secret, for the interface.
    pub fn public(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        v["providers"] = self.providers.iter().map(Provider::masked).collect();
        v["search_key"] = "".into();
        v["has_search_key"] = (!self.search_key.is_empty()).into();
        // Values of environment variables may be secret; only their names leave.
        v["mcp"] = self
            .mcp
            .iter()
            .map(|m| {
                let names: Vec<&String> = m.env.keys().collect();
                json!({"name": m.name, "command": m.command, "enabled": m.enabled, "env": names})
            })
            .collect();
        v
    }

    /// Puts a workspace at the top of the recent list.
    pub fn remember(&mut self, ws: &str) {
        self.workspaces.retain(|w| w != ws);
        self.workspaces.insert(0, ws.into());
        self.workspaces.truncate(12);
    }

    pub fn project(&self, ws: &str) -> Project {
        self.projects.get(ws).cloned().unwrap_or_default()
    }
}

/// Writes atomically, readable by the owner only.
pub fn write_private(path: &Path, data: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The user's own folder.
pub fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|p| !p.as_os_str().is_empty())
}

/// Settings and tasks are kept in `rcode`, in the folder the system has for settings.
pub fn data_dir() -> PathBuf {
    let var = |k| std::env::var_os(k).map(PathBuf::from);
    if let Some(own) = var("RCODE_HOME") {
        return own;
    }
    let place = if cfg!(windows) {
        var("APPDATA").or_else(|| Some(home()?.join("AppData").join("Roaming")))
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").filter(|p| p.is_absolute()).or_else(|| Some(home()?.join(".config")))
    };
    place.unwrap_or_else(|| ".".into()).join("rcode")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_view_has_no_secret() {
        let c = Config {
            providers: vec![Provider { api_key: "sk-secret-1234567890".into(), ..Default::default() }],
            search_key: "search-secret".into(),
            mcp: vec![McpServer {
                env: [("TOKEN".into(), "mcp-secret".into())].into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let s = c.public().to_string();
        assert!(!s.contains("secret"), "{s}");
        assert!(s.contains("7890") && s.contains("TOKEN"));
    }

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let c: Config = serde_json::from_str(r#"{"model":"m","from_the_future":1}"#).unwrap();
        assert_eq!((c.model.as_str(), c.max_steps, c.saver), ("m", 60, true));
    }
}
