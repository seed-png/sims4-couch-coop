//! Player 1 with keyboard and mouse. While our views are on, the game gets neither: what they do comes here and is turned
//! into the same thing a controller gives (a `Pad` with the id DESK), plus what only a mouse has. In the game's own
//! screens they work as always; only Esc and Tab are ours there.
use std::{sync::Mutex, time::Instant};
use windows::Win32::{Foundation::POINT, UI::{Input::{KeyboardAndMouse::*, XboxController::*}, WindowsAndMessaging::*}};
pub const DESK: u32 = 99;
/// 0 = everything goes to the game, 1 = our views, 2 = the game's own screen is open for player 1, 3 = for player 2
pub const PASS: u8 = 0; pub const OURS: u8 = 1; pub const GAME: u8 = 2; pub const OTHER: u8 = 3;
const KEYS: [(VIRTUAL_KEY, u32); 25] = [(VK_W, 0), (VK_UP, 1), (VK_S, 2), (VK_DOWN, 3), (VK_A, 4), (VK_LEFT, 5), (VK_D, 6), (VK_RIGHT, 7), (VK_Q, 8), (VK_E, 9), (VK_SPACE, 10), (VK_P, 11), (VK_1, 12), (VK_2, 13), (VK_3, 14), (VK_TAB, 15), (VK_ESCAPE, 16), (VK_PRIOR, 17), (VK_NEXT, 18), (VK_HOME, 19), (VK_END, 20), (VK_RETURN, 21), (VK_NUMPAD1, 12), (VK_NUMPAD2, 13), (VK_NUMPAD3, 14)];
const LEFT: u32 = 24; const RIGHT: u32 = 25; const MIDDLE: u32 = 26;
struct Raw { mode: u8, beat: Option<Instant>, down: u32, hit: u32, mv: [i32; 2], wheel: i32, kept: [u64; 4], far: (i32, Option<Instant>), held: Option<(Instant, i32, bool)>,
    /// what was held when a list opened or closed: it did its work already
    menu: bool, spent: u32 }
