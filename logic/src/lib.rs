//! The working part: watches what the game gives the graphics card, and joins two views. Reloaded while the game runs.
#![allow(function_casts_as_integer)]
mod body;
mod join;
mod search;
mod link;
mod desk;
mod mouse;
mod paint;
mod play;
mod ps;
mod thumb;
mod ui;
mod py;
mod spot;
mod floor;
mod fx;
mod twin;
mod tables;
use std::{collections::HashMap, ffi::c_void, io::Write, path::PathBuf, sync::{atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed}, Mutex}};
use tables::{old, SLOTS};
use windows::{core::*, Win32::Graphics::{Direct3D11::*, Dxgi::*}};

pub type P = *mut c_void;
/// Every how many pictures the log tells how things go: a few times an hour is enough for a report.
pub const OFTEN: usize = if cfg!(feature = "dev") { 600 } else { 60000 };
pub fn dir() -> PathBuf { PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("SimsCouch") }
pub fn log(s: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(dir().join("log.txt")) { let _ = writeln!(f, "{s}"); }
}
/// Whose picture is being drawn (2 = not known): the game writes the camera's place into a 288-byte block of numbers.
static SHOWN: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static SIDE: AtomicUsize = AtomicUsize::new(2);
/// Blocks already looked at: address, with the lowest bit set when it has that size.
static SIZES: [AtomicUsize; 4096] = [const { AtomicUsize::new(0) }; 4096];
unsafe fn named(r: P) -> bool {
    let (a, s) = (r as usize, &SIZES[(r as usize >> 4) % 4096]);
    let v = s.load(Relaxed);
    if v & !1 == a { return v & 1 == 1; }
    let is = constants(r) == 288;
    s.store(a | is as usize, Relaxed);
    is
}
static LISTS: AtomicU32 = AtomicU32::new(0);
/// The game's menus are the last list but one; it is the same list in every picture.
static LAST_LIST: AtomicUsize = AtomicUsize::new(0);
static ALMOST: AtomicUsize = AtomicUsize::new(0);
static MENUS: AtomicUsize = AtomicUsize::new(0);
static RAN: AtomicBool = AtomicBool::new(false);
static HIDE: AtomicBool = AtomicBool::new(false);
/// The picture the game puts everything on before it goes to the screen, as big as the screen (`SCREEN`: width, height).
static WHOLE: AtomicUsize = AtomicUsize::new(0);
static SCREEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
thread_local!(static MINE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) });
/// Frames still to write down.
static LEFT: AtomicUsize = AtomicUsize::new(0);
static FRAME: AtomicUsize = AtomicUsize::new(0);
static CALLS: [AtomicU32; SLOTS.len()] = [const { AtomicU32::new(0) }; SLOTS.len()];
static OPEN: Mutex<Option<HashMap<(usize, usize), (usize, u32)>>> = Mutex::new(None);
static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
fn on(slot: usize) -> bool {
    let on = LEFT.load(Relaxed) > 0;
    if on { CALLS[slot].fetch_add(1, Relaxed); }
    on
}
/// kind, frame, a, b, c, length, bytes
fn note(kind: u32, a: u64, b: u64, c: P, data: &[u8]) {
    let mut o = OUT.lock().unwrap();
    o.extend(kind.to_le_bytes());
    o.extend((FRAME.load(Relaxed) as u32).to_le_bytes());
    for v in [a, b, c as u64, data.len() as u64] { o.extend(v.to_le_bytes()); }
    o.extend(data);
}
unsafe fn bytes<'a>(p: *const c_void, n: usize) -> &'a [u8] { std::slice::from_raw_parts(p.cast(), n) }
/// The size of a constant buffer; 0 for anything else.
unsafe fn constants(res: P) -> u32 {
    let Some(r) = ID3D11Resource::from_raw_borrowed(&res) else { return 0 };
    let Ok(b) = r.cast::<ID3D11Buffer>() else { return 0 };
    let mut d = D3D11_BUFFER_DESC::default();
    b.GetDesc(&mut d);
    if d.BindFlags & D3D11_BIND_CONSTANT_BUFFER.0 as u32 != 0 { d.ByteWidth } else { 0 }
}

