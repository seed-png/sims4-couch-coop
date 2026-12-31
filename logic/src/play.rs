//! The two players: their controllers, their cameras and their pointers.
use crate::{body, desk, link, log, paint, ps, ui};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::time::Instant;
use windows::Win32::UI::Input::XboxController::*;

#[derive(Clone, Copy)]
pub struct Pad { pub id: u32, pub buttons: u16, pub was: u16, pub left: [f32; 2], pub right: [f32; 2], pub lt: f32, pub rt: f32 }
#[derive(Clone, Copy)]
pub struct Player {
    pub pad: Option<Pad>,
    /// what the camera looks at, and how: turn, tilt, distance
    pub look: [f32; 3], pub turn: f32, pub tilt: f32, pub far: f32,
    /// looks at the Sim (false = the player moved away)
    pub follow: bool, pub known: bool,
    /// pointer in the player's own half, 0..1
    pub at: [f32; 2],
    /// speeds of the camera (turn, tilt, distance) and the pointer: they build up and fade within a few pictures
    pub go: [f32; 5],
}
/// What a player's half says, and the choices made in it.
pub struct Talk { seen: u32, model: ui::Model, title: String, at: usize, orders: Vec<String>, hover: Option<Instant>, held: Option<(i32, Instant, bool)>, shown: Option<ui::Model>, size: (u32, u32),
    /// the last jump done, and where the pointer glides to
    jumped: i32, to: Option<[f32; 2]>,
    /// since when A and B are held (a held button does more than a short press)
    down: [Option<Instant>; 2],
    /// how strongly the controller still shakes, and what it was told last
    buzz: (f32, f32),
    /// where the Sim under the pointer was in the picture before
    aimed: Option<[f32; 2]>, goes: Option<([f32; 3], Option<Instant>)>,
    /// menus used before and what was chosen in them
    chose: Vec<(String, String)>,
    /// a menu was asked for and is on its way: the stick already belongs to it
    coming: Option<Instant>,
    /// since when this player is in
    since: Option<Instant>,
    /// how far the view is on its way to another floor
    lifted: f32,
    /// the stick was let go since this list opened (it may still be tilted from choosing in the wheel)
    calm: bool,
    /// the first row in sight, with a mouse
    top: usize }
const QUIET: Talk = Talk { seen: 0, model: ui::Model { name: String::new(), mood: String::new(), needs: [-1; 6], doing: vec![], clock: [0; 5], hover: String::new(), note: String::new(), menu: None, at: 0, aim: None, jump: (0, [0.0; 2]), game: None, zone: 0, family: 0, built: false, ask: None, bare: false, desk: false, top: 0, modal: false, asked: false, keys: 0, two: false, hot: [None; 2], both: false, help: false, call: 0, ps: false, lift: 0.0, tale: [String::new(), String::new()], goals: vec![] }, title: String::new(), at: 0, orders: vec![], hover: None, held: None, shown: None, size: (0, 0), jumped: 0, to: None, down: [None; 2], buzz: (0.0, 0.0), aimed: None, goes: None, chose: vec![], coming: None, since: None, lifted: 0.0, top: 0, calm: true };
static TALK: Mutex<[Talk; 2]> = Mutex::new([QUIET; 2]);
/// Player 2 chose to stop.
static LEAVE: AtomicBool = AtomicBool::new(false);
/// The game's own menus are wanted for a moment.
pub static GAME_UI: AtomicBool = AtomicBool::new(false);
/// Nobody holds a controller, but a story runs: its goals stand over the game's own picture.
pub static ALONE: AtomicBool = AtomicBool::new(false);
/// Whose the game's own screen is (2 = nobody's in particular, both steer), the key that closes what was opened there,
/// and the place it was opened in.
static OWNER: AtomicUsize = AtomicUsize::new(2);
/// The game shows no scene (the travel map, also opened from the phone), and who chose something last.
pub static FLAT: AtomicBool = AtomicBool::new(false);
static LAST: AtomicUsize = AtomicUsize::new(0);
/// The last controller is gone: the game waits.
static HALT: AtomicBool = AtomicBool::new(false);
static CLOSE: Mutex<(String, i32)> = Mutex::new((String::new(), 0));
/// The game's own screen for one player; `key` opens a part of it, `close` ends that.
fn enter(i: usize, key: &str, zone: i32) {
    GAME_UI.store(true, Relaxed);
    OWNER.store(i, Relaxed);
    let close = match key { "F2" => "F1", k => k };
    *CLOSE.lock().unwrap() = (close.into(), zone);
    // the script first shows this player's Sim there
    if !key.is_empty() { crate::mouse::press(key, 500); }
}
fn leave() {
    let c = std::mem::take(&mut CLOSE.lock().unwrap().0);
    if !c.is_empty() { crate::mouse::press(&c, 0); }
    GAME_UI.store(false, Relaxed);
    OWNER.store(2, Relaxed);
}
const NEW: Player = Player { pad: None, look: [0.0; 3], turn: 0.0, tilt: 0.55, far: 7.0, follow: true, known: false, at: [0.5, 0.5], go: [0.0; 5] };
pub struct All { pub p: [Player; 2], pub two: bool, pub head: [f32; 3], last: Option<Instant>, tried: Option<Instant>, taken: [bool; 12], beat: u32, joined: Option<Instant>, double: [bool; 4], lost: [Option<Instant>; 2], pub waiting: bool,
    /// player 1's controller while player 1 uses keyboard and mouse, with its buttons; and what those do
    spare: Option<(u32, u16)>, desk: desk::Now, ask: Option<Ask> }
/// One controller for two people: its pause button asks who holds it.
#[derive(Clone, Copy)]
struct Ask { id: u32, since: Instant, up: bool, at: usize, was: u16, tilted: bool }
/// That question is on the screen.
pub static ASKING: AtomicBool = AtomicBool::new(false);
pub static ALL: Mutex<All> = Mutex::new(All { p: [NEW; 2], two: false, head: [0.0; 3], last: None, tried: None, taken: [false; 12], beat: 0, joined: None, double: [false; 4], lost: [None; 2], waiting: false, spare: None, desk: desk::Now { mv: [0.0; 2], turn: [0.0; 2], wheel: 0.0, pan: [0.0; 2], buttons: 0, speed: None, stop: false, click: false, enter: false, touch: false }, ask: None });
/// Our cameras are in charge.
pub static ON: AtomicBool = AtomicBool::new(false);
pub static TWO: AtomicBool = AtomicBool::new(false);
/// Half of the picture's height at distance 1 (from the game's own lens), and its width to height.
pub static LENS: Mutex<[f32; 2]> = Mutex::new([0.3107, 1.7778]);

