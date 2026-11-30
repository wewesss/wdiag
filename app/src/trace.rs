//! Test-only event log: when `--test-log <file>` is given, notable events are appended to it
//! so the automated runs can observe things no window shows (tray registration, refusals).

use std::io::Write;
use std::sync::OnceLock;

static FILE: OnceLock<String> = OnceLock::new();

pub fn init(path: Option<String>) {
    if let Some(p) = path {
        let _ = FILE.set(p);
    }
}

pub fn event(text: &str) {
    if let Some(p) = FILE.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{text}");
        }
    }
}
