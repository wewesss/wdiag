//! The only code that touches the network: WinHTTP (a system component, loaded only when a
//! request is made) on a background thread, at most one GitHub check per 24 h and only when
//! the user turned "Connect to GitHub" on. It refreshes the translation cache and looks for a
//! newer release; nothing here ever blocks the replacement window.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_ETAG, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateWaitableTimerW, SetEvent, SetWaitableTimer, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::i18n;
use crate::install::Opts;
use crate::lang;
use crate::settings::Settings;
use crate::trace;
use crate::update;

pub const VERSION: &str = env!("WDIAG_VERSION");
pub const WM_STATE: u32 = 0x8000 + 0x40;

const TIMEOUT_MS: i32 = 5000;
const DAY: u64 = 24 * 60 * 60;
const STARTUP_GRACE_MS: u32 = 5000;
const TOTAL_BOUND: Duration = Duration::from_secs(120);
const MAX_JSON: usize = 256 * 1024;

#[derive(Clone)]
pub struct Endpoints {
    pub api: String,
    pub download: String,
    pub lang: String,
    pub plain_http: bool,
}

impl Endpoints {
    pub fn from_opts(o: &Opts) -> Endpoints {
        let default = Endpoints {
            api: "https://api.github.com".into(),
            download: "https://github.com".into(),
            lang: "https://raw.githubusercontent.com/wewesss/wdiag/main/lang".into(),
            plain_http: false,
        };
        Endpoints {
            api: o.update_base_url.clone().unwrap_or(default.api),
            download: o.update_base_url.clone().unwrap_or(default.download),
            lang: o.lang_base_url.clone().unwrap_or(default.lang),
            plain_http: o.update_base_url.is_some() || o.lang_base_url.is_some(),
        }
    }

    pub fn latest_url(&self) -> String {
        format!("{}/repos/wewesss/wdiag/releases/latest", self.api.trim_end_matches('/'))
    }

    pub fn asset_url(&self, tag: &str, name: &str) -> String {
        format!("{}/wewesss/wdiag/releases/download/{tag}/{name}", self.download.trim_end_matches('/'))
    }

    pub fn lang_url(&self, code: &str) -> String {
        format!("{}/{code}.toml", self.lang.trim_end_matches('/'))
    }
}

pub struct Reply {
    pub status: u32,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split(url: &str, plain_http: bool) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://").filter(|_| plain_http)?),
    };
    let (authority, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(a, p)| (a, format!("/{p}")));
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    (!host.is_empty() && !host.contains('@')).then(|| (secure, host.to_string(), port, path))
}

