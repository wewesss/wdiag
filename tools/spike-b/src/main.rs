use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::ptr::{addr_of, null, null_mut};
use std::time::Instant;

use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW,
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
    OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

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

struct Hit {
    kind: &'static str,
    path: String,
}

struct Proc {
    ppid: u32,
    exe: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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

unsafe fn open_path(p: &str) -> Option<HANDLE> {
    let h = CreateFileW(
        wide(p).as_ptr(),
        0,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        null(),
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS,
        null_mut(),
    );
    (h != INVALID_HANDLE_VALUE).then_some(h)
}

unsafe fn final_path(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let flags = FILE_NAME_NORMALIZED | VOLUME_NAME_DOS;
    let mut n = GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, flags) as usize;
    if n >= buf.len() {
        buf = vec![0u16; n + 1];
        n = GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, flags) as usize;
    }
    (n > 0 && n < buf.len()).then(|| strip_prefix(String::from_utf16_lossy(&buf[..n])))
}

fn is_under(path_lower: &str, target_lower: &str) -> bool {
    path_lower == target_lower
        || (path_lower.starts_with(target_lower)
            && (target_lower.ends_with('\\') || path_lower[target_lower.len()..].starts_with('\\')))
}

unsafe fn query_handles() -> Vec<HandleEntryEx> {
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
            eprintln!("NtQuerySystemInformation failed: 0x{:08X}", st as u32);
            std::process::exit(2);
        }
        let info = buf.as_ptr() as *const HandleInfoEx;
        let first = addr_of!((*info).handles) as *const HandleEntryEx;
        return std::slice::from_raw_parts(first, (*info).count).to_vec();
    }
}

unsafe fn processes() -> HashMap<u32, Proc> {
    let mut map = HashMap::new();
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap == INVALID_HANDLE_VALUE {
        return map;
    }
    let mut e: PROCESSENTRY32W = std::mem::zeroed();
    e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut ok = Process32FirstW(snap, &mut e);
    while ok != 0 {
        map.insert(e.th32ProcessID, Proc { ppid: e.th32ParentProcessID, exe: from_wide(&e.szExeFile) });
        ok = Process32NextW(snap, &mut e);
    }
    CloseHandle(snap);
    map
}

unsafe fn module_hits(pid: u32, target_lower: &str) -> Option<Vec<String>> {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
    if snap == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut out = Vec::new();
    let mut m: MODULEENTRY32W = std::mem::zeroed();
    m.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    let mut ok = Module32FirstW(snap, &mut m);
    while ok != 0 {
        let p = from_wide(&m.szExePath);
        if is_under(&p.to_lowercase(), target_lower) {
            out.push(p);
        }
        ok = Module32NextW(snap, &mut m);
    }
    CloseHandle(snap);
    Some(out)
}

unsafe fn image_path(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut n = buf.len() as u32;
    (QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0)
        .then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

unsafe fn command_line(h: HANDLE) -> Option<String> {
    let mut len = 0u32;
    NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, null_mut(), 0, &mut len);
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u64; (len as usize + 7) / 8];
    if NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr() as *mut c_void, len, &mut len) < 0 {
        return None;
    }
    let us = &*(buf.as_ptr() as *const UnicodeString);
    Some(String::from_utf16_lossy(std::slice::from_raw_parts(us.buffer, us.length as usize / 2)))
}

