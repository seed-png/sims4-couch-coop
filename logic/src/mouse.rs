//! The game's own screens (main menu, map, making a Sim, building) with a controller: it moves the mouse.
//! Left stick = pointer, A = click (hold to drag), X = other click, B = Esc, right stick = move the view,
//! triggers = closer / further, LB / RB = turn, Y = build / live.
use crate::play::Player;
use std::sync::Mutex;
use windows::Win32::UI::{Input::{KeyboardAndMouse::*, XboxController::*}, WindowsAndMessaging::*};
struct Held { left: bool, right: bool, keys: [bool; 7], rest: [f32; 2], wheel: f32, was: bool, build: bool, y: bool }
static HELD: Mutex<Held> = Mutex::new(Held { left: false, right: false, keys: [false; 7], rest: [0.0; 2], wheel: 0.0, was: false, build: false, y: false });
unsafe fn mouse(f: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32) {
    SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: f, ..Default::default() } } }], size_of::<INPUT>() as i32);
}
unsafe fn key(v: VIRTUAL_KEY, down: bool) {
    let f = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, wScan: MapVirtualKeyW(v.0 as u32, MAPVK_VK_TO_VSC) as u16, dwFlags: f, ..Default::default() } } }], size_of::<INPUT>() as i32);
}
pub fn every(on: bool, p: &[Player; 2], dt: f32) {
    let mut h = HELD.lock().unwrap();
    unsafe {
        // never into another program
        let mut who = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut who));
        let on = on && who == std::process::id();
        // both controllers may steer; the one doing something counts
        let (mut b, mut l, mut r, mut z) = (0u16, [0f32; 2], [0f32; 2], 0f32);
        if on { for d in p.iter().filter_map(|p| p.pad) { b |= d.buttons; for k in 0..2 { l[k] += d.left[k]; r[k] += d.right[k]; } z += d.rt - d.lt; } }
        let has = |x: XINPUT_GAMEPAD_BUTTON_FLAGS| b & x.0 != 0;
        let (a, x) = (has(XINPUT_GAMEPAD_A), has(XINPUT_GAMEPAD_X));
        if a != h.left { mouse(if a { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP }, 0, 0, 0); h.left = a; }
        if x != h.right { mouse(if x { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_RIGHTUP }, 0, 0, 0); h.right = x; }
        let keys = [(VK_W, r[1] > 0.25), (VK_S, r[1] < -0.25), (VK_A, r[0] < -0.25), (VK_D, r[0] > 0.25), (VK_OEM_COMMA, has(XINPUT_GAMEPAD_LEFT_SHOULDER)), (VK_OEM_PERIOD, has(XINPUT_GAMEPAD_RIGHT_SHOULDER)), (VK_ESCAPE, has(XINPUT_GAMEPAD_B))];
        for (i, (k, d)) in keys.into_iter().enumerate() { if d != h.keys[i] { key(k, d); h.keys[i] = d; } }
        // begins in the middle: at the edge the game would slide the view away
        let joined = p.iter().any(|p| p.pad.is_some());
        if on && !h.was && joined { let _ = SetCursorPos(GetSystemMetrics(SM_CXSCREEN) / 2, GetSystemMetrics(SM_CYSCREEN) / 2); }
        h.was = on && joined;
        if !on { h.build = false; return }
        // Y: building and back
        let y = has(XINPUT_GAMEPAD_Y);
        if y != h.y { if y { h.build = !h.build; } key(if h.build { VK_F2 } else { VK_F1 }, y); h.y = y; }
        let tall = GetSystemMetrics(SM_CYSCREEN) as f32;
        let (mut mx, mut my) = (h.rest[0] + l[0] * tall * 1.15 * dt, h.rest[1] - l[1] * tall * 1.15 * dt);
        let (ix, iy) = (mx.trunc(), my.trunc());
        (mx, my) = (mx - ix, my - iy);
        h.rest = [mx, my];
        if ix != 0.0 || iy != 0.0 {
            // straight to the place, so Windows' own pointer speed doesn't interfere
            let mut q = Default::default();
            if GetCursorPos(&mut q).is_ok() { let _ = SetCursorPos(q.x + ix as i32, q.y + iy as i32); mouse(MOUSEEVENTF_MOVE, 0, 0, 0); }
        }
        h.wheel += z * 900.0 * dt;
        if h.wheel.abs() >= 120.0 { let n = (h.wheel / 120.0).trunc() * 120.0; h.wheel -= n; mouse(MOUSEEVENTF_WHEEL, 0, 0, n as i32); }
    }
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
/// Is the game what the player looks at?
pub fn front() -> bool {
    let mut who = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut who)); }
    who == std::process::id()
}
