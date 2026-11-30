//! Per-user install, update, uninstall and status: copies the exe and the embedded hook DLL
//! under `%LOCALAPPDATA%\Programs\wdiag`, writes the `HKCU` keys (Run, Uninstall entry,
//! copy-hook registration) and restarts Explorer so it loads or drops the hook.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING, PCWSTR};
use windows::Win32::UI::Controls::{
    TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_COMMON_BUTTON_FLAGS, TASKDIALOG_FLAGS, TDCBF_CANCEL_BUTTON,
    TDCBF_OK_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TD_ERROR_ICON, TD_INFORMATION_ICON,
};
use windows_registry::CURRENT_USER;

use crate::console::say;
use crate::i18n::{t, tf};
use crate::net::VERSION;
use crate::proto::CLSID_STR as CLSID;
use crate::settings::Settings;
use crate::{restart, update, watcher, Args};

const DLL_NAME: &str = "wdiag_hook.dll";
const HANDLER: &str = "wdiag";
const NAME: &str = "wdiag";
const MAX_VERSIONS: u32 = 100;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const STOP_BOUND: Duration = Duration::from_secs(8);
const COPY_BOUND: Duration = Duration::from_secs(8);
const DLL_BOUND: Duration = Duration::from_secs(4);
const IDOK: i32 = 1;

static HOOK_DLL: &[u8] = include_bytes!(env!("WDIAG_HOOK_DLL"));

#[derive(Default, Clone)]
pub struct Opts {
    pub quiet: bool,
    pub no_restart: bool,
    pub root: Option<PathBuf>,
    pub reg_root: Option<String>,
    pub prefix: Option<String>,
    pub hint_dir: Option<String>,
    pub update_base_url: Option<String>,
    pub lang_base_url: Option<String>,
    pub update_pubkey: Option<String>,
    pub test_log: Option<String>,
}

impl Opts {
    pub fn from_args(args: &Args) -> Opts {
        Opts {
            quiet: args.has("--quiet"),
            no_restart: args.has("--no-explorer-restart"),
            root: args.get("--install-root").map(PathBuf::from),
            reg_root: args.get("--reg-root"),
            prefix: args.get("--only-name-prefix"),
            hint_dir: args.get("--test-hint-dir"),
            update_base_url: args.get("--update-base-url"),
            lang_base_url: args.get("--lang-base-url"),
            update_pubkey: args.get("--update-pubkey"),
            test_log: args.get("--test-log"),
        }
    }

    pub fn child_args(&self) -> Vec<String> {
        let mut a = Vec::new();
        let mut pair = |k: &str, v: Option<String>| {
            if let Some(v) = v {
                a.extend([k.to_string(), v]);
            }
        };
        pair("--install-root", self.root.as_ref().map(|r| r.to_string_lossy().into_owned()));
        pair("--reg-root", self.reg_root.clone());
        pair("--only-name-prefix", self.prefix.clone());
        pair("--test-hint-dir", self.hint_dir.clone());
        pair("--update-base-url", self.update_base_url.clone());
        pair("--lang-base-url", self.lang_base_url.clone());
        pair("--update-pubkey", self.update_pubkey.clone());
        pair("--test-log", self.test_log.clone());
        if self.quiet {
            a.push("--quiet".to_string());
        }
        if self.no_restart {
            a.push("--no-explorer-restart".to_string());
        }
        a
    }

    pub fn settings(&self) -> Settings {
        Settings::new(self.reg_root.as_deref())
    }

    fn command_suffix(&self) -> String {
        let mut s = String::new();
        if let Some(r) = &self.root {
            s.push_str(&format!(" --install-root \"{}\"", r.display()));
        }
        if let Some(g) = &self.reg_root {
            s.push_str(&format!(" --reg-root \"{g}\""));
        }
        s
    }
}

struct Layout {
    dir: PathBuf,
    run: String,
    run_once: String,
    uninstall: String,
    classes: String,
    tag: String,
}

fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

