//! The wdiag window: lists the holders found by the scan, runs retry, cancel and terminate
//! jobs on worker threads, and shrinks to a status panel docked under the Windows dialog
//! while the operation resumes. It hides the original dialog while open and restores it on
//! any exit, including a panic.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateFontIndirectW, DeleteObject, GetDC, GetMonitorInfoW, GetStockObject, GetTextExtentPoint32W,
    GetTextMetricsW, MonitorFromRect, ReleaseDC, ScreenToClient, SelectObject, COLOR_BTNFACE, DEFAULT_GUI_FONT, HBRUSH,
    HFONT, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST, TEXTMETRICW,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData, COPYDATASTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, LVCFMT_LEFT, LVCF_FMT, LVCF_TEXT, LVCF_WIDTH,
    LVCOLUMNW, LVHITTESTINFO, LVIF_TEXT, LVIR_BOUNDS, LVIS_FOCUSED, LVIS_SELECTED, LVIS_STATEIMAGEMASK, LVITEMW,
    LVM_DELETEALLITEMS, LVM_GETITEMRECT, LVM_GETITEMSTATE, LVM_GETNEXTITEM, LVM_HITTEST, LVM_INSERTCOLUMNW,
    LVM_INSERTITEMW, LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETITEMSTATE, LVM_SETITEMTEXTW,
    LVN_ITEMCHANGED, LVN_ITEMCHANGING, LVNI_SELECTED, LVS_EX_CHECKBOXES, LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT,
    LIST_VIEW_ITEM_STATE_FLAGS, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMLISTVIEW, WC_LISTVIEWW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BringWindowToTop, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetDlgItem, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsDialogMessageW, IsWindow, KillTimer,
    LoadCursorW, LoadIconW, MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, ShowWindowAsync,
    TrackPopupMenu, TranslateMessage, BS_PUSHBUTTON, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, ES_READONLY,
    GWLP_USERDATA, GWL_STYLE, HMENU, HWND_TOP, IDC_ARROW, IDI_APPLICATION, IDYES, MB_DEFBUTTON2, MB_ICONWARNING,
    MB_YESNO, MF_GRAYED, MF_STRING, MINMAXINFO, MSG, MSGFLT_ALLOW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNA,
    SW_SHOWNORMAL, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_COPYDATA, WM_CREATE, WM_DPICHANGED, WM_GETMINMAXINFO, WM_NCCREATE, WM_NOTIFY, WM_SETFONT, WM_SIZE, WM_TIMER,
    WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_OVERLAPPEDWINDOW, WS_SYSMENU, WS_TABSTOP, WS_THICKFRAME, WS_VISIBLE,
};

use crate::elevated;
use crate::i18n::{t, tf};
use crate::resolve::title_without_progress;
use crate::scan::{self, Holder, ScanResult};
use crate::uia::{self, Uia};
use crate::wire;

pub struct Args {
    pub hwnd: isize,
    pub name: String,
    pub props: String,
    pub hint_dir: Option<String>,
    pub src_path: Option<String>,
}

static ORIG: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicBool = AtomicBool::new(false);

const WM_APP_SCAN: u32 = WM_APP + 1;
const WM_APP_OUTCOME: u32 = WM_APP + 2;

const ID_DESC: i32 = 101;
const ID_PATH: i32 = 102;
const ID_STATUS: i32 = 103;
const ID_LIST: i32 = 104;
const ID_TERMINATE: i32 = 201;
const ID_RETRY: i32 = 202;
const ID_CANCEL: i32 = 2;
const ID_SHOW: i32 = 204;
const ID_CLOSE: i32 = 205;
const ID_ADMIN_KILL: i32 = 206;
const ID_ADMIN_SCAN: i32 = 207;
const ID_CM_PID: i32 = 301;
const ID_CM_CMD: i32 = 302;
const ID_CM_PATH: i32 = 303;
const ID_CM_LOCATION: i32 = 304;
const ID_CM_TASKMGR: i32 = 305;

const CONTROLS: [i32; 11] = [
    ID_DESC,
    ID_PATH,
    ID_STATUS,
    ID_LIST,
    ID_TERMINATE,
    ID_RETRY,
    ID_CANCEL,
    ID_SHOW,
    ID_ADMIN_KILL,
    ID_ADMIN_SCAN,
    ID_CLOSE,
];

const BUTTONS: [(i32, &str); 7] = [
    (ID_TERMINATE, "btn.terminate"),
    (ID_RETRY, "btn.retry"),
    (ID_CANCEL, "btn.cancel"),
    (ID_SHOW, "btn.show"),
    (ID_ADMIN_KILL, "btn.admin_kill"),
    (ID_ADMIN_SCAN, "btn.admin_scan"),
    (ID_CLOSE, "btn.close"),
];

const TIMER_DOCK: usize = 1;
const TIMER_CLOSE: usize = 2;
const DOCK_MS: u32 = 200;
const PANEL_MIN: Duration = Duration::from_millis(1000);
const PANEL_AFTER: Duration = Duration::from_millis(500);
const DONE_SHOWN_MS: u32 = 2000;

#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Full,
    Panel,
}

enum Seen {
    Locked,
    Active,
    Absent,
}

#[derive(Clone, Copy, PartialEq)]
enum Verb {
    Move,
    Copy,
    Recycle,
    Delete,
    Rename,
    Process,
}

