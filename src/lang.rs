//! Interface language.
//!
//! Every message shown to the user keeps its Turkish and English text side by side where it is used:
//! `msg!("{n} dosya", "{n} files")`. Text written for the model is always English.
use std::sync::atomic::{AtomicBool, Ordering};

static TURKISH: AtomicBool = AtomicBool::new(false);

/// Accepts a config value, a `LANG` variable or an `Accept-Language` header.
pub fn set(code: &str) {
    TURKISH.store(code.trim_start().to_ascii_lowercase().starts_with("tr"), Ordering::Relaxed);
}

pub fn turkish() -> bool {
    TURKISH.load(Ordering::Relaxed)
}

/// Name of the interface language, for prompts that ask the model to answer in it.
pub fn name() -> &'static str {
    pick("Turkish", "English")
}

pub fn pick(tr: &'static str, en: &'static str) -> &'static str {
    if turkish() {
        tr
    } else {
        en
    }
}

/// `format!` with a Turkish and an English pattern.
#[macro_export]
macro_rules! msg {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::turkish() { format!($tr $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