impl Layout {
    fn new(o: &Opts) -> Result<Layout, String> {
        let dir = match &o.root {
            Some(r) => r.clone(),
            None => std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .ok_or_else(|| "LOCALAPPDATA is not set".to_string())?
                .join("Programs")
                .join(NAME),
        };
        let (run, run_once, uninstall, classes) = match &o.reg_root {
            Some(r) => (format!(r"{r}\Run"), format!(r"{r}\RunOnce"), format!(r"{r}\Uninstall\{NAME}"), format!(r"{r}\Classes")),
            None => (
                r"Software\Microsoft\Windows\CurrentVersion\Run".to_string(),
                r"Software\Microsoft\Windows\CurrentVersion\RunOnce".to_string(),
                format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{NAME}"),
                r"Software\Classes".to_string(),
            ),
        };
        let tag = match &o.root {
            Some(r) => format!("-{:08x}", fnv(&r.to_string_lossy().to_lowercase())),
            None => String::new(),
        };
        Ok(Layout { dir, run, run_once, uninstall, classes, tag })
    }

    fn exe(&self) -> PathBuf {
        self.dir.join(format!("{NAME}.exe"))
    }

    fn clsid_key(&self) -> String {
        format!(r"{}\CLSID\{CLSID}", self.classes)
    }

    fn inproc_key(&self) -> String {
        format!(r"{}\InprocServer32", self.clsid_key())
    }

    fn handler_key(&self) -> String {
        format!(r"{}\Directory\shellex\CopyHookHandlers\{HANDLER}", self.classes)
    }
}

pub fn install_dir(o: &Opts) -> Option<PathBuf> {
    Layout::new(o).ok().map(|l| l.dir)
}

pub fn watcher_tag(o: &Opts) -> String {
    Layout::new(o).map(|l| l.tag).unwrap_or_default()
}

pub fn is_installed_copy(o: &Opts) -> bool {
    let (Ok(l), Ok(cur)) = (Layout::new(o), std::env::current_exe()) else { return false };
    cur.to_string_lossy().eq_ignore_ascii_case(&l.exe().to_string_lossy())
}

fn dialog(text: &str, detail: &str, icon: PCWSTR, buttons: TASKDIALOG_COMMON_BUTTON_FLAGS, check: Option<&str>) -> (i32, bool) {
    let title = HSTRING::from(NAME);
    let main = HSTRING::from(text);
    let content = HSTRING::from(detail);
    let check_text = check.map(HSTRING::from);
    let mut cfg = TASKDIALOGCONFIG::default();
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.dwFlags = TASKDIALOG_FLAGS(TDF_ALLOW_DIALOG_CANCELLATION.0);
    cfg.dwCommonButtons = buttons;
    cfg.pszWindowTitle = PCWSTR(title.as_ptr());
    cfg.Anonymous1.pszMainIcon = icon;
    cfg.pszMainInstruction = PCWSTR(main.as_ptr());
    cfg.pszContent = PCWSTR(content.as_ptr());
    if let Some(c) = &check_text {
        cfg.pszVerificationText = PCWSTR(c.as_ptr());
    }
    let (mut pressed, mut checked) = (0i32, BOOL(0));
    let _ = unsafe { TaskDialogIndirect(&cfg, Some(&mut pressed), None, Some(&mut checked)) };
    (pressed, checked.as_bool())
}

fn inform(o: &Opts, text: &str, detail: &str) {
    if o.quiet {
        say(text);
        if !detail.is_empty() {
            say(detail);
        }
    } else {
        dialog(text, detail, TD_INFORMATION_ICON, TDCBF_OK_BUTTON, None);
    }
}

fn fail(o: &Opts, text: &str) -> i32 {
    if o.quiet {
        say(text);
    } else {
        dialog(&t("inst.failed"), text, TD_ERROR_ICON, TDCBF_OK_BUTTON, None);
    }
    1
}

pub fn report_failure(o: &Opts, text: &str) {
    if !o.quiet {
        dialog(&t("upd.failed"), text, TD_ERROR_ICON, TDCBF_OK_BUTTON, None);
    }
}

pub fn ask_update(o: &Opts, version: &str) -> bool {
    o.quiet || dialog(&tf("upd.confirm", &[version]), &t("upd.detail"), TD_INFORMATION_ICON, TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON, None).0 == IDOK
}

pub fn notify(o: &Opts, text: &str, detail: &str) {
    if !o.quiet {
        dialog(text, detail, TD_INFORMATION_ICON, TDCBF_OK_BUTTON, None);
    }
}

fn confirm(o: &Opts, text: &str, detail: &str) -> bool {
    o.quiet || dialog(text, detail, TD_INFORMATION_ICON, TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON, None).0 == IDOK
}

