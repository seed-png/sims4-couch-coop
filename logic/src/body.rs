//! Where a Sim is on the picture. The script's place moves in steps and is a little off while walking; the game also
//! keeps the smooth one it draws with. We look for it: numbers equal to the place while the Sim stands, then the ones
//! that move in every picture while the Sim walks. All reading goes through ReadProcessMemory, so a wrong place can't crash.
use crate::{link, log};
use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering::*}, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Memory::*, Threading::GetCurrentProcess};
static FOUND: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static END: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(true);
/// The game is paused: a Sim stopped in the middle of a walk is no sign of a wrong place.
pub static PAUSED: AtomicBool = AtomicBool::new(false);
static ONCE: Mutex<bool> = Mutex::new(false);
fn read(at: usize) -> Option<[f32; 3]> {
    let mut v = [0f32; 3];
    unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, v.as_mut_ptr().cast(), 12, None).ok()? }
    v.iter().all(|x| x.is_finite()).then_some(v)
}
fn off(a: [f32; 3], b: [f32; 3]) -> f32 { (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) }
struct Still { smooth: [f32; 3], script: [f32; 3], since: Option<Instant> }
static STILL: [Mutex<Still>; 2] = [const { Mutex::new(Still { smooth: [0.0; 3], script: [0.0; 3], since: None }) }; 2];
/// The smooth place of a player's Sim, or the script's.
pub fn at(p: usize, script: [f32; 3]) -> [f32; 3] {
    let f = FOUND[p].load(Relaxed);
    if f == 0 { return script }
    let mut s = STILL[p].lock().unwrap();
    if let Some(v) = read(f) {
        if v != s.smooth || script != s.script || s.since.is_none() || PAUSED.load(Relaxed) { *s = Still { smooth: v, script, since: Some(Instant::now()) }; }
        // both at rest: then they must agree (the script's place may only change at the end of a walk)
        let rest = s.since.is_some_and(|t| t.elapsed().as_secs() > 8);
        if off(v, script) < if rest { 0.3 } else { 60.0 } { return v }
    }
    log(&format!("player {}: lost the smooth place", p + 1));
    FOUND[p].store(0, Relaxed);
    s.since = None;
    script
}
pub fn start() {
    let mut o = ONCE.lock().unwrap();
    if *o { return }
    *o = true;
    DONE.store(false, SeqCst);
    std::thread::spawn(|| { while !END.load(SeqCst) { for p in 0..2 { if FOUND[p].load(Relaxed) == 0 { seek(p); } } nap(200); } DONE.store(true, SeqCst); });
}
pub fn stop() { END.store(true, SeqCst); let t = Instant::now(); while !DONE.load(SeqCst) && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(5)); } }
fn nap(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
fn seek(p: usize) {
    // standing still for a second?
    let a = link::who(p);
    if !a.here { return }
    for _ in 0..10 { nap(100); if END.load(SeqCst) || off(link::who(p).at, a.at) > 0.0 { return } }
    let t = Instant::now();
    let mut c = scan(a.at);
    if END.load(SeqCst) || off(link::who(p).at, a.at) > 0.0 || c.is_empty() { return }
    let (n, took) = (c.len(), t.elapsed().as_millis());
    // wait for the first step of any of them, then watch closely; what moved may have been something else, so again and again
    let mut base: Vec<[f32; 3]> = c.iter().map(|x| read(*x).unwrap_or(a.at)).collect();
    let t = Instant::now();
    let (seen, b, steps, tries) = 'found: {
        for tries in 1.. {
            loop {
                nap(30);
                if END.load(SeqCst) { return }
                if t.elapsed().as_secs() > 90 { log(&format!("player {}: none of {n} places follows the Sim, {tries} tries", p + 1)); return }
                if c.iter().zip(&base).any(|(x, w)| read(*x).is_some_and(|v| { let d = off(v, *w); d > 0.03 && d < 1.0 })) { break }
            }
            let mut seen: Vec<([f32; 3], u32, f32)> = c.iter().zip(&base).map(|(x, w)| (read(*x).unwrap_or(*w), 0, 0.0)).collect();
            let (mut script, mut steps) = (link::who(p).at, 0);
            let w = Instant::now();
            while w.elapsed().as_millis() < 1500 {
                nap(8);
                if END.load(SeqCst) { return }
                let s = link::who(p).at;
                if off(s, script) > 0.0 { script = s; steps += 1; }
                for (x, v) in c.iter().zip(seen.iter_mut()) {
                    let Some(q) = read(*x) else { v.1 = 0; v.2 = 99.0; continue };
                    let d = off(q, v.0);
                    if d > 0.0 { v.1 += 1; if d > 0.5 { v.2 += 1.0; } v.0 = q; } // (getting up from a chair is a jump)
                    if off(q, s) > 60.0 { v.2 = 99.0; }
                }
            }
            // the game keeps several copies of the real one; a chance find is alone
            let good: Vec<usize> = (0..c.len()).filter(|i| seen[*i].2 < 3.0 && seen[*i].1 > 20).collect();
            let mates = |i: usize| good.iter().filter(|j| off(seen[**j].0, seen[i].0) < 0.05).count();
            let best = good.iter().copied().filter(|i| mates(*i) >= 3).max_by_key(|i| (seen[*i].1, mates(*i)));
            if let Some(b) = best { break 'found (seen, b, steps, tries); }
            // what flew off belongs to something else now
            let keep: Vec<bool> = seen.iter().map(|s| s.2 < 90.0).collect();
            base = seen.iter().zip(&keep).filter(|k| *k.1).map(|k| k.0.0).collect();
            let mut k = keep.iter();
            c.retain(|_| *k.next().unwrap());
            if c.is_empty() { return }
        }
        return
    };
    let top = seen[b].1;
    log(&format!("player {}: {n} places in {took} ms; best {:x} moved {top} times, script {steps}; alike {}, try {tries}", p + 1, c[b], seen.iter().filter(|s| s.1 + 3 >= top && s.2 < 3.0).count()));
    if top > steps + 10 { FOUND[p].store(c[b], Relaxed); }
    c.clear();
}
fn scan(q: [f32; 3]) -> Vec<usize> {
    let mut found = vec![];
    let mut buf = vec![0f32; 1 << 20];
    let mut m = MEMORY_BASIC_INFORMATION::default();
    let mut at = 0usize;
    unsafe {
        while VirtualQuery(Some(at as *const _), &mut m, size_of_val(&m)) > 0 {
            let (base, len) = (m.BaseAddress as usize, m.RegionSize);
            if m.State == MEM_COMMIT && m.Type == MEM_PRIVATE && m.Protect == PAGE_READWRITE && base != buf.as_ptr() as usize & !0xffff {
                let mut o = 0;
                while o < len {
                    if END.load(SeqCst) { return found }
                    let n = (len - o).min(buf.len() * 4);
                    if ReadProcessMemory(GetCurrentProcess(), (base + o) as _, buf.as_mut_ptr().cast(), n, None).is_ok() {
                        let b = &buf[..n / 4];
                        for i in 0..b.len().saturating_sub(2) {
                            if (b[i] - q[0]).abs() < 0.002 && (b[i + 2] - q[2]).abs() < 0.002 && (b[i + 1] - q[1]).abs() < 0.03 { found.push(base + o + i * 4); if found.len() > 20000 { return found } }
                        }
                    }
                    if n < buf.len() * 4 { break }
                    o += n - 8;
                }
            }
            at = base + len;
        }
    }
    let own = buf.as_ptr() as usize;
    found.retain(|x| *x < own || *x >= own + buf.len() * 4);
    found
}