const VERBS: [(Verb, &str, &str); 5] = [
    (Verb::Move, "déplacement", "moving"),
    (Verb::Copy, "copie", "copying"),
    (Verb::Recycle, "recyclage", "recycling"),
    (Verb::Delete, "suppression", "deleting"),
    (Verb::Rename, "changement de nom", "renaming"),
];

impl Verb {
    fn of(title: &str) -> Verb {
        let l = title.to_lowercase();
        VERBS.iter().find(|(_, f, e)| l.starts_with(f) || l.starts_with(e)).map_or(Verb::Process, |(v, ..)| *v)
    }

    fn label(self) -> String {
        t(match self {
            Verb::Move => "verb.move",
            Verb::Copy => "verb.copy",
            Verb::Recycle => "verb.recycle",
            Verb::Delete => "verb.delete",
            Verb::Rename => "verb.rename",
            Verb::Process => "verb.process",
        })
    }
}

fn restore_original() {
    let h = ORIG.load(Ordering::SeqCst);
    if h != 0 && HIDDEN.swap(false, Ordering::SeqCst) {
        unsafe {
            let _ = ShowWindowAsync(HWND(h as *mut c_void), SW_SHOWNA);
        }
    }
}

fn bail(code: i32) -> ! {
    restore_original();
    std::process::exit(code)
}

fn quit(hwnd: HWND, code: i32, restore: bool) {
    if restore {
        restore_original();
    } else {
        HIDDEN.store(false, Ordering::SeqCst);
    }
    unsafe {
        PostQuitMessage(code);
        let _ = DestroyWindow(hwnd);
    }
}

#[derive(Clone, Default)]
struct Ctx {
    orig: isize,
    name: String,
    props: String,
    path: String,
    title: String,
    copy: bool,
}

enum Job {
    Terminate(Vec<Holder>, bool),
    AdminScan,
    Retry,
    Cancel,
}

enum Outcome {
    Quit { code: i32, restore: bool },
    Panel(String),
    Finished(bool),
    Ready(Option<String>),
}

fn fail() -> Outcome {
    Outcome::Quit { code: 1, restore: true }
}

#[derive(Default)]
struct App {
    hwnd: HWND,
    ctx: Ctx,
    desc: String,
    font: HFONT,
    dpi: u32,
    line_h: i32,
    holders: Vec<Holder>,
    admin_found: Vec<Holder>,
    not_inspectable: usize,
    admin_scanned: bool,
    busy: bool,
    populating: bool,
    mode: Mode,
    full_rect: RECT,
    last_orig: RECT,
    panel_head: String,
    panel_tail: String,
}

impl App {
    fn panel_text(&self) -> String {
        if self.panel_head.is_empty() {
            self.panel_tail.clone()
        } else {
            format!("{}\n{}", self.panel_head, self.panel_tail)
        }
    }

    fn panel_lines(&self) -> i32 {
        self.panel_text().lines().count().max(1) as i32
    }
}

fn s(app: &App, v: i32) -> i32 {
    v * app.dpi as i32 / 96
}

fn send(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, m, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn ctl(app: &App, id: i32) -> HWND {
    unsafe { GetDlgItem(Some(app.hwnd), id) }.unwrap_or_default()
}

fn window_text(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn set_text(h: HWND, txt: &str) {
    unsafe {
        let _ = SetWindowTextW(h, &HSTRING::from(txt));
    }
}

fn enable(h: HWND, on: bool) {
    unsafe {
        let _ = EnableWindow(h, on);
    }
}

fn make_font(dpi: u32) -> HFONT {
    unsafe {
        let mut ncm = NONCLIENTMETRICSW::default();
        ncm.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            ncm.cbSize,
            Some(&mut ncm as *mut _ as *mut c_void),
            0,
            dpi,
        )
        .is_ok()
        {
            CreateFontIndirectW(&ncm.lfMessageFont)
        } else {
            HFONT(GetStockObject(DEFAULT_GUI_FONT).0)
        }
    }
}

fn apply_font(app: &mut App) {
    unsafe {
        let old = app.font;
        app.font = make_font(app.dpi);
        let dc = GetDC(Some(app.hwnd));
        let prev = SelectObject(dc, HGDIOBJ(app.font.0));
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        SelectObject(dc, prev);
        ReleaseDC(Some(app.hwnd), dc);
        app.line_h = tm.tmHeight;
        for id in CONTROLS {
            send(ctl(app, id), WM_SETFONT, app.font.0 as usize, 1);
        }
        if !old.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(old.0));
        }
    }
}

fn child(app: &App, class: PCWSTR, text: &str, style: u32, ex: u32, id: i32) -> HWND {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            class,
            &HSTRING::from(text),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            0,
            0,
            0,
            0,
            Some(app.hwnd),
            Some(HMENU(id as isize as *mut c_void)),
            Some(inst.into()),
            None,
        )
        .unwrap_or_default()
    }
}

fn text_width(app: &App, txt: &str) -> i32 {
    unsafe {
        let dc = GetDC(Some(app.hwnd));
        let prev = SelectObject(dc, HGDIOBJ(app.font.0));
        let units: Vec<u16> = txt.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &units, &mut sz);
        SelectObject(dc, prev);
        ReleaseDC(Some(app.hwnd), dc);
        sz.cx
    }
}

fn put(app: &App, id: i32, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = MoveWindow(ctl(app, id), x, y, w, h, true);
    }
}

