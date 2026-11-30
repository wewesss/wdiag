//! Console output for a GUI-subsystem binary: writes to the redirected stdout if any,
//! otherwise attaches to the parent console. Used by the flags meant for scripts.

use std::io::Write;

use windows::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE};

pub fn say(text: &str) {
    let line = format!("{text}\r\n");
    let piped = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }.is_ok_and(|h| !h.is_invalid() && !h.0.is_null());
    if piped {
        let _ = std::io::stdout().write_all(line.as_bytes());
        return;
    }
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    if let Ok(mut con) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
        let _ = con.write_all(line.as_bytes());
    }
}
