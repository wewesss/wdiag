//! Scan: finds the processes that hold a path open (file or directory handles through the
//! extended handle table, loaded modules) and terminates a chosen process safely.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr::{addr_of, null_mut};

use windows::core::{Owned, HSTRING};
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_TYPE_DISK, GETFINALPATHNAMEBYHANDLE_FLAGS, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW, MODULEENTRY32W,
    PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

pub const DIR: u8 = 1;
pub const FILE: u8 = 2;
pub const MODULE: u8 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
struct HandleEntryEx {
    object: *mut c_void,
    pid: usize,
    handle: usize,
    access: u32,
    backtrace: u16,
    type_index: u16,
    attrs: u32,
    reserved: u32,
}

#[repr(C)]
struct HandleInfoEx {
    count: usize,
    reserved: usize,
    handles: [HandleEntryEx; 1],
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    max: u16,
    buffer: *const u16,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
    fn NtQueryInformationProcess(h: HANDLE, class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

#[derive(Clone)]
pub struct Holder {
    pub pid: u32,
    pub exe: String,
    pub image: Option<String>,
    pub cmd: Option<String>,
    pub created: Option<u64>,
    pub parent: Option<(String, u32)>,
    pub kinds: u8,
    pub protected: bool,
    pub can_terminate: bool,
    pub elevated: bool,
}

pub struct ScanResult {
    pub holders: Vec<Holder>,
    pub not_inspectable: usize,
}

struct Proc {
    ppid: u32,
    exe: String,
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn strip_prefix(p: String) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        p
    }
}

fn open_path(p: &str) -> Option<Owned<HANDLE>> {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        CreateFileW(&HSTRING::from(p), 0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None)
            .ok()
            .map(|h| Owned::new(h))
    }
}

fn open_process(access: PROCESS_ACCESS_RIGHTS, pid: u32) -> Option<Owned<HANDLE>> {
    unsafe { OpenProcess(access, false, pid).ok().map(|h| Owned::new(h)) }
}

fn final_path(h: HANDLE) -> Option<String> {
    let flags = GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0);
    let mut buf = vec![0u16; 1024];
    let mut n = unsafe { GetFinalPathNameByHandleW(h, &mut buf, flags) } as usize;
    if n >= buf.len() {
        buf = vec![0u16; n + 1];
        n = unsafe { GetFinalPathNameByHandleW(h, &mut buf, flags) } as usize;
    }
    (n > 0 && n < buf.len()).then(|| strip_prefix(String::from_utf16_lossy(&buf[..n])))
}

fn is_under(path_lower: &str, target_lower: &str) -> bool {
    path_lower == target_lower
        || (path_lower.starts_with(target_lower)
            && (target_lower.ends_with('\\') || path_lower[target_lower.len()..].starts_with('\\')))
}

unsafe fn query_handles() -> Result<Vec<HandleEntryEx>, String> {
    let mut size: usize = 1 << 24;
    loop {
        let mut buf = vec![0u64; size / 8];
        let mut ret = 0u32;
        let st = NtQuerySystemInformation(
            SYSTEM_EXTENDED_HANDLE_INFORMATION,
            buf.as_mut_ptr() as *mut c_void,
            size as u32,
            &mut ret,
        );
        if st == STATUS_INFO_LENGTH_MISMATCH {
            size = (ret as usize).max(size * 2) + (1 << 20);
            continue;
        }
        if st < 0 {
            return Err(format!("NtQuerySystemInformation failed: 0x{:08X}", st as u32));
        }
        let info = buf.as_ptr() as *const HandleInfoEx;
        let first = addr_of!((*info).handles) as *const HandleEntryEx;
        return Ok(std::slice::from_raw_parts(first, (*info).count).to_vec());
    }
}

fn processes() -> BTreeMap<u32, Proc> {
    let mut map = BTreeMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return map };
        let snap = Owned::new(snap);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(*snap, &mut e).is_ok();
        while ok {
            map.insert(e.th32ProcessID, Proc { ppid: e.th32ParentProcessID, exe: from_wide(&e.szExeFile) });
            ok = Process32NextW(*snap, &mut e).is_ok();
        }
    }
    map
}

