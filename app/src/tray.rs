//! Notification-area icon of the watcher: one hidden top-level window (a message-only window
//! never receives the `TaskbarCreated` broadcast), the icon, its badge when a signed update
//! is available and the context menu. Everything is event-driven: nothing here polls.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Globalization::GetLocaleInfoEx;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, SW_SHOWNORMAL, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::i18n::{self, t, tf};
use crate::install::{self, Opts};
use crate::net::{self, NetCfg, VERSION, WM_STATE};
use crate::trace;
use crate::update;

pub const CLASS: &str = "WdiagTray";
pub const WM_TRAY: u32 = WM_APP + 0x30;

pub const ID_HEADER: usize = 900;
pub const ID_UPDATE: usize = 901;
pub const ID_CHECK: usize = 902;
pub const ID_NETWORK: usize = 903;
pub const ID_LANG_AUTO: usize = 910;
pub const ID_LANG_EN: usize = 911;
pub const ID_LANG_BASE: usize = 920;
pub const ID_GITHUB: usize = 950;
pub const ID_REPORT: usize = 951;
pub const ID_ABOUT: usize = 952;
pub const ID_UNINSTALL: usize = 953;
pub const ID_QUIT: usize = 954;

const MAX_LANGS: usize = 30;
const ICON_NORMAL: usize = 1;
const ICON_UPDATE: usize = 2;
const PROJECT_URL: &str = "https://github.com/wewesss/wdiag";
const ISSUES_URL: &str = "https://github.com/wewesss/wdiag/issues/new";

struct Ctx {
    opts: Opts,
    dir: PathBuf,
    cfg: NetCfg,
}

static CTX: OnceLock<Ctx> = OnceLock::new();
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn icon(id: usize) -> HICON {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        LoadIconMetric(Some(inst.into()), PCWSTR(id as *const u16), LIM_SMALL).unwrap_or_default()
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let update = net::available();
    let tip = match &update {
        Some(v) => tf("tray.tip_update", &[VERSION, v]),
        None => tf("tray.tip", &[VERSION]),
    };
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon(if update.is_some() { ICON_UPDATE } else { ICON_NORMAL }),
        ..Default::default()
    };
    for (slot, unit) in nid.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
        *slot = unit;
    }
    nid
}

fn add(hwnd: HWND) {
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data(hwnd)) }.as_bool();
    trace::event(&format!("tray-add ok={ok}"));
}

fn refresh(hwnd: HWND) {
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data(hwnd)) }.as_bool();
    trace::event(&format!("tray-modify ok={ok} update={}", net::available().unwrap_or_default()));
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}

fn language_label(code: &str) -> String {
    let mut buf = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(code), 0x4, Some(&mut buf)) };
    if n > 1 {
        format!("{} ({code})", String::from_utf16_lossy(&buf[..n as usize - 1]))
    } else {
        code.to_string()
    }
}

fn item(menu: HMENU, flags: u32, id: usize, text: &str) {
    unsafe {
        let _ = AppendMenuW(menu, windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(flags), id, &HSTRING::from(text));
    }
}

fn language_menu(ctx: &Ctx) -> HMENU {
    let sub = unsafe { CreatePopupMenu() }.unwrap_or_default();
    let chosen = ctx.opts.settings().language();
    let mark = |on: bool| if on { MF_CHECKED.0 } else { 0 };
    item(sub, MF_STRING.0 | mark(chosen.is_none()), ID_LANG_AUTO, &t("tray.lang_auto"));
    item(sub, MF_STRING.0 | mark(chosen.as_deref() == Some("en")), ID_LANG_EN, &t("tray.lang_en"));
    for (i, code) in i18n::cached_languages(&ctx.dir).iter().take(MAX_LANGS).enumerate() {
        item(sub, MF_STRING.0 | mark(chosen.as_deref() == Some(code.as_str())), ID_LANG_BASE + i, &language_label(code));
    }
    sub
}

