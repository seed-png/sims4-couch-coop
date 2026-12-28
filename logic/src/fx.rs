//! Splashes, fireflies, smoke: the game starts and stops such effects by how far they are from the one viewer it knows.
//! With two cameras in turn that viewer jumps to and fro, and an effect near one player and far from the other was started
//! anew with every picture, thousands in a minute. Here the nearer player decides for each effect: right before the game
//! looks at them for one player's picture, those nearer to the other player are marked as still being in their range.
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};

/// `test rcx,rcx; je; mov rax,[rcx]; lea rdx,[rsi+170h]; call [rax+10h]; movss xmm1,[rsi+0E0h]; xorps xmm8,xmm8; comiss`:
/// the viewer has just been fetched (rsi = the keeper of all effects). Seen in 1.130.87 at 0x193c228.
pub const CODE: [Option<u8>; 34] = {
    const B: [u8; 34] = [0x48, 0x85, 0xc9, 0x74, 0x0d, 0x48, 0x8b, 0x01, 0x48, 0x8d, 0x96, 0x70, 0x01, 0, 0, 0xff, 0x50, 0x10, 0xf3, 0x0f, 0x10, 0x8e, 0xe0, 0, 0, 0, 0x45, 0x0f, 0x57, 0xc0, 0x41, 0x0f, 0x2f, 0xc8];
    let mut o = [None; 34];
    let mut i = 0;
    while i < 34 { o[i] = Some(B[i]); i += 1; }
    o
};
/// From the first byte to where the viewer is known.
pub const CALL: usize = 18;
/// The code that looks at the effects of one group; only groups that use it are built the way this file expects.
const LOOK: [u8; 20] = [0x4c, 0x8b, 0xdc, 0x4d, 0x89, 0x4b, 0x20, 0x56, 0x41, 0x57, 0x48, 0x81, 0xec, 0x28, 0x01, 0, 0, 0x8b, 0x41, 0x38];
/// A range from 0 to this = marked by us (no range of the game's own begins at 0 and ends here).
const FAR: f32 = 1.0e30;
struct Seen(UnsafeCell<[[f32; 3]; 2]>);
unsafe impl Sync for Seen {} // only the game's main thread comes here
static SEEN: Seen = Seen(UnsafeCell::new([[f32::NAN; 3]; 2]));
/// The table of functions of a group that was checked.
static KNOWN: AtomicUsize = AtomicUsize::new(0);
/// Marks may be left (also from a part that was replaced while the game runs).
static LEFT: AtomicBool = AtomicBool::new(true);

unsafe fn get<T: Copy>(a: usize) -> T { (a as *const T).read_unaligned() }
fn known(table: usize) -> bool {
    if KNOWN.load(Relaxed) == table { return true }
    let ok = crate::search::readable(table + 0xe8, 8) && { let f = unsafe { get::<usize>(table + 0xe8) }; crate::search::readable(f, 20) && unsafe { get::<[u8; 20]>(f) } == LOOK };
    if ok { KNOWN.store(table, Relaxed); }
    ok
}
/// `who` = whose picture this is, `two` = both players have one.
pub unsafe fn look(all: usize, who: usize, two: bool) {
    let seen = &mut *SEEN.0.get();
    let me: [f32; 3] = get(all + 0x170 + 0xa0);
    seen[who] = me;
    let other = seen[1 - who];
    let two = two && other.iter().all(|v| v.is_finite());
    if !two { seen[1 - who] = [f32::NAN; 3]; if !LEFT.swap(false, Relaxed) { return } } else { LEFT.store(true, Relaxed); }
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f32>();
    let (groups, n): (usize, u32) = (get(all + 0x8d0), get(all + 0x8d8));
    if groups == 0 { return }
    for i in 0..n as usize {
        let mut node: usize = get(groups + i * 8);
        while node != 0 {
            let g: usize = get(node + 8);
            node = get(node + 16);
            if g == 0 || !known(get(g)) || get::<usize>(g + 0x20) != all { continue }
            let (list, first, end): (usize, usize, usize) = (get(g + 0x60), get(g + 0x90), get(g + 0x98));
            if list == 0 { continue }
            for at in (first..end).step_by(4) {
                let e: usize = get(list + get::<u32>(at) as usize * 8);
                if e == 0 || get::<i32>(e + 0x30) < 0 { continue }
                let range = (e + 0x50) as *mut [f32; 2];
                if two {
                    let p: [f32; 3] = get(e + 0x2b0);
                    // (level 0 = has not been looked at yet: the first look is always the game's own)
                    if far(p, other) < far(p, me) && get::<u32>(e + 0x60) != 0 { range.write_unaligned([0.0, FAR]); continue }
                }
                // an empty range: the game decides anew, and only acts when its answer has changed
                if range.read_unaligned() == [0.0, FAR] { range.write_unaligned([FAR, FAR]); }
            }
        }
    }
}
