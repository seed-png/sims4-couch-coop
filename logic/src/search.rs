//! Looks through the game's own data for numbers, to find where it keeps the camera.
//! `find` = lines of up to 4 numbers and an allowed difference; the answer comes in `found`.
//! `peek` = lines of address (hex) and a count of numbers; the answer comes in `peeked`.
use crate::{dir, log};
use std::fmt::Write;
use windows::Win32::System::Memory::*;

fn pages() -> Vec<(usize, usize)> {
    let (mut at, mut out) = (0usize, vec![]);
    let mut m = MEMORY_BASIC_INFORMATION::default();
    while unsafe { VirtualQuery(Some(at as *const _), &mut m, size_of_val(&m)) } > 0 {
        let (b, l) = (m.BaseAddress as usize, m.RegionSize);
        let plain = m.Protect == PAGE_READWRITE || m.Protect == PAGE_WRITECOPY;
        if m.State == MEM_COMMIT && plain && (m.Type == MEM_PRIVATE || m.Type == MEM_IMAGE) { out.push((b, l)); }
        at = b + l;
    }
    out
}
pub fn readable(a: usize, n: usize) -> bool {
    let mut m = MEMORY_BASIC_INFORMATION::default();
    unsafe { VirtualQuery(Some(a as *const _), &mut m, size_of_val(&m)) > 0 && m.State == MEM_COMMIT && !m.Protect.contains(PAGE_GUARD) && m.Protect != PAGE_NOACCESS && a + n <= m.BaseAddress as usize + m.RegionSize }
}
fn take(name: &str) -> Option<String> {
    let p = dir().join(name);
    let s = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(p);
    Some(s)
}
/// `nudge` = first line: the three numbers now; then one address a line. Each copy is moved by 3 for some pictures and
/// put back; `nudged` says how many of the other copies followed (that is the one the game really uses).
struct Nudge { eye: [f32; 3], at: Vec<usize>, k: usize, n: u32, out: String }
static NUDGE: std::sync::Mutex<Option<Nudge>> = std::sync::Mutex::new(None);
unsafe fn three(a: usize) -> Option<[f32; 3]> { readable(a, 12).then(|| (a as *const [f32; 3]).read_unaligned()) }
fn same(a: [f32; 3], b: [f32; 3]) -> bool { a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.003) }
pub fn every() {
    let Ok(mut g) = NUDGE.try_lock() else { return };
    let Some(d) = g.as_mut() else { return };
    if d.k >= d.at.len() {
        let _ = std::fs::write(dir().join("nudged"), &d.out);
        *g = None;
        return;
    }
    let (a, moved) = (d.at[d.k], [d.eye[0] + 3.0, d.eye[1], d.eye[2]]);
    unsafe {
        let now = three(a);
        let ours = now.is_some_and(|v| same(v, d.eye) || same(v, moved));
        if d.n < 12 && ours {
            if d.n == 8 {
                let c = d.at.iter().filter(|&&b| b != a && three(b).is_some_and(|v| same(v, moved))).count();
                let _ = writeln!(d.out, "{a:x} followed {c}, kept {}", same(now.unwrap(), moved));
            }
            (a as *mut [f32; 3]).write_unaligned(moved);
            d.n += 1;
        } else {
            if ours { (a as *mut [f32; 3]).write_unaligned(d.eye); } else { let _ = writeln!(d.out, "{a:x} gone {now:?}"); }
            d.n += 1;
            if d.n > 20 || !ours { d.k += 1; d.n = 0; }
        }
    }
}
pub fn orders() {
    if let Some(s) = take("nudge") {
        let mut l = s.lines();
        let e: Vec<f32> = l.next().unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let at = l.filter_map(|x| usize::from_str_radix(x.trim(), 16).ok()).collect();
        if e.len() == 3 { *NUDGE.lock().unwrap() = Some(Nudge { eye: [e[0], e[1], e[2]], at, k: 0, n: 0, out: String::new() }); }
    }
    if let Some(s) = take("find") {
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let want: Vec<(Vec<f32>, f32)> = s.lines().filter_map(|l| {
                let mut v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                let e = v.pop()?;
                (!v.is_empty()).then_some((v, e))
            }).collect();
            let all = pages();
            let part = all.iter().map(|p| p.1).sum::<usize>() / 8 + 1;
            // even shares, a few channels at once
            let mut jobs: Vec<Vec<(usize, usize)>> = vec![vec![]; 8];
            let mut k = 0;
            let mut full = 0;
            for (b, l) in all { if full > part && k < 7 { k += 1; full = 0; } jobs[k].push((b, l)); full += l; }
            let hits: Vec<(usize, usize)> = std::thread::scope(|s| {
                let want = &want;
                let hs: Vec<_> = jobs.iter().map(|j| s.spawn(move || {
                    let mut hits = vec![];
                    for &(b, l) in j {
                        if !readable(b, 16) { continue }
                        let p = b as *const f32;
                        for i in 0..(l / 4).saturating_sub(4) {
                            let x = unsafe { p.add(i).read_volatile() };
                            for (w, (v, e)) in want.iter().enumerate() {
                                if (x - v[0]).abs() <= *e && v.iter().enumerate().skip(1).all(|(k, v)| (unsafe { p.add(i + k).read_volatile() } - v).abs() <= *e) { hits.push((w, b + i * 4)); }
                            }
                        }
                    }
                    hits
                })).collect();
                hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            let mut o = String::new();
            for (w, a) in &hits { let _ = writeln!(o, "{w} {a:x}"); }
            let _ = std::fs::write(dir().join("found"), o);
            log(&format!("found {} places in {} ms", hits.len(), t.elapsed().as_millis()));
        });
    }
    if let Some(s) = take("peek") {
        let mut o = String::new();
        for l in s.lines() {
            let mut w = l.split_whitespace();
            let (Some(a), n) = (w.next().and_then(|a| usize::from_str_radix(a, 16).ok()), w.next().and_then(|n| n.parse().ok()).unwrap_or(16usize)) else { continue };
            let _ = write!(o, "{a:x}");
            if readable(a, n * 4) { for i in 0..n { let _ = write!(o, " {}", unsafe { (a as *const u32).add(i).read_volatile() }); } }
            o.push('\n');
        }
        let _ = std::fs::write(dir().join("peeked"), o);
    }
}