fn stick(x: i16, y: i16) -> [f32; 2] {
    let (x, y) = (x as f32 / 32767.0, y as f32 / 32767.0);
    let l = (x * x + y * y).sqrt();
    if l < 0.2 { return [0.0; 2] }
    let k = ((l - 0.2) / 0.8).min(1.0);
    [x / l * k * k, y / l * k * k] // gentle near the middle
}
impl Player {
    pub fn pressed(&self, b: XINPUT_GAMEPAD_BUTTON_FLAGS) -> bool { self.pad.is_some_and(|p| p.buttons & b.0 != 0 && p.was & b.0 == 0) }
    /// rows: right, up, back, place
    pub fn camera(&self) -> [[f32; 4]; 4] {
        let ((s, c), (u, d)) = (self.turn.sin_cos(), self.tilt.sin_cos());
        let back = [s * d, u, c * d];
        let right = [c, 0.0, -s];
        let up = [-s * u, d, -c * u];
        let e: [f32; 3] = std::array::from_fn(|k| self.look[k] + back[k] * self.far);
        [[right[0], right[1], right[2], 0.0], [up[0], up[1], up[2], 0.0], [back[0], back[1], back[2], 0.0], [e[0], e[1], e[2], 1.0]]
    }
    /// Where a place is in the player's half, 0..1.
    pub fn see(&self, q: [f32; 3], two: bool) -> Option<[f32; 2]> {
        let (w, [h, wide]) = (self.camera(), *LENS.lock().unwrap());
        let d = |a: usize| (0..3).map(|k| w[a][k] * (q[k] - w[3][k])).sum::<f32>();
        let z = -d(2);
        if z < 0.3 { return None }
        Some([(d(0) / z / (h * wide * if two { 0.5 } else { 1.0 }) + 1.0) / 2.0, (1.0 - d(1) / z / h) / 2.0])
    }
    /// The line from the camera through the pointer: where from, which way.
    pub fn ray(&self, two: bool) -> ([f32; 3], [f32; 3]) {
        let (w, [h, wide]) = (self.camera(), *LENS.lock().unwrap());
        let x = (self.at[0] * 2.0 - 1.0) * h * wide * if two { 0.5 } else { 1.0 };
        let y = (1.0 - self.at[1] * 2.0) * h;
        let d: [f32; 3] = std::array::from_fn(|k| w[0][k] * x + w[1][k] * y - w[2][k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        ([w[3][0], w[3][1], w[3][2]], d.map(|v| v / l))
    }
}
/// Once a picture.
pub fn every() {
    let mut g = ALL.lock().unwrap();
    let a = &mut *g;
    let now = Instant::now();
    let dt = a.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f32()).min(0.1);
    pads(a, now);
    let two = a.two;
    let mut talk = TALK.lock().unwrap();
    for (i, t) in talk.iter_mut().enumerate() { hear(i, t); }
    if HALT.swap(false, Relaxed) { talk[0].orders.push("speed\t-9".into()); }
    let a_game = GAME_UI.load(Relaxed) || talk.iter().any(|t| t.model.game.is_some());
    // View opens our menu in the middle for whoever pressed it (the script stops the clock), and closes what was opened. Only who opened something gets out of it again, unless their controller is gone
    let owner = OWNER.load(Relaxed);
    // whose menu stands in the middle
    let pause = talk.iter().position(|t| t.model.menu.as_ref().is_some_and(|m| m.by.is_some()));
    let may = |i: usize| owner > 1 || owner == i || a.p[owner].pad.is_none();
    let (inside, small) = (GAME_UI.load(Relaxed), { let c = CLOSE.lock().unwrap(); !c.0.is_empty() && c.0 != "F1" });
    static MAP: AtomicBool = AtomicBool::new(false);
    let flat = FLAT.load(Relaxed);
    if flat && !inside && ON.load(Relaxed) && link::fresh() {
        let i = LAST.load(Relaxed);
        enter(i, "", talk[i].model.zone);
        CLOSE.lock().unwrap().0 = "M".into();
        talk[i].orders.push("game".into());
    }
    // the game itself says something (at arrival for example): nobody would see it behind the split screen
    static SAYS: Mutex<Option<Instant>> = Mutex::new(None);
    static POP: AtomicBool = AtomicBool::new(false);
    if inside || !talk[0].model.modal || talk[0].model.asked || !link::fresh() || !ON.load(Relaxed) { *SAYS.lock().unwrap() = None; } else {
        let since = *SAYS.lock().unwrap().get_or_insert(now);
        if (now - since).as_secs_f32() > 1.5 {
            let i = LAST.load(Relaxed);
            enter(i, "", talk[i].model.zone);
            POP.store(true, Relaxed);
            talk[i].orders.push("game".into());
            *SAYS.lock().unwrap() = None;
        }
    }
    let inside = GAME_UI.load(Relaxed);
    if !inside { POP.store(false, Relaxed); }
    let modal = inside && link::fresh() && talk[0].model.modal;
    // building may also begin and end with the game's own buttons; the split screen must not come back into it
    static BUILT: AtomicBool = AtomicBool::new(false);
    let built = inside && link::fresh() && talk[0].model.built;
    if BUILT.swap(built, Relaxed) != built && inside && link::fresh() {
        let mut c = CLOSE.lock().unwrap();
        if built && c.0.is_empty() { c.0 = "F1".into(); } else if !built && c.0 == "F1" { c.0.clear(); }
    }
    // building: Esc lets go of a thing, but with empty hands it opens the game's menu; nobody asked for that
    static LET: Mutex<Option<(Instant, u8)>> = Mutex::new(None);
    if inside && CLOSE.lock().unwrap().0 == "F1" {
        let mut l = LET.lock().unwrap();
        if !modal { if owner < 2 && a.p[owner].pressed(XINPUT_GAMEPAD_B) { *l = Some((now, 0)); } }
        // (the menu takes no key while it slides in)
        else if let Some((t, n)) = *l {
            if (now - t).as_secs_f32() > 0.5 { crate::mouse::press("ESC", 0); log(&format!("building: closed the menu, {}", n + 1)); *l = (n < 2).then_some((now, n + 1)); }
        }
    }
    let menu = inside && (CLOSE.lock().unwrap().0 == "ESC" || POP.load(Relaxed));
    static MODAL: AtomicBool = AtomicBool::new(false);
    let was = MODAL.swap(modal, Relaxed);
    // who wants out, when the next Esc is due, how many there were
    static SHUT: Mutex<Option<(usize, Instant, u8)>> = Mutex::new(None);
    let mut shut = SHUT.lock().unwrap();
    if !inside { *shut = None; }
    let map = inside && CLOSE.lock().unwrap().0 == "M";
    let back = MAP.swap(map && flat, Relaxed) && map && !flat;
    if back || inside && !flat && talk[0].model.zone != 0 && talk[0].model.zone != CLOSE.lock().unwrap().1 {
        // they travelled: a new place begins with the split screen
        CLOSE.lock().unwrap().0.clear();
        leave();
        talk[0].orders.push("done".into());
    } else if inside && !modal && (menu && was || shut.is_some()) {
        // the last window closed
        let i = shut.map_or(owner.min(1), |s| s.0);
        if menu { CLOSE.lock().unwrap().0.clear(); }
        leave();
        talk[i].orders.push("done".into());
    } else if let (Some(s), true) = (*shut, modal) {
        if now >= s.1 { if s.2 < 5 { crate::mouse::press("ESC", 0); *shut = Some((s.0, now + std::time::Duration::from_millis(700), s.2 + 1)); } else { *shut = None; } }
    } else if let (Some(i), false) = ((0..2).find(|i| a.p[*i].known && a.p[*i].pressed(XINPUT_GAMEPAD_BACK)), a_game || inside) {
        if pause.is_none_or(|q| q == i) { talk[i].orders.push("menu".into()); talk[i].buzz.0 = 0.4; talk[i].coming = Some(now); }
    } else if let Some(i) = (0..2).find(|i| inside && may(*i) && (a.p[*i].pressed(XINPUT_GAMEPAD_BACK) || small && a.p[*i].pressed(XINPUT_GAMEPAD_B))) {
        if map && flat { crate::mouse::shut_map(talk[0].model.family); }
        // one of the game's windows is open: B closes that one (the game gets it as Esc), View closes all of them
        else if modal { if a.p[i].pressed(XINPUT_GAMEPAD_BACK) { *shut = Some((i, now, 0)); } }
        else { if map { CLOSE.lock().unwrap().0.clear(); } leave(); talk[i].orders.push("done".into()); }
    }
    for (i, t) in talk.iter_mut().enumerate() { if !t.orders.is_empty() && link::ask(i, &t.orders.join("\n")) { t.orders.clear(); } }
    let (mut slip, mut smooth) = ([0f32; 3], false);
    body::start();
    body::PAUSED.store(talk[0].model.clock[3] == 0, Relaxed);
    for (i, p) in a.p.iter_mut().enumerate() {
        let mut sim = link::who(i);
        let script = sim.at;
        if sim.here { sim.at = body::at(i, sim.at); }
        if i == 1 { slip = std::array::from_fn(|k| sim.at[k] - script[k]); smooth = sim.at != script; }
        // (a view that only began somewhere because the Sim was not there yet, and was left alone since, starts over at the Sim)
        static LOOSE: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
        if sim.here && (!p.known || (LOOSE[i].swap(false, Relaxed) && p.follow)) { (p.look, p.known, p.turn, p.far, p.follow, p.at) = (up(sim.at), true, sim.facing + 0.6, NEW.far, true, [0.5, 0.5]); }
        if !sim.here {
            // no Sim to look after: a free view that stays where it was, or begins at the other player's Sim
            let other = link::who(1 - i);
            // (with everybody out, at work for example, the lot stays in view; no place at all = the game is loading or in its menu)
            if !other.here && !sim.out { p.known = false; } else if !p.known {
                LOOSE[i].store(true, Relaxed);
                p.far = if other.here { p.far } else { 16.0 };
                (p.look, p.known, p.follow) = (up(if other.here { other.at } else { sim.at }), true, true);
            }
        }
        // another floor: the view goes there too
        let t = &mut talk[i];
        let step = (t.model.lift - t.lifted) * (1.0 - (-9.0 * dt).exp());
        t.lifted += step;
        p.look[1] += step;
        // (the other player's menu in the middle: only they choose)
        if a_game || pause.is_some_and(|q| q != i) { continue }
        // player 1's mouse moves the pointer by itself
        let dk = p.pad.is_some_and(|d| d.id == desk::DESK).then_some(a.desk);
        if let Some(n) = dk {
            let g = crate::mouse::area();
            p.at[0] += n.mv[0] / (g[2] as f32 * if two { 0.5 } else { 1.0 });
            p.at[1] += n.mv[1] / g[3] as f32;
            p.at = [p.at[0].clamp(0.0, 1.1), p.at[1].clamp(0.0, 1.0)];
        }
        let menu = say(i, p, &mut talk[i], two, now, dk);
        if i == 0 { MENU.store(menu, Relaxed); }
        if let Some(d) = p.pad {
            let t = &mut talk[i];
            let slow = if t.model.hover.is_empty() { 1.0 } else { 0.6 }; // the pointer sticks a little to things
            let d = if menu { Pad { left: [0.0; 2], ..d } } else { d };
            let moving = d.left != [0.0; 2] || dk.is_some_and(|n| n.mv != [0.0; 2]);
            let want = [-d.right[0] * 2.9, -d.right[1] * 1.8, (d.lt - d.rt) * 2.2, d.left[0] * if two { 1.25 } else { 0.7 } * slow, -d.left[1] * 0.7 * slow];
            for (k, w) in want.into_iter().enumerate() {
                let quick = if w == 0.0 { 26.0 } else if k < 3 { 14.0 } else { 30.0 };
                p.go[k] += (w - p.go[k]) * (1.0 - (-quick * dt).exp());
            }
            p.turn += p.go[0] * dt;
            p.tilt = (p.tilt + p.go[1] * dt).clamp(0.08, 1.45);
            p.far = (p.far * (1.0 + p.go[2] * dt)).clamp(2.0, 45.0);
            for k in 0..2 { p.at[k] += p.go[3 + k] * dt; }
            if let (Some(n), false) = (dk, menu) {
                p.turn -= n.turn[0] * 0.0045;
                p.tilt = (p.tilt + n.turn[1] * 0.0035).clamp(0.08, 1.45);
                p.far = (p.far * 0.88f32.powf(n.wheel)).clamp(2.0, 45.0);
                if n.pan != [0.0; 2] {
                    p.follow = false;
                    let (s, c) = p.turn.sin_cos();
                    let (x, z) = (n.pan[0] * p.far * 0.9 * dt, -n.pan[1] * p.far * 0.9 * dt);
                    p.look[0] += c * x + s * z;
                    p.look[2] += -s * x + c * z;
                }
            }
            // a jump: the pointer glides to the thing
            if t.model.jump.0 != t.jumped { t.jumped = t.model.jump.0; let j = t.model.jump.1; if t.jumped != 0 { t.to = Some([(j[0] + 1.0) / 2.0, (1.0 - j[1]) / 2.0]); } }
            if moving || menu { t.to = None; }
            if let Some(g) = t.to {
                let k = 1.0 - (-22.0 * dt).exp();
                for j in 0..2 { p.at[j] += (g[j] - p.at[j]) * k; }
                if (0..2).all(|j| (g[j] - p.at[j]).abs() < 0.002) { t.to = None; }
            }
            // a Sim who walks takes the pointer along; things that stand still don't, or the pointer would leave with them when the view follows the own Sim
            if let Some(s) = t.model.aim { if t.goes.is_none_or(|g| g.0 != s) { t.goes = Some((s, if t.goes.is_some_and(|g| (0..3).all(|k| (g.0[k] - s[k]).abs() < 0.7)) { Some(now) } else { None })); } } else { t.goes = None; }
            let goes = t.goes.and_then(|g| g.1).is_some_and(|w| (now - w).as_secs_f32() < 0.6);
            let here = t.model.aim.and_then(|s| p.see(s, two));
            if let (Some(n), Some(o), None, false, false) = (here, t.aimed, t.to, menu, moving) { if goes && n.iter().all(|v| (0.1..0.9).contains(v)) { for j in 0..2 { let m = n[j] - o[j]; if m.abs() < 0.05 { p.at[j] += m; } } } }
            t.aimed = here;
            // the pointer pushes the camera along at the edges
            let (_, past, near) = ui::bar(i, p.at, two, LENS.lock().unwrap()[1]);
            let mut over = [(p.at[0] - 0.94).max(0.0) - (0.06 - p.at[0]).max(0.0), (p.at[1] - 0.92).max(0.0) - (0.08 - p.at[1]).max(0.0)];
            // (not on the way to the speed buttons; those may be reached past the line between the halves)
            if near && !menu { over = [0.0; 2]; }
            let past = if near && !menu && p.at[1] < 0.05 { past } else { -0.02 };
            p.at = [p.at[0].clamp(if i == 1 { -past } else { 0.02 }, if i == 0 { 1.0 + past } else { 0.98 }), p.at[1].clamp(0.03, 0.97)];
            if (over[0] != 0.0 && d.left[0] != 0.0) || (over[1] != 0.0 && d.left[1] != 0.0) {
                p.follow = false;
                let (s, c) = p.turn.sin_cos();
                let (x, z) = (d.left[0] * p.far * 0.9 * dt, -d.left[1] * p.far * 0.9 * dt);
                p.look[0] += c * x + s * z;
                p.look[2] += -s * x + c * z;
            }
            if p.pressed(XINPUT_GAMEPAD_RIGHT_THUMB) { (p.follow, p.at) = (true, [0.5, 0.5]); t.orders.push("floor\t0".into()); }
        }
        if p.follow && sim.here {
            let k = 1.0 - (-6.0 * dt).exp(); // soft, a Sim moves in small steps
            let mut t = up(sim.at);
            t[1] += talk[i].lifted;
            for j in 0..3 { p.look[j] += (t[j] - p.look[j]) * k; }
        }
    }
    if LEAVE.swap(false, Relaxed) {
        // with player 1 at the keyboard, the controller is free for whoever comes next
        if let (Some(d), true, None) = (a.p[1].pad, a.p[0].pad.is_some_and(|d| d.id == desk::DESK), a.spare) { a.spare = Some((d.id, !0)); }
        a.p[1].pad = None; a.two = false;
    }
    // two cameras in the very same place could not be told apart
    let (x, y) = (a.p[0].camera()[3], a.p[1].camera()[3]);
    if (0..3).all(|j| (x[j] - y[j]).abs() < 0.02) { a.p[1].turn += 0.03; }
    // player 2's plumbob follows the Sim softly
    let h = link::head(1);
    let h: [f32; 3] = std::array::from_fn(|j| h[j] + slip[j]);
    let k = 1.0 - (-if smooth { 40.0 } else { 14.0 } * dt).exp();
    let far = (0..3).any(|j| (h[j] - a.head[j]).abs() > 3.0);
    for j in 0..3 { a.head[j] = if far { h[j] } else { a.head[j] + (h[j] - a.head[j]) * k }; }
    let game = GAME_UI.load(Relaxed) || !a.p[0].known || talk.iter().any(|t| t.model.game.is_some());
    let owner = if GAME_UI.load(Relaxed) { OWNER.load(Relaxed) } else { talk.iter().find_map(|t| t.model.game).unwrap_or(2) };
    let owner = if owner < 2 && a.p[owner].pad.is_some() { owner } else { 2 };
    // the small panels open in the lower right corner
    let begin = if GAME_UI.load(Relaxed) && CLOSE.lock().unwrap().0.len() == 1 { [0.92, 0.93] } else { [0.5, 0.5] };
    // on the map B leaves it; Esc would open the game's menu there
    let esc = !(GAME_UI.load(Relaxed) && CLOSE.lock().unwrap().0 == "M");
    let scene = esc && GAME_UI.load(Relaxed) && link::fresh() && !flat;
    crate::mouse::every(game, owner, begin, esc, scene, &a.p, dt);
    let two = a.two && a.p[1].known && !game && !crate::twin::FAIL.load(Relaxed);
    if two && !TWO.load(Relaxed) { crate::mouse::walls(); }
    TWO.store(two, Relaxed);
    if a.beat as usize % crate::OFTEN == 1 { log(&format!("in front {} pads {:?} game {game} waiting {}", crate::mouse::front(), a.p.map(|p| p.pad.map(|d| (d.id, d.buttons))), a.waiting)); }
    let ours = !game && !crate::twin::FAIL.load(Relaxed) && a.p.iter().any(|p| p.pad.is_some());
    ON.store(ours, Relaxed);
    let t = &talk[0].model;
    ALONE.store(!ours && !game && a.p.iter().all(|p| p.pad.is_none()) && !t.tale[0].is_empty() && link::fresh() && !flat && !t.modal && !t.built, Relaxed);
    crate::mouse::park(ours, dt);
    let any = a.p.iter().any(|p| p.pad.is_some()) || a.spare.is_some();
    desk::mode(if !crate::mouse::front() || !a.p[0].known || !any || crate::twin::FAIL.load(Relaxed) { desk::PASS } else if ours { desk::OURS } else if owner == 1 { desk::OTHER } else { desk::GAME });
}
/// A list or wheel of player 1 is open.
static MENU: AtomicBool = AtomicBool::new(false);
fn up(p: [f32; 3]) -> [f32; 3] { [p[0], p[1] + 1.1, p[2]] }
fn pads(a: &mut All, now: Instant) {
    // the game switches all controllers off when it loses the screen, and not always on again
    let front = crate::mouse::front();
    static WAS: AtomicBool = AtomicBool::new(false);
    if front != WAS.swap(front, Relaxed) || (front && a.last.is_some() && a.beat % 120 == 0) { #[allow(deprecated)] unsafe { XInputEnable(front); } }
    a.beat = a.beat.wrapping_add(1);
    // empty places are slow to ask, so only every other second
    if a.tried.is_none() { for (i, id) in link::pads().into_iter().enumerate() { if let Some(id) = id { a.p[i].pad = Some(Pad { id, buttons: !0, was: !0, left: [0.0; 2], right: [0.0; 2], lt: 0.0, rt: 0.0 }); if i == 1 { a.two = true; } } } }
    link::unknown_game(crate::twin::FAIL.load(Relaxed));
    link::keep_pads([0, 1].map(|i| a.p[i].pad.map(|p| p.id).and_then(|id| if id == desk::DESK { a.spare.map(|s| s.0) } else { Some(id) })));
    let look = a.tried.is_none_or(|t| (now - t).as_secs_f32() > 2.0);
    if look { a.tried = Some(now); }
    ps::start();
    let any = a.p.iter().any(|p| p.pad.is_some());
    crate::mouse::steam::watch(front && any && a.p[0].known);
    a.desk = desk::now(MENU.load(Relaxed));
    ASKING.store(a.ask.is_some_and(|k| k.up), Relaxed);
    // (while it asks, the keyboard waits too)
    if a.ask.is_some() { a.desk = Default::default(); }
    let n = a.desk;
    match a.p[0].pad {
        Some(d) if d.id == desk::DESK => {
            // nobody has a controller any more: the plain game again
            if a.spare.is_none() && a.p[1].pad.is_none() && a.lost[1].is_none() { a.p[0].pad = None; log("the last controller is gone"); }
            else { a.p[0].pad = Some(Pad { buttons: n.buttons, was: d.buttons, ..d }); }
        }
        d if n.touch && any && front => {
            // player 1 takes keyboard and mouse; the controller stays ready
            if let Some(d) = d { a.spare = Some((d.id, !0)); if ps::is(d.id) { ps::feel(d.id, 0.0, ui::COLOR[0]); } else { unsafe { XInputSetState(d.id, &Default::default()); } } }
            // (the click that woke it up is not meant for a thing: the pointer was somewhere else)
            a.p[0].pad = Some(Pad { id: desk::DESK, buttons: n.buttons, was: if n.click { n.buttons } else { 0 }, left: [0.0; 2], right: [0.0; 2], lt: 0.0, rt: 0.0 });
            a.lost[0] = None;
            log("player 1 uses keyboard and mouse");
        }
        _ => {}
    }
    // the PlayStation ones first: Steam may show one of them a second time as an Xbox controller
    for id in (ps::FIRST..ps::FIRST + 4).chain(0..4u32) {
        let real = id >= ps::FIRST;
        let owner = a.p.iter().position(|p| p.pad.is_some_and(|d| d.id == id));
        let spare = a.spare.filter(|s| s.0 == id);
        if !real && owner.is_none() && spare.is_none() && !a.taken[id as usize] && !look { continue }
        let mut s = XINPUT_STATE::default();
        let ok = if real { ps::state(id).map(|g| if front { s.Gamepad = g; }).is_some() } else { unsafe { XInputGetState(id, &mut s) == 0 } };
        a.taken[id as usize] = ok;
        // another program is in front: what the controllers do is not for the game
        let g = if front { s.Gamepad } else { Default::default() };
        if let Some(mut k) = a.ask.filter(|k| k.id == id) {
            let b = g.wButtons.0;
            let desk = a.p[0].pad.is_some_and(|d| d.id == desk::DESK);
            let mut end = !ok || (now - k.since).as_secs() > 30;
            if end && !ok && spare.is_some() { a.spare = None; }
            let d = Pad { id, buttons: b, was: b, left: [0.0; 2], right: [0.0; 2], lt: 0.0, rt: 0.0 };
            let mut chosen = None;
            if end {} else if !k.up {
                // a moment to see whether Steam shows the same controller twice
                if (now - k.since).as_millis() > 130 {
                    let more = (0..12u32).any(|i| i != id && a.taken[i as usize] && !(i < 4 && a.double[i as usize]));
                    if desk || !more { k.up = true; } else { chosen = Some(0); }
                }
            } else {
                let new = b & !k.was;
                let y = stick(g.sThumbLX, g.sThumbLY)[1];
                if new & XINPUT_GAMEPAD_DPAD_UP.0 != 0 || y > 0.3 && !k.tilted { k.at = 0; }
                if new & XINPUT_GAMEPAD_DPAD_DOWN.0 != 0 || y < -0.3 && !k.tilted { k.at = 1; }
                k.tilted = y.abs() > 0.15;
                if new & XINPUT_GAMEPAD_A.0 != 0 { chosen = Some(k.at); }
                if new & XINPUT_GAMEPAD_B.0 != 0 { end = true; }
            }
            k.was = b;
            a.ask = Some(k);
            if let Some(c) = chosen {
                (a.ask, a.spare, a.lost[0]) = (None, None, None);
                if c == 0 { a.p[0].pad = Some(d); log(&format!("player 1 joined with controller {id}")); } else {
                    if !desk { a.p[0].pad = Some(Pad { id: desk::DESK, ..d }); }
                    (a.p[1].pad, a.two, a.lost[1], a.p[1].at) = (Some(d), true, None, [0.5, 0.5]);
                    log(&format!("player 2 joined with controller {id}, player 1 has keyboard and mouse"));
                }
            } else if end {
                a.ask = None;
                if a.spare.is_some() { a.spare = Some((id, !0)); }
            }
            continue
        }
        if let Some((_, was)) = spare {
            if !ok { a.spare = None; continue }
            let (new, b) = (g.wButtons.0 & !was, g.wButtons.0);
            let d = Pad { id, buttons: b, was: b, left: stick(g.sThumbLX, g.sThumbLY), right: stick(g.sThumbRX, g.sThumbRY), lt: g.bLeftTrigger as f32 / 255.0, rt: g.bRightTrigger as f32 / 255.0 };
            // held since it belonged to somebody: first it has to be let go
            let still = b == 0 && d.lt < 0.2 && d.rt < 0.2 && d.left == [0.0; 2] && d.right == [0.0; 2];
            if was == !0 { if still { a.spare = Some((id, 0)); } continue }
            a.spare = Some((id, b));
            if new & XINPUT_GAMEPAD_START.0 != 0 && a.p[1].pad.is_none() {
                // player 1 was the last to hold it, and plays at the keyboard now: it can be either of them
                if !GAME_UI.load(Relaxed) { a.joined = Some(now); a.ask = Some(Ask { id, since: now, up: false, at: 1, was: b, tilted: false }); }
            } else if new != 0 || d.lt > 0.4 || d.rt > 0.4 || d.left.iter().chain(&d.right).any(|v| v.abs() > 0.08) {
                (a.p[0].pad, a.spare) = (Some(d), None);
                log(&format!("player 1 uses controller {id}"));
            }
            continue
        }
        if let Some(o) = owner {
            if !ok { log(&format!("player {} lost the controller", o + 1)); a.p[o].pad = None; a.lost[o] = Some(now); if a.p.iter().all(|p| p.pad.is_none()) { HALT.store(true, Relaxed); } continue }
            let was = a.p[o].pad.unwrap().buttons;
            a.p[o].pad = Some(Pad { id, buttons: g.wButtons.0, was, left: stick(g.sThumbLX, g.sThumbLY), right: stick(g.sThumbRX, g.sThumbRY), lt: g.bLeftTrigger as f32 / 255.0, rt: g.bRightTrigger as f32 / 255.0 });
        } else if ok && front && g.wButtons.0 & if a.p[0].pad.is_none() { XINPUT_GAMEPAD_A.0 | XINPUT_GAMEPAD_START.0 } else { XINPUT_GAMEPAD_START.0 } != 0 {
            // the same press on a PlayStation controller: this one is only its double
            if !real && ps::any() && (a.joined.is_some_and(|t| (now - t).as_millis() < 400) || (ps::FIRST..ps::FIRST + 4).any(|i| ps::state(i).is_some_and(|p| p.wButtons.0 & g.wButtons.0 != 0))) { a.double[id as usize] = true; }
            if !real && a.double[id as usize] { continue }
            a.joined = Some(now);
            // the only controller there is, with nobody playing yet: is it for player 1, or for player 2 with player 1 at the keyboard?
            // (in the main menu it only moves the pointer, and somebody whose battery was empty is known)
            if a.p.iter().all(|p| p.pad.is_none()) && a.p[0].known && !a.lost[0].is_some_and(|t| (now - t).as_secs() < 25) {
                if a.ask.is_none() { a.ask = Some(Ask { id, since: now, up: false, at: 0, was: g.wButtons.0, tilted: false }); }
                continue
            }
            // the first controller begins with A or the pause button, a second one joins with the pause button
            let free = a.p.iter().position(|p| p.pad.is_none()).or((a.p[0].pad.is_some_and(|d| d.id == desk::DESK) && a.spare.is_none()).then_some(0));
            if let Some(o) = free {
                log(&format!("player {} joined with controller {id}", o + 1));
                a.p[o].pad = Some(Pad { id, buttons: g.wButtons.0, was: g.wButtons.0, left: [0.0; 2], right: [0.0; 2], lt: 0.0, rt: 0.0 });
                a.lost[o] = None;
                if o == 1 { a.two = true; a.p[1].at = [0.5, 0.5]; }
            }
        }
    }
    a.waiting = a.p[0].pad.is_some() && a.p[1].pad.is_none() && (0..12u32).any(|id| a.taken[id as usize] && !(id < 4 && a.double[id as usize]) && a.p[0].pad.unwrap().id != id);
    // an empty battery is no goodbye: the half stays a while
    if a.lost[1].is_some_and(|t| (now - t).as_secs() > 25) { a.lost[1] = None; a.two = false; log("player 2 left"); }
}

/// Takes in what the script says about one player.
fn hear(i: usize, t: &mut Talk) {
    if let Some(s) = link::text(i, &mut t.seen) {
        let was = std::mem::replace(&mut t.model, ui::Model::read(&s));
        if t.model.hover != was.hover && !t.model.hover.is_empty() { t.buzz.0 = t.buzz.0.max(0.16); }
        if t.model.note != was.note && !t.model.note.is_empty() { t.buzz.0 = 0.5; }
        let title = t.model.menu.as_ref().map_or(String::new(), |m| format!("{}|{}", m.title, m.rows.len()));
        if title != t.title {
            // a menu starts at what was chosen in it the last time; the needs start at the worst one
            let needs = t.model.menu.as_ref().is_some_and(|m| m.rows.iter().any(|r| r.id == "stop"));
            let last = t.chose.iter().find(|c| c.0 == title && !needs).map(|c| c.1.clone());
            t.at = last.filter(|_| t.model.menu.as_ref().is_some_and(|m| m.by.is_none())).and_then(|l| t.model.menu.as_ref()?.rows.iter().position(|r| r.label == l && r.off.is_empty())).unwrap_or(0);
            t.title = title;
            t.calm = false;
            t.top = t.at.saturating_sub(4);
        }
    }
}
/// Talks with the script for one player; true while a menu is open (the stick then moves in the menu).
fn say(i: usize, p: &Player, t: &mut Talk, two: bool, now: Instant, dk: Option<desk::Now>) -> bool {
    let rows = t.model.menu.as_ref().map_or(0, |m| m.rows.len());
    let open = t.model.menu.is_some();
    if let Some(d) = p.pad {
        let ray = |k: &str| { let (a, v) = p.ray(two); format!("{k}\t{}\t{}\t{}\t{}\t{}\t{}", a[0], a[1], a[2], v[0], v[1], v[2]) };
        let (idle, mut new) = (t.orders.is_empty(), Vec::<String>::new());
        let mut go = |s: String| new.push(s);
        if open {
            let round = t.model.menu.as_ref().is_some_and(|m| m.wheel);
            // the mouse: what it points at is marked, a click chooses it, and a click beside it all closes
            let (mut choose, mut away) = (p.pressed(XINPUT_GAMEPAD_A), false);
            if let Some(n) = dk {
                let moved = n.mv != [0.0; 2];
                choose = n.enter;
                if round && rows > 0 {
                    let wide = 1080.0 * LENS.lock().unwrap()[1] * if two { 0.5 } else { 1.0 };
                    let (x, y) = ((p.at[0] - 0.5) * wide, (0.5 - p.at[1]) * 1080.0);
                    let far = (x * x + y * y).sqrt();
                    if far > 60.0 && far < 300.0 && (moved || n.click) { t.at = (x.atan2(y).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * rows as f32).round() as usize % rows; }
                    if n.click { if far > 300.0 { away = true } else { choose = true } }
                    if n.wheel != 0.0 { t.at = (t.at as i32 - n.wheel.signum() as i32).rem_euclid(rows as i32) as usize; }
                } else if rows > 0 {
                    let last = rows.saturating_sub(9);
                    if n.wheel != 0.0 { t.top = (t.top as i32 - n.wheel.round() as i32).clamp(0, last as i32) as usize; t.at = t.at.clamp(t.top, (t.top + 8).min(rows - 1)); }
                    let g = ui::HIT.lock().unwrap();
                    let g = &g[i];
                    let title = t.model.menu.as_ref().map_or("", |m| &m.title);
                    if g.title == title && g.n == rows {
                        let inside = |r: &[f32; 4]| p.at[0] >= r[0] && p.at[0] < r[2] && p.at[1] >= r[1] && p.at[1] < r[3];
                        let on = g.rows.iter().find(|r| inside(&r.1)).map(|r| r.0);
                        if let (Some(k), true) = (on, moved || n.click) { t.at = k; }
                        if n.click { choose = on.is_some(); away = !inside(&g.card); }
                    }
                }
            }
            if round && rows > 0 {
                // the stick points at a choice
                let [x, y] = d.left;
                if x * x + y * y > 0.12 {
                    let to = (x.atan2(y).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * rows as f32).round() as usize % rows;
                    if to != t.at { t.at = to; t.buzz.0 = 0.13; }
                }
            }
            if d.left[1].abs() < 0.3 && d.left[0].abs() < 0.3 { t.calm = true; }
            let tilt = if t.calm { d.left[1] } else { 0.0 };
            // one step at once, then a steady run
            let y = if round { if d.buttons & (XINPUT_GAMEPAD_DPAD_LEFT.0 | XINPUT_GAMEPAD_DPAD_UP.0) != 0 { -1 } else if d.buttons & (XINPUT_GAMEPAD_DPAD_RIGHT.0 | XINPUT_GAMEPAD_DPAD_DOWN.0) != 0 { 1 } else { 0 } } else if d.buttons & XINPUT_GAMEPAD_DPAD_UP.0 != 0 || tilt > 0.3 { -1 } else if d.buttons & XINPUT_GAMEPAD_DPAD_DOWN.0 != 0 || tilt < -0.3 { 1 } else { 0 };
            let step = match t.held {
                _ if y == 0 => { t.held = None; false }
                Some((h, at, fast)) if h == y => { let w = if fast { 0.075 } else { 0.32 }; if (now - at).as_secs_f32() > w { t.held = Some((y, now, true)); true } else { false } }
                _ => { t.held = Some((y, now, false)); true }
            };
            if step && rows > 0 { t.at = (t.at as i32 + y).rem_euclid(rows as i32) as usize; t.buzz.0 = 0.13; if t.at < t.top || t.at > t.top + 8 { t.top = t.at.saturating_sub(4).min(rows.saturating_sub(9)); } }
            if rows > 9 { for (b, by) in [(XINPUT_GAMEPAD_LEFT_SHOULDER, -8), (XINPUT_GAMEPAD_RIGHT_SHOULDER, 8)] { if p.pressed(b) { t.at = (t.at as i32 + by).clamp(0, rows as i32 - 1) as usize; } } }
            let row = t.model.menu.as_ref().and_then(|m| m.rows.get(t.at)).cloned();
            if let Some(r) = row {
                let deeper = r.inside > 0 && p.pressed(XINPUT_GAMEPAD_DPAD_RIGHT);
                if (choose || deeper) && r.off.is_empty() {
                    t.chose.retain(|c| c.0 != t.title);
                    t.chose.push((t.title.clone(), r.label.clone()));
                    if t.chose.len() > 60 { t.chose.remove(0); }
                    t.buzz.0 = 0.35;
                    LAST.store(i, Relaxed);
                    if let Some(k) = r.id.strip_prefix('k') { enter(i, k, t.model.zone); }
                    if r.id == "leave" { LEAVE.store(true, Relaxed); }
                    go(format!("pick\t{}", r.id));
                }
            }
            if away || p.pressed(XINPUT_GAMEPAD_B) || !round && p.pressed(XINPUT_GAMEPAD_DPAD_LEFT) { go("back".into()); }
            t.down = [None; 2];
        } else {
            t.held = None;
            // on a speed button A presses that, not what lies behind it
            let bar = ui::bar(i, p.at, two, LENS.lock().unwrap()[1]).0;
            if let Some(n) = bar {
                (t.model.hover, t.model.aim) = (String::new(), None);
                if p.pressed(XINPUT_GAMEPAD_A) { go(format!("speed\t={n}")); t.buzz.0 = 0.3; }
            }
            if bar.is_none() && t.hover.is_none_or(|h| (now - h).as_secs_f32() > 0.08) { t.hover = Some(now); if idle { go(ray("hover")); } }
            // short and held presses of A and B
            for (k, (b, short, long)) in [(XINPUT_GAMEPAD_A, "open", "here"), (XINPUT_GAMEPAD_B, "cancel", "stop")].into_iter().enumerate() {
                if k == 0 && bar.is_some() { t.down[0] = None; continue }
                let say = |w: &str| if k == 0 { ray(w) } else { w.to_string() };
                let floor = k == 0 && t.model.hover.is_empty();
                if p.pressed(b) {
                    // on a thing the menu comes at once; only where holding means more is the release awaited
                    if k == 0 && !floor { go(say(short)); t.buzz.0 = 0.3; } else { t.down[k] = Some(now); }
                } else if let Some(s) = t.down[k] {
                    if d.buttons & b.0 == 0 { go(say(short)); t.down[k] = None; t.buzz.0 = 0.25; }
                    else if (now - s).as_secs_f32() > 0.4 { go(say(long)); t.down[k] = None; t.buzz.0 = 0.6; }
                }
            }
            if let Some(n) = dk { if let Some(s) = n.speed { go(format!("speed\t={s}")); } if n.stop { go("stop".into()); } }
            if p.pressed(XINPUT_GAMEPAD_X) { go("quick".into()); t.coming = Some(now); }
            if p.pressed(XINPUT_GAMEPAD_Y) { go("wheel".into()); t.coming = Some(now); }
            if p.pressed(XINPUT_GAMEPAD_LEFT_SHOULDER) { go("next\t-1".into()); }
            if p.pressed(XINPUT_GAMEPAD_RIGHT_SHOULDER) { go("next\t1".into()); }
            if p.pressed(XINPUT_GAMEPAD_LEFT_THUMB) { go("speed\tround".into()); }
            // floors are each player's own; the walls are one setting of the game, for both halves
            if p.pressed(XINPUT_GAMEPAD_DPAD_UP) { go("floor\t1".into()); t.buzz.0 = 0.2; }
            if p.pressed(XINPUT_GAMEPAD_DPAD_DOWN) { go("floor\t-1".into()); t.buzz.0 = 0.2; }
            if p.pressed(XINPUT_GAMEPAD_DPAD_LEFT) { crate::mouse::press("END", 0); t.buzz.0 = 0.2; }
            if p.pressed(XINPUT_GAMEPAD_DPAD_RIGHT) { crate::mouse::press("HOME", 0); t.buzz.0 = 0.2; }
        }
        if p.pressed(XINPUT_GAMEPAD_START) { go("speed\tpause".into()); }
        if t.orders.len() < 12 { t.orders.append(&mut new); }
    }
    // a short tick, felt rather than heard
    if let Some(d) = p.pad {
        if (t.buzz.0 - t.buzz.1).abs() > 0.02 {
            let v = XINPUT_VIBRATION { wLeftMotorSpeed: 0, wRightMotorSpeed: (t.buzz.0 * 65535.0) as u16 };
            if d.id == desk::DESK {} else if ps::is(d.id) { ps::feel(d.id, t.buzz.0, ui::COLOR[i]); } else { unsafe { XInputSetState(d.id, &v); } }
            t.buzz.1 = t.buzz.0;
        } else if t.buzz.0 > 0.0 { t.buzz.0 = if t.buzz.0 > 0.1 { t.buzz.0 - 0.06 } else { 0.0 }; }
    }
    if !t.orders.is_empty() && link::ask(i, &t.orders.join("\n")) { t.orders.clear(); }
    if open { t.coming = None; }
    open || t.coming.is_some_and(|c| (now - c).as_secs_f32() < 0.8)
}
/// Draws what belongs over the finished picture.
pub unsafe fn paint(chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain, cams: &[Option<[[f32; 4]; 4]>; 2]) {
    static BEGAN: Mutex<Option<Instant>> = Mutex::new(None);
    let time = BEGAN.lock().unwrap().get_or_insert_with(Instant::now).elapsed().as_secs_f32();
    let alone = ALONE.load(Relaxed);
    // (the controllers of both may be gone: one picture, one list)
    let two = TWO.load(Relaxed) && !alone;
    let owner = if GAME_UI.load(Relaxed) { OWNER.load(Relaxed) } else { 2 };
    let asking = ASKING.load(Relaxed);
    if owner > 1 && !ON.load(Relaxed) && !asking && !alone { return }
    let Ok(d) = chain.GetDesc() else { return };
    let (w, h) = (d.BufferDesc.Width, d.BufferDesc.Height);
    let (each, n) = if two { (w / 2, 2) } else { (w, 1) };
    let (halves, bob) = {
        let (a, mut t) = (ALL.lock().unwrap(), TALK.lock().unwrap());
        let wide = LENS.lock().unwrap()[1];
        let pause = t.iter().position(|t| t.model.menu.as_ref().is_some_and(|m| m.by.is_some())).filter(|_| owner > 1);
        let hot = std::array::from_fn(|i| if i < n as usize && owner > 1 && a.p[i].pad.is_some() && t[i].model.menu.is_none() { ui::bar(i, a.p[i].at, two, wide).0 } else { None });
        let halves: Vec<paint::Half> = (0..n).map(|i| {
            let who = if owner < 2 { owner } else { i };
            let mut m = t[who].model.clone();
            m.at = t[i].at;
            // the menu in the middle lies across both halves
            if let Some(q) = pause { (m.menu, m.at) = (t[q].model.menu.clone(), t[q].at); }
            (m.two, m.both, m.clock) = (two, two && t[0].model.note == t[1].model.note, t[0].model.clock);
            m.hot = hot;
            // a new player sees the buttons for a while
            if a.p[i].pad.is_none() || !a.p[i].known { t[i].since = None; } else if t[i].since.is_none() { t[i].since = Some(Instant::now()); }
            m.help = m.menu.is_none() && t[i].since.is_some_and(|s| s.elapsed().as_secs() < 20);
            if owner < 2 { m = ui::Model { keys: match CLOSE.lock().unwrap().0.as_str() { "F1" => 3, /* the script is silent: a place loads, or a Sim is being made */ "M" if !link::fresh() => 6, _ if !link::fresh() => 5, "M" => 4, "" => 2, _ => 1 }, modal: t[0].model.modal, ..Default::default() }; }
            // (the menu in the middle shows the buttons of the one who opened it, in both halves)
            let theirs = a.p[pause.unwrap_or(who)].pad;
            m.ps = theirs.is_some_and(|d| ps::is(d.id));
            m.desk = theirs.is_some_and(|d| d.id == desk::DESK);
            m.top = t[pause.unwrap_or(who)].top;
            let desk = a.p[i].pad.is_some_and(|d| d.id == desk::DESK);
            m.ask = a.ask.filter(|k| k.up).map(|k| (k.at, ps::is(k.id)));
            if m.ask.is_some() && a.p.iter().all(|p| p.pad.is_none()) { m = ui::Model { ask: m.ask, bare: true, ..Default::default() }; }
            else if alone { m = ui::Model { tale: m.tale, goals: m.goals, bare: true, ..Default::default() }; }
            m.call = if m.ask.is_some() || alone { 0 } else if i == 1 && a.p[1].pad.is_none() { 2 } else if i == 0 && a.waiting && !two { 1 } else { 0 };
            if t[i].shown.as_ref() != Some(&m) || t[i].size != (each, h) { ui::want(i, who, &m, each, h); t[i].shown = Some(m); t[i].size = (each, h); }
            paint::Half { x: (each * i as u32) as f32, w: each as f32, at: a.p[i].at, on: owner > 1 && pause.is_none_or(|q| desk && q == i) && a.p[i].pad.is_some() && t[i].model.menu.as_ref().is_none_or(|m| desk && !m.wheel) && hot[i as usize].is_none(), cam: cams[i] }
        }).collect();
        let s = link::who(1);
        (halves, (two && s.here).then(|| { let g = a.head; [g[0], g[1] + 0.30 + (time * 1.8).sin() * 0.025, g[2]] }))
    };
    if let Err(e) = paint::draw(chain, &halves, bob, time) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) { log(&format!("drawing over the picture: {e:?}")); }
    }
}
