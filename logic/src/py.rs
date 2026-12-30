//! Runs our script inside the game's own Python: `run.py` once when it appears (its output goes to `ran`).
use crate::{dir, link, log};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::ffi::{c_char, c_int, CString};
use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
/// Starts the script part once the game's own scripts are there; again after this part was replaced.
fn boot(n: usize) {
    if n % 90 != 0 || !ready() { return }
    static STAMP: AtomicU32 = AtomicU32::new(0);
    if STAMP.load(Relaxed) == 0 { STAMP.store(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u32 | 1), Relaxed); }
    let me = STAMP.load(Relaxed);
    if link::started() == me { return }
    let Some(game) = std::env::current_exe().ok().and_then(|p| p.ancestors().nth(3).map(|p| p.to_string_lossy().into_owned())) else { return };
    let code = format!("import sys, types, struct\nif all(m in sys.modules for m in ('clock', 'services', 'interactions.choices')):\n m = types.ModuleType('couch')\n sys.modules['couch'] = m\n exec(compile({}, 'couch.py', 'exec'), m.__dict__)\n l = m.start()\n struct.pack_into('<I', l.m, 2064, {me})\n m.fresh_words({}, {})\n", quoted(include_str!("../../couch.py")), quoted(include_str!("../../words.py")), quoted(&game));
    unsafe { python(code, "booted"); }
}
pub unsafe fn every(n: usize) {
    boot(n);
    if !cfg!(feature = "dev") || n % 10 != 0 || BUSY.load(Relaxed) { return }
    if !ready() { return }
    let p = dir().join("run.py");
    let Ok(code) = std::fs::read_to_string(&p) else { return };
    let _ = std::fs::remove_file(&p);
    python(code, "ran");
}
/// The game's Python has started, and not just now. Asking for its lock any earlier crashes the game: there is no interpreter yet
/// that a new thread could belong to. How many pictures the game shows before that differs from start to start.
fn ready() -> bool {
    static SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let up = unsafe {
        GetModuleHandleW(w!("python37_x64.dll")).ok().and_then(|m| GetProcAddress(m, s!("Py_IsInitialized")))
            .is_some_and(|f| std::mem::transmute::<_, unsafe extern "C" fn() -> c_int>(f)() != 0)
    };
    let mut since = SINCE.lock().unwrap();
    if !up { *since = None; return false }
    since.get_or_insert_with(std::time::Instant::now).elapsed().as_secs() >= 2
}
static BUSY: AtomicBool = AtomicBool::new(false);
unsafe fn python(code: String, out: &'static str) {
    if BUSY.swap(true, Relaxed) { return }
    struct Done;
    impl Drop for Done { fn drop(&mut self) { BUSY.store(false, Relaxed); } }
    std::thread::spawn(move || {
        let _done = Done;
        let Ok(m) = GetModuleHandleW(w!("python37_x64.dll")) else { return };
        let (Some(take), Some(give), Some(run)) = (GetProcAddress(m, s!("PyGILState_Ensure")), GetProcAddress(m, s!("PyGILState_Release")), GetProcAddress(m, s!("PyRun_SimpleStringFlags"))) else { log("Python functions not found"); return };
        let take: unsafe extern "C" fn() -> c_int = std::mem::transmute(take);
        let give: unsafe extern "C" fn(c_int) = std::mem::transmute(give);
        let run: unsafe extern "C" fn(*const c_char, *mut std::ffi::c_void) -> c_int = std::mem::transmute(run);
        // own space and own output, so nothing of the game is touched by accident
        let wrap = format!("def _couch_run():\n import io,contextlib,traceback,os\n d=os.path.join(os.environ['USERPROFILE'],'SimsCouch')\n o=io.StringIO()\n with contextlib.redirect_stdout(o):\n  try: exec(compile({},'run.py','exec'),{{'__name__':'couch_run','DIR':d}})\n  except BaseException: traceback.print_exc(file=o)\n open(os.path.join(d,'{out}.t'),'w',encoding='utf8').write(o.getvalue())\n os.replace(os.path.join(d,'{out}.t'),os.path.join(d,'{out}'))\n_couch_run()\ndel _couch_run\n", quoted(&code));
        let Ok(c) = CString::new(wrap) else { return };
        let g = take();
        let r = run(c.as_ptr(), std::ptr::null_mut());
        give(g);
        if r != 0 { log("the script did not run"); }
    });
}
/// The script as a Python string.
fn quoted(s: &str) -> String {
    let mut o = String::from("'");
    for c in s.chars() { match c { '\n' => o += "\\n", '\r' => {}, '\'' => o += "\\'", '\\' => o += "\\\\", c if c.is_ascii() && c != '\0' => o.push(c), c => o += &format!("\\U{:08x}", c as u32) } }
    o + "'"
}