fn module_paths(pid: u32) -> Option<Vec<String>> {
    unsafe {
        let snap = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid).ok()?);
        let mut m = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut paths = Vec::new();
        let mut ok = Module32FirstW(*snap, &mut m).is_ok();
        while ok {
            paths.push(from_wide(&m.szExePath));
            ok = Module32NextW(*snap, &mut m).is_ok();
        }
        Some(paths)
    }
}

fn image_path(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n) }
        .ok()
        .map(|_| String::from_utf16_lossy(&buf[..n as usize]))
}

fn command_line(h: HANDLE) -> Option<String> {
    unsafe {
        let mut len = 0u32;
        NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, null_mut(), 0, &mut len);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u64; (len as usize + 7) / 8];
        let buf_ptr = buf.as_mut_ptr() as *mut c_void;
        if NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, buf_ptr, len, &mut len) < 0 {
            return None;
        }
        let us = &*(buf.as_ptr() as *const UnicodeString);
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(us.buffer, us.length as usize / 2)))
    }
}

fn creation_time(h: HANDLE) -> Option<u64> {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }
        .ok()
        .map(|_| ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
}

pub fn process_start(pid: u32) -> Option<u64> {
    creation_time(*open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid)?)
}

pub fn pids_named(name: &str) -> Vec<u32> {
    processes().into_iter().filter(|(_, p)| p.exe.eq_ignore_ascii_case(name)).map(|(pid, _)| pid).collect()
}

const TERMINATE_ACCESS: PROCESS_ACCESS_RIGHTS =
    PROCESS_ACCESS_RIGHTS(PROCESS_TERMINATE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0 | PROCESS_SYNCHRONIZE.0);

pub fn can_terminate(pid: u32) -> bool {
    open_process(TERMINATE_ACCESS, pid).is_some()
}

pub fn is_protected(pid: u32, exe: &str) -> bool {
    if pid == 0 || pid == 4 || pid == unsafe { GetCurrentProcessId() } {
        return true;
    }
    matches!(
        exe.to_lowercase().as_str(),
        "explorer.exe"
            | "system"
            | "system idle process"
            | "registry"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "winlogon.exe"
            | "services.exe"
            | "lsass.exe"
            | "svchost.exe"
    )
}

fn disk_handle(src: HANDLE, e: &HandleEntryEx) -> Option<(Owned<HANDLE>, String)> {
    unsafe {
        let mut dup = HANDLE::default();
        DuplicateHandle(src, HANDLE(e.handle as *mut c_void), GetCurrentProcess(), &mut dup, 0, false, DUPLICATE_SAME_ACCESS)
            .ok()?;
        let dup = Owned::new(dup);
        if GetFileType(*dup) != FILE_TYPE_DISK {
            return None;
        }
        let p = final_path(*dup)?;
        Some((dup, p))
    }
}

fn handle_kind(h: HANDLE, path: &str) -> u8 {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let is_dir = if unsafe { GetFileInformationByHandle(h, &mut info) }.is_ok() {
        info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    } else {
        std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
    };
    if is_dir { DIR } else { FILE }
}

// Calls `f` for every disk handle and returns the processes that could not be inspected.
fn each_disk_handle(mut f: impl FnMut(u32, HANDLE, &str)) -> Result<BTreeSet<u32>, String> {
    let self_pid = unsafe { GetCurrentProcessId() } as usize;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let probe = open_path(&exe.to_string_lossy()).ok_or("probe handle")?;
    let table = unsafe { query_handles() }?;
    let file_type = table
        .iter()
        .find(|e| e.pid == self_pid && e.handle == probe.0 as usize)
        .map(|e| e.type_index)
        .ok_or("file object type index")?;
    drop(probe);

    let mut opened: BTreeMap<usize, Option<Owned<HANDLE>>> = BTreeMap::new();
    for e in table.iter().filter(|e| e.type_index == file_type && e.pid != self_pid) {
        let src = opened.entry(e.pid).or_insert_with(|| open_process(PROCESS_DUP_HANDLE, e.pid as u32));
        let Some(src) = src else { continue };
        if let Some((h, path)) = disk_handle(**src, e) {
            f(e.pid as u32, *h, &path);
        }
    }
    Ok(opened.iter().filter(|(_, h)| h.is_none()).map(|(p, _)| *p as u32).collect())
}