fn build(ctx: &Ctx) -> HMENU {
    let menu = unsafe { CreatePopupMenu() }.unwrap_or_default();
    let settings = ctx.opts.settings();
    let on = settings.network();
    item(menu, MF_STRING.0 | MF_GRAYED.0, ID_HEADER, &tf("tray.header", &[VERSION]));
    if let Some(v) = net::available() {
        item(menu, MF_STRING.0, ID_UPDATE, &tf("tray.update", &[&v]));
    }
    item(menu, MF_STRING.0 | if on { 0 } else { MF_GRAYED.0 }, ID_CHECK, &t("tray.check"));
    let sub = language_menu(ctx);
    item(menu, MF_POPUP.0, sub.0 as usize, &t("tray.language"));
    item(menu, MF_STRING.0 | if on { MF_CHECKED.0 } else { 0 }, ID_NETWORK, &t("tray.network"));
    item(menu, MF_SEPARATOR.0, 0, "");
    item(menu, MF_STRING.0, ID_GITHUB, &t("tray.github"));
    item(menu, MF_STRING.0, ID_REPORT, &t("tray.report"));
    item(menu, MF_STRING.0, ID_ABOUT, &t("tray.about"));
    item(menu, MF_SEPARATOR.0, 0, "");
    item(menu, MF_STRING.0, ID_UNINSTALL, &t("tray.uninstall"));
    item(menu, MF_STRING.0, ID_QUIT, &t("tray.quit"));
    menu
}

fn show_menu(hwnd: HWND, ctx: &Ctx) {
    unsafe {
        let menu = build(ctx);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

fn open(url: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn reload(ctx: &Ctx) {
    i18n::load(&ctx.dir, ctx.opts.settings().language().as_deref());
}

fn choose_language(ctx: &Ctx, code: Option<&str>) {
    ctx.opts.settings().set_language(code);
    reload(ctx);
    trace::event(&format!("language={}", code.unwrap_or("auto")));
}

fn command(hwnd: HWND, ctx: &Ctx, id: usize) {
    let settings = ctx.opts.settings();
    match id {
        ID_UPDATE => {
            let (cfg, opts) = (ctx.cfg.clone(), ctx.opts.clone());
            std::thread::spawn(move || update::install_available(&cfg, &opts));
        }
        ID_CHECK => net::check_now(),
        ID_NETWORK => {
            let on = !settings.network();
            settings.set_network(on);
            trace::event(&format!("network={}", if on { "on" } else { "off" }));
            net::wake();
        }
        ID_LANG_AUTO => choose_language(ctx, None),
        ID_LANG_EN => choose_language(ctx, Some("en")),
        i if (ID_LANG_BASE..ID_LANG_BASE + MAX_LANGS).contains(&i) => {
            if let Some(code) = i18n::cached_languages(&ctx.dir).get(i - ID_LANG_BASE) {
                choose_language(ctx, Some(code));
            }
        }
        ID_GITHUB => open(PROJECT_URL),
        ID_REPORT => open(ISSUES_URL),
        ID_ABOUT => install::notify(&ctx.opts, &tf("about.title", &[VERSION]), &t("about.detail")),
        ID_UNINSTALL => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--uninstall").args(ctx.opts.child_args()).spawn();
            }
        }
        ID_QUIT => {
            trace::event("quit");
            install::notify(&ctx.opts, &t("tray.quit_note"), "");
            unsafe { PostQuitMessage(0) };
        }
        _ => {}
    }
    refresh(hwnd);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(ctx) = CTX.get() else { return DefWindowProcW(hwnd, msg, wp, lp) };
    match msg {
        WM_TRAY => {
            if matches!(lp.0 as u32 & 0xFFFF, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) {
                show_menu(hwnd, ctx);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            command(hwnd, ctx, wp.0 & 0xFFFF);
            LRESULT(0)
        }
        WM_STATE => {
            reload(ctx);
            refresh(hwnd);
            LRESULT(0)
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            add(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn create(opts: &Opts, title: &str) -> Option<HWND> {
    let dir = install::install_dir(opts)?;
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let class = HSTRING::from(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            &HSTRING::from(title),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .ok()?;
        let settings = opts.settings();
        net::restore_available(&settings);
        let cfg = NetCfg { settings, dir: dir.clone(), endpoints: net::Endpoints::from_opts(opts), notify: hwnd.0 as isize };
        let _ = CTX.set(Ctx { opts: opts.clone(), dir, cfg: cfg.clone() });
        add(hwnd);
        net::start(cfg);
        Some(hwnd)
    }
}
