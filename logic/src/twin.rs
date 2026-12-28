//! Player 2's camera. Once per picture the game copies its active camera into the renderer; the processor stops us at
//! that one call and on every other picture we pass our own copy instead. The game's code is not changed.
use crate::{dir, log, spot};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;

/// `mov rdx,[rdi+10h]; mov rcx,rax; mov rbx,rax; call ....; xor r8d,r8d; xor edx,edx; mov rcx,rbx` (rdx = the active
/// camera). An update of the game moves it, so it is looked for; `None` = any byte. Seen in 1.130.87 at 0x183df2.
const CODE: [Option<u8>; 23] = { const fn b(v: u8) -> Option<u8> { Some(v) } [b(0x48), b(0x8b), b(0x57), b(0x10), b(0x48), b(0x8b), b(0xc8), b(0x48), b(0x8b), b(0xd8), b(0xe8), None, None, None, None, b(0x45), b(0x33), b(0xc0), b(0x33), b(0xd2), b(0x48), b(0x8b), b(0xcb)] };
/// From the first byte to the call.
const CALL: usize = 10;
/// 0 = not looked yet, 1 = looking, 2 = not there or not alone, else the address of the call
static SITE: AtomicUsize = AtomicUsize::new(0);
/// The game changed too much: no split, everything else of the game stays as it is.
pub static FAIL: AtomicBool = AtomicBool::new(false);
fn fail(why: &str) { if !FAIL.swap(true, SeqCst) { log(&format!("this game version is not supported yet: {why}")); } }
/// Finds the one place in the game's code that looks like `CODE`.
unsafe fn seek(name: &str, code: &[Option<u8>], call: usize) -> Option<usize> {
    let base = GetModuleHandleW(None).ok()?.0 as usize;
    let word = |a: usize| (a as *const u32).read_unaligned() as usize;
    let pe = base + word(base + 60);
    let first = pe + 24 + (word(pe + 20) & 0xffff);
    let mut hits = vec![];
    for k in 0..word(pe + 6) & 0xffff {
        let s = first + k * 40;
        if word(s + 36) & 0x2000_0000 == 0 { continue } // no code in this part
        let (mut a, end) = (base + word(s + 12), base + word(s + 12) + word(s + 8));
        while a < end {
            // only what can be read; a match across the edge of two pieces is found by going back a little
            let mut m = windows::Win32::System::Memory::MEMORY_BASIC_INFORMATION::default();
            if windows::Win32::System::Memory::VirtualQuery(Some(a as *const _), &mut m, size_of_val(&m)) == 0 { break }
            let stop = (m.BaseAddress as usize + m.RegionSize).min(end);
            if crate::search::readable(a, 1) {
                let from = if a > base + word(s + 12) && crate::search::readable(a - code.len(), 1) { a - code.len() + 1 } else { a };
                let b = core::slice::from_raw_parts(from as *const u8, stop - from);
                for (i, w) in b.windows(code.len()).enumerate() {
                    if w[0] == 0x48 && Some(w[2]) == code[2] && w.iter().zip(code).all(|(x, y)| y.is_none_or(|y| y == *x)) { hits.push(from + i); }
                }
            }
            a = stop;
        }
    }
    hits.dedup();
    if hits.len() == 1 { Some(hits[0] + call) } else { log(&format!("{} places look like the {name} code", hits.len())); None }
}
/// Is this really a camera as we know it? Three directions at right angles, a lens, and a view that undoes the place.
unsafe fn known(c: *const f32) -> bool {
    if !crate::search::readable(c as usize, SIZE) { return false }
    let (w, v, p) = (get(c, 0x30), get(c, 0xf0), get(c, 0x70));
    let dot = |a: usize, b: usize| (0..3).map(|k| w[a][k] * w[b][k]).sum::<f32>();
    let straight = (0..3).all(|a| (0..3).all(|b| (dot(a, b) - if a == b { 1.0 } else { 0.0 }).abs() < 0.01));
    let undo = mul(&w, &v);
    let one = (0..4).all(|r| (0..4).all(|k| (undo[r][k] - if r == k { 1.0 } else { 0.0 }).abs() < 0.05));
    straight && one && p[1][1].is_finite() && p[1][1] > 0.1
}
/// Strange cameras in a row; a few are normal while a place loads.
static ODD: AtomicU32 = AtomicU32::new(0);
const SIZE: usize = 0x700;
#[repr(C, align(64))]
struct Cam(UnsafeCell<[f32; SIZE / 4]>);
unsafe impl Sync for Cam {}
static CAM: [Cam; 4] = [const { Cam(UnsafeCell::new([0.0; SIZE / 4])) }; 4];
static LAST: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// How many pictures have been started; odd ones are player 2's.
pub static TURN: AtomicU32 = AtomicU32::new(0);
pub static ON: AtomicBool = AtomicBool::new(false);
static VEH: AtomicUsize = AtomicUsize::new(0);
static AT: AtomicUsize = AtomicUsize::new(0);
/// Where the game has the viewer for its effects.
static FX: AtomicUsize = AtomicUsize::new(0);