fn place_row(app: &App, ids: &[i32], right: i32, y: i32, bh: i32) {
    let gap = s(app, 8);
    let widths: Vec<i32> = ids.iter().map(|&id| text_width(app, &window_text(ctl(app, id))) + s(app, 28)).collect();
    let total: i32 = widths.iter().sum::<i32>() + gap * (ids.len() as i32 - 1);
    let mut x = (right - total).max(0);
    for (&id, bw) in ids.iter().zip(widths) {
        put(app, id, x, y, bw, bh);
        x += bw + gap;
    }
}

fn client_size(app: &App) -> (i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(app.hwnd, &mut rc);
    }
    (rc.right, rc.bottom)
}

fn layout_full(app: &App) {
    let (w, h) = client_size(app);
    let (m, gap, lh) = (s(app, 12), s(app, 8), app.line_h);
    let mut y = m;
    let dh = lh * 2 + s(app, 4);
    put(app, ID_DESC, m, y, w - 2 * m, dh);
    y += dh + gap / 2;
    let ph = lh + s(app, 10);
    put(app, ID_PATH, m, y, w - 2 * m, ph);
    y += ph + gap;
    put(app, ID_STATUS, m, y, w - 2 * m, lh + s(app, 4));
    y += lh + s(app, 4) + gap;
    let bh = lh + s(app, 14);
    let by = h - m - bh;
    let ay = by - gap - bh;
    put(app, ID_LIST, m, y, w - 2 * m, (ay - gap - y).max(s(app, 40)));
    place_row(app, &[ID_TERMINATE, ID_RETRY, ID_CANCEL, ID_SHOW], w - m, by, bh);
    place_row(app, &[ID_ADMIN_KILL, ID_ADMIN_SCAN], w - m, ay, bh);
    let lw = (w - 2 * m - s(app, 24)).max(100);
    for (i, c) in [24, 38, 20, 18].iter().enumerate() {
        send(ctl(app, ID_LIST), LVM_SETCOLUMNWIDTH, i, (lw * c / 100) as isize);
    }
}

fn layout_panel(app: &App) {
    let (w, h) = client_size(app);
    let (m, lh) = (s(app, 12), app.line_h);
    put(app, ID_STATUS, m, m, w - 2 * m, lh * app.panel_lines() + s(app, 4));
    let bh = lh + s(app, 14);
    place_row(app, &[ID_CLOSE], w - m, h - m - bh, bh);
}

fn layout(app: &App) {
    match app.mode {
        Mode::Full => layout_full(app),
        Mode::Panel => layout_panel(app),
    }
}

fn create_controls(app: &mut App) {
    unsafe {
        app.dpi = GetDpiForWindow(app.hwnd).max(96);
        child(app, w!("STATIC"), &app.desc, 0, 0, ID_DESC);
        let edit = WS_TABSTOP.0 | ES_READONLY as u32 | ES_AUTOHSCROLL as u32;
        let (path, status) = if app.ctx.path.is_empty() {
            (t("ui.path_unknown"), t("ui.path_hint"))
        } else {
            (app.ctx.path.clone(), t("ui.analyzing"))
        };
        child(app, w!("EDIT"), &path, edit, WS_EX_CLIENTEDGE.0, ID_PATH);
        child(app, w!("STATIC"), &status, 0, 0, ID_STATUS);
        let list_style = WS_TABSTOP.0 | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS;
        let list = child(app, WC_LISTVIEWW, "", list_style, WS_EX_CLIENTEDGE.0, ID_LIST);
        let ext = LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, ext as isize);
        let heads = [t("col.process"), t("col.command"), t("col.parent"), t("col.reason")];
        for (i, hd) in heads.iter().enumerate() {
            let text = HSTRING::from(hd.as_str());
            let col = LVCOLUMNW {
                mask: LVCF_FMT | LVCF_TEXT | LVCF_WIDTH,
                fmt: LVCFMT_LEFT,
                cx: 120,
                pszText: PWSTR(text.as_ptr() as *mut u16),
                ..Default::default()
            };
            send(list, LVM_INSERTCOLUMNW, i, &col as *const _ as isize);
        }
        for (id, key) in BUTTONS {
            child(app, w!("BUTTON"), &t(key), WS_TABSTOP.0 | BS_PUSHBUTTON as u32, 0, id);
        }
        let _ = ShowWindow(ctl(app, ID_CLOSE), SW_HIDE);
        apply_font(app);
        update_buttons(app);
        layout(app);
        // UIPI message filter: accepts the WM_COPYDATA sent by the elevated scan helper.
        let _ = ChangeWindowMessageFilterEx(app.hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
    }
}

fn checked(app: &App, i: usize) -> bool {
    (send(ctl(app, ID_LIST), LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK.0 as isize) as u32 >> 12) == 2
}

fn checked_holders(app: &App, admin: bool) -> Vec<&Holder> {
    (0..app.holders.len())
        .filter(|&i| checked(app, i))
        .map(|i| &app.holders[i])
        .filter(|h| !h.protected && h.can_terminate != admin)
        .collect()
}

fn update_buttons(app: &App) {
    enable(ctl(app, ID_TERMINATE), !app.busy && !checked_holders(app, false).is_empty());
    enable(ctl(app, ID_ADMIN_KILL), !app.busy && !checked_holders(app, true).is_empty());
    let wanted = app.ctx.path.is_empty() || app.not_inspectable > 0;
    enable(ctl(app, ID_ADMIN_SCAN), !app.busy && !app.admin_scanned && wanted);
}

