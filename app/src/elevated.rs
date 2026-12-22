//! Elevated helpers: `--elevated-kill`, `--elevated-scan` and `--elevated-find` run in a copy of this exe
//! started with the `runas` verb, so the UI process itself never needs administrator rights.

use std::ffi::c_void;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, GetProcessId, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, SW_HIDE, WM_COPYDATA};

use crate::console::say;
use crate::i18n::t;
use crate::resolve;
use crate::scan;
use crate::uia::digits;
use crate::wire;

pub static EXPECTED_PID: AtomicU32 = AtomicU32::new(0);

const WAIT_KILL: Duration = Duration::from_secs(60);
const WAIT_SCAN: Duration = Duration::from_secs(120);
const REPLY_TIMEOUT_MS: u32 = 10_000;
const ERROR_CANCELLED: i32 = 1223;
const NOT_FOUND: i32 = 3;

pub fn kill(specs: &[String]) -> i32 {
    if specs.is_empty() {
        return 2;
    }
    let mut parsed = Vec::new();
    for s in specs {
        let Some((pid, created)) = s.split_once(':').and_then(|(p, c)| Some((p.parse::<u32>().ok()?, c.parse::<u64>().ok()?)))
        else {
            return 2;
        };
        parsed.push((pid, created));
    }
    let mut code = 0;
    for (pid, created) in parsed {
        if let Err(e) = scan::terminate(pid, Some(created), None) {
            say(&e);
            code = 1;
        }
    }
    code
}

// Hex keeps a display name containing quotes from injecting an argument into the elevated command line.
fn encode_query(title: &str, name: &str, digits: &str) -> String {
    format!("{title}\0{name}\0{digits}").bytes().map(|b| format!("{b:02x}")).collect()
}

fn decode_query(hex: &str) -> Option<(String, String, String)> {
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect::<Option<Vec<_>>>()?;
    let text = String::from_utf8(bytes).ok()?;
    let mut f = text.split('\0');
    let query = (f.next()?.to_string(), f.next()?.to_string(), f.next()?.to_string());
    f.next().is_none().then_some(query)
}

pub fn find_reply(query: &str, reply: isize) -> i32 {
    let Some((title, name, props)) = decode_query(query) else { return 2 };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
    }
    match resolve::held_item(&title, &name, &props) {
        Some(p) => scan_reply(&p.to_string_lossy(), reply),
        None => NOT_FOUND,
    }
}

// The result goes back to the UI window as WM_COPYDATA; the UI accepts it through a UIPI message filter.
pub fn scan_reply(path: &str, reply: isize) -> i32 {
    let result = match scan::scan(path) {
        Ok(r) => r,
        Err(e) => {
            say(&e);
            return 1;
        }
    };
    let bytes = wire::encode(unsafe { GetCurrentProcessId() }, path, &result);
    let data = COPYDATASTRUCT { dwData: wire::TAG, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut c_void };
    let mut answer = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            HWND(reply as *mut c_void),
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            REPLY_TIMEOUT_MS,
            Some(&mut answer),
        )
    };
    if sent.0 != 0 && answer != 0 {
        0
    } else {
        1
    }
}

fn run_as(params: &str) -> Result<HANDLE, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        if e.code().0 & 0xFFFF == ERROR_CANCELLED {
            "cancelled".to_string()
        } else {
            e.to_string()
        }
    })?;
    Ok(info.hProcess)
}

fn wait_exit(h: HANDLE, bound: Duration) -> Option<u32> {
    unsafe {
        let finished = WaitForSingleObject(h, bound.as_millis() as u32).0 == 0;
        let mut code = 0u32;
        let ok = finished && GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok.then_some(code)
    }
}

pub fn kill_as_admin(targets: &[(u32, u64)]) -> Result<(), String> {
    let params = targets.iter().map(|(p, c)| format!("{p}:{c}")).collect::<Vec<_>>().join(" ");
    let h = run_as(&format!("--elevated-kill {params}"))?;
    match wait_exit(h, WAIT_KILL) {
        Some(0) => Ok(()),
        Some(_) => Err("elevated helper refused or failed".into()),
        None => Err("elevated helper did not finish in time".into()),
    }
}

fn reply_as_admin(params: &str) -> Result<Option<u32>, String> {
    let h = run_as(params)?;
    EXPECTED_PID.store(unsafe { GetProcessId(h) }, std::sync::atomic::Ordering::SeqCst);
    let code = wait_exit(h, WAIT_SCAN);
    EXPECTED_PID.store(0, std::sync::atomic::Ordering::SeqCst);
    Ok(code)
}

fn scan_outcome(code: Option<u32>) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(_) => Err("elevated scan failed".into()),
        None => Err("elevated scan did not finish in time".into()),
    }
}

pub fn scan_as_admin(path: &str, reply: isize) -> Result<(), String> {
    scan_outcome(reply_as_admin(&format!("--elevated-scan \"{path}\" --reply {reply:x}"))?)
}

pub fn find_as_admin(title: &str, name: &str, props: &str, reply: isize) -> Result<(), String> {
    let query = encode_query(title, name, &digits(props));
    match reply_as_admin(&format!("--elevated-find {query} --reply {reply:x}"))? {
        Some(c) if c == NOT_FOUND as u32 => Err(t("ui.path_not_found")),
        code => scan_outcome(code),
    }
}

#[cfg(test)]
mod tests;
