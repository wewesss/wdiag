//! Texts by stable key. The English table below is the only language compiled in and the
//! source of truth for keys; another language comes from a validated `lang/<code>.toml` file
//! in the local cache (see `lang`), key by key, with English as fallback.

use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

use windows::core::PWSTR;
use windows::Win32::Globalization::GetUserPreferredUILanguages;

use crate::lang;

pub const EN: &[(&str, &str)] = &[
    ("btn.terminate", "End and retry"),
    ("btn.retry", "Try again"),
    ("btn.cancel", "Cancel"),
    ("btn.show", "Show Windows dialog"),
    ("btn.admin_kill", "End as administrator"),
    ("btn.admin_scan", "Scan as administrator"),
    ("btn.close", "Close"),
    ("verb.move", "move"),
    ("verb.copy", "copy"),
    ("verb.recycle", "recycle"),
    ("verb.delete", "delete"),
    ("verb.rename", "rename"),
    ("verb.process", "process"),
    ("ui.analyzing", "Analyzing…"),
    ("ui.cannot", "Cannot"),
    ("ui.folder_in_use", "Folder In Use"),
    ("ui.exited", "exited"),
    ("ui.unknown", "unknown"),
    ("ui.ended", "ended"),
    ("ui.still_blocked", "Still blocked: another process holds the item."),
    ("ui.elevation_refused", "Elevation refused."),
    ("ui.path_unknown", "(path not found)"),
    ("ui.path_hint", "The process holding it may run as administrator: scan as administrator to find it."),
    ("ui.path_not_found", "Path not found, even as administrator. The Windows dialog is still available."),
    ("col.process", "Process"),
    ("col.command", "Command line"),
    ("col.parent", "Parent"),
    ("col.reason", "Reason"),
    ("reason.dir", "open directory"),
    ("reason.file", "open file"),
    ("reason.module", "loaded module"),
    ("reason.protected", "(protected)"),
    ("reason.denied", "(access denied)"),
    ("reason.elevated", "(found as administrator)"),
    ("scan.failed", "Scan failed:"),
    ("scan.none", "No holder found among inspectable processes. %1 processes not inspectable."),
    ("scan.one", "1 process holds this item. %1 processes not inspectable."),
    ("scan.many", "%1 processes hold this item. %2 processes not inspectable."),
    ("term.as_admin", " as administrator"),
    ("term.uac", "\n\nWindows will ask for administrator confirmation."),
    ("term.confirm", "End %1 process(es)%2?%3\n\nUnsaved data in these processes will be lost.%4"),
    ("term.status_admin", "Ending as administrator…"),
    ("term.status", "Ending processes…"),
    ("menu.pid", "Copy PID"),
    ("menu.cmd", "Copy command line"),
    ("menu.path", "Copy path"),
    ("menu.location", "Open file location"),
    ("menu.taskmgr", "Open Task Manager"),
    ("panel.progress", "Operation in progress… progress is shown in the Windows window"),
    ("panel.done", "Done"),
    ("panel.cancelled", "Cancelled"),
    ("job.admin_scan", "Scanning as administrator…"),
    ("job.retry", "Retrying…"),
    ("job.cancel", "Cancelling…"),
    ("inst.failed", "wdiag could not finish"),
    ("inst.running", "wdiag is running and did not close."),
    ("inst.restart_activate", "Windows Explorer could not restart by itself: restart it or sign out to activate the extension."),
    ("inst.restart_unload", "Windows Explorer could not restart by itself: restart it or sign out to unload the extension."),
    ("inst.active", "wdiag is active"),
    ("inst.updated", "wdiag is updated"),
    ("inst.installed", "wdiag is installed and active"),
    ("inst.confirm", "Install wdiag for this user?"),
    (
        "inst.detail",
        "wdiag replaces the \"Folder In Use\" dialog with a window that names the process holding the folder.\n\nWindows Explorer will restart: open folder windows reopen and ongoing copies are interrupted.\n\nNo administrator rights are needed.",
    ),
    ("inst.network", "Connect to GitHub for updates and translations"),
    ("uninst.confirm", "Uninstall wdiag?"),
    (
        "uninst.detail",
        "Windows Explorer will restart to unload the extension: open folder windows reopen and ongoing copies are interrupted.",
    ),
    ("uninst.done", "wdiag is uninstalled"),
    ("uninst.leftover", "A file is still in use: the install folder will be removed at your next sign-in."),
    ("upd.not_installed", "wdiag is not installed: there is nothing to update."),
    ("upd.not_newer", "Update refused: version %1 is not newer than the installed version %2."),
    ("upd.confirm", "Update wdiag to version %1?"),
    (
        "upd.detail",
        "The update comes from GitHub and its signature was verified.\n\nWindows Explorer restarts only if the Explorer extension changed.",
    ),
    ("upd.failed", "wdiag could not be updated"),
    ("upd.err.download", "The download failed."),
    ("upd.err.signature", "The signature did not verify: nothing was installed."),
    ("upd.err.version", "The signed version does not match the release or is not newer: nothing was installed."),
    ("tray.header", "wdiag %1 — active"),
    ("tray.update", "Update %1 available — Install"),
    ("tray.check", "Check for updates"),
    ("tray.language", "Language"),
    ("tray.lang_auto", "Auto"),
    ("tray.lang_en", "English"),
    ("tray.network", "Connect to GitHub"),
    ("tray.github", "GitHub — project page"),
    ("tray.report", "Report a problem"),
    ("tray.about", "About"),
    ("tray.uninstall", "Uninstall…"),
    ("tray.quit", "Quit"),
    ("tray.quit_note", "wdiag is stopped until your next sign-in."),
    ("tray.tip", "wdiag %1"),
    ("tray.tip_update", "wdiag %1 — update %2 available"),
    ("about.title", "About wdiag %1"),
    (
        "about.detail",
        "MIT license.\nProject: https://github.com/wewesss/wdiag\nIssues: https://github.com/wewesss/wdiag/issues\n\nNo telemetry. The network is used only when \"Connect to GitHub\" is on: at most one check a day for updates and translations.",
    ),
];