fn set_busy(app: &mut App, busy: bool, status: Option<&str>) {
    app.busy = busy;
    for id in [ID_RETRY, ID_CANCEL, ID_SHOW, ID_LIST] {
        enable(ctl(app, id), !busy);
    }
    if let Some(txt) = status {
        set_text(ctl(app, ID_STATUS), txt);
    }
    update_buttons(app);
}

fn reason_text(h: &Holder) -> String {
    let mut parts: Vec<String> = [(scan::DIR, "reason.dir"), (scan::FILE, "reason.file"), (scan::MODULE, "reason.module")]
        .into_iter()
        .filter(|(bit, _)| h.kinds & bit != 0)
        .map(|(_, key)| t(key))
        .collect();
    if h.protected {
        parts.push(t("reason.protected"));
    } else if !h.can_terminate {
        parts.push(t("reason.denied"));
    }
    if h.elevated {
        parts.push(t("reason.elevated"));
    }
    parts.join(", ")
}

fn populate(app: &mut App, res: Result<ScanResult, String>) {
    app.populating = true;
    let list = ctl(app, ID_LIST);
    send(list, LVM_DELETEALLITEMS, 0, 0);
    let (mut holders, ni, err) = match res {
        Ok(r) => (r.holders, r.not_inspectable, None),
        Err(e) => (Vec::new(), 0, Some(e)),
    };
    for a in &app.admin_found {
        if !holders.iter().any(|h| h.pid == a.pid && h.created == a.created) && scan::process_start(a.pid) == a.created {
            holders.push(a.clone());
        }
    }
    for (i, h) in holders.iter().enumerate() {
        let name = HSTRING::from(format!("{} — PID {}", h.exe, h.pid));
        let item = LVITEMW { mask: LVIF_TEXT, iItem: i as i32, pszText: PWSTR(name.as_ptr() as *mut u16), ..Default::default() };
        send(list, LVM_INSERTITEMW, 0, &item as *const _ as isize);
        let parent = match &h.parent {
            Some((e, p)) => format!("{e} (PID {p})"),
            None => t("ui.exited"),
        };
        let subs = [h.cmd.clone().unwrap_or_else(|| t("ui.unknown")), parent, reason_text(h)];
        for (k, txt) in subs.iter().enumerate() {
            let text = HSTRING::from(txt.as_str());
            let sub = LVITEMW { iSubItem: (k + 1) as i32, pszText: PWSTR(text.as_ptr() as *mut u16), ..Default::default() };
            send(list, LVM_SETITEMTEXTW, i, &sub as *const _ as isize);
        }
        if h.protected {
            let st = LVITEMW { stateMask: LVIS_STATEIMAGEMASK, state: LIST_VIEW_ITEM_STATE_FLAGS(0), ..Default::default() };
            send(list, LVM_SETITEMSTATE, i, &st as *const _ as isize);
        }
    }
    if let Some(first) = holders.iter().position(|h| !h.protected).or(if holders.is_empty() { None } else { Some(0) }) {
        select_row(app, first);
    }
    let (n, ni_text) = (holders.len().to_string(), ni.to_string());
    let txt = match err {
        Some(e) => format!("{} {e}", t("scan.failed")),
        None if holders.is_empty() => tf("scan.none", &[&ni_text]),
        None if holders.len() == 1 => tf("scan.one", &[&ni_text]),
        None => tf("scan.many", &[&n, &ni_text]),
    };
    app.holders = holders;
    app.not_inspectable = ni;
    app.populating = false;
    set_text(ctl(app, ID_STATUS), &txt);
    update_buttons(app);
}

fn merge_admin_scan(app: &mut App, m: wire::Message) {
    let mut holders = app.holders.clone();
    for mut h in m.result.holders {
        if holders.iter().any(|x| x.pid == h.pid && x.created == h.created) {
            continue;
        }
        h.can_terminate = scan::can_terminate(h.pid);
        app.admin_found.push(h.clone());
        holders.push(h);
    }
    app.admin_scanned = true;
    populate(app, Ok(ScanResult { holders, not_inspectable: m.result.not_inspectable }));
}

