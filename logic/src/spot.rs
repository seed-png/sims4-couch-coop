//! Lets the processor say which code touches one address (no change to the game's code).
//! `spot` = "address w|r|x bytes pictures"; the answer comes in `spotted`.
use crate::{dir, log};
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::{Debug::*, ToolHelp::*};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;

pub const FLAGS: CONTEXT_FLAGS = CONTEXT_FLAGS(0x0010_0010); // debug registers only
#[repr(C, align(16))]
pub struct Regs(pub CONTEXT);
struct Seen { key: AtomicU64, tid: AtomicU32, n: AtomicU32, sum: AtomicU64, regs: [AtomicU64; 16], calls: [AtomicU64; 12] }
static SEEN: [Seen; 96] = [const { Seen { key: AtomicU64::new(0), tid: AtomicU32::new(0), n: AtomicU32::new(0), sum: AtomicU64::new(0), regs: [const { AtomicU64::new(0) }; 16], calls: [const { AtomicU64::new(0) }; 12] } }; 96];
static VEH: AtomicUsize = AtomicUsize::new(0);
static PICTURE: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static EXE: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 { unsafe { core::arch::x86_64::_rdtsc() } }
unsafe extern "system" fn hit(p: *mut EXCEPTION_POINTERS) -> i32 {
    let (r, c) = (&*(*p).ExceptionRecord, &mut *(*p).ContextRecord);
    if r.ExceptionCode != EXCEPTION_SINGLE_STEP || c.Dr6 & 1 == 0 { return 0; }
    c.Dr6 = 0;
    c.EFlags |= 0x10000;
    let (t, exe) = (GetCurrentThreadId(), EXE.load(Relaxed));
    for s in &SEEN {
        let k = s.key.load(Relaxed);
        if k == 0 && s.key.compare_exchange(0, c.Rip, SeqCst, SeqCst).is_ok() {
            s.tid.store(t, Relaxed);
            for (o, v) in s.regs.iter().zip([c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15]) { o.store(v, Relaxed); }
            let mut k = 0;
            for i in 0..400 {
                let q = (c.Rsp as *const u64).add(i);
                if q as usize & 0xffff == 0 && !crate::search::readable(q as usize, 8) { break; }
                let v = q.read_volatile();
                if v > exe + 0x1000 && v < exe + 0x6000_0000 && k < 12 { s.calls[k].store(v, Relaxed); k += 1; }
            }
        } else if k != c.Rip || s.tid.load(Relaxed) != t { continue }
        s.n.fetch_add(1, Relaxed);
        s.sum.fetch_add(now().wrapping_sub(PICTURE.load(Relaxed)), Relaxed);
        break;
    }
    -1
}
/// Sets one watch (0..3) on every thread; address 0 takes it away. Nothing is allocated while a thread is held.
pub unsafe fn arm(slot: u32, a: usize, kind: u64, len: u64) -> u32 {
    let me = GetCurrentThreadId();
    let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return 0 };
    let mut e = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let (pid, mut n) = (GetCurrentProcessId(), 0);
    let mut more = Thread32First(snap, &mut e).is_ok();
    while more {
        if e.th32OwnerProcessID == pid && e.th32ThreadID != me {
            if let Ok(h) = OpenThread(THREAD_GET_CONTEXT | THREAD_SET_CONTEXT | THREAD_SUSPEND_RESUME, false, e.th32ThreadID) {
                if SuspendThread(h) != u32::MAX {
                    let mut c: Regs = core::mem::zeroed();
                    c.0.ContextFlags = FLAGS;
                    if GetThreadContext(h, &mut c.0).is_ok() {
                        let x = &mut c.0;
                        match slot { 0 => x.Dr0 = a as u64, 1 => x.Dr1 = a as u64, 2 => x.Dr2 = a as u64, _ => x.Dr3 = a as u64 }
                        x.Dr7 &= !((3 << (slot * 2)) | (15 << (16 + slot * 4)));
                        if a != 0 { x.Dr7 |= (1 << (slot * 2)) | ((kind | (len - 1) << 2) << (16 + slot * 4)); }
                        x.Dr6 = 0;
                        if SetThreadContext(h, &c.0).is_ok() { n += 1; }
                    }
                    ResumeThread(h);
                }
                let _ = CloseHandle(h);
            }
        }
        more = Thread32Next(snap, &mut e).is_ok();
    }
    let _ = CloseHandle(snap);
    n
}
pub unsafe fn every(n: usize) {
    PICTURE.store(now(), Relaxed);
    if LEFT.load(Relaxed) > 0 && LEFT.fetch_sub(1, Relaxed) == 1 {
        std::thread::spawn(|| unsafe {
            arm(0, 0, 0, 1);
            std::thread::sleep(std::time::Duration::from_millis(100));
            let v = VEH.swap(0, SeqCst);
            if v != 0 { RemoveVectoredExceptionHandler(v as *const _); }
            let mut o = String::new();
            for s in SEEN.iter().filter(|s| s.key.load(Relaxed) != 0) {
                let c = s.n.load(Relaxed).max(1);
                let _ = write!(o, "{:x} thread {} times {c} at {} regs", s.key.load(Relaxed) as i64 - EXE.load(Relaxed) as i64, s.tid.load(Relaxed), s.sum.load(Relaxed) / c as u64 / 4200);
                for r in &s.regs { let _ = write!(o, " {:x}", r.load(Relaxed)); }
                o.push_str(" calls");
                for r in &s.calls { let v = r.load(Relaxed); if v != 0 { let _ = write!(o, " {:x}", v - EXE.load(Relaxed)); } }
                o.push('\n');
            }
            let _ = std::fs::write(dir().join("spotted"), o);
            BUSY.store(false, SeqCst);
        });
    }
    if n % 30 != 0 || BUSY.load(SeqCst) { return }
    let p = dir().join("spot");
    let Ok(s) = std::fs::read_to_string(&p) else { return };
    let _ = std::fs::remove_file(p);
    let w: Vec<&str> = s.split_whitespace().collect();
    if w.len() < 4 { return }
    let (Ok(a), Ok(len), Ok(k)) = (usize::from_str_radix(w[0], 16), w[2].parse::<u64>(), w[3].parse::<u32>()) else { return };
    let kind = match w[1] { "w" => 1, "r" => 3, _ => 0 };
    BUSY.store(true, SeqCst);
    let main = GetCurrentThreadId();
    std::thread::spawn(move || unsafe {
        EXE.store(GetModuleHandleW(None).map(|m| m.0 as u64).unwrap_or(0), Relaxed);
        for s in &SEEN { s.n.store(0, Relaxed); s.sum.store(0, Relaxed); s.key.store(0, Relaxed); for c in &s.calls { c.store(0, Relaxed); } }
        VEH.store(AddVectoredExceptionHandler(1, Some(hit)) as usize, SeqCst);
        let n = arm(0, a, kind, len);
        log(&format!("watching {a:x} on {n} threads; pictures are shown by thread {main}"));
        LEFT.store(k, SeqCst);
    });
}
pub unsafe fn stop() {
    if VEH.load(SeqCst) == 0 { return }
    std::thread::spawn(|| unsafe { arm(0, 0, 0, 1) }).join().ok();
    std::thread::sleep(std::time::Duration::from_millis(50));
    RemoveVectoredExceptionHandler(VEH.swap(0, SeqCst) as *const _);
}
