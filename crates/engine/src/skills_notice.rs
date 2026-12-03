//! Deprecated or refused `[skills] always_load` entries, held so the session
//! can tell the user once.
//!
//! The prompt composer is a pure function with no access to the event channel,
//! so it records refusals here and the engine drains them when it next composes.
//! `tracing` alone is not enough: the non-interactive `exec` path installs no
//! subscriber, so a `warn!` there reaches nobody.

use std::sync::Mutex;
use std::sync::OnceLock;

fn slot() -> &'static Mutex<Vec<String>> {
    static REFUSED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    REFUSED.get_or_init(|| Mutex::new(Vec::new()))
}

/// Remember one refused entry. Repeated calls with the same text collapse, so a
/// per-compose caller never grows the list.
pub fn record(refusal: &str) {
    let mut refused = slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !refused.iter().any(|existing| existing == refusal) {
        refused.push(refusal.to_string());
    }
}

/// Take everything recorded since the last drain, leaving the slot empty.
pub fn take() -> Vec<String> {
    let mut refused = slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    std::mem::take(&mut *refused)
}

/// One user-facing sentence for the entries that were not injected, or `None`
/// when nothing was refused.
#[must_use]
pub fn notice(refusals: &[String]) -> Option<String> {
    if refusals.is_empty() {
        return None;
    }
    Some(format!(
        "[skills] always_load did not inject {} entry(s): {}. \
         Fix the name, or clear the [skills.bundled] policy or the /skills choice that excludes it.",
        refusals.len(),
        refusals.join("; ")
    ))
}