fn post<T>(ui: isize, msg: u32, v: T) {
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if PostMessageW(Some(HWND(ui as *mut c_void)), msg, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

fn rescan(ctx: &Ctx, ui: isize) {
    if ctx.path.is_empty() {
        return;
    }
    post(ui, WM_APP_SCAN, scan::scan(&ctx.path));
}

fn matching(uia: &Uia, ctx: &Ctx) -> windows::core::Result<Vec<uia::Tile>> {
    uia.tiles(ctx.orig).map(|v| v.into_iter().filter(|t| t.matches(&ctx.name, &ctx.props)).collect())
}

fn seen(uia: &Uia, ctx: &Ctx) -> Seen {
    let Ok(tiles) = uia.tiles(ctx.orig) else { return Seen::Absent };
    if let Some(t) = tiles.iter().find(|t| t.matches(&ctx.name, &ctx.props)) {
        return if t.locked() { Seen::Locked } else { Seen::Active };
    }
    let base = title_without_progress(&ctx.title);
    if tiles.iter().any(|t| !t.locked() && title_without_progress(&t.title) == base) {
        Seen::Active
    } else {
        Seen::Absent
    }
}

fn set_orig_visible(ctx: &Ctx, visible: bool) {
    unsafe {
        let _ = ShowWindowAsync(HWND(ctx.orig as *mut c_void), if visible { SW_SHOWNA } else { SW_HIDE });
    }
}

fn one_tile(ctx: &Ctx) -> Option<(Uia, Option<uia::Tile>)> {
    let uia = Uia::new().ok()?;
    set_orig_visible(ctx, true);
    let end = Instant::now() + Duration::from_secs(3);
    let mut tiles = loop {
        let v = matching(&uia, ctx).ok()?;
        if !v.is_empty() || Instant::now() > end {
            break v;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    if tiles.len() > 1 {
        return None;
    }
    Some((uia, tiles.pop()))
}

fn enter(ui: isize, head: &str, at: &mut Option<Instant>) {
    if at.is_none() {
        *at = Some(Instant::now());
        post(ui, WM_APP_OUTCOME, Outcome::Panel(head.to_string()));
    }
}

fn verdict(ctx: &Ctx) -> bool {
    if ctx.copy {
        return true;
    }
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if !Path::new(&ctx.path).exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn finish(ctx: &Ctx, ui: isize, head: &str, at: &mut Option<Instant>) -> Outcome {
    if ctx.path.is_empty() {
        return Outcome::Quit { code: 0, restore: false };
    }
    enter(ui, head, at);
    let done = verdict(ctx);
    if let Some(since) = *at {
        std::thread::sleep(PANEL_MIN.saturating_sub(since.elapsed()));
    }
    Outcome::Finished(done)
}

fn retry_flow(ctx: &Ctx, ui: isize, head: &str) -> Outcome {
    let Some((uia, tile)) = one_tile(ctx) else { return fail() };
    let mut at: Option<Instant> = None;
    let Some(tile) = tile else { return finish(ctx, ui, head, &mut at) };
    if let Some(btn) = tile.retry.as_ref() {
        if uia::invoke(btn).is_err() {
            return fail();
        }
    } else {
        enter(ui, head, &mut at);
    }
    let start = Instant::now();
    let mut unblocked_at: Option<Instant> = None;
    let mut absent_since: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(150));
        if !unsafe { IsWindow(Some(HWND(ctx.orig as *mut c_void))).as_bool() } {
            return finish(ctx, ui, head, &mut at);
        }
        match seen(&uia, ctx) {
            Seen::Absent => {
                let since = *absent_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_millis(1500) {
                    return finish(ctx, ui, head, &mut at);
                }
            }
            Seen::Locked => {
                absent_since = None;
                if unblocked_at.is_some() || start.elapsed() > Duration::from_millis(1500) {
                    set_orig_visible(ctx, false);
                    rescan(ctx, ui);
                    return Outcome::Ready(Some(t("ui.still_blocked")));
                }
            }
            Seen::Active => {
                absent_since = None;
                let since = *unblocked_at.get_or_insert_with(Instant::now);
                if since.elapsed() > PANEL_AFTER {
                    enter(ui, head, &mut at);
                }
            }
        }
    }
}

fn cancel_flow(ctx: &Ctx) -> Outcome {
    let Some((_, tile)) = one_tile(ctx) else { return fail() };
    match tile.map(|t| t.cancel) {
        None => Outcome::Quit { code: 0, restore: false },
        Some(None) => Outcome::Quit { code: 0, restore: true },
        Some(Some(b)) if uia::invoke(&b).is_ok() => Outcome::Quit { code: 0, restore: false },
        Some(Some(_)) => fail(),
    }
}

fn head_lines(labels: &[String]) -> String {
    let mut lines: Vec<String> = labels.iter().take(3).map(|l| format!("{l} {}", t("ui.ended"))).collect();
    if labels.len() > 3 {
        lines.push(format!("… (+{})", labels.len() - 3));
    }
    lines.join("\n")
}

fn admin_message(e: &str) -> String {
    if e == "cancelled" {
        t("ui.elevation_refused")
    } else {
        e.to_string()
    }
}

fn label(h: &Holder) -> String {
    format!("{} (PID {})", h.exe, h.pid)
}

fn run_job(ctx: &Ctx, job: Job, ui: isize) -> Outcome {
    match job {
        Job::Cancel => cancel_flow(ctx),
        Job::Retry => retry_flow(ctx, ui, ""),
        Job::AdminScan => {
            let result = if ctx.path.is_empty() {
                elevated::find_as_admin(&ctx.title, &ctx.name, &ctx.props, ui)
            } else {
                elevated::scan_as_admin(&ctx.path, ui)
            };
            match result {
                Ok(()) => Outcome::Ready(None),
                Err(e) => Outcome::Ready(Some(admin_message(&e))),
            }
        }
        Job::Terminate(targets, admin) => {
            let mut done = Vec::new();
            let blocked = if admin {
                let pairs: Vec<(u32, u64)> = targets.iter().filter_map(|h| h.created.map(|c| (h.pid, c))).collect();
                let result = if pairs.len() == targets.len() {
                    elevated::kill_as_admin(&pairs)
                } else {
                    Err("creation time unavailable".to_string())
                };
                done = targets.iter().map(label).collect();
                result.err().map(|e| admin_message(&e))
            } else {
                let mut errs = Vec::new();
                for h in &targets {
                    match scan::terminate(h.pid, h.created, h.image.as_deref()) {
                        Ok(()) => done.push(label(h)),
                        Err(e) => errs.push(e),
                    }
                }
                (!errs.is_empty()).then(|| errs.join("; "))
            };
            rescan(ctx, ui);
            match blocked {
                Some(m) => Outcome::Ready(Some(m)),
                None => retry_flow(ctx, ui, &head_lines(&done)),
            }
        }
    }
}

fn spawn_job(app: &mut App, job: Job, status: &str) {
    set_busy(app, true, Some(status));
    let ctx = app.ctx.clone();
    let ui = app.hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED).ok();
        }
        let o = run_job(&ctx, job, ui);
        post(ui, WM_APP_OUTCOME, o);
    });
}

