//! Path verification: turns what the progress tile shows into one absolute path, and re-checks
//! any path handed over by the copy hook. A folder tile shows the creation date; a file tile
//! shows its type, size and usually the modification date, and the copy hook never sees files,
//! so a blocked file is looked up among the files that processes hold open.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IShellWindows, IWebBrowser2, PathCreateFromUrlW, SHGetFileInfoW, ShellWindows, StrFormatByteSizeEx, SFBS_FLAGS,
    SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, SHFILEINFOW,
    SHGFI_DISPLAYNAME,
};
use windows::Win32::UI::WindowsAndMessaging::LoadStringW;

use crate::scan;
use crate::uia::digits;

fn url_to_path(url: &str) -> Option<String> {
    let mut buf = [0u16; 4096];
    let mut len = buf.len() as u32;
    unsafe { PathCreateFromUrlW(&HSTRING::from(url), PWSTR(buf.as_mut_ptr()), &mut len, 0) }.ok()?;
    let raw = String::from_utf16_lossy(&buf[..len as usize]);
    let bytes: Option<Vec<u8>> = raw.chars().map(|c| u8::try_from(c).ok()).collect();
    Some(bytes.and_then(|b| String::from_utf8(b).ok()).unwrap_or(raw))
}

fn explorer_folders() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else { return out };
        let n = sw.Count().unwrap_or(0);
        for i in 0..n {
            let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
            let Ok(wb) = d.cast::<IWebBrowser2>() else { continue };
            let Ok(url) = wb.LocationURL() else { continue };
            if let Some(p) = url_to_path(&url.to_string()) {
                out.push(p);
            }
        }
    }
    out
}

pub fn title_without_progress(title: &str) -> &str {
    match title.rfind(" - ") {
        Some(i) if title[i..].contains('%') => &title[..i],
        _ => title,
    }
}

fn leaf_matches_title(title: &str, leaf: &str) -> bool {
    if leaf.is_empty() {
        return false;
    }
    let t = title_without_progress(title).to_lowercase();
    let l = leaf.to_lowercase();
    t.contains(&format!(" de {l} vers "))
        || t.ends_with(&format!(" de {l}"))
        || t.contains(&format!(" from {l} to "))
        || t.ends_with(&format!(" from {l}"))
}

// Titles use the localized display name ("Téléchargements" for "Downloads").
fn display_name(folder: &Path) -> String {
    let mut info = SHFILEINFOW::default();
    let size = std::mem::size_of::<SHFILEINFOW>() as u32;
    unsafe {
        SHGetFileInfoW(&HSTRING::from(folder.as_os_str()), Default::default(), Some(&mut info), size, SHGFI_DISPLAYNAME)
    };
    let end = info.szDisplayName.iter().position(|&c| c == 0).unwrap_or(info.szDisplayName.len());
    String::from_utf16_lossy(&info.szDisplayName[..end])
}

fn folder_in_title(title: &str, folder: &Path) -> bool {
    folder.file_name().is_some_and(|leaf| leaf_matches_title(title, &leaf.to_string_lossy()))
        || leaf_matches_title(title, &display_name(folder))
}

fn item_in(folder: &Path, item: &str) -> Option<PathBuf> {
    let direct = folder.join(item);
    if direct.exists() {
        return Some(direct);
    }
    let want = item.to_lowercase();
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|e| {
            Path::new(&e.file_name())
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase() == want)
                .unwrap_or(false)
        })
        .map(|e| e.path())
}

// Explorer shows the creation time rounded to the minute and may be about 1.5 s late, so the
// time is also tried 2 s later.
fn time_forms(t: std::io::Result<SystemTime>) -> Vec<String> {
    let Ok(t) = t else { return Vec::new() };
    let Ok(d) = t.duration_since(UNIX_EPOCH) else { return Vec::new() };
    let ticks = (d.as_secs() + 11_644_473_600) * 10_000_000 + (d.subsec_nanos() / 100) as u64;
    let mut forms = forms_at(ticks);
    forms.extend(forms_at(ticks + 20_000_000));
    forms
}