type Map = unsafe extern "system" fn(P, P, u32, u32, u32, *mut D3D11_MAPPED_SUBRESOURCE) -> HRESULT;
type Unmap = unsafe extern "system" fn(P, P, u32);
type Update = unsafe extern "system" fn(P, P, u32, *const D3D11_BOX, *const c_void, u32, u32);
type Update1 = unsafe extern "system" fn(P, P, u32, *const D3D11_BOX, *const c_void, u32, u32, u32);
type Bind = unsafe extern "system" fn(P, u32, u32, *const P);
type Bind1 = unsafe extern "system" fn(P, u32, u32, *const P, *const u32, *const u32);
type Draw = unsafe extern "system" fn(P, u32, u32, i32);
type DrawMany = unsafe extern "system" fn(P, u32, u32, u32, i32, u32);
type Targets = unsafe extern "system" fn(P, u32, *const P, P);
type Run = unsafe extern "system" fn(P, P, i32);

pub unsafe extern "system" fn bind(c: P, at: u32, n: u32, b: *const P) {
    if on(0) && !b.is_null() { note(3, at as u64, 0, c, bytes(b.cast(), n as usize * 8)); }
    std::mem::transmute::<usize, Bind>(old(c, 0))(c, at, n, b)
}
pub unsafe extern "system" fn draw(c: P, n: u32, a: u32, b: i32) {
    if on(1) { note(4, n as u64, 1, c, &[]); }
    std::mem::transmute::<usize, Draw>(old(c, 1))(c, n, a, b)
}
pub unsafe extern "system" fn map(c: P, r: P, sub: u32, kind: u32, fl: u32, m: *mut D3D11_MAPPED_SUBRESOURCE) -> HRESULT {
    let hr = std::mem::transmute::<usize, Map>(old(c, 2))(c, r, sub, kind, fl, m);
    if twin::ON.load(Relaxed) && hr.is_ok() && !m.is_null() && named(r) { MINE.set((r as usize, (*m).pData as usize)); }
    if on(2) && hr.is_ok() && !m.is_null() {
        let n = constants(r);
        if n > 0 { OPEN.lock().unwrap().get_or_insert_default().insert((c as usize, r as usize), ((*m).pData as usize, n)); }
    }
    hr
}
pub unsafe extern "system" fn unmap(c: P, r: P, sub: u32) {
    let (mr, mp) = MINE.get();
    if mr == r as usize && mr != 0 {
        if let Some((w, e)) = twin::whose((mp as *const [f32; 3]).read_unaligned()) { SIDE.store(w | e << 4, Relaxed); }
        MINE.set((0, 0));
    }
    if on(3) {
        let e = OPEN.lock().unwrap().as_mut().and_then(|o| o.remove(&(c as usize, r as usize)));
        if let Some((p, n)) = e { note(1, r as u64, 0, c, bytes(p as *const c_void, n as usize)); }
    }
    std::mem::transmute::<usize, Unmap>(old(c, 3))(c, r, sub)
}
pub unsafe extern "system" fn targets(c: P, n: u32, v: *const P, z: P) {
    tables::again();
    if on(4) || HIDE.load(Relaxed) {
        let mut s = [0u32; 5];
        if n > 0 && !v.is_null() {
            if let Some(Ok(r)) = ID3D11RenderTargetView::from_raw_borrowed(&*v).map(|v| v.GetResource()) {
                if let Ok(t) = r.cast::<ID3D11Texture2D>() {
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    t.GetDesc(&mut d);
                    s = [d.Width, d.Height, d.Format.0 as u32, t.as_raw() as usize as u32, (t.as_raw() as usize >> 32) as u32];
                }
            }
        }
        if s[2] == 87 && s[0] == SCREEN[0].load(Relaxed) && s[1] == SCREEN[1].load(Relaxed) { WHOLE.store(s[3] as usize | (s[4] as usize) << 32, Relaxed); }
        if LEFT.load(Relaxed) > 0 { note(5, n as u64, z as u64, c, bytes(s.as_ptr().cast(), 20)); }
    }
    std::mem::transmute::<usize, Targets>(old(c, 4))(c, n, v, z)
}
pub unsafe extern "system" fn update(c: P, r: P, sub: u32, b: *const D3D11_BOX, d: *const c_void, rp: u32, dp: u32) {
    if on(5) && !d.is_null() { updated(c, r, b, d); }
    std::mem::transmute::<usize, Update>(old(c, 5))(c, r, sub, b, d, rp, dp)
}
unsafe fn updated(c: P, r: P, b: *const D3D11_BOX, d: *const c_void) {
    let n = constants(r);
    if n > 0 { let (at, n) = if b.is_null() { (0, n) } else { ((*b).left, (*b).right - (*b).left) }; note(2, r as u64, at as u64, c, bytes(d, n as usize)); }
}
pub unsafe extern "system" fn draw_many(c: P, n: u32, k: u32, a: u32, b: i32, i: u32) {
    if on(6) { note(4, n as u64, k as u64, c, &[]); }
    std::mem::transmute::<usize, DrawMany>(old(c, 6))(c, n, k, a, b, i)
}
pub unsafe extern "system" fn run(c: P, list: P, keep: i32) {
    if on(7) { note(6, list as u64, 0, c, &[]); }
    LISTS.fetch_add(1, Relaxed);
    let before = LAST_LIST.swap(list as usize, Relaxed);
    ALMOST.store(before, Relaxed);
    let go = || std::mem::transmute::<usize, Run>(old(c, 7))(c, list, keep);
    let menus = list as usize == MENUS.load(Relaxed);
    if menus { RAN.store(true, Relaxed); }
    if HIDE.load(Relaxed) && menus { join::without(c, WHOLE.load(Relaxed) as P, &go); } else { go(); }
}
pub unsafe extern "system" fn update1(c: P, r: P, sub: u32, b: *const D3D11_BOX, d: *const c_void, rp: u32, dp: u32, fl: u32) {
    if on(8) && !d.is_null() { updated(c, r, b, d); }
    std::mem::transmute::<usize, Update1>(old(c, 8))(c, r, sub, b, d, rp, dp, fl)
}
pub unsafe extern "system" fn bind1(c: P, at: u32, n: u32, b: *const P, first: *const u32, many: *const u32) {
    if on(9) && !b.is_null() { note(3, at as u64, if first.is_null() { 0 } else { *first as u64 }, c, bytes(b.cast(), n as usize * 8)); }
    std::mem::transmute::<usize, Bind1>(old(c, 9))(c, at, n, b, first, many)
}