fn confirm_terminate(app: &App, targets: &[Holder], admin: bool) -> bool {
    let mut list = String::new();
    for h in targets.iter().take(8) {
        list.push_str(&format!("\n  {} — PID {}", h.exe, h.pid));
    }
    if targets.len() > 8 {
        list.push_str("\n  …");
    }
    let as_admin = if admin { t("term.as_admin") } else { String::new() };
    let uac = if admin { t("term.uac") } else { String::new() };
    let msg = tf("term.confirm", &[&targets.len().to_string(), &as_admin, &list, &uac]);
    let r = unsafe {
        MessageBoxW(
            Some(app.hwnd),
            &HSTRING::from(msg),
            &HSTRING::from(window_text(app.hwnd)),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    r == IDYES
}

fn on_terminate(app: &mut App, admin: bool) {
    let targets: Vec<Holder> = checked_holders(app, admin).into_iter().cloned().collect();
    if targets.is_empty() || !confirm_terminate(app, &targets, admin) {
        return;
    }
    let status = t(if admin { "term.status_admin" } else { "term.status" });
    spawn_job(app, Job::Terminate(targets, admin), &status);
}

fn set_clipboard(owner: HWND, text: &str) {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let data = HSTRING::from(text);
        let units = data.len() + 1;
        if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, units * 2) {
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                let _ = GlobalFree(Some(mem));
            } else {
                std::ptr::copy_nonoverlapping(data.as_ptr(), dst, units);
                let _ = GlobalUnlock(mem);
                if SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).is_err() {
                    let _ = GlobalFree(Some(mem));
                }
            }
        }
        let _ = CloseClipboard();
    }
}

fn selected_row(app: &App) -> Option<usize> {
    let i = send(ctl(app, ID_LIST), LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
    (i >= 0 && (i as usize) < app.holders.len()).then_some(i as usize)
}

fn select_row(app: &App, row: usize) {
    let flags = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    let st = LVITEMW { stateMask: flags, state: flags, ..Default::default() };
    send(ctl(app, ID_LIST), LVM_SETITEMSTATE, row, &st as *const _ as isize);
}

fn show_menu(app: &App, lp: LPARAM) {
    let list = ctl(app, ID_LIST);
    let (mut x, mut y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    let row = if x == -1 && y == -1 {
        let Some(r) = selected_row(app) else { return };
        let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
        send(list, LVM_GETITEMRECT, r, &mut rc as *mut _ as isize);
        let mut pt = POINT { x: rc.left + s(app, 24), y: rc.bottom };
        unsafe {
            let _ = ClientToScreen(list, &mut pt);
        }
        (x, y) = (pt.x, pt.y);
        r
    } else {
        let mut hit = LVHITTESTINFO { pt: POINT { x, y }, ..Default::default() };
        unsafe {
            let _ = ScreenToClient(list, &mut hit.pt);
        }
        let idx = send(list, LVM_HITTEST, 0, &mut hit as *mut _ as isize);
        if idx < 0 || idx as usize >= app.holders.len() {
            return;
        }
        select_row(app, idx as usize);
        idx as usize
    };
    let h = &app.holders[row];
    let items = [
        (ID_CM_PID, t("menu.pid"), true),
        (ID_CM_CMD, t("menu.cmd"), h.cmd.is_some()),
        (ID_CM_PATH, t("menu.path"), h.image.is_some()),
        (ID_CM_LOCATION, t("menu.location"), h.image.is_some()),
        (ID_CM_TASKMGR, t("menu.taskmgr"), true),
    ];
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (id, label, on) in items {
            let flags = if on { MF_STRING } else { MF_STRING | MF_GRAYED };
            let _ = AppendMenuW(menu, flags, id as usize, &HSTRING::from(label.as_str()));
        }
        let _ = SetForegroundWindow(app.hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, x, y, None, app.hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

fn menu_action(app: &App, id: i32) {
    let Some(h) = selected_row(app).map(|i| &app.holders[i]) else { return };
    match id {
        ID_CM_PID => set_clipboard(app.hwnd, &h.pid.to_string()),
        ID_CM_CMD | ID_CM_PATH => {
            if let Some(text) = if id == ID_CM_CMD { &h.cmd } else { &h.image } {
                set_clipboard(app.hwnd, text);
            }
        }
        ID_CM_LOCATION => {
            if let Some(p) = &h.image {
                let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{p}\"")).spawn();
            }
        }
        ID_CM_TASKMGR => unsafe {
            ShellExecuteW(None, w!("open"), w!("taskmgr.exe"), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        },
        _ => {}
    }
}

fn visual_rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        let framed = DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_ok();
        if (framed && r.right > r.left) || GetWindowRect(h, &mut r).is_ok() {
            Some(r)
        } else {
            None
        }
    }
}

fn clamp_to_work(near: &RECT, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mon = MonitorFromRect(near, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let wa = mi.rcWork;
            (x.min(wa.right - w).max(wa.left), y.min(wa.bottom - h).max(wa.top))
        } else {
            (x, y)
        }
    }
}

