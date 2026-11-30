//! Elevated helpers: `--elevated-kill` and `--elevated-scan` run in a copy of this exe
//! started with the `runas` verb, so the UI process itself never needs administrator rights.

use std::ffi::c_void;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, GetProcessId, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, SW_HIDE, WM_COPYDATA};

use crate::console::say;
use crate::scan;
use crate::wire;

pub static EXPECTED_PID: AtomicU32 = AtomicU32::new(0);

const WAIT_KILL: Duration = Duration::from_secs(60);
const WAIT_SCAN: Duration = Duration::from_secs(120);
const REPLY_TIMEOUT_MS: u32 = 10_000;
const ERROR_CANCELLED: i32 = 1223;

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

// The result goes back to the UI window as WM_COPYDATA; the UI accepts it through a UIPI message filter.
pub fn scan_reply(path: &str, reply: isize) -> i32 {
    let result = match scan::scan(path) {
        Ok(r) => r,
        Err(e) => {
            say(&e);
            return 1;
        }
    };
    let bytes = wire::encode(unsafe { GetCurrentProcessId() }, &result);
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

pub fn scan_as_admin(path: &str, reply: isize) -> Result<(), String> {
    let h = run_as(&format!("--elevated-scan \"{path}\" --reply {reply:x}"))?;
    EXPECTED_PID.store(unsafe { GetProcessId(h) }, std::sync::atomic::Ordering::SeqCst);
    let code = wait_exit(h, WAIT_SCAN);
    EXPECTED_PID.store(0, std::sync::atomic::Ordering::SeqCst);
    match code {
        Some(0) => Ok(()),
        Some(_) => Err("elevated scan failed".into()),
        None => Err("elevated scan did not finish in time".into()),
    }
}
