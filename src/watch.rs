use std::{ffi::c_void, io::Write, path::PathBuf, sync::{atomic::{AtomicUsize, Ordering::Relaxed}, Mutex}};
use windows::{core::*, Win32::{Foundation::*, Graphics::Dxgi::*, System::{LibraryLoader::*, Memory::*}}};

type P = *mut c_void;
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("SimsCouch")
}
pub fn log(s: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(dir().join("log.txt")) {
        let _ = writeln!(f, "{s}");
    }
}

unsafe fn swap(obj: P, i: usize, new: usize, old: &AtomicUsize) {
    let slot = (*(obj as *const *mut usize)).add(i);
    if *slot == new { return }
    let mut was = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut was).is_ok() {
        old.store(*slot, Relaxed);
        *slot = new;
        let _ = VirtualProtect(slot.cast(), 8, was, &mut was);
    }
}
macro_rules! old { ($a:ident, $t:ty) => { std::mem::transmute::<usize, $t>($a.load(Relaxed)) } }
type Present = unsafe extern "system" fn(P, u32, u32) -> HRESULT;
static PRESENT: AtomicUsize = AtomicUsize::new(0);
static PRESENT1: AtomicUsize = AtomicUsize::new(0);
static CHAIN: AtomicUsize = AtomicUsize::new(0);
static CHAIN_HWND: AtomicUsize = AtomicUsize::new(0);
static FRAME: AtomicUsize = AtomicUsize::new(0);

type Present1 = unsafe extern "system" fn(P, u32, u32, *const c_void) -> HRESULT;
type Create = unsafe extern "system" fn(P, P, *const DXGI_SWAP_CHAIN_DESC, *mut P) -> HRESULT;
type CreateHwnd = unsafe extern "system" fn(P, P, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const c_void, P, *mut P) -> HRESULT;