fn set_frame(hwnd: HWND, panel: bool) {
    unsafe {
        let resizable = WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let next = if panel { style & !resizable } else { style | resizable };
        SetWindowLongPtrW(hwnd, GWL_STYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn dock(app: &mut App) {
    unsafe {
        let orig = HWND(app.ctx.orig as *mut c_void);
        if IsWindow(Some(orig)).as_bool() {
            if let Some(r) = visual_rect(orig) {
                app.last_orig = r;
            }
        }
        let r = app.last_orig;
        let m = s(app, 12);
        let bh = app.line_h + s(app, 14);
        let client_h = m + app.line_h * app.panel_lines() + s(app, 4) + s(app, 8) + bh + m;
        let mut frame = RECT { left: 0, top: 0, right: 100, bottom: client_h };
        let _ = AdjustWindowRectExForDpi(
            &mut frame,
            WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0),
            false,
            WINDOW_EX_STYLE(0),
            app.dpi,
        );
        let (w, h) = ((r.right - r.left).max(s(app, 320)), frame.bottom - frame.top);
        let (x, y) = clamp_to_work(&r, r.left, r.bottom, w, h);
        let mut now = RECT::default();
        let _ = GetWindowRect(app.hwnd, &mut now);
        if (now.left, now.top, now.right - now.left, now.bottom - now.top) != (x, y, w, h) {
            let _ = SetWindowPos(app.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        layout_panel(app);
    }
}

fn enter_panel(app: &mut App, head: String) {
    if app.mode == Mode::Panel {
        return;
    }
    unsafe {
        let _ = GetWindowRect(app.hwnd, &mut app.full_rect);
        for id in CONTROLS {
            let _ = ShowWindow(ctl(app, id), SW_HIDE);
        }
        let _ = ShowWindow(ctl(app, ID_STATUS), SW_SHOW);
        let _ = ShowWindow(ctl(app, ID_CLOSE), SW_SHOW);
        app.mode = Mode::Panel;
        app.panel_head = head;
        app.panel_tail = t("panel.progress");
        HIDDEN.store(false, Ordering::SeqCst);
        set_frame(app.hwnd, true);
        let _ = SetWindowPos(
            HWND(app.ctx.orig as *mut c_void),
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        dock(app);
        set_text(ctl(app, ID_STATUS), &app.panel_text());
        SetTimer(Some(app.hwnd), TIMER_DOCK, DOCK_MS, None);
    }
}

fn exit_panel(app: &mut App) {
    if app.mode == Mode::Full {
        return;
    }
    unsafe {
        let _ = KillTimer(Some(app.hwnd), TIMER_DOCK);
        app.mode = Mode::Full;
        set_frame(app.hwnd, false);
        for id in CONTROLS {
            let _ = ShowWindow(ctl(app, id), SW_SHOW);
        }
        let _ = ShowWindow(ctl(app, ID_CLOSE), SW_HIDE);
        let r = app.full_rect;
        let _ = SetWindowPos(app.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        layout(app);
        let _ = BringWindowToTop(app.hwnd);
    }
}

fn finish_panel(app: &mut App, done: bool) {
    app.panel_tail = t(if done { "panel.done" } else { "panel.cancelled" });
    set_text(ctl(app, ID_STATUS), &app.panel_text());
    unsafe {
        SetTimer(Some(app.hwnd), TIMER_CLOSE, DONE_SHOWN_MS, None);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let Some(app) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App).as_mut() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            app.hwnd = hwnd;
            create_controls(app);
            LRESULT(0)
        }
        WM_SIZE => {
            if app.line_h != 0 {
                layout(app);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if app.mode == Mode::Full {
                let mm = &mut *(lp.0 as *mut MINMAXINFO);
                mm.ptMinTrackSize.x = s(app, 560);
                mm.ptMinTrackSize.y = s(app, 380);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            app.dpi = (wp.0 & 0xFFFF) as u32;
            apply_font(app);
            if app.mode == Mode::Panel {
                dock(app);
            } else {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                layout(app);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            match id {
                ID_TERMINATE if !app.busy => on_terminate(app, false),
                ID_ADMIN_KILL if !app.busy => on_terminate(app, true),
                ID_ADMIN_SCAN if !app.busy => {
                    spawn_job(app, Job::AdminScan, &t("job.admin_scan"))
                }
                ID_RETRY if !app.busy => spawn_job(app, Job::Retry, &t("job.retry")),
                ID_CANCEL if !app.busy => spawn_job(app, Job::Cancel, &t("job.cancel")),
                ID_SHOW if !app.busy => quit(hwnd, 0, true),
                ID_CLOSE => quit(hwnd, 0, false),
                ID_CM_PID..=ID_CM_TASKMGR => menu_action(app, id),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CONTEXTMENU => {
            if wp.0 as isize == ctl(app, ID_LIST).0 as isize {
                show_menu(app, lp);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            if app.mode == Mode::Panel {
                quit(hwnd, 0, false);
            } else if !app.busy {
                spawn_job(app, Job::Cancel, &t("job.cancel"));
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_DOCK if app.mode == Mode::Panel => dock(app),
                TIMER_CLOSE => {
                    let _ = KillTimer(Some(hwnd), TIMER_CLOSE);
                    quit(hwnd, 0, false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_NOTIFY => {
            let nm = &*(lp.0 as *const NMLISTVIEW);
            if nm.hdr.idFrom == ID_LIST as usize {
                if nm.hdr.code == LVN_ITEMCHANGING {
                    let new_img = (nm.uNewState & LVIS_STATEIMAGEMASK.0) >> 12;
                    let idx = nm.iItem;
                    if !app.populating
                        && new_img != 0
                        && idx >= 0
                        && (idx as usize) < app.holders.len()
                        && app.holders[idx as usize].protected
                    {
                        return LRESULT(1);
                    }
                } else if nm.hdr.code == LVN_ITEMCHANGED && !app.populating {
                    update_buttons(app);
                }
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let Some(cds) = (lp.0 as *const COPYDATASTRUCT).as_ref() else { return LRESULT(0) };
            let len = cds.cbData as usize;
            if cds.dwData != wire::TAG || cds.lpData.is_null() || len > wire::MAX_BYTES {
                return LRESULT(0);
            }
            let expected = elevated::EXPECTED_PID.load(Ordering::SeqCst);
            match wire::decode(std::slice::from_raw_parts(cds.lpData as *const u8, len)) {
                Some(m) if expected != 0 && m.helper_pid == expected => {
                    if app.ctx.path.is_empty() {
                        if m.path.is_empty() {
                            return LRESULT(0);
                        }
                        app.ctx.path = m.path.clone();
                        set_text(ctl(app, ID_PATH), &app.ctx.path);
                    }
                    merge_admin_scan(app, m);
                    LRESULT(1)
                }
                _ => LRESULT(0),
            }
        }
        WM_APP_SCAN => {
            populate(app, *Box::from_raw(lp.0 as *mut Result<ScanResult, String>));
            LRESULT(0)
        }
        WM_APP_OUTCOME => {
            match *Box::from_raw(lp.0 as *mut Outcome) {
                Outcome::Quit { code, restore } => quit(hwnd, code, restore),
                Outcome::Panel(head) => enter_panel(app, head),
                Outcome::Finished(done) => finish_panel(app, done),
                Outcome::Ready(status) => {
                    exit_panel(app);
                    HIDDEN.store(true, Ordering::SeqCst);
                    set_busy(app, false, status.as_deref());
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn run(a: Args) -> i32 {
    ORIG.store(a.hwnd, Ordering::SeqCst);
    std::panic::set_hook(Box::new(|_| bail(101)));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
        let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        let _ = InitCommonControlsEx(&icc);
    }
    let orig = HWND(a.hwnd as *mut c_void);
    let mut ctx = Ctx { orig: a.hwnd, name: a.name.clone(), props: a.props.clone(), ..Default::default() };
    let (title_tile, tile_desc) = {
        let Ok(uia) = Uia::new() else { return 1 };
        match matching(&uia, &ctx) {
            Ok(mut m) if m.len() == 1 && m[0].locked() => {
                let tile = m.pop().unwrap();
                (tile.title, tile.desc)
            }
            Ok(_) => return 0,
            Err(_) => return 1,
        }
    };
    let verified = a.src_path.as_deref().and_then(|p| crate::resolve::verify(p, &a.name, &a.props));
    let found = verified.or_else(|| crate::resolve::resolve(&title_tile, &a.name, &a.props, a.hint_dir.as_deref()));
    if found.is_none() && !crate::resolve::says_in_use(&tile_desc) {
        return 0;
    }
    let verb = Verb::of(&title_tile);
    ctx.path = found.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    ctx.title = title_tile;
    ctx.copy = verb == Verb::Copy;
    let desc = format!("{} {} {}", t("ui.cannot"), verb.label(), a.name);
    let mut title = window_text(orig);
    if title.is_empty() {
        title = t("ui.folder_in_use");
    }

    unsafe {
        let mut orc = RECT::default();
        let _ = GetWindowRect(orig, &mut orc);
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut c_void),
            lpszClassName: w!("WdiagDialog"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let app = Box::into_raw(Box::new(App {
            ctx: ctx.clone(),
            desc,
            dpi: 96,
            last_orig: visual_rect(orig).unwrap_or(orc),
            ..Default::default()
        }));
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("WdiagDialog"),
            &HSTRING::from(title),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            orc.left,
            orc.top,
            (orc.right - orc.left).max(100),
            (orc.bottom - orc.top).max(100),
            None,
            None,
            Some(inst.into()),
            Some(app as *const c_void),
        ) {
            Ok(h) => h,
            Err(_) => return 1,
        };

        let dpi = (*app).dpi as i32;
        let (mw, mh) = (640 * dpi / 96, 440 * dpi / 96);
        let (ow, oh) = (orc.right - orc.left, orc.bottom - orc.top);
        let mut frame = RECT { left: 0, top: 0, right: mw.max(ow), bottom: mh.max(oh) };
        let _ = AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi as u32);
        let (fw, fh) = (frame.right - frame.left, frame.bottom - frame.top);
        let (cx, cy) = ((orc.left + orc.right) / 2, (orc.top + orc.bottom) / 2);
        let (x, y) = clamp_to_work(&orc, cx - fw / 2, cy - fh / 2, fw, fh);
        let _ = SetWindowPos(hwnd, None, x, y, fw, fh, SWP_NOZORDER | SWP_NOACTIVATE);

        HIDDEN.store(true, Ordering::SeqCst);
        let _ = ShowWindowAsync(orig, SW_HIDE);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let me = GetCurrentThreadId();
        let fg = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let attached = fg != 0 && fg != me && AttachThreadInput(me, fg, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let _ = BringWindowToTop(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg, false);
        }
        let _ = SetFocus(Some(ctl(&*app, ID_LIST)));

        if !ctx.path.is_empty() {
            let (path, ui) = (ctx.path.clone(), hwnd.0 as isize);
            std::thread::spawn(move || post(ui, WM_APP_SCAN, scan::scan(&path)));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        msg.wParam.0 as i32
    }
}