static RAW: Mutex<Raw> = Mutex::new(Raw { mode: 0, beat: None, down: 0, hit: 0, mv: [0; 2], wheel: 0, kept: [0; 4], far: (0, None), held: None, menu: false, spent: 0 });
/// What keyboard and mouse did since the last picture.
#[derive(Clone, Copy, Default)]
pub struct Now {
    /// the mouse in pixels of the screen; turning = moved with the right or middle button held
    pub mv: [f32; 2], pub turn: [f32; 2], pub wheel: f32,
    /// moving the view: to the right, forward
    pub pan: [f32; 2],
    pub buttons: u16, pub speed: Option<u8>, pub stop: bool,
    /// the left button went down; Enter went down in a list
    pub click: bool, pub enter: bool,
    /// somebody uses them
    pub touch: bool,
}
/// A key; true = it is not for the game.
pub fn key(vk: u32, down: bool, alt: bool) -> bool {
    let Ok(mut r) = RAW.lock() else { return false };
    let (n, b, k) = (vk as usize / 64 & 3, 1u64 << (vk % 64), KEYS.iter().find(|k| k.0.0 as u32 == vk).map(|k| k.1));
    // who got a key pressed also gets it let go
    if !down { if let Some(k) = k { r.down &= !(1 << k); } let mine = r.kept[n] & b != 0; r.kept[n] &= !b; return mine; }
    // Alt+Tab, Windows key, Shift+Tab (Steam), volume and the like stay what they are
    let shift = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
    if r.beat.is_none_or(|t| t.elapsed().as_millis() > 400) || r.mode == PASS || alt || matches!(vk, 0x10..=0x12 | 0x14 | 0x2c | 0x5b..=0x5d | 0x90 | 0x91 | 0xa0..=0xb7) || vk == VK_TAB.0 as u32 && shift { return false }
    let take = r.mode != GAME || vk == VK_TAB.0 as u32 || vk == VK_ESCAPE.0 as u32;
    if let (Some(k), true, true) = (k, take, r.mode != OTHER) { if r.down >> k & 1 == 0 { r.hit |= 1 << k; } r.down |= 1 << k; }
    if take { r.kept[n] |= b; }
    take
}
/// The mouse; true = it is not for the game.
pub fn mouse(what: u32, at: POINT, data: u32) -> bool {
    let Ok(mut r) = RAW.lock() else { return false };
    let on = r.mode != PASS && r.beat.is_some_and(|t| t.elapsed().as_millis() <= 400);
    let take = on && r.mode != GAME;
    let button = match what { WM_LBUTTONDOWN | WM_LBUTTONUP => LEFT, WM_RBUTTONDOWN | WM_RBUTTONUP => RIGHT, WM_MBUTTONDOWN | WM_MBUTTONUP => MIDDLE, _ => 0 };
    match what {
        WM_MOUSEMOVE => {
            if !on { return false }
            let mut p = POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_err() { return take }
            let (x, y) = (at.x - p.x, at.y - p.y);
            if r.mode == OTHER { return true }
            if take { r.mv[0] += x; r.mv[1] += y; }
            // a bump on the table is not somebody taking over
            if r.far.1.is_none_or(|t| t.elapsed().as_millis() > 400) { r.far.0 = 0; }
            r.far = (r.far.0 + x.abs() + y.abs(), Some(Instant::now()));
            if let Some(h) = &mut r.held { h.1 += x.abs() + y.abs(); }
            take
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            if !take { return false }
            if r.mode == OURS { r.hit |= 1 << button; r.down |= 1 << button; if button == RIGHT { r.held = Some((Instant::now(), 0, false)); } }
            r.kept[3] |= 1 << (32 + button);
            true
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let mine = r.kept[3] & 1 << (32 + button) != 0;
            r.kept[3] &= !(1 << (32 + button));
            r.down &= !(1 << button);
            // the right button without a move: a click
            if button == RIGHT { if let Some((t, far, done)) = r.held.take() { if far < 10 && !done && t.elapsed().as_millis() < 450 { r.hit |= 1 << 27; } } }
            mine
        }
        WM_MOUSEWHEEL => { if r.mode == OURS && take { r.wheel += (data >> 16) as i16 as i32; } take }
        _ => take && what != 0,
    }
}
/// Once a picture. `menu`: a list or wheel of player 1 is open.
pub fn now(menu: bool) -> Now {
    let mut r = RAW.lock().unwrap();
    let mut hit = std::mem::take(&mut r.hit);
    // (moving the view and turning it may go on)
    if r.menu != menu { r.menu = menu; r.spent = r.down & !(0xff | 1 << RIGHT | 1 << MIDDLE); hit &= !r.spent; }
    r.spent &= r.down;
    let on = (r.down & !r.spent) | hit;
    let is = |k: u32| on >> k & 1 != 0;
    let mv = std::mem::take(&mut r.mv).map(|v| v as f32);
    let mut n = Now { wheel: std::mem::take(&mut r.wheel) as f32 / 120.0, touch: hit != 0 || r.far.0 > 25, click: hit >> LEFT & 1 != 0, ..Default::default() };
    if n.touch { r.far.0 = 0; }
    if is(RIGHT) || is(MIDDLE) { if r.held.is_none_or(|h| h.1 >= 10) { n.turn = mv; } } else { n.mv = mv; }
    if let Some(h) = &mut r.held { if h.1 < 10 && !h.2 && h.0.elapsed().as_millis() >= 450 { h.2 = true; n.stop = !menu; } }
    let mut set = |b: XINPUT_GAMEPAD_BUTTON_FLAGS, on: bool| if on { n.buttons |= b.0; };
    let (up, down, left, right) = (is(0) || is(1), is(2) || is(3), is(4) || is(5), is(6) || is(7));
    set(XINPUT_GAMEPAD_B, is(27) || is(16) && (menu || r.mode != OURS));
    set(XINPUT_GAMEPAD_BACK, is(15) || is(16) && !menu && r.mode == OURS);
    if r.mode != OURS { return n }
    set(XINPUT_GAMEPAD_A, is(LEFT));
    set(XINPUT_GAMEPAD_START, is(11));
    if menu {
        set(XINPUT_GAMEPAD_B, is(8) || is(9)); // the key that opened a wheel closes it
        set(XINPUT_GAMEPAD_DPAD_UP, up); set(XINPUT_GAMEPAD_DPAD_DOWN, down); set(XINPUT_GAMEPAD_DPAD_LEFT, left); set(XINPUT_GAMEPAD_DPAD_RIGHT, right);
        n.enter = hit >> 21 & 1 != 0;
    } else {
        set(XINPUT_GAMEPAD_X, is(8)); set(XINPUT_GAMEPAD_Y, is(9)); set(XINPUT_GAMEPAD_RIGHT_SHOULDER, is(10)); set(XINPUT_GAMEPAD_RIGHT_THUMB, is(21));
        set(XINPUT_GAMEPAD_DPAD_UP, is(17)); set(XINPUT_GAMEPAD_DPAD_DOWN, is(18)); set(XINPUT_GAMEPAD_DPAD_RIGHT, is(19)); set(XINPUT_GAMEPAD_DPAD_LEFT, is(20));
        n.pan = [right as i32 as f32 - left as i32 as f32, up as i32 as f32 - down as i32 as f32];
        n.speed = (0..3).find(|k| hit >> (12 + k) & 1 != 0).map(|k| k as u8 + 1);
    }
    n
}
/// Whose keyboard and mouse are, once a picture; when that stops, everything goes to the game again.
pub fn mode(m: u8) {
    let mut r = RAW.lock().unwrap();
    if r.mode != m { (r.mode, r.down, r.hit, r.mv, r.wheel, r.held) = (m, 0, 0, [0; 2], 0, None); }
    r.beat = Some(Instant::now());
}
