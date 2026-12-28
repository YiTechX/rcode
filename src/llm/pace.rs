//! Leaves a busy service alone for as long as it asks.
//!
//! Small services and free tiers allow a few requests per second or minute, and some of them block
//! accounts that keep knocking. So everything meant for the same model waits together, and then goes
//! out one by one.
use super::{Delta, OnDelta, Request};
use anyhow::{bail, Result};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Distance between two requests to a service that was busy before.
const GAP: Duration = Duration::from_millis(400);

struct Hold {
    until: Instant,
    /// A limit of requests was reached, in contrast to other trouble.
    full: bool,
    why: String,
}

static HOLDS: LazyLock<Mutex<HashMap<String, Hold>>> = LazyLock::new(Default::default);

/// The queue a request belongs to.
pub fn queue(rq: &Request) -> String {
    format!("{} {} {}", rq.provider.base_url, rq.model, rq.provider.api_key)
}

/// Nobody in this queue asks before the time is over.
pub fn hold(queue: &str, seconds: u64, full: bool, why: String) {
    let until = Instant::now() + Duration::from_secs(seconds.min(86_400));
    let mut holds = HOLDS.lock().unwrap();
    if holds.get(queue).is_none_or(|h| h.until < until) {
        holds.insert(queue.into(), Hold { until, full, why });
    }
}

/// Waits until it is our turn. Fails at once if that would take more than `patience` seconds.
pub async fn turn(queue: &str, patience: u64, cancel: &CancellationToken, on: OnDelta<'_>) -> Result<()> {
    let mut waited = None;
    loop {
        let (left, full, why) = {
            let mut holds = HOLDS.lock().unwrap();
            let Some(h) = holds.get_mut(queue) else { return Ok(()) };
            let left = h.until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                h.until = Instant::now() + GAP;
                break;
            }
            if left.as_secs() > patience {
                bail!(h.why.clone());
            }
            (left, h.full, h.why.clone())
        };
        if left > GAP {
            waited = Some(full);
            on(Delta::Wait { seconds: left.as_secs_f32().ceil() as u64, full, why: &why });
        }
        // At most a second at a time, so that the window can count down.
        let nap = tokio::time::sleep(left.min(Duration::from_secs(1)));
        tokio::select! { _ = nap => {}, _ = cancel.cancelled() => bail!("stopped") }
    }
    if let Some(full) = waited {
        on(Delta::Wait { seconds: 0, full, why: "" });
    }
    Ok(())
}
