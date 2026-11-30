//! Restarts Explorer through the Restart Manager so open folder windows come back.
//! Only used by install and uninstall, never by the automated runs.

use std::process::Command;
use std::time::{Duration, Instant};

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::RestartManager::{
    RmEndSession, RmRegisterResources, RmRestart, RmShutdown, RmStartSession, CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

use crate::scan;

const SHELL_WAIT: Duration = Duration::from_secs(10);
const SHUTDOWN_ONLY_REGISTERED: u32 = 0x10;

fn session_of(pid: u32) -> Option<u32> {
    let mut s = 0u32;
    unsafe { ProcessIdToSessionId(pid, &mut s) }.ok().map(|_| s)
}

fn shell_pid() -> Option<u32> {
    let tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(tray, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn explorer_processes() -> Vec<RM_UNIQUE_PROCESS> {
    let mine = session_of(unsafe { GetCurrentProcessId() });
    let mut pids: Vec<u32> = scan::pids_named("explorer.exe").into_iter().filter(|p| session_of(*p) == mine).collect();
    if let Some(p) = shell_pid() {
        if !pids.contains(&p) {
            pids.push(p);
        }
    }
    pids.into_iter()
        .filter_map(|pid| {
            let t = scan::process_start(pid)?;
            Some(RM_UNIQUE_PROCESS {
                dwProcessId: pid,
                ProcessStartTime: FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 },
            })
        })
        .collect()
}

fn ensure_shell() {
    let end = Instant::now() + SHELL_WAIT;
    while Instant::now() < end {
        if shell_pid().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = Command::new("explorer.exe").spawn();
}

pub fn explorer() -> Result<(), String> {
    let procs = explorer_processes();
    if procs.is_empty() {
        return Err("no explorer.exe process found".into());
    }
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let started = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    if started.0 != 0 {
        return Err(format!("RmStartSession failed: {}", started.0));
    }
    let result = (|| {
        let registered = unsafe { RmRegisterResources(session, None, Some(&procs), None) };
        if registered.0 != 0 {
            return Err(format!("RmRegisterResources failed: {}", registered.0));
        }
        let down = unsafe { RmShutdown(session, SHUTDOWN_ONLY_REGISTERED, None) };
        let up = unsafe { RmRestart(session, None, None) };
        ensure_shell();
        if down.0 != 0 {
            return Err(format!("RmShutdown failed: {}", down.0));
        }
        if up.0 != 0 {
            return Err(format!("RmRestart failed: {}", up.0));
        }
        Ok(())
    })();
    let _ = unsafe { RmEndSession(session) };
    result
}