static ACTIVE: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

pub fn english(key: &str) -> Option<&'static str> {
    EN.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

pub fn t(key: &str) -> String {
    if let Ok(g) = ACTIVE.read() {
        if let Some(v) = g.as_ref().and_then(|m| m.get(key)) {
            return v.clone();
        }
    }
    english(key).unwrap_or(key).to_string()
}

pub fn tf(key: &str, args: &[&str]) -> String {
    let text = t(key);
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek().and_then(|d| d.to_digit(10)).filter(|d| c == '%' && *d >= 1) {
            Some(d) => {
                out.push_str(args.get(d as usize - 1).copied().unwrap_or(""));
                chars.next();
            }
            None => out.push(c),
        }
    }
    out
}

pub fn valid_code(code: &str) -> bool {
    (2..=12).contains(&code.len()) && code.starts_with(|c: char| c.is_ascii_alphabetic()) && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn base(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

pub fn is_english(code: &str) -> bool {
    base(code).eq_ignore_ascii_case("en")
}

pub fn ui_languages() -> Vec<String> {
    unsafe {
        let (mut count, mut len) = (0u32, 0u32);
        if GetUserPreferredUILanguages(0x8, &mut count, None, &mut len).is_err() || len == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if GetUserPreferredUILanguages(0x8, &mut count, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_err() {
            return Vec::new();
        }
        buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).filter(|c| valid_code(c)).collect()
    }
}

pub fn candidates(forced: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let langs = match forced {
        Some(f) => vec![f.to_string()],
        None => ui_languages(),
    };
    for l in langs {
        if is_english(&l) {
            break;
        }
        out.push(l.clone());
        if base(&l) != l {
            out.push(base(&l).to_string());
        }
    }
    out
}

pub fn file_of(dir: &Path, code: &str) -> std::path::PathBuf {
    dir.join("lang").join(format!("{code}.toml"))
}

pub fn cached_languages(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir.join("lang"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.strip_suffix(".toml").map(str::to_string)
                })
                .filter(|c| valid_code(c) && !is_english(c))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn load(dir: &Path, forced: Option<&str>) {
    let found = if forced.is_some_and(is_english) {
        None
    } else {
        candidates(forced).iter().find_map(|c| lang::load(&file_of(dir, c)))
    };
    if let Ok(mut g) = ACTIVE.write() {
        *g = found;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique() {
        for (i, (k, _)) in EN.iter().enumerate() {
            assert!(EN.iter().skip(i + 1).all(|(o, _)| o != k), "{k}");
        }
    }

    #[test]
    fn french_file_covers_the_english_table() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../lang/fr.toml")).unwrap();
        let entries = lang::parse(&text).unwrap();
        let kept = lang::from_bytes(text.as_bytes()).unwrap();
        for (k, _) in EN {
            assert!(entries.iter().any(|(e, _)| e == k), "missing in fr.toml: {k}");
            assert!(kept.contains_key(*k), "rejected by validation: {k}");
        }
        assert_eq!(entries.len(), EN.len());
    }

    #[test]
    fn fills_placeholders() {
        assert_eq!(tf("upd.not_newer", &["2.0.0", "1.0.0"]), "Update refused: version 2.0.0 is not newer than the installed version 1.0.0.");
    }
}