unsafe fn picture(chain: &IDXGISwapChain) -> Result<()> {
    let dev: ID3D11Device = chain.GetDevice()?;
    let ctx = dev.GetImmediateContext()?;
    let tex: ID3D11Texture2D = chain.GetBuffer(0)?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    tex.GetDesc(&mut d);
    (d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0);
    let mut copy = None;
    dev.CreateTexture2D(&d, None, Some(&mut copy))?;
    let copy = copy.unwrap();
    ctx.CopyResource(&copy, &tex);
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
    // a quarter of the size is enough to look at
    let k = (d.Width as usize / 960).max(1);
    let (w, h) = (d.Width as usize / k, d.Height as usize / k);
    let mut o = vec![];
    for v in [w as u32, h as u32, d.Format.0 as u32] { o.extend(v.to_le_bytes()); }
    for y in 0..h { let row = (m.pData as *const u8).add(y * k * m.RowPitch as usize); for x in 0..w { o.extend(bytes(row.add(x * k * 4).cast(), 4)); } }
    ctx.Unmap(&copy, 0);
    let _ = std::fs::write(dir().join(format!("pic{}.raw", FRAME.load(Relaxed))), o);
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn before(s: P, n: usize) {
    FRAME.store(n, Relaxed);
    let Some(chain) = IDXGISwapChain::from_raw_borrowed(&s) else { return };
    static KNOWN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap();
    if known.is_empty() || (n % 30 == 0 && std::fs::remove_file(dir().join("scan")).is_ok()) {
        if let Ok(Ok(c)) = chain.GetDevice::<ID3D11Device>().map(|d| d.GetImmediateContext()) {
            let t = std::time::Instant::now();
            *known = tables::channels(c.as_raw()).iter().map(|p| *p as usize).collect();
            if !known.contains(&(c.as_raw() as usize)) { known.push(c.as_raw() as usize); }
            tables::MAIN.store(c.as_raw() as usize, Relaxed);
            log(&format!("main channel {:x}; all {known:x?} ({} ms)", c.as_raw() as usize, t.elapsed().as_millis()));
        }
    }
    for c in known.iter() { tables::hook(*c as P); }
    drop(known);
    if n % OFTEN == 0 {
        log(&format!("on {} two {} turn {} ticks {} sims {:?} {:?}", play::ON.load(Relaxed), play::TWO.load(Relaxed), twin::TURN.load(Relaxed), link::ticks(), link::who(0).at, link::who(1).at));
        static T: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        let was = T.lock().unwrap().replace(std::time::Instant::now());
        if let Some(w) = was { log(&format!("{:.0} pictures a second; player 1 {}, player 2 {}", OFTEN as f32 / w.elapsed().as_secs_f32(), SHOWN[0].swap(0, Relaxed), SHOWN[1].swap(0, Relaxed))); }
    }
    join::ON.store(play::TWO.load(Relaxed), Relaxed);
    let side = SIDE.swap(2, Relaxed);
    let (side, slot) = (side & 15, side >> 4);
    let lists = LISTS.swap(0, Relaxed);
    // the travel map has no scene: far fewer lists than a picture with one
    static USUAL: AtomicU32 = AtomicU32::new(0);
    static FEW: AtomicU32 = AtomicU32::new(0);
    // (the fewest of the last pictures with one: a single busy picture, right after loading for example, says nothing)
    static LOW: AtomicU32 = AtomicU32::new(u32::MAX);
    static SEEN: AtomicU32 = AtomicU32::new(0);
    if side < 2 {
        LOW.fetch_min(lists, Relaxed);
        if SEEN.fetch_add(1, Relaxed) % 60 == 59 { USUAL.store(LOW.swap(u32::MAX, Relaxed), Relaxed); } else { USUAL.fetch_min(lists, Relaxed); }
    }
    if lists * 4 < USUAL.load(Relaxed) * 3 { FEW.fetch_add(1, Relaxed); } else { FEW.store(0, Relaxed); }
    play::FLAT.store(FEW.load(Relaxed) > 20, Relaxed);
    // a message of Steam ("controller connected") adds a list of its own at the end: then the menus stay the list they were
    static CLEAN: AtomicU32 = AtomicU32::new(u32::MAX);
    static MORE: AtomicU32 = AtomicU32::new(0);
    let ran = RAN.swap(false, Relaxed);
    if side < 2 && lists > 4 {
        if lists <= CLEAN.load(Relaxed) || MORE.fetch_add(1, Relaxed) > 4000 { CLEAN.store(lists, Relaxed); MORE.store(0, Relaxed); }
        let a = ALMOST.load(Relaxed);
        if (lists == CLEAN.load(Relaxed) || !ran) && MENUS.swap(a, Relaxed) != a { log(&format!("menus are list {a:x} of {lists}")); }
    }
    if let Ok(d) = chain.GetDesc() { SCREEN[0].store(d.BufferDesc.Width, Relaxed); SCREEN[1].store(d.BufferDesc.Height, Relaxed); }
    HIDE.store(play::ON.load(Relaxed) && !play::GAME_UI.load(Relaxed), Relaxed);
    if n % OFTEN == 0 { let k = floor::TOOK[1].swap(0, Relaxed); let t = floor::TOOK[0].swap(0, Relaxed); if k > 0 { log(&format!("floor changed {k} times, {} us each", t / k)); } }
    if n % OFTEN == 0 { log(&format!("{lists} lists; whole {:x} screen {:?}", WHOLE.load(Relaxed), SCREEN)); }
    if n % 600 == 0 { for s in &SIZES { s.store(0, Relaxed); } }
    if side < 2 { SHOWN[side].fetch_add(1, Relaxed); }
    if side < 2 && join::ON.load(Relaxed) {
        if let Err(e) = join::halves(chain, side) { log(&format!("join {e:?}")); }
    }
    static CAMS: Mutex<[Option<[[f32; 4]; 4]>; 2]> = Mutex::new([None; 2]);
    let mut cams = CAMS.lock().unwrap();
    if side < 2 { cams[side] = Some(twin::camera(side, slot)); }
    if (play::ON.load(Relaxed) && side < 2) || play::GAME_UI.load(Relaxed) || play::ASKING.load(Relaxed) || play::ALONE.load(Relaxed) { play::paint(chain, &cams); }
    drop(cams);
    LISTS.store(0, Relaxed);
    play::every();
    twin::every(n);
    py::every(n);
    #[cfg(feature = "dev")]
    tools(chain, n);
}
#[cfg(feature = "dev")]
unsafe fn tools(chain: &IDXGISwapChain, n: usize) {
    search::every();
    spot::every(n);
    if n % 30 == 0 { search::orders(); }
    let left = LEFT.load(Relaxed);
    if left > 0 {
        let _ = picture(chain);
        LEFT.store(left - 1, Relaxed);
        if left == 1 {
            let _ = std::fs::write(dir().join("frames.bin"), std::mem::take(&mut *OUT.lock().unwrap()));
            log(&format!("captured; calls {:?}", CALLS.each_ref().map(|c| c.swap(0, Relaxed))));
        }
    } else if n % 30 == 0 && std::fs::remove_file(dir().join("cap")).is_ok() {
        LEFT.store(3, Relaxed);
        if let Ok(t) = chain.GetBuffer::<ID3D11Texture2D>(0) { log(&format!("screen {:x}", t.as_raw() as usize)); }
    }
}
#[no_mangle]
pub unsafe extern "C" fn stop() { mouse::steam::stop(); ps::stop(); body::stop(); ui::stop(); twin::stop(); spot::stop(); tables::unhook(); }