unsafe extern "system" fn create(f: P, d: P, desc: *const DXGI_SWAP_CHAIN_DESC, out: *mut P) -> HRESULT {
    let hr = old!(CHAIN, Create)(f, d, desc, out);
    if hr.is_ok() && !out.is_null() && !desc.is_null() {
        let b = &(*desc).BufferDesc;
        if b.Width < 64 { return hr }
        log(&format!("picture chain {}x{} format {} buffers {} effect {}", b.Width, b.Height, b.Format.0, (*desc).BufferCount, (*desc).SwapEffect.0));
        hook_chain(*out);
    }
    hr
}
unsafe extern "system" fn create_hwnd(f: P, d: P, w: HWND, desc: *const DXGI_SWAP_CHAIN_DESC1, full: *const c_void, o: P, out: *mut P) -> HRESULT {
    let hr = old!(CHAIN_HWND, CreateHwnd)(f, d, w, desc, full, o, out);
    if hr.is_ok() && !out.is_null() && !desc.is_null() {
        let b = &*desc;
        if (1..64).contains(&b.Width) { return hr }
        log(&format!("picture chain (new kind) {}x{} format {} buffers {} effect {}", b.Width, b.Height, b.Format.0, b.BufferCount, b.SwapEffect.0));
        hook_chain(*out);
    }
    hr
}
/// Once only: Steam's overlay hangs itself into the same place and calls whoever was there before it. Taking its
/// function as "the original" on a second visit would make the two of us call each other for ever.
unsafe fn hook_chain(c: P) {
    if PRESENT.load(Relaxed) == 0 { swap(c, 8, present as usize, &PRESENT); }
    if PRESENT1.load(Relaxed) == 0 { swap(c, 22, present1 as usize, &PRESENT1); }
}
thread_local!(static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
pub unsafe fn factory(name: &str, hr: i32, out: usize) {
    log(&format!("{name} {hr:#x}"));
    if hr < 0 || out == 0 { return }
    let f = *(out as *const P);
    if f.is_null() { return }
    if CHAIN.load(Relaxed) == 0 { swap(f, 10, create as usize, &CHAIN); }
    if CHAIN_HWND.load(Relaxed) == 0 && IUnknown::from_raw_borrowed(&f).is_some_and(|u| u.cast::<IDXGIFactory2>().is_ok()) { swap(f, 15, create_hwnd as usize, &CHAIN_HWND); }
}
unsafe extern "system" fn present1(s: P, sync: u32, flags: u32, p: *const c_void) -> HRESULT {
    let outer = !INSIDE.replace(true);
    if outer { before(s); }
    let hr = old!(PRESENT1, Present1)(s, sync, flags, p);
    if outer { INSIDE.set(false); }
    hr
}
unsafe extern "system" fn present(s: P, sync: u32, flags: u32) -> HRESULT {
    let outer = !INSIDE.replace(true);
    if outer { before(s); }
    let hr = old!(PRESENT, Present)(s, sync, flags);
    if outer { INSIDE.set(false); }
    hr
}
/// The working part is a file of its own, so that it can be changed while the game runs.
unsafe fn before(s: P) {
    type Before = unsafe extern "C" fn(P, usize);
    static NOW: Mutex<Option<(std::time::SystemTime, Before, Option<unsafe extern "C" fn()>)>> = Mutex::new(None);
    let n = FRAME.fetch_add(1, Relaxed);
    if n == 0 { log("first picture"); }
    let mut now = NOW.lock().unwrap();
    // for players: the file beside this one, once
    #[cfg(not(feature = "dev"))]
    if n == 0 {
        let p = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("couchcoop.dll"))).unwrap_or_default();
        *now = LoadLibraryW(&HSTRING::from(p.as_os_str())).ok().and_then(|h| Some((std::time::UNIX_EPOCH, std::mem::transmute(GetProcAddress(h, s!("before"))?), None)));
        log(if now.is_some() { "couchcoop.dll loaded" } else { "couchcoop.dll is missing: copy it beside dxgi.dll" });
    }
    #[cfg(feature = "dev")]
    if n % 60 == 0 {
        if let Ok(t) = std::fs::metadata(dir().join("logic.dll")).and_then(|m| m.modified()) {
            if now.as_ref().is_none_or(|(was, ..)| *was != t) {
                let copy = dir().join(format!("logic-{n}.dll"));
                if std::fs::copy(dir().join("logic.dll"), &copy).is_ok() {
                    if let Some((_, _, Some(stop))) = *now { stop(); }
                    *now = LoadLibraryW(&HSTRING::from(copy.as_os_str())).ok().and_then(|h| {
                        Some((t, std::mem::transmute(GetProcAddress(h, s!("before"))?), std::mem::transmute(GetProcAddress(h, s!("stop")))))
                    });
                    log(&format!("working part {} at picture {n}", if now.is_some() { "loaded" } else { "NOT loaded" }));
                }
            }
        }
    }
    let f = now.as_ref().map(|x| x.1);
    drop(now);
    if let Some(f) = f { f(s, n); }
}

/// Which graphics libraries sit in the game, for when nothing arrives.
fn libraries() {
    for n in ["dxgi.dll", "d3d9.dll", "d3d11.dll", "d3d12.dll", "d3d11on12.dll", "gameoverlayrenderer64.dll", "xinput1_3.dll", "xinput1_4.dll", "xinput9_1_0.dll"] {
        if let Ok(h) = unsafe { GetModuleHandleW(&HSTRING::from(n)) } {
            let mut b = [0u16; 400];
            let k = unsafe { GetModuleFileNameW(Some(h), &mut b) } as usize;
            log(&format!("has {}", String::from_utf16_lossy(&b[..k])));
        }
    }
}
pub fn start() {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::remove_file(dir().join("log.txt"));
    log("loaded");
    {
        for wait in [15, 45] { std::thread::sleep(std::time::Duration::from_secs(wait)); libraries(); log(&format!("{} pictures so far", FRAME.load(Relaxed))); }
    }
}