fn registered(l: &Layout) -> Option<String> {
    let handler = CURRENT_USER.open(l.handler_key()).ok()?.get_string("").ok()?;
    if handler != CLSID {
        return None;
    }
    CURRENT_USER.open(l.inproc_key()).ok()?.get_string("").ok()
}

fn installed_version(l: &Layout) -> Option<String> {
    let v = CURRENT_USER.open(&l.uninstall).ok()?.get_string("DisplayVersion").ok()?;
    l.exe().is_file().then_some(v)
}

fn place_dll(dir: &Path) -> Result<PathBuf, String> {
    for n in 0..MAX_VERSIONS {
        let name = if n == 0 { DLL_NAME.to_string() } else { format!("wdiag_hook.{n}.dll") };
        let target = dir.join(name);
        if std::fs::read(&target).is_ok_and(|b| b == HOOK_DLL) || std::fs::write(&target, HOOK_DLL).is_ok() {
            return Ok(target);
        }
    }
    Err(format!("no writable destination for the hook DLL in {}", dir.display()))
}

fn copy_self(target: &Path) -> Result<(), String> {
    let cur = std::env::current_exe().map_err(|e| e.to_string())?;
    let end = Instant::now() + COPY_BOUND;
    loop {
        match std::fs::copy(&cur, target) {
            Ok(_) => return Ok(()),
            Err(e) if Instant::now() > end => return Err(format!("cannot write {}: {e}", target.display())),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn register(l: &Layout, o: &Opts, dll: &Path) -> Result<(), String> {
    let e = |e: windows::core::Error| e.to_string();
    let server = CURRENT_USER.create(l.inproc_key()).map_err(e)?;
    server.set_string("", dll.to_string_lossy()).map_err(e)?;
    server.set_string("ThreadingModel", "Apartment").map_err(e)?;
    CURRENT_USER.create(l.handler_key()).map_err(e)?.set_string("", CLSID).map_err(e)?;
    let exe = l.exe();
    let quoted = format!("\"{}\"", exe.display());
    CURRENT_USER.create(&l.run).map_err(e)?.set_string(NAME, &quoted).map_err(e)?;
    let size = (std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0) + HOOK_DLL.len() as u64) / 1024;
    let key = CURRENT_USER.create(&l.uninstall).map_err(e)?;
    key.set_string("DisplayName", NAME).map_err(e)?;
    key.set_string("DisplayVersion", VERSION).map_err(e)?;
    key.set_string("DisplayIcon", exe.to_string_lossy()).map_err(e)?;
    key.set_string("InstallLocation", l.dir.to_string_lossy()).map_err(e)?;
    let suffix = o.command_suffix();
    key.set_string("UninstallString", format!("{quoted} --uninstall{suffix}")).map_err(e)?;
    key.set_string("QuietUninstallString", format!("{quoted} --uninstall --quiet{suffix}")).map_err(e)?;
    key.set_u32("NoModify", 1).map_err(e)?;
    key.set_u32("NoRepair", 1).map_err(e)?;
    key.set_u32("EstimatedSize", size as u32).map_err(e)?;
    Ok(())
}

fn hook_dlls(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("wdiag_hook") && name.ends_with(".dll")
        })
        .map(|e| e.path())
        .collect()
}

