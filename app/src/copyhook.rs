//! Receiving side of the copy hook: a hidden message-only window that gets `WM_COPYDATA`
//! from the hook DLL loaded in Explorer and keeps a short ring of exact source paths.
//! The watcher looks a path up by process id and leaf name when it spawns the window.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, PostQuitMessage, RegisterClassExW, HWND_MESSAGE, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLOSE, WM_COPYDATA, WM_DESTROY, WNDCLASSEXW,
};

use crate::proto::{COPY_TAG, MAX_CHARS, WATCHER_CLASS};

const MAX_RECORDS: usize = 64;
const TTL: Duration = Duration::from_secs(120);

struct Record {
    at: Instant,
    pid: u32,
    src: String,
}

static RING: Mutex<VecDeque<Record>> = Mutex::new(VecDeque::new());

fn parse(tag_pid: usize, b: &[u8]) -> Option<Record> {
    if (tag_pid >> 32) as u64 != COPY_TAG || b.is_empty() || b.len() % 2 != 0 || b.len() > 2 * MAX_CHARS {
        return None;
    }
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let src = String::from_utf16(&units).ok().filter(|s| !s.contains('\0'))?;
    Some(Record { at: Instant::now(), pid: tag_pid as u32, src })
}

fn push(r: Record) {
    if let Ok(mut ring) = RING.lock() {
        ring.retain(|x| x.at.elapsed() <= TTL);
        ring.push_back(r);
        while ring.len() > MAX_RECORDS {
            ring.pop_front();
        }
    }
}

pub fn lookup(pid: u32, leaf: &str) -> Option<String> {
    let want = leaf.to_lowercase();
    let ring = RING.lock().ok()?;
    ring.iter()
        .rev()
        .find(|r| {
            r.pid == pid
                && r.at.elapsed() <= TTL
                && Path::new(&r.src).file_name().is_some_and(|l| l.to_string_lossy().to_lowercase() == want)
        })
        .map(|r| r.src.clone())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {}
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    let Some(cds) = (lp.0 as *const COPYDATASTRUCT).as_ref() else { return LRESULT(0) };
    if cds.lpData.is_null() || cds.cbData as usize > 2 * MAX_CHARS {
        return LRESULT(0);
    }
    let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
    match parse(cds.dwData, bytes) {
        Some(r) => {
            push(r);
            LRESULT(1)
        }
        None => LRESULT(0),
    }
}

pub fn create_window(title: &str) {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = HSTRING::from(WATCHER_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let _ = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            &HSTRING::from(title),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(inst.into()),
            None,
        );
    }
}
