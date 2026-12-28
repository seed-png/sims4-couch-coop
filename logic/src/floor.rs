//! The game shows one floor of a house for the whole picture. With one player upstairs and the other downstairs each
//! half needs its own, so the game's own "show this floor" is called before each picture, on the game's main thread
//! (the pictures are finished by other threads at times; from there it crashes).
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};

const fn parse<const N: usize>(s: &str) -> [Option<u8>; N] {
    const fn hex(c: u8) -> u8 { if c > b'9' { c - b'a' + 10 } else { c - b'0' } }
    let (b, mut o, mut i) = (s.as_bytes(), [None; N], 0);
    while i < N { if b[i * 3] != b'?' { o[i] = Some(hex(b[i * 3]) << 4 | hex(b[i * 3 + 1])); } i += 1; }
    o
}
/// What the game does for "one floor up": `mov rcx,[the world]; call lot; mov ebx,eax; call lots; mov edx,ebx; mov rcx,rax;
/// call find; ...; movzx edx,[rbx+0E4h] (the floor); inc dl; mov r8b,1; mov rcx,rbx; call show`. Seen in 1.130.87 at 0x1fd693.
pub const CODE: [Option<u8>; 95] = parse("48 8b 0d ?? ?? ?? ?? e8 ?? ?? ?? ?? 8b d8 e8 ?? ?? ?? ?? 8b d3 48 8b c8 e8 ?? ?? ?? ?? 48 8b d8 48 85 c0 74 ?? 48 8b c8 f6 46 08 02 74 ?? 0f b6 90 ?? ?? 00 00 fe c2 e8 ?? ?? ?? ?? b0 01 e9 ?? ?? ?? ?? 45 33 c0 41 8d 50 03 e8 ?? ?? ?? ?? 0f b6 93 ?? ?? 00 00 fe c2 41 b0 01 48 8b cb e8 ");
pub static SITE: AtomicUsize = AtomicUsize::new(0);
/// How long it took and how often, for the log.
pub static TOOK: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// Where a house keeps the floor that is shown: `movzx esi,byte [rbx+14Ch]; mov [rbx+14Ch],dil` in the function that
/// `show` calls. 0 = not found.
unsafe fn shown(show: usize) -> usize {
    static AT: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
    if AT[0].load(Relaxed) == show { return AT[1].load(Relaxed) }
    let code = |a: usize, n: usize| if crate::search::readable(a, n) { std::slice::from_raw_parts(a as *const u8, n) } else { &[] };
    let c = code(show, 0xa8);
    let found = (0..c.len().saturating_sub(5)).filter(|&i| c[i] == 0xe8).find_map(|i| {
        let f = (show + i + 5).wrapping_add((c[i + 1..].as_ptr() as *const i32).read_unaligned() as isize as usize);
        code(f, 0x200).windows(14).find(|w| w[..3] == [0x0f, 0xb6, 0xb3] && w[7..10] == [0x40, 0x88, 0xbb] && w[3..7] == w[10..14]).map(|w| u32::from_le_bytes([w[3], w[4], w[5], w[6]]) as usize)
    }).filter(|v| *v < 0x1000).unwrap_or(0);
    if found == 0 { crate::log("the shown floor was not found in this version"); }
    AT[1].store(found, Relaxed);
    AT[0].store(show, Relaxed);
    found
}
/// The halves show different floors, so the house has to be put right afterwards.
static MIXED: AtomicBool = AtomicBool::new(false);
/// One floor for the whole picture again.
pub unsafe fn settle() { if MIXED.load(Relaxed) { show(None, None); } }
/// Only from the game's main thread, before a picture is put together. `level` = the floor of this picture (`None` = as
/// it is), `next` = that of the picture after it: the walls are lowered one picture later than the rest, by what the
/// house says then.
pub unsafe fn show(level: Option<i32>, next: Option<i32>) {
    let s = SITE.load(Relaxed);
    if s == 0 { return }
    let to = |at: usize| s + at + 4 + ((s + at) as *const i32).read_unaligned() as isize as usize;
    let world = (to(3) as *const usize).read();
    if world == 0 { return }
    let lot: extern "system" fn(usize) -> u32 = std::mem::transmute(to(8));
    let lots: extern "system" fn() -> usize = std::mem::transmute(to(15));
    let find: extern "system" fn(usize, u32) -> usize = std::mem::transmute(to(25));
    let show: extern "system" fn(usize, i8, u8) = std::mem::transmute(to(95));
    let all = lots();
    if all == 0 { return }
    let house = find(all, lot(world));
    if house == 0 { return }
    let now = ((house + ((s + 82) as *const u32).read_unaligned() as usize) as *const i8).read() as i32;
    let level = level.unwrap_or(now);
    let next = next.unwrap_or(level);
    if ![level, next].iter().all(|l| (-4..=5).contains(l)) { return }
    let mixed = next != level;
    if !MIXED.swap(mixed, Relaxed) && !mixed && now == level { return }
    let t = std::time::Instant::now();
    show(house, level as i8, 1);
    if mixed { let f = shown(to(95)); if f != 0 { ((house + f) as *mut i8).write(next as i8); } }
    TOOK[0].fetch_add(t.elapsed().as_micros() as u32, Relaxed);
    TOOK[1].fetch_add(1, Relaxed);
}