pub fn get(url: &str, plain_http: bool, etag: Option<&str>, max: usize) -> Option<Reply> {
    let (secure, host, port, path) = split(url, plain_http)?;
    let deadline = Instant::now() + TOTAL_BOUND;
    unsafe {
        let agent = HSTRING::from(format!("wdiag/{VERSION}"));
        let session = Handle(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS).ok()?;
        let connection = Handle(WinHttpConnect(session.0, &HSTRING::from(host), port, 0));
        if connection.0.is_null() {
            return None;
        }
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            &HSTRING::from("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        ));
        if request.0.is_null() {
            return None;
        }
        let headers: Option<Vec<u16>> = etag.map(|e| format!("If-None-Match: {e}\r\n").encode_utf16().collect());
        WinHttpSendRequest(request.0, headers.as_deref(), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
        .ok()?;
        let mut tag = vec![0u16; 256];
        let mut tag_len = (tag.len() * 2) as u32;
        let etag = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_ETAG,
            PCWSTR::null(),
            Some(tag.as_mut_ptr() as *mut c_void),
            &mut tag_len,
            std::ptr::null_mut(),
        )
        .ok()
        .map(|_| String::from_utf16_lossy(&tag[..tag_len as usize / 2]));
        let mut body = Vec::new();
        if status == 200 {
            let mut chunk = [0u8; 8192];
            loop {
                let mut read = 0u32;
                WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut c_void, chunk.len() as u32, &mut read).ok()?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > max || Instant::now() > deadline {
                    return None;
                }
            }
        }
        Some(Reply { status, etag, body })
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);

pub fn available() -> Option<String> {
    AVAILABLE.lock().ok().and_then(|g| g.clone())
}

fn set_available(v: Option<String>) {
    if let Ok(mut g) = AVAILABLE.lock() {
        *g = v;
    }
}

pub fn restore_available(settings: &Settings) {
    let newer = settings.latest().filter(|v| update::newer(v, VERSION));
    set_available(newer);
}

fn cache_write(path: &std::path::Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("part");
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn fetch_languages(cfg: &NetCfg) {
    let mut codes = i18n::candidates(cfg.settings.language().as_deref());
    for c in i18n::cached_languages(&cfg.dir) {
        if !codes.contains(&c) {
            codes.push(c);
        }
    }
    for code in codes {
        if !cfg.settings.network() {
            return;
        }
        let file = i18n::file_of(&cfg.dir, &code);
        let tag_file = file.with_extension("etag");
        let have = std::fs::read_to_string(&tag_file).ok().filter(|_| file.is_file());
        let Some(r) = get(&cfg.endpoints.lang_url(&code), cfg.endpoints.plain_http, have.as_deref(), lang::MAX_FILE) else {
            continue;
        };
        if r.status == 200 && lang::from_bytes(&r.body).is_some() {
            cache_write(&file, &r.body);
            match &r.etag {
                Some(e) => cache_write(&tag_file, e.as_bytes()),
                None => {
                    let _ = std::fs::remove_file(&tag_file);
                }
            }
        }
    }
}

fn check_release(cfg: &NetCfg) {
    let Some(r) = get(&cfg.endpoints.latest_url(), cfg.endpoints.plain_http, None, MAX_JSON) else { return };
    if r.status != 200 {
        return;
    }
    let newer = update::latest_tag(&r.body).and_then(|t| update::tag_version(&t)).filter(|v| update::newer(v, VERSION));
    cfg.settings.set_latest(newer.as_deref());
    set_available(newer);
}

#[derive(Clone)]
pub struct NetCfg {
    pub settings: Settings,
    pub dir: PathBuf,
    pub endpoints: Endpoints,
    pub notify: isize,
}

static WAKE: AtomicIsize = AtomicIsize::new(0);
static MANUAL: AtomicBool = AtomicBool::new(false);

pub fn wake() {
    let h = WAKE.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(h as *mut c_void));
        }
    }
}

pub fn check_now() {
    MANUAL.store(true, Ordering::SeqCst);
    wake();
}

fn run_check(cfg: &NetCfg) {
    cfg.settings.set_last_check(unix_now());
    trace::event("net-check");
    fetch_languages(cfg);
    if cfg.settings.network() {
        check_release(cfg);
    }
    trace::event(&format!("net-done available={}", available().unwrap_or_default()));
    unsafe {
        let _ = PostMessageW(Some(HWND(cfg.notify as *mut c_void)), WM_STATE, WPARAM(0), LPARAM(0));
    }
}

fn arm(timer: HANDLE, in_secs: u64) {
    let due = ((unix_now() + in_secs + 11_644_473_600) * 10_000_000) as i64;
    unsafe {
        let _ = SetWaitableTimer(timer, &due, 0, None, None, false);
    }
}

fn worker(cfg: NetCfg, wake: HANDLE) {
    let Ok(timer) = (unsafe { CreateWaitableTimerW(None, true, PCWSTR::null()) }) else { return };
    let mut first = true;
    loop {
        let enabled = cfg.settings.network();
        let manual = MANUAL.swap(false, Ordering::SeqCst) && enabled;
        let due_in = (cfg.settings.last_check() + DAY).saturating_sub(unix_now());
        if enabled && (manual || due_in == 0) {
            if first && !manual && unsafe { WaitForSingleObject(wake, STARTUP_GRACE_MS) }.0 == 0 {
                first = false;
                continue;
            }
            first = false;
            run_check(&cfg);
            continue;
        }
        first = false;
        let handles = if enabled {
            arm(timer, due_in);
            vec![timer, wake]
        } else {
            vec![wake]
        };
        unsafe { WaitForMultipleObjects(&handles, false, u32::MAX) };
    }
}

pub fn start(cfg: NetCfg) {
    let Ok(event) = (unsafe { CreateEventW(None, false, false, PCWSTR::null()) }) else { return };
    WAKE.store(event.0 as isize, Ordering::SeqCst);
    let raw = event.0 as isize;
    std::thread::spawn(move || worker(cfg, HANDLE(raw as *mut c_void)));
}