/// The last places both cameras stood at, to recognise whose picture is being drawn.
static EYES: [[[AtomicU32; 3]; 4]; 2] = [const { [const { [const { AtomicU32::new(0) }; 3] }; 4] }; 2];
static MATS: [[[AtomicU32; 16]; 4]; 2] = [const { [const { [const { AtomicU32::new(0) }; 16] }; 4] }; 2];
/// The camera of a picture found with `whose`.
pub fn camera(who: usize, at: usize) -> M { std::array::from_fn(|r| std::array::from_fn(|c| f32::from_bits(MATS[who][at][r * 4 + c].load(Relaxed)))) }
fn remember(who: usize, t: u32, w: &M) {
    for r in 0..4 { for c in 0..4 { MATS[who][t as usize / 2 % 4][r * 4 + c].store(w[r][c].to_bits(), Relaxed); } }
    for k in 0..3 { EYES[who][t as usize / 2 % 4][k].store(w[3][k].to_bits(), Relaxed); } }
pub fn whose(p: [f32; 3]) -> Option<(usize, usize)> {
    (0..8).map(|i| (i / 4, i % 4)).find(|(w, e)| (0..3).all(|k| (f32::from_bits(EYES[*w][*e][k].load(Relaxed)) - p[k]).abs() < 0.001))
}
type M = [[f32; 4]; 4];
fn mul(a: &M, b: &M) -> M {
    let mut o = [[0.0; 4]; 4];
    for r in 0..4 { for c in 0..4 { o[r][c] = (0..4).map(|k| a[r][k] * b[k][c]).sum(); } }
    o
}
unsafe fn get(c: *const f32, at: usize) -> M { (c.byte_add(at) as *const M).read_unaligned() }
unsafe fn put(c: *mut f32, at: usize, m: &M) { (c.byte_add(at) as *mut M).write_unaligned(*m) }
/// Turns a copied camera into one standing at `w` (rows: right, up, back, place) and refreshes everything made from it.
unsafe fn place(c: *mut f32, w: &M) {
    let old = get(c, 0x30);
    let (proj, back) = (get(c, 0x70), get(c, 0xb0));
    let dot = |r: usize| -(0..3).map(|k| w[r][k] * w[3][k]).sum::<f32>();
    let view: M = [[w[0][0], w[1][0], w[2][0], 0.0], [w[0][1], w[1][1], w[2][1], 0.0], [w[0][2], w[1][2], w[2][2], 0.0], [dot(0), dot(1), dot(2), 1.0]];
    let mut turn = view;
    turn[3] = [0.0, 0.0, 0.0, 1.0];
    put(c, 0x30, w);
    put(c, 0xf0, &view);
    put(c, 0x130, &mul(&turn, &proj));
    put(c, 0x170, &mul(&view, &proj));
    put(c, 0x1b0, &mul(&back, w));
    let look = c.byte_add(0x200) as *mut [f32; 3];
    let mut l = look.read_unaligned();
    for k in 0..3 { l[k] += w[3][k] - old[3][k]; }
    look.write_unaligned(l);
}
unsafe extern "system" fn hit(p: *mut EXCEPTION_POINTERS) -> i32 {
    let (r, c) = (&*(*p).ExceptionRecord, &mut *(*p).ContextRecord);
    if r.ExceptionCode != EXCEPTION_SINGLE_STEP { return 0; }
    if c.Rip as usize == FX.load(Relaxed) && c.Rip != 0 {
        c.Dr6 = 0;
        c.EFlags |= 0x10000;
        crate::fx::look(c.Rsi as usize, TURN.load(Relaxed) as usize % 2, ON.load(Relaxed) && crate::play::ON.load(Relaxed) && crate::play::TWO.load(Relaxed));
        return -1;
    }
    if c.Rip as usize != AT.load(Relaxed) { return 0; }
    c.Dr6 = 0;
    c.EFlags |= 0x10000;
    let t = TURN.fetch_add(1, Relaxed) + 1;
    // which player this picture is for; only one when the other has not joined
    let mine = CAM[(t as usize) % 4].0.get() as *mut f32;
    let lens = c.Rdx as *const f32;
    let who = if crate::play::TWO.load(Relaxed) { t as usize % 2 } else { 0 };
    if !crate::play::ON.load(Relaxed) {
        crate::floor::settle();
    } else if !known(lens) {
        if ODD.fetch_add(1, Relaxed) > 600 { FAIL.store(true, Relaxed); }
    } else if let Ok(a) = crate::play::ALL.try_lock() {
        ODD.store(0, Relaxed);
        core::ptr::copy_nonoverlapping(lens as *const u8, mine as *mut u8, SIZE);
        let sim = crate::link::who(who);
        if sim.here {
            let other = crate::link::who(1 - who);
            crate::floor::show(Some(sim.level), Some(if crate::play::TWO.load(Relaxed) && other.here { other.level } else { sim.level }));
        }
        let w = a.p[who].camera();
        if let Ok(mut l) = crate::play::LENS.try_lock() { *l = [lens.byte_add(0x84).read(), lens.byte_add(0x20).read()]; l[0] = 1.0 / l[0]; }
        place(mine, &w);
        remember(who, t, &w);
        LAST[who].store(mine as usize, Relaxed);
        c.Rdx = mine as u64;
    } else if LAST[who].load(Relaxed) != 0 { c.Rdx = LAST[who].load(Relaxed) as u64; } // the same place once more
    -1
}
pub unsafe fn every(n: usize) {
    if n % 30 != 0 { return }
    let on = n > 200 && !(cfg!(feature = "dev") && dir().join("notwin").exists());
    let on = on && !FAIL.load(Relaxed);
    if on == (AT.load(Relaxed) != 0) { return }
    if !on { stop(); return }
    let at = match SITE.load(SeqCst) {
        0 => {
            SITE.store(1, SeqCst);
            std::thread::spawn(|| unsafe {
                let t = std::time::Instant::now();
                let f = if cfg!(feature = "dev") && dir().join("oldcam").exists() { None } else { seek("camera", &CODE, CALL) };
                // (not found: the split works all the same, only slower where effects are)
                if f.is_some() {
                    FX.store(seek("effects", &crate::fx::CODE, crate::fx::CALL).unwrap_or(0), SeqCst);
                    crate::floor::SITE.store(seek("floor", &crate::floor::CODE, 0).unwrap_or(0), SeqCst);
                }
                if let Some(a) = f { log(&format!("camera code at {:x}, found in {} ms", a, t.elapsed().as_millis())); }
                SITE.store(f.unwrap_or(2), SeqCst);
            });
            return
        }
        1 => return,
        2 => return fail("its camera code was not found"),
        a => a,
    };
    AT.store(at, SeqCst);
    VEH.store(AddVectoredExceptionHandler(1, Some(hit)) as usize, SeqCst);
    ON.store(true, SeqCst);
    let k = std::thread::spawn(move || unsafe { let f = FX.load(SeqCst); if f != 0 { spot::arm(2, f, 0, 1); } spot::arm(3, at, 0, 1) }); // it holds every thread for a moment
    std::thread::spawn(move || log(&format!("player 2's camera is on ({} threads)", k.join().unwrap_or(0))));
}
pub unsafe fn stop() {
    if AT.load(SeqCst) == 0 { return }
    ON.store(false, SeqCst);
    let _ = std::thread::spawn(|| unsafe { spot::arm(2, 0, 0, 1); spot::arm(3, 0, 0, 1) }).join();
    std::thread::sleep(std::time::Duration::from_millis(30));
    AT.store(0, SeqCst);
    RemoveVectoredExceptionHandler(VEH.swap(0, SeqCst) as *const _);
}