pub fn held_items(wanted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut keep = |p: &str| {
        for a in Path::new(p).ancestors() {
            if wanted(a) {
                found.insert(a.to_string_lossy().to_lowercase(), a.to_path_buf());
            }
        }
    };
    let _ = each_disk_handle(|_, _, p| keep(p));
    for pid in processes().into_keys().filter(|&p| p != 0 && p != 4) {
        for m in module_paths(pid).unwrap_or_default() {
            keep(&m);
        }
    }
    found.into_values().filter(|p| p.exists()).collect()
}

pub fn scan(target: &str) -> Result<ScanResult, String> {
    unsafe {
        let th = open_path(target).ok_or_else(|| format!("cannot open target: {target}"))?;
        let resolved = final_path(*th).unwrap_or_else(|| target.to_string());
        drop(th);
        let target_lower = resolved.to_lowercase();
        let self_pid = GetCurrentProcessId();

        let mut hits: BTreeMap<u32, u8> = BTreeMap::new();
        let mut denied = each_disk_handle(|pid, h, path| {
            if is_under(&path.to_lowercase(), &target_lower) {
                *hits.entry(pid).or_default() |= handle_kind(h, path);
            }
        })?;
        let procs = processes();

        for &pid in procs.keys().filter(|&&p| p != 0 && p != 4 && p != self_pid) {
            match module_paths(pid) {
                Some(m) if m.iter().any(|p| is_under(&p.to_lowercase(), &target_lower)) => {
                    *hits.entry(pid).or_default() |= MODULE
                }
                Some(_) => {}
                None => {
                    denied.insert(pid);
                }
            }
        }

        let mut holders = Vec::new();
        for (pid, kinds) in hits {
            let info = procs.get(&pid);
            let exe = info.map(|p| p.exe.clone()).unwrap_or_else(|| "?".into());
            let (image, cmd, created) = match open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) {
                Some(h) => (image_path(*h), command_line(*h), creation_time(*h)),
                None => (None, None, None),
            };
            let parent = info.and_then(|p| {
                let pp = procs.get(&p.ppid)?;
                let started = open_process(PROCESS_QUERY_LIMITED_INFORMATION, p.ppid).and_then(|h| creation_time(*h));
                let alive = match (started, created) {
                    (Some(a), Some(b)) => a <= b,
                    _ => true,
                };
                alive.then(|| (pp.exe.clone(), p.ppid))
            });
            holders.push(Holder {
                pid,
                protected: is_protected(pid, &exe),
                can_terminate: can_terminate(pid),
                elevated: false,
                exe,
                image,
                cmd,
                created,
                parent,
                kinds,
            });
        }
        Ok(ScanResult { holders, not_inspectable: denied.len() })
    }
}

// A pid can be reused after the scan: the creation time and image path recorded at scan time
// are checked again on the opened handle before terminating.
pub fn terminate(pid: u32, created: Option<u64>, image: Option<&str>) -> Result<(), String> {
    if is_protected(pid, "") {
        return Err(format!("PID {pid}: protected process"));
    }
    let Some(h) = open_process(TERMINATE_ACCESS, pid) else {
        return Err(format!("PID {pid}: access denied or gone"));
    };
    if created.is_none() || creation_time(*h) != created {
        return Err(format!("PID {pid}: process changed since scan"));
    }
    let Some(have) = image_path(*h) else {
        return Err(format!("PID {pid}: image path unavailable"));
    };
    if image.is_some_and(|want| !want.eq_ignore_ascii_case(&have)) {
        return Err(format!("PID {pid}: image changed since scan"));
    }
    if is_protected(pid, have.rsplit('\\').next().unwrap_or("")) {
        return Err(format!("PID {pid}: protected process"));
    }
    if unsafe { TerminateProcess(*h, 1) }.is_err() {
        return Err(format!("PID {pid}: TerminateProcess failed"));
    }
    if unsafe { WaitForSingleObject(*h, 3000) } != WAIT_OBJECT_0 {
        return Err(format!("PID {pid}: still running after 3 s"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn terminate_revalidates_pid_and_creation_time() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let created = process_start(pid).unwrap();
        assert!(terminate(pid, Some(created + 1), None).is_err());
        assert!(terminate(pid, None, None).is_err());
        assert!(child.try_wait().unwrap().is_none());
        assert!(terminate(pid, Some(created), Some("C:/nowhere/other.exe")).is_err());
        assert!(child.try_wait().unwrap().is_none());
        assert!(terminate(pid, Some(created), None).is_ok());
        assert!(child.wait().is_ok());
    }
}
