//! Copy-hook shell extension loaded by Explorer. It only forwards the source path of each
//! directory operation to the watcher window and always answers yes.
//!
//! The DLL lives inside Explorer, so it has no allocator, no CRT and no panic path: the panic
//! handler calls a function that is never defined, so any code that could still panic fails
//! the link.

#![no_std]

#[allow(dead_code)]
mod proto;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicI32, Ordering};

type Guid = [u8; 16];
type Hresult = i32;

const fn guid(v: u128) -> Guid {
    let d1 = ((v >> 96) as u32).to_le_bytes();
    let d2 = ((v >> 80) as u16).to_le_bytes();
    let d3 = ((v >> 64) as u16).to_le_bytes();
    let d4 = (v as u64).to_be_bytes();
    [
        d1[0], d1[1], d1[2], d1[3], d2[0], d2[1], d3[0], d3[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7],
    ]
}

const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

const CLSID: Guid = guid(proto::CLSID);
const IID_UNKNOWN: Guid = guid(0x00000000_0000_0000_C000_000000000046);
const IID_CLASS_FACTORY: Guid = guid(0x00000001_0000_0000_C000_000000000046);
const IID_COPY_HOOK_W: Guid = guid(0x000214FC_0000_0000_C000_000000000046);

const WATCHER_CLASS: [u16; proto::WATCHER_CLASS.len() + 1] = wide(proto::WATCHER_CLASS);

const S_OK: Hresult = 0;
const S_FALSE: Hresult = 1;
const E_NOINTERFACE: Hresult = 0x8000_4002u32 as i32;
const E_POINTER: Hresult = 0x8000_4003u32 as i32;
const CLASS_E_NOAGGREGATION: Hresult = 0x8004_0110u32 as i32;
const CLASS_E_CLASSNOTAVAILABLE: Hresult = 0x8004_0111u32 as i32;

const IDYES: u32 = 6;
const WM_COPYDATA: u32 = 0x4A;
const SMTO_BLOCK: u32 = 1;
const SMTO_ABORTIFHUNG: u32 = 2;
const SEND_TIMEOUT_MS: u32 = 50;
const HWND_MESSAGE: *mut c_void = -3isize as *mut c_void;

#[repr(C)]
struct CopyData {
    data: usize,
    len: u32,
    ptr: *const c_void,
}

#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: *mut c_void, after: *mut c_void, class: *const u16, title: *const u16) -> *mut c_void;
    fn SendMessageTimeoutW(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
}

// Never defined: a panic inside Explorer would take it down, so any surviving panic path breaks the link.
extern "Rust" {
    fn hook_has_a_panic_path() -> !;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { hook_has_a_panic_path() }
}

#[no_mangle]
pub extern "system" fn _DllMainCRTStartup(_: *mut c_void, _: u32, _: *mut c_void) -> i32 {
    1
}

static LIVE: AtomicI32 = AtomicI32::new(0);

unsafe fn wide_len(p: *const u16) -> usize {
    let mut n = 0;
    while n <= proto::MAX_CHARS {
        if *p.add(n) == 0 {
            return n;
        }
        n += 1;
    }
    0
}

// Explorer waits for this callback: never block it, so the send is bounded and gives up on a hung watcher.
unsafe fn notify(src: *const u16) {
    if src.is_null() {
        return;
    }
    let n = wide_len(src);
    if n == 0 {
        return;
    }
    let hwnd = FindWindowExW(HWND_MESSAGE, null_mut(), WATCHER_CLASS.as_ptr(), null());
    if hwnd.is_null() {
        return;
    }
    let data = CopyData { data: (proto::COPY_TAG << 32 | GetCurrentProcessId() as u64) as usize, len: (2 * n) as u32, ptr: src.cast() };
    let mut result = 0usize;
    SendMessageTimeoutW(
        hwnd,
        WM_COPYDATA,
        0,
        &data as *const CopyData as isize,
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        SEND_TIMEOUT_MS,
        &mut result,
    );
}

#[repr(C)]
struct Obj<V: 'static> {
    vtbl: &'static V,
    iid: Guid,
}

type Qi = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;

#[repr(C)]
struct HookVtbl {
    query_interface: Qi,
    add_ref: Count,
    release: Count,
    copy_callback: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, *const u16, u32, *const u16, u32) -> u32,
}

#[repr(C)]
struct FactoryVtbl {
    query_interface: Qi,
    add_ref: Count,
    release: Count,
    create_instance: unsafe extern "system" fn(*mut c_void, *mut c_void, *const Guid, *mut *mut c_void) -> Hresult,
    lock_server: unsafe extern "system" fn(*mut c_void, i32) -> Hresult,
}

static HOOK_VTBL: HookVtbl =
    HookVtbl { query_interface, add_ref, release, copy_callback };
static FACTORY_VTBL: FactoryVtbl =
    FactoryVtbl { query_interface, add_ref, release, create_instance, lock_server };
static HOOK: Obj<HookVtbl> = Obj { vtbl: &HOOK_VTBL, iid: IID_COPY_HOOK_W };
static FACTORY: Obj<FactoryVtbl> = Obj { vtbl: &FACTORY_VTBL, iid: IID_CLASS_FACTORY };

unsafe extern "system" fn query_interface(this: *mut c_void, riid: *const Guid, out: *mut *mut c_void) -> Hresult {
    if riid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    if *riid == IID_UNKNOWN || *riid == (*this.cast::<Obj<()>>()).iid {
        add_ref(this);
        *out = this;
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "system" fn add_ref(_: *mut c_void) -> u32 {
    (LIVE.fetch_add(1, Ordering::AcqRel) + 1) as u32
}

unsafe extern "system" fn release(_: *mut c_void) -> u32 {
    (LIVE.fetch_sub(1, Ordering::AcqRel) - 1) as u32
}

unsafe extern "system" fn copy_callback(
    _this: *mut c_void,
    _hwnd: *mut c_void,
    _func: u32,
    _flags: u32,
    src: *const u16,
    _src_attribs: u32,
    _dst: *const u16,
    _dst_attribs: u32,
) -> u32 {
    notify(src);
    IDYES
}

unsafe extern "system" fn create_instance(
    _this: *mut c_void,
    outer: *mut c_void,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    if !outer.is_null() {
        return CLASS_E_NOAGGREGATION;
    }
    query_interface(&HOOK as *const Obj<HookVtbl> as *mut c_void, riid, out)
}

unsafe extern "system" fn lock_server(_: *mut c_void, lock: i32) -> Hresult {
    LIVE.fetch_add(if lock != 0 { 1 } else { -1 }, Ordering::AcqRel);
    S_OK
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const Guid, riid: *const Guid, out: *mut *mut c_void) -> Hresult {
    if clsid.is_null() || riid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    if *clsid != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    query_interface(&FACTORY as *const Obj<FactoryVtbl> as *mut c_void, riid, out)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> Hresult {
    if LIVE.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
