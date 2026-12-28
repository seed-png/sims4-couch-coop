//! The channels to the graphics card keep their functions in tables; we put ours in and remember what was there, per table.
use crate::P;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use windows::Win32::System::Memory::*;
/// Our function number -> its place in the table.
pub const SLOTS: [usize; 10] = [7, 12, 14, 15, 33, 48, 20, 58, 116, 119];
fn ours() -> [usize; SLOTS.len()] {
    use crate::*;
    [bind as usize, draw as usize, map as usize, unmap as usize, targets as usize, update as usize, draw_many as usize, run as usize, update1 as usize, bind1 as usize]
}
struct Table { at: AtomicUsize, old: [AtomicUsize; SLOTS.len()] }
static TABLES: [Table; 24] = [const { Table { at: AtomicUsize::new(0), old: [const { AtomicUsize::new(0) }; SLOTS.len()] } }; 24];

pub unsafe fn old(c: P, i: usize) -> usize {
    let t = *(c as *const usize);
    TABLES.iter().find(|x| x.at.load(Relaxed) == t).unwrap_or(&TABLES[0]).old[i].load(Relaxed)
}
unsafe fn write(slot: *mut usize, v: usize) {
    let mut was = PAGE_PROTECTION_FLAGS(0);
    if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut was).is_ok() {
        *slot = v;
        let _ = VirtualProtect(slot.cast(), 8, was, &mut was);
    }
}
/// Is there still a channel here? A closed one's memory may be gone, or used for something else.
unsafe fn alive(c: usize) -> bool {
    let mut m = MEMORY_BASIC_INFORMATION::default();
    if VirtualQuery(Some(c as *const _), &mut m, size_of_val(&m)) == 0 || m.State != MEM_COMMIT || m.Protect != PAGE_READWRITE { return false }
    if c + 0x500 > m.BaseAddress as usize + m.RegionSize { return false }
    let p = c as *const usize;
    *p == c + 8 && *p.add(1) == CODE.load(Relaxed)
}
static CODE: AtomicUsize = AtomicUsize::new(0);
/// Puts ours in, also again where Windows has meanwhile chosen another variant of a function.
pub unsafe fn hook(c: P) -> bool {
    if !alive(c as usize) { return false }
    let t = *(c as *const usize);
    let known = TABLES.iter().find(|x| x.at.load(Relaxed) == t);
    let Some(x) = known.or_else(|| TABLES.iter().find(|x| x.at.load(Relaxed) == 0)) else { return false };
    for ((i, s), f) in SLOTS.iter().enumerate().zip(ours()) {
        let slot = (t as *mut usize).add(*s);
        if *slot != f { x.old[i].store(*slot, Relaxed); }
    }
    x.at.store(t, Relaxed);
    for (s, f) in SLOTS.iter().zip(ours()) { let slot = (t as *mut usize).add(*s); if *slot != f { write(slot, f); } }
    known.is_none()
}
/// The channel everything is put together on. When Steam shows a message, its functions are changed after our turn at the end
/// of a picture; then ours come back while the next picture is being prepared (on another channel, whose functions stay).
pub static MAIN: AtomicUsize = AtomicUsize::new(0);
pub unsafe fn again() {
    let c = MAIN.load(Relaxed);
    if c == 0 { return }
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let t = *(c as *const usize) as *const usize;
    if t as usize != c + 8 || t.add(SLOTS[7]).read_volatile() == crate::run as usize || BUSY.swap(true, Relaxed) { return }
    hook(c as P);
    BUSY.store(false, Relaxed);
}
/// Every channel object looks alike: its first word points right behind itself, to its own table of functions.
pub unsafe fn channels(main: P) -> Vec<P> {
    let near = |a: usize, b: usize| a.abs_diff(b) < 0x40_0000;
    let code = *(main as *const usize).add(1); // QueryInterface in d3d11.dll
    CODE.store(code, Relaxed);
    let (mut at, mut found) = (0usize, vec![]);
    let mut m = MEMORY_BASIC_INFORMATION::default();
    while VirtualQuery(Some(at as *const _), &mut m, size_of_val(&m)) > 0 {
        let (base, len) = (m.BaseAddress as usize, m.RegionSize);
        if m.State == MEM_COMMIT && m.Type == MEM_PRIVATE && m.Protect == PAGE_READWRITE {
            let mut a = base;
            while a + 0x500 < base + len {
                let p = a as *const usize;
                if *p == a + 8 && *p.add(1) == code && *p.add(2) == *(main as *const usize).add(2) && near(*p.add(1 + 27), code) && near(*p.add(1 + 60), code) { found.push(a as P); }
                a += 8;
            }
        }
        at = base + len;
    }
    found
}
pub unsafe fn unhook() {
    for x in &TABLES {
        let t = x.at.load(Relaxed);
        if t == 0 || !alive(t - 8) { continue }
        for ((i, s), f) in SLOTS.iter().enumerate().zip(ours()) {
            let slot = (t as *mut usize).add(*s);
            if *slot == f { write(slot, x.old[i].load(Relaxed)); }
        }
    }
}