fn forms_at(ticks: u64) -> Vec<String> {
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err()
        {
            return Vec::new();
        }
        let mut forms = vec![format!(
            "{:02}{:02}{:04}{:02}{:02}",
            local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute
        )];
        let mut dbuf = [0u16; 64];
        let mut tbuf = [0u16; 64];
        let dn = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&local), PCWSTR::null(), Some(&mut dbuf), PCWSTR::null());
        let tn = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&local), PCWSTR::null(), Some(&mut tbuf));
        if dn > 0 && tn > 0 {
            let d = String::from_utf16_lossy(&dbuf[..(dn as usize).saturating_sub(1)]);
            let t = String::from_utf16_lossy(&tbuf[..(tn as usize).saturating_sub(1)]);
            forms.push(digits(&format!("{d} {t}")));
        }
        forms
    }
}

fn date_is(p: &Path, want: &str) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    if m.is_dir() {
        return time_forms(m.created()).iter().any(|c| c == want);
    }
    [m.modified(), m.created()].into_iter().flat_map(time_forms).any(|c| want.contains(&c))
}

fn size_is(p: &Path, want: &str) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    if m.is_dir() {
        return false;
    }
    let shown = |flags: SFBS_FLAGS| {
        let mut buf = [0u16; 64];
        unsafe { StrFormatByteSizeEx(m.len(), flags, &mut buf) }.ok()?;
        let end = buf.iter().position(|&c| c == 0)?;
        Some(digits(&String::from_utf16_lossy(&buf[..end])))
    };
    [SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS]
        .into_iter()
        .filter_map(shown)
        .any(|s| want.contains(&s))
}

fn only(mut v: Vec<PathBuf>) -> Option<PathBuf> {
    if v.len() == 1 { v.pop() } else { None }
}

// Some file types show no date (pictures, music): the size and the source folder named in the
// title decide then. Two equally good candidates resolve to nothing.
pub fn held_item(title: &str, item: &str, want: &str) -> Option<PathBuf> {
    let item = item.to_lowercase();
    let is = |s: Option<&std::ffi::OsStr>| s.is_some_and(|s| s.to_string_lossy().to_lowercase() == item);
    let held = scan::held_items(|p| is(p.file_name()) || is(p.file_stem()));
    let dated: Vec<PathBuf> = held.iter().filter(|p| date_is(p, want)).cloned().collect();
    let in_title = |p: &PathBuf| p.ancestors().skip(1).any(|a| folder_in_title(title, a));
    match dated.len() {
        0 => only(held.into_iter().filter(|p| size_is(p, want) && in_title(p)).collect()),
        1 => only(dated),
        _ => only(dated.into_iter().filter(in_title).collect()),
    }
}

pub fn verify(path: &str, item: &str, props: &str) -> Option<PathBuf> {
    let want = digits(props);
    let p = PathBuf::from(path);
    let named = p.file_name().is_some_and(|l| l.to_string_lossy().to_lowercase() == item.to_lowercase());
    (!want.is_empty() && p.is_absolute() && named && p.exists() && date_is(&p, &want)).then_some(p)
}

pub fn resolve(title: &str, item: &str, props: &str, hint_dir: Option<&str>) -> Option<PathBuf> {
    let want = digits(props);
    if want.is_empty() {
        return None;
    }
    let mut folders: Vec<PathBuf> = explorer_folders()
        .into_iter()
        .map(PathBuf::from)
        .filter(|f| folder_in_title(title, f))
        .collect();
    folders.extend(hint_dir.map(PathBuf::from));
    let mut seen = BTreeSet::new();
    folders.retain(|f| seen.insert(f.to_string_lossy().to_lowercase()));
    only(folders.iter().filter_map(|f| item_in(f, item)).filter(|p| date_is(p, &want)).collect())
        .or_else(|| held_item(title, item, &want))
}

fn in_use_texts() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(shell) = GetModuleHandleW(w!("shell32.dll")) else { return out };
        for id in 16811..=16818 {
            let mut buf = [0u16; 512];
            let n = LoadStringW(Some(shell.into()), id, PWSTR(buf.as_mut_ptr()), buf.len() as i32);
            if n > 0 {
                out.push(String::from_utf16_lossy(&buf[..n as usize]));
            }
        }
    }
    out
}

pub fn says_in_use(desc: &str) -> bool {
    let desc = desc.replace("\r\n", "\n");
    in_use_texts().iter().any(|text| {
        let text = text.replace("\r\n", "\n");
        let part = text.split("%1").next().unwrap_or("").trim();
        !part.is_empty() && desc.trim_start().starts_with(part)
    })
}

#[cfg(test)]
mod tests;
