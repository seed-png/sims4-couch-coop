//! The game's own screens (main menu, map, making a Sim, building) with a controller: it moves the mouse.
//! Left stick = pointer, A = click (hold to drag), X = other click, B = Esc, right stick = move the view,
//! D-pad = turn the view, floors,
//! triggers = closer / further, LB / RB = turn.
use crate::play::Player;
use std::sync::Mutex;
use windows::Win32::UI::{Input::{KeyboardAndMouse::*, XboxController::*}, WindowsAndMessaging::*};
struct Held { left: bool, right: bool, keys: [bool; 9], rest: [f32; 2], wheel: f32, was: bool, wait: bool, orbit: Option<[i32; 2]> }
static HELD: Mutex<Held> = Mutex::new(Held { left: false, right: false, keys: [false; 9], rest: [0.0; 2], wheel: 0.0, was: false, wait: false, orbit: None });
/// Marks what we send ourselves.
const OURS: usize = 0x434f5543;
/// Steam turns the buttons of PlayStation controllers into keys (Options and circle are Esc, L1 is 4...), which would come
/// on top of what we do with them. While such a controller is there and the game is in front, made-up input that is not
/// ours stays out; a real keyboard and mouse always work.
pub mod steam {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
    use windows::Win32::{Foundation::*, System::Threading::GetCurrentThreadId};
    static THREAD: AtomicU32 = AtomicU32::new(0);
    static BUSY: AtomicBool = AtomicBool::new(false);
    static STOP: AtomicBool = AtomicBool::new(false);
    static KEPT: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn keys(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if n == 0 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            let up = k.flags.contains(LLKHF_UP);
            if k.dwExtraInfo != OURS && (up || front()) {
                if k.flags.contains(LLKHF_INJECTED) && !up && crate::ps::any() { KEPT.fetch_add(1, Relaxed); return LRESULT(1) }
                // (somebody who plays over the network has made-up keys too)
                if crate::desk::key(k.vkCode, !up, k.flags.contains(LLKHF_ALTDOWN)) { return LRESULT(1) }
            }
        }
        CallNextHookEx(None, n, w, l)
    }
    unsafe extern "system" fn moves(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if n == 0 {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            let up = matches!(w.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP);
            if m.dwExtraInfo != OURS && (up || front()) {
                if m.flags & LLMHF_INJECTED != 0 && !up && crate::ps::any() { KEPT.fetch_add(1, Relaxed); return LRESULT(1) }
                if crate::desk::mouse(w.0 as u32, m.pt, m.mouseData) { return LRESULT(1) }
            }
        }
        CallNextHookEx(None, n, w, l)
    }
    /// once a picture; `desk`: keyboard and mouse may be player 1's
    pub fn watch(desk: bool) {
        let (on, t) = (desk || crate::ps::any(), THREAD.load(SeqCst));
        if STOP.load(SeqCst) || on == (t != 0) || BUSY.swap(true, SeqCst) { return }
        if !on { end(); BUSY.store(false, SeqCst); return }
        std::thread::spawn(|| unsafe {
            let a = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0);
            let b = SetWindowsHookExW(WH_MOUSE_LL, Some(moves), None, 0);
            crate::log(&format!("keyboard and mouse are watched, {} {}", a.is_ok(), b.is_ok()));
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            THREAD.store(GetCurrentThreadId(), SeqCst);
            BUSY.store(false, SeqCst);
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
            for h in [a, b].into_iter().flatten() { let _ = UnhookWindowsHookEx(h); }
            crate::log(&format!("keyboard and mouse are free again, {} made up by Steam kept out", KEPT.swap(0, Relaxed)));
            THREAD.store(0, SeqCst);
        });
    }
    /// takes the hooks away and waits for it: this code may be unloaded next
    pub fn stop() {
        STOP.store(true, SeqCst);
        let t = std::time::Instant::now();
        while BUSY.load(SeqCst) && t.elapsed().as_secs() < 2 { std::thread::sleep(std::time::Duration::from_millis(5)); }
        end();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    fn end() {
        let t = std::time::Instant::now();
        while THREAD.load(SeqCst) != 0 && t.elapsed().as_secs() < 2 {
            unsafe { let _ = PostThreadMessageW(THREAD.load(SeqCst), WM_QUIT, WPARAM(0), LPARAM(0)); }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
unsafe fn mouse(f: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32) {
    SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: f, dwExtraInfo: OURS, ..Default::default() } } }], size_of::<INPUT>() as i32);
}
unsafe fn key(v: VIRTUAL_KEY, down: bool) {
    let f = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, wScan: MapVirtualKeyW(v.0 as u32, MAPVK_VK_TO_VSC) as u16, dwFlags: f, dwExtraInfo: OURS, ..Default::default() } } }], size_of::<INPUT>() as i32);
}
/// Where the picture of the game (the window in front) lies on the desktop: left, top, width, height.
pub fn area() -> [i32; 4] {
    let mut i = WINDOWINFO { cbSize: size_of::<WINDOWINFO>() as u32, ..Default::default() };
    unsafe {
        let ok = GetWindowInfo(GetForegroundWindow(), &mut i).is_ok();
        let r = i.rcClient;
        if ok && r.right > r.left && r.bottom > r.top { [r.left, r.top, r.right - r.left, r.bottom - r.top] } else { [0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)] }
    }
}
/// `scene`: the game shows the place itself, so the view can be turned (with its own way: Ctrl, the middle button and a move; without Ctrl it slides).
pub fn every(on: bool, owner: usize, begin: [f32; 2], esc: bool, scene: bool, p: &[Player; 2], dt: f32) {
    let mut h = HELD.lock().unwrap();
    unsafe {
        // never into another program
        let mut who = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut who));
        let on = on && who == std::process::id();
        // in the main menu and on loading screens both controllers steer; a screen one player opened is only theirs
        let (mut b, mut l, mut r, mut z) = (0u16, [0f32; 2], [0f32; 2], 0f32);
        if on { for d in p.iter().enumerate().filter(|(i, _)| owner > 1 || *i == owner).filter_map(|(_, p)| p.pad) { b |= d.buttons; for k in 0..2 { l[k] += d.left[k]; r[k] += d.right[k]; } z += d.rt - d.lt; } }
        // the press that opened this screen is not meant for what is in it
        if on && !h.was { h.wait = true; }
        if b == 0 { h.wait = false; }
        if h.wait { b = 0; }
        let has = |x: XINPUT_GAMEPAD_BUTTON_FLAGS| b & x.0 != 0;
        let (a, x) = (has(XINPUT_GAMEPAD_A), has(XINPUT_GAMEPAD_X));
        if a != h.left { mouse(if a { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP }, 0, 0, 0); h.left = a; }
        if x != h.right { mouse(if x { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_RIGHTUP }, 0, 0, 0); h.right = x; }
        // the right stick gets around the lot, the D-pad turns
        let cross = |m: XINPUT_GAMEPAD_BUTTON_FLAGS, p: XINPUT_GAMEPAD_BUTTON_FLAGS| (has(p) as i32 - has(m) as i32) as f32;
        let s = r;
        let r = [0.7 * cross(XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT), 0.0];
        let turns = on && scene && !a && !x && r != [0.0; 2];
        let keys = [(VK_W, s[1] > 0.25), (VK_S, s[1] < -0.25), (VK_A, s[0] < -0.25), (VK_D, s[0] > 0.25), (VK_OEM_COMMA, has(XINPUT_GAMEPAD_LEFT_SHOULDER)), (VK_OEM_PERIOD, has(XINPUT_GAMEPAD_RIGHT_SHOULDER)), (VK_ESCAPE, esc && has(XINPUT_GAMEPAD_B)), (VK_PRIOR, scene && has(XINPUT_GAMEPAD_DPAD_UP)), (VK_NEXT, scene && has(XINPUT_GAMEPAD_DPAD_DOWN))];
        // no other key while Ctrl is held for turning: with Ctrl they mean something else
        let alone = turns || h.orbit.is_some();
        for (i, (k, d)) in keys.into_iter().enumerate() { let d = d && !alone; if d != h.keys[i] { key(k, d); h.keys[i] = d; } }
        // begins at what was opened, or in the middle: at the edge the game would slide the view away
        let joined = p.iter().any(|p| p.pad.is_some());
        if on && !h.was && joined { let g = area(); let _ = SetCursorPos(g[0] + (g[2] as f32 * begin[0]) as i32, g[1] + (g[3] as f32 * begin[1]) as i32); }
        h.was = on && joined;
        // turning begins in the middle, so there is way to all sides; afterwards the pointer is where it was
        if let (Some(q), false) = (h.orbit, turns) { mouse(MOUSEEVENTF_MIDDLEUP, 0, 0, 0); key(VK_CONTROL, false); if on { let _ = SetCursorPos(q[0], q[1]); } h.orbit = None; h.rest = [0.0; 2]; }
        if turns {
            let g = area();
            let middle = [g[0] + g[2] / 2, g[1] + g[3] / 2];
            let mut q = windows::Win32::Foundation::POINT::default();
            if GetCursorPos(&mut q).is_err() { return }
            let far = (q.x - middle[0]).abs() > g[2] * 2 / 5 || (q.y - middle[1]).abs() > g[3] * 2 / 5;
            if h.orbit.is_none() || far {
                if h.orbit.is_some() { mouse(MOUSEEVENTF_MIDDLEUP, 0, 0, 0); } else { key(VK_CONTROL, true); h.orbit = Some([q.x, q.y]); h.rest = [0.0; 2]; }
                let _ = SetCursorPos(middle[0], middle[1]);
                mouse(MOUSEEVENTF_MOVE, 0, 0, 0);
                mouse(MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0);
                return
            }
            let k = g[3] as f32 * 0.8 * dt;
            let (mx, my) = (h.rest[0] + r[0] * k, h.rest[1] - r[1] * k);
            let (ix, iy) = (mx.trunc(), my.trunc());
            h.rest = [mx - ix, my - iy];
            if ix != 0.0 || iy != 0.0 { let _ = SetCursorPos(q.x + ix as i32, q.y + iy as i32); mouse(MOUSEEVENTF_MOVE, 0, 0, 0); }
            return
        }
        if !on { return }
        let g = area();
        let tall = g[3] as f32;
        let (mut mx, mut my) = (h.rest[0] + l[0] * tall * 1.15 * dt, h.rest[1] - l[1] * tall * 1.15 * dt);
        let (ix, iy) = (mx.trunc(), my.trunc());
        (mx, my) = (mx - ix, my - iy);
        h.rest = [mx, my];
        if ix != 0.0 || iy != 0.0 {
            // straight to the place, so Windows' own pointer speed doesn't interfere
            let mut q = Default::default();
            if GetCursorPos(&mut q).is_ok() { let _ = SetCursorPos((q.x + ix as i32).clamp(g[0], g[0] + g[2] - 1), (q.y + iy as i32).clamp(g[1], g[1] + g[3] - 1)); mouse(MOUSEEVENTF_MOVE, 0, 0, 0); }
        }
        h.wheel += z * 900.0 * dt;
        if h.wheel.abs() >= 120.0 { let n = (h.wheel / 120.0).trunc() * 120.0; h.wheel -= n; mouse(MOUSEEVENTF_WHEEL, 0, 0, n as i32); }
    }
}
/// Presses one of the game's own keys after a while, when the game is still in front.
pub fn press(k: &str, after: u64) {
    let v = match k { "ESC" => VK_ESCAPE, "F1" => VK_F1, "HOME" => VK_HOME, "END" => VK_END, "F2" => VK_F2, k => VIRTUAL_KEY(k.as_bytes()[0] as u16) };
    std::thread::spawn(move || unsafe {
        std::thread::sleep(std::time::Duration::from_millis(after));
        if !front() { return }
        for d in [true, false] { key(v, d); std::thread::sleep(std::time::Duration::from_millis(60)); }
    });
}
/// How large the player made the game's own menus (Game Options, Accessibility, UI Scale): 1 = usual. The number in the
/// file is the other way round, 50 = twice as large. The folder has another name in some languages, so the newest counts.
fn size() -> f32 {
    use windows::Win32::UI::Shell::*;
    let find = || unsafe {
        let docs = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok()?;
        let path = docs.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(docs.0 as *const _));
        let all = std::fs::read_dir(std::path::Path::new(&path?).join("Electronic Arts")).ok()?;
        let file = all.flatten().map(|d| d.path().join("Options.ini")).filter(|f| f.is_file()).max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())?;
        let text = std::fs::read_to_string(file).ok()?;
        text.lines().find_map(|l| l.strip_prefix("uiscale")?.trim_start_matches([' ', '=']).trim().parse::<f32>().ok())
    };
    find().filter(|v| *v > 10.0).map_or(1.0, |v| 100.0 / v)
}
/// The travel map has no key to close it, only the cross behind "Traveling with: (family)" at the top. The words are
/// about as wide as they have letters, so the clicks go along that spot; beside the cross there is nothing to press.
/// While the map slides in it takes no click: then once more, until it is gone.
pub fn shut_map(letters: i32) {
    use std::sync::atomic::{AtomicBool, Ordering::*};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, SeqCst) { return }
    std::thread::spawn(move || {
        let open = || front() && crate::play::FLAT.load(Relaxed);
        for _ in 0..5 {
            for i in [0, -8, 8, -16, 16, 24] {
                if !open() { break }
                let (g, k) = (area(), size());
                unsafe {
                    let _ = SetCursorPos(g[0] + g[2] / 2 + ((117 + (letters - 3) * 6 + i) as f32 * k) as i32, g[1] + (22.0 * k) as i32);
                    mouse(MOUSEEVENTF_MOVE, 0, 0, 0);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(900));
            if !open() { break }
        }
        BUSY.store(false, SeqCst);
    });
}
/// Walls down, so both players see into the house: all the way up first, as the game only knows "one step".
pub fn walls() {
    std::thread::spawn(|| unsafe {
        for k in [VK_HOME, VK_HOME, VK_END, VK_END] {
            let mut who = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut who));
            if who != std::process::id() { return }
            for d in [true, false] { key(k, d); std::thread::sleep(std::time::Duration::from_millis(60)); }
        }
    });
}
/// With our own views on (split or whole), the PC's own pointer lies over the game's (hidden) money display. In the middle of the screen it would
/// touch another thing in every picture, as the cameras take turns, and the game gets slower and slower from that.
pub fn park(ours: bool, dt: f32) {
    static REST: std::sync::Mutex<([i32; 2], f32)> = std::sync::Mutex::new(([-1, -1], 9.0));
    let mut r = REST.lock().unwrap();
    if !ours { r.1 = 9.0; return }
    unsafe {
        let mut p = windows::Win32::Foundation::POINT::default();
        if GetCursorPos(&mut p).is_err() || !front() { return }
        let g = area();
        let to = [g[0] + g[2] / 20, g[1] + g[3] - g[3] / 80];
        if [p.x, p.y] == to { return }
        // somebody uses the mouse: only once it lies still
        r.1 = if [p.x, p.y] == r.0 || r.1 > 8.0 { r.1 + dt } else { 0.0 };
        r.0 = [p.x, p.y];
        if r.1 > 3.0 { let _ = SetCursorPos(to[0], to[1]); r.1 = 0.0; }
    }
}
/// Is the game what the player looks at?
pub fn front() -> bool {
    let mut who = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut who)); }
    who == std::process::id()
}
