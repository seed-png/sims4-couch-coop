//! The page of memory shared with the script in the game (couch.py).
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Memory::*;
const SIZE: u32 = 1 << 17;
const MENU: usize = 4096;
const ASK: usize = 65536;
const ROOM: usize = 16384;
static AT: AtomicUsize = AtomicUsize::new(0);
/// Kept for as long as the game runs, so a reloaded part finds the same page.
fn page() -> usize {
    let a = AT.load(Relaxed);
    if a != 0 { return a }
    unsafe {
        // a real file: both sides surely get the same page
        let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(crate::dir().join("page.bin")) else { return 0 };
        if f.metadata().map_or(0, |m| m.len()) != SIZE as u64 { let _ = f.set_len(SIZE as u64); }
        let h = match CreateFileMappingW(HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&f)), None, PAGE_READWRITE, 0, SIZE, None) { Ok(h) => h, Err(e) => { crate::log(&format!("no shared page: {e:?}")); return 0 } };
        let a = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, SIZE as usize).Value as usize;
        if a == 0 { crate::log(&format!("no shared page: {:?}", windows::core::Error::from_thread())); return 0 }
        AT.store(a, Relaxed);
        a
    }
}
unsafe fn word<'a>(at: usize) -> &'a AtomicU32 { &*((page() + at) as *const AtomicU32) }
#[derive(Clone, Copy, Default)]
pub struct Who { pub at: [f32; 3], pub facing: f32, pub level: i32, pub here: bool, /** the Sim is out, `at` is the middle of the lot */ pub out: bool }
pub fn who(p: usize) -> Who {
    if page() == 0 || !fresh() { return Who::default() }
    unsafe {
        let v = ((page() + 16 + p * 32) as *const [u32; 6]).read_volatile();
        Who { at: [f32::from_bits(v[0]), f32::from_bits(v[1]), f32::from_bits(v[2])], facing: f32::from_bits(v[3]), level: v[4] as i32, here: v[5] == 1, out: v[5] == 2 }
    }
}
/// How often the game's script has run.
pub fn ticks() -> u32 { if page() == 0 { 0 } else { unsafe { word(0).load(Relaxed) } } }
/// The text for a player's half, when it is newer than `seen`.
pub fn text(p: usize, seen: &mut u32) -> Option<String> {
    if page() == 0 { return None }
    unsafe {
        let at = MENU + p * ROOM;
        let n = word(at).load(Acquire);
        if n == *seen || n & 1 == 1 { return None }
        let l = (word(at + 4).load(Relaxed) as usize).min(ROOM - 8);
        let b = std::slice::from_raw_parts((page() + at + 8) as *const u8, l).to_vec();
        if word(at).load(Acquire) != n { return None }
        *seen = n;
        String::from_utf8(b).ok()
    }
}
/// Sends orders to the script once it has read the ones before; false = try again next picture.
pub fn ask(p: usize, orders: &str) -> bool {
    if page() == 0 { return false }
    unsafe {
        let at = ASK + p * ROOM;
        let n = word(at).load(Relaxed);
        if n != 0 && word(8 + p * 4).load(Relaxed) != n { return false }
        let l = orders.len().min(ROOM - 8);
        word(at).store(n | 1, Release);
        std::ptr::copy_nonoverlapping(orders.as_ptr(), (page() + at + 8) as *mut u8, l);
        word(at + 4).store(l as u32, Relaxed);
        word(at).store((n | 1) + 1, Release);
        true
    }
}

/// Where the top of a Sim's head is.
pub fn head(p: usize) -> [f32; 3] {
    if page() == 0 { return [0.0; 3] }
    unsafe { ((page() + 128 + p * 16) as *const [f32; 3]).read_volatile() }
}
pub fn pads() -> [Option<u32>; 2] {
    if page() == 0 { return [None; 2] }
    unsafe { let v = ((page() + 2048) as *const [u32; 3]).read(); if v[0] != std::process::id() { [None; 2] } else { [v[1].checked_sub(1), v[2].checked_sub(1)] } }
}
pub fn keep_pads(p: [Option<u32>; 2]) {
    if page() != 0 { unsafe { ((page() + 2048) as *mut [u32; 3]).write([std::process::id(), p[0].map_or(0, |v| v + 1), p[1].map_or(0, |v| v + 1)]) } }
}
/// Tells the script that this game version is not supported; it shows the player a note.
pub fn unknown_game(yes: bool) { if page() != 0 { unsafe { ((page() + 2068) as *mut u32).write_volatile(yes as u32) } } }
/// Which start of this part the running script belongs to.
pub fn started() -> u32 { if page() == 0 { 0 } else { unsafe { ((page() + 2064) as *const u32).read_volatile() } } }
/// Does the script still speak? It is silent in the main menu, on the map and while a place loads; what is on the page
/// then is from before.
pub fn fresh() -> bool {
    static LAST: std::sync::Mutex<Option<(u32, std::time::Instant, bool)>> = std::sync::Mutex::new(None);
    let t = ticks();
    let mut l = LAST.lock().unwrap();
    match *l {
        Some((was, at, moved)) if was == t => moved && at.elapsed().as_millis() < 2500,
        // the very first number may be an old one
        None => { *l = Some((t, std::time::Instant::now(), false)); false }
        _ => { *l = Some((t, std::time::Instant::now(), true)); true }
    }
}
