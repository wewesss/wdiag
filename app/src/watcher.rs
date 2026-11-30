//! The resident watcher: listens to window events, finds Explorer `OperationStatusWindow`
//! windows holding a blocked tile and spawns one `--ui` process per tile.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM};
use windows::Win32::System::Com::{CoFreeUnusedLibraries, CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, GetAncestor, GetClassNameW, GetMessageW, GetWindowThreadProcessId,
    IsWindow, IsWindowVisible, PostMessageW, ShowWindowAsync, TranslateMessage, GA_ROOT, HWND_MESSAGE, MSG, SW_HIDE,
    SW_SHOWNA, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE,
};

use crate::copyhook;
use crate::install::{self, Opts};
use crate::proto::WATCHER_CLASS;
use crate::tray;
use crate::uia::Uia;

const EVENT_OBJECT_CREATE: u32 = 0x8000;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_REORDER: u32 = 0x8004;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;

static TX: OnceLock<Sender<isize>> = OnceLock::new();

type Key = (isize, String, String);
type Seen = Arc<Mutex<BTreeMap<Key, bool>>>;

struct Cfg {
    prefix: Option<String>,
    hint_dir: Option<String>,
    ui_args: Vec<String>,
}

fn is_status_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    n == 21 && String::from_utf16_lossy(&buf[..n]) == "OperationStatusWindow"
}

unsafe extern "system" fn hook_proc(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if hwnd.0.is_null() {
        return;
    }
    let mut root = GetAncestor(hwnd, GA_ROOT);
    if root.0.is_null() {
        root = hwnd;
    }
    if is_status_class(root) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(root.0 as isize);
        }
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, _: LPARAM) -> BOOL {
    if is_status_class(hwnd) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(hwnd.0 as isize);
        }
    }
    BOOL(1)
}

fn dialog_pid(hwnd: isize) -> Option<u32> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn spawn_ui(cfg: &Cfg, seen: &Seen, key: Key) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = Command::new(exe);
    cmd.arg("--ui")
        .arg("--hwnd")
        .arg(format!("{:x}", key.0))
        .arg("--name")
        .arg(&key.1)
        .arg("--props")
        .arg(&key.2);
    if let Some(h) = &cfg.hint_dir {
        cmd.arg("--test-hint-dir").arg(h);
    }
    cmd.args(&cfg.ui_args);
    if let Some(src) = dialog_pid(key.0).and_then(|pid| copyhook::lookup(pid, &key.1)) {
        cmd.arg("--src-path").arg(src);
    }
    seen.lock().unwrap().insert(key.clone(), true);
    match cmd.spawn() {
        Ok(mut child) => {
            let seen = seen.clone();
            std::thread::spawn(move || {
                let _ = child.wait();
                after_exit(key, seen);
            });
        }
        Err(_) => {
            seen.lock().unwrap().remove(&key);
        }
    }
}

fn after_exit(key: Key, seen: Seen) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED).ok();
    }
    let hwnd = key.0;
    let h = HWND(hwnd as *mut c_void);
    let was_hidden = unsafe { IsWindow(Some(h)).as_bool() && !IsWindowVisible(h).as_bool() };
    if was_hidden {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    let uia = Uia::new().ok();
    let end = Instant::now() + Duration::from_millis(1500);
    let present = loop {
        let p = uia
            .as_ref()
            .and_then(|u| u.tiles(hwnd).ok())
            .map(|ts| ts.iter().any(|t| t.locked() && t.matches(&key.1, &key.2)))
            .unwrap_or(false);
        if p || !was_hidden || Instant::now() > end {
            break p;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    if was_hidden && !present {
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
    let mut s = seen.lock().unwrap();
    if present {
        s.insert(key, false);
    } else {
        s.remove(&key);
    }
}

// Explorer reuses one OperationStatusWindow for several operations, so a window can hold
// several tiles; each blocked tile is tracked on its own by (window, name, properties).
fn handle(cfg: &Cfg, seen: &Seen, uia: &Uia, hwnd: isize) {
    let tiles = match uia.tiles(hwnd) {
        Ok(t) => t,
        Err(_) => return,
    };
    let current: Vec<Key> = tiles
        .iter()
        .filter(|t| t.locked())
        .map(|t| (hwnd, t.item.clone(), t.props.clone()))
        .collect();
    {
        let mut s = seen.lock().unwrap();
        s.retain(|k, alive| k.0 != hwnd || *alive || current.contains(k));
    }
    for key in current {
        if let Some(p) = &cfg.prefix {
            if !key.1.starts_with(p.as_str()) {
                continue;
            }
        }
        if seen.lock().unwrap().contains_key(&key) {
            continue;
        }
        spawn_ui(cfg, seen, key);
    }
}

fn worker(rx: Receiver<isize>, cfg: Cfg) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED).ok();
    }
    let seen: Seen = Arc::new(Mutex::new(BTreeMap::new()));
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        let start = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(h) => {
                    if !batch.contains(&h) {
                        batch.push(h);
                    }
                    if start.elapsed() > Duration::from_millis(600) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if let Ok(uia) = Uia::new() {
            for h in batch {
                handle(&cfg, &seen, &uia, h);
            }
        }
        unsafe { CoFreeUnusedLibraries() };
    }
}

fn mutex_name(tag: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\wdiag-watcher{tag}"))
}

pub fn is_running(tag: &str) -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &mutex_name(tag)) } {
        Ok(h) => {
            unsafe {
                let _ = CloseHandle(h);
            }
            true
        }
        Err(_) => false,
    }
}

pub fn stop(tag: &str, bound: Duration) -> bool {
    if !is_running(tag) {
        return true;
    }
    let title = HSTRING::from(format!("wdiag{tag}"));
    let class = HSTRING::from(WATCHER_CLASS);
    if let Ok(h) = unsafe { FindWindowExW(Some(HWND_MESSAGE), None, &class, &title) } {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
        }
    }
    let end = Instant::now() + bound;
    while Instant::now() < end {
        if !is_running(tag) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

pub fn run(opts: Opts) -> i32 {
    let tag = install::watcher_tag(&opts);
    let tag = tag.as_str();
    let Ok(_instance) = (unsafe { CreateMutexW(None, false, &mutex_name(tag)) }) else { return 1 };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return 0;
    }
    let (tx, rx) = channel();
    let _ = TX.set(tx);
    let mut ui_args = Vec::new();
    if let Some(r) = &opts.root {
        ui_args.extend(["--install-root".to_string(), r.to_string_lossy().into_owned()]);
    }
    if let Some(g) = &opts.reg_root {
        ui_args.extend(["--reg-root".to_string(), g.clone()]);
    }
    let cfg = Cfg { prefix: opts.prefix.clone(), hint_dir: opts.hint_dir.clone(), ui_args };
    std::thread::spawn(move || worker(rx, cfg));
    if let Some(dir) = install::install_dir(&opts) {
        let _ = std::fs::remove_dir_all(dir.join("update"));
    }
    copyhook::create_window(&format!("wdiag{tag}"));
    let tray_window = tray::create(&opts, &format!("wdiag{tag}"));
    unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        for ev in [EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, EVENT_OBJECT_NAMECHANGE] {
            SetWinEventHook(ev, ev, None, Some(hook_proc), 0, 0, flags);
        }
        let _ = EnumWindows(Some(enum_proc), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Some(h) = tray_window {
        tray::remove(h);
    }
    0
}
