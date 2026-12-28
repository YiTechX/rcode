//! Token use per hour and model, for the usage page. Stored in `usage.json`, nothing is kept in memory.
use crate::config::write_private;
use crate::llm::Turn;
use crate::session::now;
use crate::App;
use std::collections::BTreeMap;
use std::path::Path;

const HOUR: u64 = 3_600_000;
const KEEP_HOURS: u64 = 24 * 90;

/// Hour since 1970 → "provider id/model" → input, output, cached input, requests.
pub type Table = BTreeMap<u64, BTreeMap<String, [u64; 4]>>;

pub fn load(dir: &Path) -> Table {
    let text = std::fs::read(dir.join("usage.json")).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

fn add(t: &mut Table, hour: u64, key: &str, n: [u64; 4]) {
    t.retain(|h, _| h + KEEP_HOURS > hour);
    let row = t.entry(hour).or_default().entry(key.into()).or_default();
    for (a, b) in row.iter_mut().zip(n) {
        *a += b;
    }
}

impl App {
    pub fn record(&self, provider: &str, model: &str, t: &Turn) {
        let _guard = self.usage.lock().unwrap();
        let mut table = load(&self.dir);
        add(&mut table, now() / HOUR, &format!("{provider}/{model}"), [t.input, t.output, t.cached, 1]);
        let saved = serde_json::to_vec(&table).map_err(anyhow::Error::from);
        if let Err(e) = saved.and_then(|b| write_private(&self.dir.join("usage.json"), &b)) {
            eprintln!("could not save usage: {e}");
        }
    }
}

#[cfg(test)]
#[test]
fn adds_up_and_forgets_old_hours() {
    let mut t = Table::new();
    add(&mut t, 10, "p/a/b", [1, 2, 3, 1]);
    add(&mut t, 10, "p/a/b", [1, 2, 3, 1]);
    assert_eq!(t[&10]["p/a/b"], [2, 4, 6, 2]);
    add(&mut t, 10 + KEEP_HOURS, "p/x", [1, 1, 0, 1]);
    assert_eq!(t.len(), 1);
}