unsafe fn creation_time(h: HANDLE) -> Option<u64> {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    (GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0)
        .then(|| ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn opt(s: &Option<String>) -> String {
    s.as_deref().map(json_str).unwrap_or_else(|| "null".into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    let Some(arg) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: wdiag-scan <path> [--json]");
        std::process::exit(1);
    };

    unsafe {
        let t0 = Instant::now();
        let Some(th) = open_path(arg) else {
            eprintln!("cannot open target: {arg}");
            std::process::exit(1);
        };
        let target = final_path(th).unwrap_or_else(|| arg.clone());
        CloseHandle(th);
        let target_lower = target.to_lowercase();
        let self_pid = GetCurrentProcessId() as usize;

        let exe = std::env::current_exe().expect("current_exe");
        let probe = open_path(&exe.to_string_lossy()).expect("probe handle");
        let t_snap = Instant::now();
        let table = query_handles();
        let snap_ms = t_snap.elapsed().as_millis();
        let file_type = table
            .iter()
            .find(|e| e.pid == self_pid && e.handle == probe as usize)
            .map(|e| e.type_index)
            .expect("file object type index");
        CloseHandle(probe);

        let procs = processes();
        let mut hits: BTreeMap<u32, Vec<Hit>> = BTreeMap::new();
        let mut opened: HashMap<usize, Option<HANDLE>> = HashMap::new();
        let mut denied = 0usize;
        let mut file_handles = 0usize;

        let t_handles = Instant::now();
        for e in table.iter().filter(|e| e.type_index == file_type && e.pid != self_pid) {
            file_handles += 1;
            let src = *opened.entry(e.pid).or_insert_with(|| {
                let h = OpenProcess(PROCESS_DUP_HANDLE, 0, e.pid as u32);
                if h.is_null() {
                    denied += 1;
                    None
                } else {
                    Some(h)
                }
            });
            let Some(src) = src else { continue };
            let mut dup: HANDLE = null_mut();
            if DuplicateHandle(src, e.handle as HANDLE, GetCurrentProcess(), &mut dup, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                continue;
            }
            if GetFileType(dup) == FILE_TYPE_DISK {
                if let Some(p) = final_path(dup) {
                    if is_under(&p.to_lowercase(), &target_lower) {
                        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
                        let is_dir = if GetFileInformationByHandle(dup, &mut info) != 0 {
                            info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
                        } else {
                            std::fs::metadata(&p).map(|m| m.is_dir()).unwrap_or(false)
                        };
                        hits.entry(e.pid as u32).or_default().push(Hit {
                            kind: if is_dir { "handle:dir" } else { "handle:file" },
                            path: p,
                        });
                    }
                }
            }
            CloseHandle(dup);
        }
        for h in opened.values().flatten() {
            CloseHandle(*h);
        }
        let handles_ms = t_handles.elapsed().as_millis();

        let t_mod = Instant::now();
        let mut module_denied = 0usize;
        for &pid in procs.keys() {
            if pid == 0 || pid == 4 || pid as usize == self_pid {
                continue;
            }
            match module_hits(pid, &target_lower) {
                Some(list) => {
                    for p in list {
                        hits.entry(pid).or_default().push(Hit { kind: "module", path: p });
                    }
                }
                None => module_denied += 1,
            }
        }
        let modules_ms = t_mod.elapsed().as_millis();
        let total_ms = t0.elapsed().as_millis();

        let mut rows = Vec::new();
        for (pid, list) in &hits {
            let info = procs.get(pid);
            let ppid = info.map(|p| p.ppid);
            let parent = ppid.and_then(|pp| procs.get(&pp)).map(|p| p.exe.clone());
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *pid);
            let (image, cmd, created) = if h.is_null() {
                (None, None, None)
            } else {
                let r = (image_path(h), command_line(h), creation_time(h));
                CloseHandle(h);
                r
            };
            rows.push((*pid, info.map(|p| p.exe.clone()), image, cmd, created, ppid, parent, list));
        }

        if as_json {
            let mut o = format!(
                "{{\"target\":{},\"stats\":{{\"handles_total\":{},\"file_handles\":{},\"processes_denied_dup\":{},\"processes_denied_modules\":{},\"snapshot_ms\":{},\"handles_ms\":{},\"modules_ms\":{},\"total_ms\":{}}},\"processes\":[",
                json_str(&target), table.len(), file_handles, denied, module_denied, snap_ms, handles_ms, modules_ms, total_ms
            );
            for (i, (pid, exe, image, cmd, created, ppid, parent, list)) in rows.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                let reasons: Vec<String> = list
                    .iter()
                    .map(|h| format!("{{\"kind\":{},\"path\":{}}}", json_str(h.kind), json_str(&h.path)))
                    .collect();
                o.push_str(&format!(
                    "{{\"pid\":{},\"exe\":{},\"image\":{},\"command_line\":{},\"created_filetime\":{},\"ppid\":{},\"parent_exe\":{},\"reasons\":[{}]}}",
                    pid,
                    opt(exe),
                    opt(image),
                    opt(cmd),
                    created.map(|c| c.to_string()).unwrap_or_else(|| "null".into()),
                    ppid.map(|p| p.to_string()).unwrap_or_else(|| "null".into()),
                    opt(parent),
                    reasons.join(",")
                ));
            }
            o.push_str("]}");
            println!("{o}");
        } else {
            println!("target: {target}");
            println!(
                "handles: {} total, {} file; processes not inspectable: {} (handles), {} (modules); {} ms (snapshot {} ms, handles {} ms, modules {} ms)",
                table.len(), file_handles, denied, module_denied, total_ms, snap_ms, handles_ms, modules_ms
            );
            if rows.is_empty() {
                println!("no holder found among inspectable processes");
            }
            for (pid, exe, image, cmd, _created, ppid, parent, list) in &rows {
                println!();
                println!("{} — PID {}", exe.as_deref().unwrap_or("?"), pid);
                println!("  image:   {}", image.as_deref().unwrap_or("unknown"));
                println!("  command: {}", cmd.as_deref().unwrap_or("unknown"));
                println!(
                    "  parent:  {} (PID {})",
                    parent.as_deref().unwrap_or("exited"),
                    ppid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
                );
                for h in list.iter() {
                    println!("  {:<12} {}", h.kind, h.path);
                }
            }
        }
    }
}