fn remove_hook_dlls(dir: &Path, keep: Option<&Path>) {
    for p in hook_dlls(dir) {
        if keep.is_none_or(|k| k != p) {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn start_watcher(o: &Opts, l: &Layout) {
    let _ = Command::new(l.exe()).args(o.child_args()).spawn();
}

fn restart_failed(o: &Opts) -> bool {
    !o.no_restart && restart::explorer().is_err()
}

fn still_running() -> String {
    t("inst.running")
}

fn restart_note(failed: bool, activate: bool) -> String {
    if !failed {
        return String::new();
    }
    t(if activate { "inst.restart_activate" } else { "inst.restart_unload" })
}

fn deploy(o: &Opts, l: &Layout, existing: bool) -> Result<bool, String> {
    if !watcher::stop(&l.tag, STOP_BOUND) {
        return Err(still_running());
    }
    let before = registered(l);
    std::fs::create_dir_all(&l.dir).map_err(|e| e.to_string())?;
    copy_self(&l.exe())?;
    let dll = place_dll(&l.dir)?;
    register(l, o, &dll)?;
    let same = before.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&dll.to_string_lossy()));
    let failed = if existing && same { false } else { restart_failed(o) };
    remove_hook_dlls(&l.dir, Some(&dll));
    start_watcher(o, l);
    Ok(failed)
}

fn finish_deploy(o: &Opts, l: &Layout, existing: bool) -> i32 {
    match deploy(o, l, existing) {
        Ok(restart_failed) => {
            let done = t(if existing { "inst.updated" } else { "inst.installed" });
            inform(o, &done, &restart_note(restart_failed, true));
            0
        }
        Err(e) => fail(o, &e),
    }
}

pub fn run(o: &Opts) -> i32 {
    let l = match Layout::new(o) {
        Ok(l) => l,
        Err(e) => return fail(o, &e),
    };
    let existing = installed_version(&l);
    match existing.as_deref() {
        Some(v) if v == VERSION => {
            if !watcher::is_running(&l.tag) {
                start_watcher(o, &l);
            }
            inform(o, &t("inst.active"), "");
            return 0;
        }
        Some(_) => {}
        None => {
            let (pressed, network) = if o.quiet {
                (IDOK, false)
            } else {
                dialog(
                    &t("inst.confirm"),
                    &t("inst.detail"),
                    TD_INFORMATION_ICON,
                    TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON,
                    Some(&t("inst.network")),
                )
            };
            if pressed != IDOK {
                return 0;
            }
            if !o.quiet {
                o.settings().set_network(network);
            }
        }
    }
    finish_deploy(o, &l, existing.is_some())
}

pub fn update(o: &Opts) -> i32 {
    let l = match Layout::new(o) {
        Ok(l) => l,
        Err(e) => return fail(o, &e),
    };
    let Some(installed) = installed_version(&l) else {
        return fail(o, &t("upd.not_installed"));
    };
    if !update::newer(VERSION, &installed) {
        return fail(o, &tf("upd.not_newer", &[VERSION, &installed]));
    }
    finish_deploy(o, &l, true)
}

fn schedule_delete(dir: &Path) {
    let line = format!("/d /s /c \"ping -n 4 127.0.0.1 >nul & rmdir /s /q \"{}\"\"", dir.display());
    let _ = Command::new("cmd.exe").raw_arg(line).creation_flags(CREATE_NO_WINDOW).spawn();
}

fn dlls_gone_within(dir: &Path, bound: Duration) -> bool {
    let end = Instant::now() + bound;
    loop {
        remove_hook_dlls(dir, None);
        if hook_dlls(dir).is_empty() {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn register_cleanup(l: &Layout) {
    if let Ok(k) = CURRENT_USER.create(&l.run_once) {
        let _ = k.set_string(format!("{NAME}-cleanup"), format!("conhost.exe --headless cmd.exe /c rmdir /s /q \"{}\"", l.dir.display()));
    }
}

pub fn uninstall(o: &Opts) -> i32 {
    let l = match Layout::new(o) {
        Ok(l) => l,
        Err(e) => return fail(o, &e),
    };
    if !confirm(o, &t("uninst.confirm"), &t("uninst.detail")) {
        return 0;
    }
    if !watcher::stop(&l.tag, STOP_BOUND) {
        return fail(o, &still_running());
    }
    if let Ok(run) = CURRENT_USER.options().write().open(&l.run) {
        let _ = run.remove_value(NAME);
    }
    let _ = CURRENT_USER.remove_tree(&l.uninstall);
    let _ = CURRENT_USER.remove_tree(l.handler_key());
    let _ = CURRENT_USER.remove_tree(l.clsid_key());
    o.settings().remove();
    let failed = restart_failed(o);
    let unloaded = dlls_gone_within(&l.dir, DLL_BOUND);
    schedule_delete(&l.dir);
    if !unloaded {
        register_cleanup(&l);
    }
    let mut note = restart_note(failed, false);
    if !unloaded {
        if !note.is_empty() {
            note.push_str("\n\n");
        }
        note.push_str(&t("uninst.leftover"));
    }
    inform(o, &t("uninst.done"), &note);
    0
}

pub fn status(o: &Opts) -> i32 {
    match Layout::new(o).ok().and_then(|l| registered(&l)) {
        Some(p) => {
            say(&format!("installed: {p}"));
            0
        }
        None => {
            say("not installed");
            1
        }
    }
}
