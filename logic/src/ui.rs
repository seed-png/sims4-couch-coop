//! What each player sees over their half: pointer, menu, needs. A side thread draws the texts, the game's thread only
//! puts the finished pictures on the screen.
use std::sync::{atomic::{AtomicBool, Ordering::*}, Condvar, Mutex};
use windows::core::*;
use windows::Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Imaging::*};
use windows::Win32::System::Com::*;
use windows_numerics::Vector2;

#[derive(Clone, PartialEq, Default)]
pub struct Row { pub id: String, pub label: String, pub off: String, pub inside: u32, pub ring: Option<Ring>,
    /// a second, smaller line
    pub more: String,
    /// the number of the thing whose picture stands in front
    pub pic: u64 }
/// How far something is, in percent; the amount in words; what stands inside the ring
#[derive(Clone, PartialEq, Default)]
pub struct Ring { pub part: i32, pub count: String, pub mid: String }
/// One goal of the story mod: how far (percent; below 0 it is no goal but what Y offers), what stands in the ring, its text, and whether both players share it
#[derive(Clone, PartialEq, Default)]
pub struct Goal { pub part: i32, pub mid: String, pub text: String, pub shared: bool }
#[derive(Clone, PartialEq, Default)]
pub struct Menu { pub title: String, pub text: String, pub rows: Vec<Row>, pub wheel: bool,
    /// a card: the line under its title, what A does, and what B does when that isn't closing it
    pub sub: [String; 3],
    /// stands in the middle of the whole screen: whose it is
    pub by: Option<usize> }
#[derive(Clone, PartialEq, Default)]
pub struct Model { pub name: String, pub mood: String, pub needs: [i32; 6], pub doing: Vec<(String, String)>, pub clock: [i32; 5], pub hover: String, pub note: String, pub menu: Option<Menu>, pub at: usize, pub aim: Option<[f32; 3]>, pub jump: (i32, [f32; 2]), pub game: Option<usize>, pub zone: i32,
    /// letters in the family's name
    pub family: i32,
    /// a window of the game waits for an answer
    pub modal: bool, pub asked: bool,
    /// the game is in its build mode
    pub built: bool,
    /// what the buttons do in the game's own screen; nothing else is drawn then
    pub keys: u8,
    /// the screen is split: what both share stands once, in the middle
    pub two: bool,
    /// the speed button each player's pointer is on
    pub hot: [Option<usize>; 2],
    /// the note is for both players
    pub both: bool,
    /// shows what the buttons do
    pub help: bool,
    /// 1 = a second controller could join, 2 = this player's controller is gone
    pub call: u8,
    /// holds a PlayStation controller: other signs on the buttons
    pub ps: bool,
    /// this player has keyboard and mouse; the first row a list shows then (the mouse must not push it along)
    pub desk: bool, pub top: usize,
    /// asks who holds the only controller: the marked answer, and whether it is a PlayStation one; `bare`: nothing else is drawn but a story's goals
    pub ask: Option<(usize, bool)>, pub bare: bool,
    /// how much higher the floor lies that is looked at than the Sim's
    pub lift: f32,
    /// the story mod: its chapter, the line under it, and the goals; always in sight
    pub tale: [String; 2], pub goals: Vec<Goal> }
impl Model {
    pub fn read(s: &str) -> Model {
        let mut m = Model { needs: [-1; 6], ..Default::default() };
        for l in s.lines() {
            let w: Vec<&str> = l.split('\t').collect();
            let g = |i: usize| w.get(i).copied().unwrap_or("").to_string();
            match w[0] {
                "S" => { m.name = g(1); m.mood = g(2); for (o, v) in m.needs.iter_mut().zip(g(3).split(',')) { *o = v.parse().unwrap_or(-1); } }
                "C" => for (o, v) in m.clock.iter_mut().zip(&w[1..]) { *o = v.parse().unwrap_or(0); },
                "Q" => m.doing.push((g(1), g(2))),
                "H" => m.hover = g(1),
                "A" => { let f = |i: usize| g(i).parse().unwrap_or(0.0); m.aim = Some([f(1), f(2), f(3)]); }
                "J" => { let f = |i: usize| g(i).parse().unwrap_or(0.0); m.jump = (g(1).parse().unwrap_or(0), [f(2), f(3)]); }
                "G" => m.game = Some(g(1).parse().unwrap_or(2)),
                "Z" => (m.zone, m.family, m.modal, m.asked, m.built) = (g(1).parse().unwrap_or(0), g(2).parse().unwrap_or(0), g(3) != "0", g(3) == "2", g(4) == "1"),
                "U" => if let Some(x) = &mut m.menu { x.sub = [g(1), g(2), g(3)]; },
                "O" => if let Some(r) = m.menu.as_mut().and_then(|x| x.rows.last_mut()) { r.ring = Some(Ring { part: g(1).parse().unwrap_or(0), count: g(2), mid: g(3) }); },
                "P" => if let Some(x) = &mut m.menu { x.by = Some(g(1).parse().unwrap_or(0).min(1)); },
                "F" => m.lift = g(1).parse().unwrap_or(0.0),
                "E" => if let Some(r) = m.menu.as_mut().and_then(|x| x.rows.last_mut()) { r.pic = g(1).parse().unwrap_or(0); },
                "W" => if let Some(x) = &mut m.menu { x.wheel = true; },
                "N" => m.note = g(1),
                "L" => m.tale = [g(1), g(2)],
                "K" => m.goals.push(Goal { part: g(1).parse().unwrap_or(0), mid: g(2), text: g(3), shared: g(4) == "1" }),
                "M" => m.menu = Some(Menu { title: g(1), ..Default::default() }),
                "T" => if let Some(x) = &mut m.menu { x.text = g(1); },
                "I" => if let Some(x) = &mut m.menu { x.rows.push(Row { id: g(1), label: g(2), off: g(3), inside: g(4).parse().unwrap_or(0), ring: None, more: String::new(), pic: 0 }); },
                "D" => if let Some(r) = m.menu.as_mut().and_then(|x| x.rows.last_mut()) { r.more = g(1); },
                _ => {}
            }
        }
        m
    }
}
/// A finished picture: size and premultiplied BGRA.
#[derive(Default)]
pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8>, pub n: u32, pub used: f32 }
struct Work { want: [Option<(usize, Model, u32, u32)>; 2] }
static WORK: Mutex<Work> = Mutex::new(Work { want: [None, None] });
static WAKE: Condvar = Condvar::new();
/// 0/1 = the players' panels, 2/3 = the little name at their pointer
pub static DONE: [Mutex<Pixels>; 4] = [const { Mutex::new(Pixels { w: 0, h: 0, data: Vec::new(), n: 0, used: 0.0 }) }; 4];
static END: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
pub const TAG: [f32; 2] = [420.0, 44.0];

/// The four speed buttons stand across the line between the halves: how wide one is, and how high they begin and end.
const STEP: f32 = 42.0;
pub const BAR: [f32; 2] = [12.0, 46.0];
/// Where the middle of the top is for one half that is `w` wide.
fn middle(who: usize, two: bool, w: f32) -> f32 { if !two { w / 2.0 } else if who == 0 { w } else { 0.0 } }
/// The speed button under a pointer, how far the pointer may go past the edge of its half to reach them all, and whether it
/// is close to them; `wide` = the whole screen's width by its height.
pub fn bar(who: usize, at: [f32; 2], two: bool, wide: f32) -> (Option<usize>, f32, bool) {
    let w = 1080.0 * wide * if two { 0.5 } else { 1.0 };
    let (x, y) = (at[0] * w - middle(who, two, w) + STEP * 2.0, at[1] * 1080.0);
    let on = (0.0..STEP * 4.0).contains(&x) && y < BAR[1] + 4.0;
    (on.then_some((x / STEP) as usize), if two { STEP * 1.8 / w } else { 0.0 }, y < 76.0 && (x - STEP * 2.0).abs() < 150.0)
}
pub fn want(p: usize, who: usize, m: &Model, w: u32, h: u32) {
    if !STARTED.swap(true, SeqCst) { std::thread::spawn(|| if let Err(e) = unsafe { work() } { crate::log(&format!("drawing texts: {e:?}")) }); }
    if let Ok(mut g) = WORK.lock() { g.want[p] = Some((who, m.clone(), w, h)); }
    WAKE.notify_one();
}
pub fn stop() { END.store(true, SeqCst); WAKE.notify_all(); }

struct Pen { d: ID2D1RenderTarget, w: IDWriteFactory, i: IWICImagingFactory, k: f32, ps: bool, desk: bool }
/// Where the rows of a list lie in each half (0..1), for the mouse.
#[derive(Default)]
pub struct Hit { pub title: String, pub n: usize, pub card: [f32; 4], pub rows: Vec<(usize, [f32; 4])> }
pub static HIT: Mutex<[Hit; 2]> = Mutex::new([const { Hit { title: String::new(), n: 0, card: [0.0; 4], rows: vec![] } }; 2]);
const fn c(r: u32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r: (r >> 16 & 255) as f32 / 255.0, g: (r >> 8 & 255) as f32 / 255.0, b: (r & 255) as f32 / 255.0, a } }
const PANEL: D2D1_COLOR_F = c(0x10161c, 0.80);
const WHITE: D2D1_COLOR_F = c(0xf4f7f8, 1.0);
const SOFT: D2D1_COLOR_F = c(0xa9b7bf, 1.0);
pub const COLOR: [u32; 2] = [0x58d68d, 0x4fb8ff];
impl Pen {
    unsafe fn brush(&self, x: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> { self.d.CreateSolidColorBrush(&x, None) }
    unsafe fn block(&self, x: f32, y: f32, w: f32, h: f32, r: f32, col: D2D1_COLOR_F) -> Result<()> {
        let k = self.k;
        self.d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x * k, top: y * k, right: (x + w) * k, bottom: (y + h) * k }, radiusX: r * k, radiusY: r * k }, &self.brush(col)?);
        Ok(())
    }
    unsafe fn layout(&self, s: &str, size: f32, bold: bool, w: f32, lines: f32) -> Result<IDWriteTextLayout> {
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let f = self.w.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * self.k, w!("en-us"))?;
        if lines <= 1.0 { f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?; }
        let t: Vec<u16> = s.encode_utf16().collect();
        let l = self.w.CreateTextLayout(&t, &f, w * self.k, size * 1.4 * lines * self.k)?;
        l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &self.w.CreateEllipsisTrimmingSign(&f)?)?;
        Ok(l)
    }
    unsafe fn text(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool, col: D2D1_COLOR_F) -> Result<f32> {
        let l = self.layout(s, size, bold, w, 1.0)?;
        self.d.DrawTextLayout(Vector2 { X: x * self.k, Y: y * self.k }, &l, &self.brush(col)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        self.width(&l)
    }
    unsafe fn width(&self, l: &IDWriteTextLayout) -> Result<f32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m)?;
        Ok(m.widthIncludingTrailingWhitespace.min(m.layoutWidth) / self.k)
    }
    /// buttons with what they do, in a row; returns how wide it is (`draw` = false only measures)
    unsafe fn hints(&self, v: &[(&str, &str)], x: f32, y: f32, draw: bool) -> Result<f32> {
        let mut at = x;
        for (b, t) in v {
            if b.len() == 1 && *b != "=" {
                if draw { self.button(b, at, y, match *b { "A" => 0x7bd88f, "B" => 0xf0776c, "X" => 0x6fb4ff, _ => 0xf5cf5b })?; }
                at += 28.0;
            } else {
                let b = if self.desk { match *b { "LB RB" => "Space", "LT RT" => "Wheel", "View" => "Tab", "=" => "P", b => b } } else { *b };
                let b = match (b, self.ps) { ("LB RB", true) => "L1 R1", ("LT RT", true) => "L2 R2", ("View", true) => "Create", ("=", _) => "\u{E700}", (b, _) => b };
                let menu = b == "\u{E700}";
                let l = if menu { 12.0 } else { self.width(&self.layout(b, 12.5, true, 90.0, 1.0)?)? };
                if draw {
                    self.block(at, y, l + 14.0, 22.0, 7.0, c(0xf4f7f8, 0.92))?;
                    if menu { self.sign(b, at + 13.0, y + 11.0, 12.0, c(0x10161c, 1.0))?; } else { self.text(b, at + 7.0, y + 2.0, l + 4.0, 12.5, true, c(0x10161c, 1.0))?; }
                }
                at += l + 20.0;
            }
            let l = self.width(&self.layout(t, 15.0, false, 260.0, 1.0)?)?;
            if draw { self.text(t, at, y + 0.5, l + 4.0, 15.0, false, WHITE)?; }
            at += l + 20.0;
        }
        Ok(at - x - 20.0)
    }
    /// a sign from the symbol font, its middle at x, y
    unsafe fn sign(&self, s: &str, x: f32, y: f32, size: f32, col: D2D1_COLOR_F) -> Result<()> {
        // two of Windows' own fonts: pictures, and the plain signs of its buttons
        let plain = s.chars().next().is_some_and(|c| ('\u{E000}'..'\u{F8FF}').contains(&c));
        let f = self.w.CreateTextFormat(if plain { w!("Segoe MDL2 Assets") } else { w!("Segoe UI Emoji") }, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * self.k, w!("en-us"))?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let t: Vec<u16> = s.encode_utf16().collect();
        let l = self.w.CreateTextLayout(&t, &f, size * 3.0 * self.k, size * 3.0 * self.k)?;
        self.d.DrawTextLayout(Vector2 { X: (x - size * 1.5) * self.k, Y: (y - size * 1.5) * self.k }, &l, &self.brush(col)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
        Ok(())
    }
    /// the game's own picture of a thing; false if there is none
    unsafe fn thing(&self, id: u64, x: f32, y: f32, size: f32) -> bool {
        crate::thumb::with(&self.i, id, |(w, h, d)| {
            let f = D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let Ok(b) = self.d.CreateBitmap(D2D_SIZE_U { width: *w, height: *h }, Some(d.as_ptr() as _), w * 4, &D2D1_BITMAP_PROPERTIES { pixelFormat: f, dpiX: 96.0, dpiY: 96.0 }) else { return false };
            let k = self.k;
            self.d.DrawBitmap(&b, Some(&D2D_RECT_F { left: x * k, top: y * k, right: (x + size) * k, bottom: (y + size) * k }), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            true
        }).unwrap_or(false)
    }
    /// a round plate with an amount (0..1) running around it, from the top to the right
    unsafe fn ring(&self, x: f32, y: f32, size: f32, amount: f32, col: u32) -> Result<()> {
        let (k, r, thick) = (self.k, size / 2.0, size * 0.095);
        let (cx, cy, rr) = ((x + r) * k, (y + r) * k, (r - thick) * k);
        let at = |a: f32| Vector2 { X: cx + a.sin() * rr, Y: cy - a.cos() * rr };
        self.block(x, y, size, size, r, PANEL)?;
        let all = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: rr, radiusY: rr };
        self.d.DrawEllipse(&all, &self.brush(c(0xffffff, 0.16))?, thick * k, None);
        if amount >= 0.995 { self.d.DrawEllipse(&all, &self.brush(c(col, 1.0))?, thick * k, None); return Ok(()) }
        let a = amount.max(0.02) * std::f32::consts::TAU;
        let made = self.d.GetFactory()?;
        let g = made.CreatePathGeometry()?;
        let o = g.Open()?;
        o.BeginFigure(at(0.0), D2D1_FIGURE_BEGIN_HOLLOW);
        o.AddArc(&D2D1_ARC_SEGMENT { point: at(a), size: D2D_SIZE_F { width: rr, height: rr }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if amount > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
        o.EndFigure(D2D1_FIGURE_END_OPEN);
        o.Close()?;
        let round = made.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None)?;
        self.d.DrawGeometry(&g, &self.brush(c(col, 1.0))?, thick * k, &round);
        Ok(())
    }
    /// a round button with its letter
    unsafe fn button(&self, b: &str, x: f32, y: f32, col: u32) -> Result<()> {
        let (k, r) = (self.k, 11.0);
        if self.desk {
            if let "X" | "Y" = b {
                let t = if b == "X" { "Q" } else { "E" };
                self.block(x, y, r * 2.0, r * 2.0, 6.0, c(0xf4f7f8, 0.95))?;
                let w = self.width(&self.layout(t, 13.0, true, 40.0, 1.0)?)?;
                return self.text(t, x + r - w / 2.0, y + 2.0, 40.0, 13.0, true, c(0x10161c, 1.0)).map(|_| ());
            }
            // a mouse with the button that is meant
            self.block(x + 3.0, y, 16.0, 22.0, 8.0, c(0xf4f7f8, 0.95))?;
            self.block(if b == "A" { x + 5.0 } else { x + 11.5 }, y + 2.0, 5.5, 8.0, 2.5, c(col, 1.0))?;
            return self.block(x + 10.5, y + 2.0, 1.0, 8.0, 0.0, c(0x10161c, 0.5))
        }
        if self.ps {
            // the four shapes, in their usual places: A is the cross, B the circle, X the square, Y the triangle
            self.block(x, y, r * 2.0, r * 2.0, r, c(0x2a3138, 1.0))?;
            let (cx, cy, e, thick) = ((x + r) * k, (y + r) * k, 5.2 * k, 2.1 * k);
            let line = |a: [f32; 2], b: [f32; 2], br: &ID2D1SolidColorBrush| self.d.DrawLine(Vector2 { X: cx + a[0] * e, Y: cy + a[1] * e }, Vector2 { X: cx + b[0] * e, Y: cy + b[1] * e }, br, thick, None);
            let br = self.brush(c(match b { "A" => 0x8fb8f5, "B" => 0xf58a86, "X" => 0xe39ad0, _ => 0x6fd8b4 }, 1.0))?;
            match b {
                "A" => { line([-0.8, -0.8], [0.8, 0.8], &br); line([-0.8, 0.8], [0.8, -0.8], &br); }
                "B" => self.d.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: e, radiusY: e }, &br, thick, None),
                "X" => self.d.DrawRectangle(&D2D_RECT_F { left: cx - e * 0.85, top: cy - e * 0.85, right: cx + e * 0.85, bottom: cy + e * 0.85 }, &br, thick, None),
                _ => for (p, q) in [([0.0, -1.0], [1.0, 0.75]), ([1.0, 0.75], [-1.0, 0.75]), ([-1.0, 0.75], [0.0, -1.0])] { line(p, q, &br); },
            }
            return Ok(())
        }
        self.d.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: (x + r) * k, Y: (y + r) * k }, radiusX: r * k, radiusY: r * k }, &self.brush(c(col, 1.0))?);
        let w = self.width(&self.layout(b, 13.0, true, 40.0, 1.0)?)?;
        self.text(b, x + r - w / 2.0, y + 2.0, 40.0, 13.0, true, c(0x10161c, 1.0))?;
        Ok(())
    }
}
/// Hunger, energy, bladder, hygiene, fun, social: signs from Windows' own symbol font, drawn in one colour.
const NEEDS: [&str; 6] = ["\u{1F374}", "\u{26A1}", "\u{1F6BD}", "\u{1F6BF}", "\u{1F3AE}", "\u{1F4AC}"];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
unsafe fn panels(p: &Pen, who: usize, m: &Model, w: f32, h: f32) -> Result<()> {
    if !m.bare { play(p, who, m, w, h)?; } else { goals(p, who, m, w)?; }
    if let Some((at, ps)) = m.ask { ask(&Pen { d: p.d.clone(), w: p.w.clone(), i: p.i.clone(), k: p.k, ps, desk: false }, at, w, h)?; }
    Ok(())
}
/// Who holds the only controller?
unsafe fn ask(p: &Pen, at: usize, w: f32, h: f32) -> Result<()> {
    let (mw, rh) = (470.0, 76.0);
    let mh = 74.0 + 2.0 * rh + 58.0;
    let (x, y) = ((w - mw) / 2.0, (h - mh) / 2.0);
    p.block(-2.0, -2.0, w + 4.0, h + 4.0, 0.0, c(0x05080a, 0.45))?;
    p.block(x, y, mw, mh, 24.0, c(0x10161c, 0.95))?;
    let title = "Who has this controller?";
    let l = p.width(&p.layout(title, 24.0, true, mw, 1.0)?)?;
    p.text(title, (w - l) / 2.0, y + 18.0, l + 6.0, 24.0, true, WHITE)?;
    for (i, (name, more)) in [("Player 1", "Playing with this controller"), ("Player 2", "Player 1 uses keyboard and mouse")].into_iter().enumerate() {
        let (yy, on) = (y + 68.0 + i as f32 * rh, i == at);
        if on { p.block(x + 14.0, yy, mw - 28.0, rh - 4.0, 14.0, c(COLOR[i], 1.0))?; }
        let ink = if on { c(0x0c1216, 1.0) } else { WHITE };
        p.sign(NEEDS[4], x + 50.0, yy + rh / 2.0 - 2.0, 24.0, ink)?;
        p.text(name, x + 86.0, yy + 9.0, mw - 110.0, 21.0, true, ink)?;
        p.text(more, x + 86.0, yy + 38.0, mw - 110.0, 17.0, false, if on { ink } else { SOFT })?;
    }
    let v = [("A", "Choose"), ("B", "Close")];
    let l = p.hints(&v, 0.0, 0.0, false)?;
    p.hints(&v, (w - l) / 2.0, y + mh - 42.0, true)?;
    Ok(())
}
unsafe fn play(p: &Pen, who: usize, m: &Model, w: f32, h: f32) -> Result<()> {
    let own = c(COLOR[who], 1.0);
    if m.keys == 6 { return Ok(()) }
    if m.keys > 0 {
        // the game's own screen: only whose it is and the way back
        let v: &[(&str, &str)] = match m.keys { 5 => &[("A", "Choose"), ("B", "Back")], 1 | 2 | 4 if m.modal => &[("A", "Choose"), ("B", "Back"), ("View", "Back to your view")], 1 | 4 => &[("A", "Choose"), ("B", "Back to your view")], 3 => &[("A", "Choose, place"), ("B", "Let go"), ("LB RB", "Turn"), ("LT RT", "Zoom"), ("D-pad", "Turn view, floor"), ("View", "Back to your view")], _ => &[("A", "Choose"), ("B", "Close"), ("LT RT", "Zoom"), ("View", "Back to your view")] };
        // (keyboard and mouse need no explaining there, only the way back)
        let own_keys: &[(&str, &str)] = match m.keys { 5 => return Ok(()), 4 => &[("Esc", "Back to your view")], 1 if !m.modal => &[("Esc", "Back to your view")], _ => &[("Tab", "Back to your view")] };
        let v = if m.desk { own_keys } else { v };
        let name = format!("Player {}", who + 1);
        let l = 100.0 + p.hints(v, 0.0, 0.0, false)?;
        // building has its tools at the top; living has its clock at the bottom and talks in the middle of the top
        let (bx, y) = (if m.keys == 3 || m.keys == 4 { (w - l) / 2.0 } else { w * 0.27 - l / 2.0 }, match m.keys { 3 => 52.0, 4 => h - 58.0, _ => 16.0 });
        p.block(bx - 24.0, y, l + 46.0, 38.0, 19.0, c(0x10161c, 0.90))?;
        p.block(bx - 10.0, y + 11.0, 4.0, 16.0, 2.0, own)?;
        p.text(&name, bx + 2.0, y + 7.0, 100.0, 16.0, true, WHITE)?;
        p.hints(v, bx + 100.0, y + 8.0, true)?;
        return Ok(())
    }
    // --- the Sim: one ring for each need, the amount runs around its sign
    let known = m.needs.iter().any(|v| *v >= 0);
    let (x, size, gap) = (22.0, 44.0, 6.0);
    let ry = h - 20.0 - size;
    for (i, v) in m.needs.iter().enumerate() {
        if *v < 0 { continue }
        let f = *v as f32 / 100.0;
        let col = if f > 0.5 { 0x63d471 } else if f > 0.25 { 0xf2c14e } else { 0xf0635a };
        p.ring(x + i as f32 * (size + gap), ry, size, f, col)?;
        p.sign(NEEDS[i], x + i as f32 * (size + gap) + size / 2.0, ry + size / 2.0, 18.0, if f > 0.25 { WHITE } else { c(0xff9a92, 1.0) })?;
    }
    let y = if known { ry - 42.0 } else { h - 54.0 };
    let nw = p.width(&p.layout(&m.name, 17.0, true, 200.0, 1.0)?)?;
    let mw = if m.mood.is_empty() { 0.0 } else { p.width(&p.layout(&m.mood, 14.0, false, 160.0, 1.0)?)? + 10.0 };
    p.block(x, y, nw + mw + 40.0, 32.0, 16.0, PANEL)?;
    p.block(x + 13.0, y + 9.0, 4.0, 14.0, 2.0, own)?;
    p.text(&m.name, x + 25.0, y + 3.5, 204.0, 17.0, true, WHITE)?;
    p.text(&m.mood, x + 35.0 + nw, y + 6.0, 164.0, 14.0, false, SOFT)?;
    // --- what the Sim does now; what waits behind it as small signs
    if let Some((d, kind)) = m.doing.first() {
        let yy = y - 38.0;
        let l = p.width(&p.layout(d, 15.0, true, 270.0, 1.0)?)?;
        p.block(x, yy, l + 54.0, 32.0, 16.0, PANEL)?;
        p.sign(deed(kind), x + 20.0, yy + 16.0, 14.0, own)?;
        p.text(d, x + 38.0, yy + 4.5, l + 6.0, 15.0, true, WHITE)?;
        let (rest, mut at) = (&m.doing[1..], x + l + 60.0);
        for (_, k) in rest.iter().take(4) {
            p.block(at, yy + 1.0, 30.0, 30.0, 15.0, PANEL)?;
            p.sign(deed(k), at + 15.0, yy + 16.0, 13.0, WHITE)?;
            at += 34.0;
        }
        if rest.len() > 4 { p.text(&format!("+{}", rest.len() - 4), at + 2.0, yy + 6.0, 40.0, 14.0, true, WHITE)?; }
    }
    if m.help {
        let v = [("A", "Do, walk"), ("B", "Cancel"), ("X", "Needs"), ("Y", "Menu"), ("LB RB", "Change Sim"), if m.desk { ("W A S D", "Move view") } else { ("D-pad", "Floor, walls") }];
        let l = p.hints(&v, 0.0, 0.0, false)?;
        // right of the needs where there is room, above them where not
        let hx = w - 22.0 - l - 16.0;
        let hy = if hx > 350.0 { h - 53.0 } else { h - 190.0 };
        p.block(hx - 16.0, hy - 8.0, l + 32.0, 38.0, 19.0, PANEL)?;
        p.hints(&v, hx, hy, true)?;
    }
    // the line between the halves
    if m.two { p.block(if who == 0 { w - 1.5 } else { -1.5 }, if m.tale[0].is_empty() { 46.0 } else { 104.0 }, 3.0, h, 0.0, c(0x0b0f13, 1.0))?; }
    let taken = goals(p, who, m, w)?;
    // --- time and money
    let [hh, mm, day, speed, money] = m.clock;
    let t = format!("{} {}:{:02} {}", DAYS[day.rem_euclid(7) as usize], (hh + 11) % 12 + 1, mm, if hh < 12 { "AM" } else { "PM" });
    let cash: String = { let d = money.to_string(); let n = d.len(); d.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect() };
    let cash = format!("\u{a7}{cash}");
    let (tl, cl) = (p.width(&p.layout(&t, 15.0, false, 360.0, 1.0)?)?, p.width(&p.layout(&cash, 15.0, false, 360.0, 1.0)?)?);
    // both ends equally wide, so the buttons stay in the middle; no narrower than any time of day, so nothing jumps
    let side = tl.max(cl).max(94.0) + 26.0;
    // once for both, across the line between the halves: each half draws its side of it
    let middle = middle(who, m.two, w);
    let from = middle - STEP * 2.0;
    p.block(from - 45.0 - side, BAR[0], STEP * 4.0 + 90.0 + side * 2.0, BAR[1] - BAR[0], 17.0, PANEL)?;
    p.text(&t, from - 45.0 - side / 2.0 - tl / 2.0 + 2.0, (BAR[0] + BAR[1]) / 2.0 - 10.5, tl + 6.0, 15.0, false, WHITE)?;
    p.text(&cash, from + STEP * 4.0 + 45.0 + side / 2.0 - cl / 2.0 - 2.0, (BAR[0] + BAR[1]) / 2.0 - 10.5, cl + 6.0, 15.0, false, WHITE)?;
    // the two buttons for it, always in sight: pause at its end, the next speed at the other
    let y = (BAR[0] + BAR[1]) / 2.0;
    for x in [from - 36.0, from + STEP * 4.0 + 6.0] { p.block(x, y - 11.0, 30.0, 22.0, 7.0, c(0x46525b, 1.0))?; }
    if m.desk { let l = p.width(&p.layout("P", 12.5, true, 40.0, 1.0)?)?; p.text("P", from - 21.0 - l / 2.0, y - 9.0, 40.0, 12.5, true, WHITE)?; } else { p.sign("\u{E700}", from - 21.0, y, 12.0, WHITE)?; }
    let key = if m.desk { "1-3" } else if m.ps { "L3" } else { "LS" };
    let kw = p.width(&p.layout(key, 12.5, true, 40.0, 1.0)?)?;
    p.text(key, from + STEP * 4.0 + 21.0 - kw / 2.0, y - 9.0, 40.0, 12.5, true, WHITE)?;
    for i in 0..4 {
        let (cx, cy, now) = (from + STEP * (i as f32 + 0.5), (BAR[0] + BAR[1]) / 2.0, speed == i as i32);
        if now { p.block(cx - 19.0, cy - 14.0, 38.0, 28.0, 14.0, c(0xf4f7f8, 0.95))?; }
        // the pointer of a player draws a line around the button in that player's colour
        for (j, x) in m.hot.iter().enumerate() {
            if *x != Some(i) { continue }
            let (o, k) = (if j == 1 && m.hot[0] == *x { 3.0 } else { 0.0 }, p.k); // both on one button: one line inside the other
            let r = D2D_RECT_F { left: (cx - 19.0 + o) * k, top: (cy - 14.0 + o) * k, right: (cx + 19.0 - o) * k, bottom: (cy + 14.0 - o) * k };
            p.d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: (14.0 - o) * k, radiusY: (14.0 - o) * k }, &p.brush(c(COLOR[j], 1.0))?, 3.0 * k, None);
        }
        let ink = if now { c(0x10161c, 1.0) } else { WHITE };
        if i == 0 { for x in [-5.0, 1.5] { p.block(cx + x, cy - 5.5, 3.5, 11.0, 1.0, ink)?; } }
        else { for k in 0..i { p.sign("\u{F5B0}", cx + (k as f32 - (i as f32 - 1.0) / 2.0) * 8.0, cy, 11.0, ink)?; } }
    }
    if !m.note.is_empty() {
        let t = p.layout(&m.note, 16.0, false, 520.0, 3.0)?;
        let mut tm = DWRITE_TEXT_METRICS::default();
        t.GetMetrics(&mut tm)?;
        let (l, tall) = (tm.width / p.k, (tm.height / p.k).min(66.0));
        let mut left = if m.both { middle } else { w / 2.0 } - l / 2.0;
        // beside the goals, and below the one both share
        if m.two && !m.both && taken > 0.0 { left = if who == 0 { left.max(taken + 58.0) } else { left.min(w - taken - 58.0 - l) }; }
        let top = if m.two && !m.tale[0].is_empty() { 112.0 } else { 54.0 };
        p.block(left - 20.0, top, l + 40.0, tall + 18.0, 18.0, PANEL)?;
        p.d.DrawTextLayout(Vector2 { X: left * p.k, Y: (top + 9.0) * p.k }, &t, &p.brush(WHITE)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    }
    if m.call > 0 {
        let t = if m.call == 1 { "Player 2: press       to join" } else { "Controller lost. Press       to carry on" };
        let l = p.width(&p.layout(t, 18.0, true, 500.0, 1.0)?)?;
        let (bx, by) = ((w - l) / 2.0, if m.two && taken > 0.0 { 212.0 } else { 152.0 });
        p.block(bx - 20.0, by - 9.0, l + 40.0, 44.0, 22.0, PANEL)?;
        p.text(t, bx, by, l + 6.0, 18.0, true, WHITE)?;
        // the pause button: three lines
        let at = p.width(&p.layout(if m.call == 1 { "Player 2: press " } else { "Controller lost. Press " }, 18.0, true, 500.0, 1.0)?)?;
        p.block(bx + at, by + 1.0, 24.0, 24.0, 12.0, c(0xf4f7f8, 1.0))?;
        for i in 0..3 { p.block(bx + at + 7.0, by + 7.5 + i as f32 * 4.5, 10.0, 2.0, 1.0, c(0x10161c, 1.0))?; }
    }
    if let Some(u) = m.menu.as_ref().filter(|u| u.by.is_some()) { pause(p, who, middle, u, m, w, h)?; }
    // --- the menu
    if let Some(u) = m.menu.as_ref().filter(|u| u.wheel) { wheel(p, own, u, m, w, h)?; }
    if let Some(u) = m.menu.as_ref().filter(|u| !u.wheel && u.by.is_none()) {
        const SHOW: usize = 9;
        let card = !u.sub[1].is_empty();
        let ask = !u.text.is_empty();
        let rh = if card { 48.0 } else { 40.0 };
        let left = if card { 66.0 } else { 24.0 };
        let wide = |s: &str, size: f32, bold: bool| -> Result<f32> { p.width(&p.layout(s, size, bold, 430.0, 1.0)?) };
        let n = u.rows.len().min(SHOW);
        let from = if m.desk { m.top } else { m.at.saturating_sub(SHOW / 2) }.min(u.rows.len().saturating_sub(SHOW));
        // only as wide as what it says; all rows count, so it does not jump while scrolling
        let word = if card { u.sub[1].as_str() } else { "Choose" };
        let no = if card && u.sub[2].is_empty() { "Close" } else { "Back" };
        let (lw, ln) = (wide(word, 14.0, false)?, wide(no, 14.0, false)?);
        let mut need = wide(&u.title, 19.0, true)?.max(28.0 + lw + if ask { 0.0 } else { 18.0 + 28.0 + ln }) + 44.0;
        // rows only to read have nothing to choose
        let act = !card || u.rows.get(m.at).is_some_and(|r| !r.id.starts_with('x'));
        for r in &u.rows { need = need.max(left + wide(&r.more, 13.0, false)? + 26.0).max(left + wide(&r.label, 16.0, true)? + if r.inside > 0 { 50.0 } else { 26.0 }); }
        let mw = if ask { 430.0 } else { need.clamp(190.0, 400.0) };
        let tl = p.layout(&u.text, 16.0, false, mw - 44.0, 12.0)?;
        let mut tm = DWRITE_TEXT_METRICS::default();
        tl.GetMetrics(&mut tm)?;
        let th = if card && !u.sub[0].is_empty() { 20.0 } else if !ask { 0.0 } else { tm.height / p.k + 16.0 };
        let mh = 50.0 + th + n as f32 * rh + 42.0;
        let (x, y) = if ask { ((w - mw) / 2.0, (h - mh) / 2.0) } else { (w - 22.0 - mw, (h - mh) / 2.0) };
        p.block(x, y, mw, mh, 18.0, c(0x10161c, 0.86))?;
        p.text(&u.title, x + 22.0, y + 13.0, mw - 40.0, 19.0, true, WHITE)?;
        if card { if th > 0.0 { p.text(&u.sub[0], x + 22.0, y + 40.0, mw - 40.0, 14.0, false, SOFT)?; } }
        else if ask { p.d.DrawTextLayout(Vector2 { X: (x + 22.0) * p.k, Y: (y + 48.0) * p.k }, &tl, &p.brush(c(0xd5dde1, 1.0))?, D2D1_DRAW_TEXT_OPTIONS_CLIP); }
        if let (Ok(mut g), true) = (HIT.lock(), who < 2) { g[who] = Hit { title: u.title.clone(), n: u.rows.len(), card: [x / w, y / h, (x + mw) / w, (y + mh) / h], rows: (from..from + n).map(|i| { let yy = y + 46.0 + th + (i - from) as f32 * rh; (i, [x / w, yy / h, (x + mw) / w, (yy + rh) / h]) }).collect() }; }
        for (i, r) in u.rows.iter().enumerate().skip(from).take(n) {
            let yy = y + 46.0 + th + (i - from) as f32 * rh;
            let on = i == m.at;
            if on {
                p.block(x + 8.0, yy, mw - 16.0, rh - 2.0, 10.0, c(0xffffff, 0.13))?;
                p.block(x + 8.0, yy + 10.0, 4.0, rh - 22.0, 2.0, own)?;
            }
            let col = if !r.off.is_empty() { c(0x7d8a92, 1.0) } else { WHITE };
            if let Some(g) = &r.ring {
                p.ring(x + 18.0, yy + 5.0, 36.0, g.part.abs() as f32 / 100.0, if g.part < 0 { 0xf0776c } else { 0x63d471 })?;
                if g.mid.starts_with('\u{e73e}') { p.sign(&g.mid, x + 36.0, yy + 23.0, 15.0, c(0x63d471, 1.0))?; }
                else if !g.mid.is_empty() {
                    let size = match g.mid.chars().count() { 1 | 2 => 15.0, 3 => 12.0, _ => 10.0 };
                    let l = wide(&g.mid, size, true)?;
                    p.text(&g.mid, x + 36.0 - l / 2.0, yy + 23.0 - size * 0.68, l + 4.0, size, true, WHITE)?;
                }
            } else if card && (r.pic == 0 || !p.thing(r.pic, x + 15.0, yy + 2.0, 42.0)) { p.sign(icon(&r.id), x + 36.0, yy + 23.0, 20.0, WHITE)?; }
            let t = p.layout(&r.label, 16.0, on, mw - left - if r.inside > 0 { 44.0 } else { 18.0 }, if card && r.more.is_empty() { 2.0 } else { 1.0 })?;
            let mut z = DWRITE_TEXT_METRICS::default();
            t.GetMetrics(&mut z)?;
            p.d.DrawTextLayout(Vector2 { X: (x + left) * p.k, Y: (yy + rh / 2.0 - if r.more.is_empty() { 1.0 } else { 9.0 }) * p.k - z.height / 2.0 }, &t, &p.brush(col)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            if !r.more.is_empty() { p.text(&r.more, x + left, yy + 25.0, mw - left - 14.0, 13.0, false, SOFT)?; }
            if r.inside > 0 { p.text("\u{203a}", x + mw - 32.0, yy + 3.0, 20.0, 22.0, true, SOFT)?; }
        }
        if u.rows.len() > n {
            let (ty, tall) = (y + 50.0 + th, n as f32 * rh - 8.0);
            p.block(x + mw - 6.0, ty, 3.0, tall, 1.5, c(0xffffff, 0.12))?;
            p.block(x + mw - 6.0, ty + tall * from as f32 / u.rows.len() as f32, 3.0, tall * n as f32 / u.rows.len() as f32, 1.5, c(0xffffff, 0.5))?;
        }
        let yy = y + mh - 34.0;
        let why = u.rows.get(m.at).map_or("", |r| r.off.as_str());
        if why.is_empty() {
            if act {
                p.button("A", x + 22.0, yy, 0x7bd88f)?;
                p.text(word, x + 50.0, yy + 0.5, lw + 6.0, 14.0, false, SOFT)?;
            }
            let bx = if act { x + 50.0 + lw + 18.0 } else { x + 22.0 };
            if !ask { p.button("B", bx, yy, 0xf0776c)?; p.text(no, bx + 28.0, yy + 0.5, ln + 6.0, 14.0, false, SOFT)?; }
        } else { p.text(why, x + 22.0, yy, mw - 40.0, 14.0, false, c(0xf2c14e, 1.0))?; }
    }
    Ok(())
}
/// The goals of the story, always in sight in the outer corner of each half; what both share stands once, under the clock.
/// Returns how wide the corner's part is.
unsafe fn goals(p: &Pen, who: usize, m: &Model, w: f32) -> Result<f32> {
    const RING: f32 = 32.0;
    let [title, sub] = &m.tale;
    if title.is_empty() { return Ok(0.0) }
    let wide = |s: &str, size: f32, bold: bool| -> Result<f32> { p.width(&p.layout(s, size, bold, 300.0, 1.0)?) };
    let ring = |g: &Goal, x: f32, y: f32| -> Result<()> {
        if g.part > 0 { p.ring(x, y, RING, g.part as f32 / 100.0, 0x63d471)?; } else { p.ring(x, y, RING, 1.0, 0x4a5a4e)?; }
        if g.mid.starts_with('\u{e73e}') { return p.sign(&g.mid, x + RING / 2.0, y + RING / 2.0, 14.0, c(0x63d471, 1.0)) }
        let size = match g.mid.chars().count() { 0 => return Ok(()), 1 | 2 => 14.0, 3 => 11.0, _ => 9.0 };
        let l = wide(&g.mid, size, true)?;
        p.text(&g.mid, x + (RING - l) / 2.0, y + RING / 2.0 - size * 0.68, l + 4.0, size, true, WHITE).map(|_| ())
    };
    let ink = |g: &Goal| if g.part >= 100 { SOFT } else { WHITE };
    if m.two {
        let middle = middle(who, true, w);
        let one = m.goals.iter().find(|g| g.shared);
        let (a, b) = (one.map_or(title.as_str(), |g| &g.text), if one.is_some() { format!("{title} \u{b7} {sub}") } else { sub.clone() });
        let (from, pad) = if one.is_some() { (RING + 12.0, 9.0) } else { (0.0, 20.0) };
        let l = wide(a, 15.0, true)?.max(wide(&b, 13.0, false)?);
        let x = middle - (from + l + pad + 20.0) / 2.0;
        p.block(x, 54.0, from + l + pad + 20.0, 50.0, 25.0, PANEL)?;
        if let Some(g) = one { ring(g, x + pad, 63.0)?; }
        p.text(a, x + pad + from, 58.0, l + 6.0, 15.0, true, one.map_or(WHITE, ink))?;
        p.text(&b, x + pad + from, 79.0, l + 6.0, 13.0, false, SOFT)?;
    }
    // a message takes the place of the own goals; what both share stays whole across the line
    if m.menu.as_ref().is_some_and(|u| !u.text.is_empty()) { return Ok(0.0) }
    let mine: Vec<&Goal> = m.goals.iter().filter(|g| !(m.two && g.shared) && !(m.bare && g.part < 0)).collect();
    if m.two && mine.is_empty() { return Ok(0.0) }
    let head = if m.two { 8.0 } else { 58.0 };
    let mut l = if m.two { 0.0 } else { (wide(title, 18.0, true)? + 8.0).max(wide(sub, 14.0, false)? + 8.0) };
    for g in &mine { l = l.max(RING + 12.0 + wide(&g.text, 16.0, true)?); }
    let (mw, mh) = (l + 36.0, head + mine.len() as f32 * 40.0 + 8.0);
    // (alone it stays clear of the game's own button in that corner)
    let (x, y) = (if who == 0 { 22.0 } else { w - 22.0 - mw }, if m.bare { 74.0 } else { 22.0 });
    p.block(x, y, mw, mh, 18.0, PANEL)?;
    if !m.two {
        p.text(title, x + 18.0, y + 10.0, l + 6.0, 18.0, true, WHITE)?;
        p.text(sub, x + 18.0, y + 34.0, l + 6.0, 14.0, false, SOFT)?;
    }
    for (i, g) in mine.iter().enumerate() {
        let yy = y + head + i as f32 * 40.0;
        if g.part < 0 { p.button("Y", x + 19.0, yy + 9.0, 0xf5cf5b)?; } else { ring(g, x + 14.0, yy + 4.0)?; }
        p.text(&g.text, x + 14.0 + RING + 12.0, yy + 9.0, l + 6.0, 16.0, (0..100).contains(&g.part), if g.part < 0 { SOFT } else { ink(g) })?;
    }
    Ok(mw)
}
/// The menu in the middle of the whole screen; with two players each half draws its part of it.
unsafe fn pause(p: &Pen, who: usize, middle: f32, u: &Menu, m: &Model, w: f32, h: f32) -> Result<()> {
    let own = c(COLOR[u.by.unwrap_or(0)], 1.0);
    let (mw, rh) = (380.0, 56.0);
    let mh = 70.0 + u.rows.len() as f32 * rh + 58.0;
    let (x, y) = (middle - mw / 2.0, (h - mh) / 2.0);
    p.block(-2.0, -2.0, w + 4.0, h + 4.0, 0.0, c(0x05080a, 0.45))?;
    p.block(x, y, mw, mh, 24.0, c(0x10161c, 0.95))?;
    if let (Ok(mut g), true) = (HIT.lock(), who < 2) { g[who] = Hit { title: u.title.clone(), n: u.rows.len(), card: [x / w, y / h, (x + mw) / w, (y + mh) / h], rows: (0..u.rows.len()).map(|i| { let yy = y + 66.0 + i as f32 * rh; (i, [x / w, yy / h, (x + mw) / w, (yy + rh) / h]) }).collect() }; }
    let l = p.width(&p.layout(&u.title, 24.0, true, mw, 1.0)?)?;
    p.text(&u.title, middle - l / 2.0, y + 18.0, l + 6.0, 24.0, true, WHITE)?;
    for (i, r) in u.rows.iter().enumerate() {
        let (yy, on) = (y + 66.0 + i as f32 * rh, i == m.at);
        if on { p.block(x + 14.0, yy, mw - 28.0, rh - 4.0, 14.0, own)?; }
        let col = if on { c(0x0c1216, 1.0) } else { WHITE };
        p.sign(icon(&r.id), x + 46.0, yy + rh / 2.0 - 2.0, 22.0, col)?;
        p.text(&r.label, x + 78.0, yy + 12.0, mw - 100.0, 19.0, on, col)?;
    }
    let v = [("A", "Choose"), ("B", "Resume")];
    let l = p.hints(&v, 0.0, 0.0, false)?;
    p.hints(&v, middle - l / 2.0, y + mh - 42.0, true)?;
    Ok(())
}
/// What the sign of a choice in a wheel is.
fn icon(id: &str) -> &'static str {
    match id {
        "nHunger" => NEEDS[0], "nEnergy" => NEEDS[1], "nBladder" => NEEDS[2], "nHygiene" => NEEDS[3], "nFun" => NEEDS[4], "nSocial" => NEEDS[5],
        "skills" => "\u{1F4C8}", "aims" => "\u{2B50}", "kI" | "kL" | "kJ" | "kR" | "kG" | "kY" => "\u{E7F4}", "phone" => "\u{E8EA}",
        "kM" => "\u{1F5FA}", "kF2" => "\u{1F528}", "k" => "\u{E7F4}", "kESC" => "\u{E713}", "resume" => "\u{E768}", "leave" => "\u{1F6AA}",
        "bag" => "\u{1F392}", "career" | "xjob" => "\u{1F4BC}", "people" => "\u{1F465}", "simology" => "\u{1F464}", "tale" => "\u{1F4D6}", "taxi" => "\u{1F695}",
        "groups" | "gstart" => "\u{1F91D}", "gend" => "\u{1F44B}", "business" | "xbiz" => "\u{1F3EA}", "xrank" => "\u{2B50}", "xcash" => "\u{1F4B0}", "xpeople" => "\u{1F465}",
        "xlike" => "\u{1F44D}", "xnot" => "\u{1F44E}", "xplus" => "\u{2728}", "xfear" => "\u{1F628}",
        "xage" => "\u{1F382}", "xmood" => "\u{1F3AD}", "xtrait" => "\u{1F9E9}",
        x if x.starts_with('o') => "\u{1F4E6}", x if x.starts_with('r') => "\u{1F464}", x if x == "gl:1" => "\u{1F464}", x if x == "gl:2" => "\u{1F465}", "gl:wake" => "\u{23F0}", x if x.starts_with("gl:") => "\u{1F695}", x if x.starts_with("gc") => "\u{1F91D}", x if x.starts_with("b+") => "\u{1F513}", x if x.starts_with("b-") => "\u{1F512}", _ => "\u{E711}",
    }
}
/// The sign of an action.
fn deed(kind: &str) -> &'static str {
    match kind {
        "sleep" => "\u{1F6CF}", "toilet" => NEEDS[2], "wash" => NEEDS[3], "swim" => "\u{1F3CA}", "sport" => "\u{1F3CB}", "cook" => "\u{1F373}", "drink" => "\u{1F379}", "eat" => NEEDS[0], "clean" => "\u{1F9F9}",
        "phone" => "\u{E8EA}", "game" => NEEDS[4], "tv" => "\u{1F4FA}", "music" => "\u{1F3B5}", "book" => "\u{1F4D6}", "write" => "\u{270F}", "paint" => "\u{1F3A8}", "repair" => "\u{1F527}", "garden" => "\u{1F331}",
        "work" => "\u{1F4BC}", "away" => "\u{1F6AA}", "sit" => "\u{1FA91}", "love" => "\u{2764}", "baby" => "\u{1F37C}", "fire" => "\u{1F525}", "fish" => "\u{1F3A3}", "mail" => "\u{2709}", "dress" => "\u{1F455}", "craft" => "\u{2702}", "shop" => "\u{1F6D2}", "walk" => "\u{1F45F}", "talk" => NEEDS[5], _ => "\u{E768}",
    }
}
/// Choices in a circle: the stick points at one, its name stands in the middle.
unsafe fn wheel(p: &Pen, own: D2D1_COLOR_F, u: &Menu, m: &Model, w: f32, h: f32) -> Result<()> {
    let (cx, cy, far, n) = (w / 2.0, h / 2.0, 172.0, u.rows.len().max(1) as f32);
    for (i, r) in u.rows.iter().enumerate() {
        let (a, on) = (i as f32 / n * std::f32::consts::TAU, i == m.at);
        let (x, y, s) = (cx + a.sin() * far, cy - a.cos() * far, if on { 78.0 } else { 64.0 });
        let need = NEEDS.iter().position(|v| *v == icon(&r.id)).and_then(|k| m.needs.get(k)).filter(|v| **v >= 0);
        if let Some(v) = need {
            let f = *v as f32 / 100.0;
            if on { p.block(x - s / 2.0 - 4.0, y - s / 2.0 - 4.0, s + 8.0, s + 8.0, s, own)?; }
            p.ring(x - s / 2.0, y - s / 2.0, s, f, if f > 0.5 { 0x63d471 } else if f > 0.25 { 0xf2c14e } else { 0xf0635a })?;
        } else { p.block(x - s / 2.0, y - s / 2.0, s, s, s / 2.0, if on { own } else { c(0x10161c, 0.86) })?; }
        p.sign(icon(&r.id), x, y, if on { 32.0 } else { 26.0 }, if on && need.is_none() { c(0x0c1216, 1.0) } else { WHITE })?;
    }
    let middle = |s: &str, y: f32, size: f32, bold: bool, col| -> Result<()> { let l = p.width(&p.layout(s, size, bold, 190.0, 1.0)?)?; p.text(s, cx - l / 2.0, y, l + 6.0, size, bold, col).map(|_| ()) };
    p.block(cx - 108.0, cy - 58.0, 216.0, 116.0, 26.0, c(0x10161c, 0.90))?;
    middle(&u.title, cy - 48.0, 14.0, false, SOFT)?;
    middle(u.rows.get(m.at).map_or("", |r| &r.label), cy - 24.0, 20.0, true, WHITE)?;
    p.button("A", cx - 82.0, cy + 19.0, 0x7bd88f)?;
    p.text(if u.rows.first().is_some_and(|r| r.id.starts_with('n')) { "Do it" } else { "Open" }, cx - 55.0, cy + 19.5, 60.0, 14.0, false, SOFT)?;
    p.button("B", cx + 14.0, cy + 19.0, 0xf0776c)?;
    p.text("Close", cx + 41.0, cy + 19.5, 60.0, 14.0, false, SOFT)?;
    Ok(())
}
unsafe fn tag(p: &Pen, m: &Model) -> Result<f32> {
    if m.bare || m.keys > 0 || m.hover.is_empty() || m.menu.is_some() { return Ok(0.0) }
    let l = p.width(&p.layout(&m.hover, 16.0, true, TAG[0] - 70.0, 1.0)?)?;
    p.block(0.0, 4.0, l + 54.0, 32.0, 16.0, PANEL)?;
    p.button("A", 6.0, 9.0, 0x7bd88f)?;
    p.text(&m.hover, 38.0, 8.0, l + 4.0, 16.0, true, WHITE)?;
    Ok((l + 54.0) * p.k)
}
unsafe fn work() -> Result<()> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let d2: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
    let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let draw = |w: u32, h: u32, k: f32, ps: (bool, bool), f: &dyn Fn(&Pen) -> Result<f32>, out: &Mutex<Pixels>| -> Result<()> {
        let b = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let d = d2.CreateWicBitmapRenderTarget(&b, &D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() })?;
        d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        d.BeginDraw();
        d.Clear(None);
        let used = f(&Pen { d: d.clone(), w: dw.clone(), i: wic.clone(), k, ps: ps.0, desk: ps.1 })?;
        d.EndDraw(None, None)?;
        let mut data = vec![0u8; (w * h * 4) as usize];
        b.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        let mut o = out.lock().unwrap();
        (o.w, o.h, o.data) = (w, h, data);
        o.n += 1;
        o.used = used;
        Ok(())
    };
    let mut last: [Option<(Model, u32, u32)>; 2] = [None, None];
    loop {
        let jobs = {
            let mut g = WORK.lock().unwrap();
            while g.want.iter().all(|w| w.is_none()) && !END.load(SeqCst) { g = WAKE.wait(g).unwrap(); }
            std::mem::take(&mut g.want)
        };
        if END.load(SeqCst) { return Ok(()) }
        for (i, j) in jobs.into_iter().enumerate() {
            let Some((who, m, w, h)) = j else { continue };
            let k = h as f32 / 1080.0;
            let was = last[i].as_ref();
            // the name at the pointer changes often and is small; the panels only when something in them changed
            if was.is_none_or(|l| l.0.hover != m.hover || l.0.menu.is_some() != m.menu.is_some() || l.0.ps != m.ps || l.0.desk != m.desk || l.0.keys != m.keys || l.2 != h) { draw((TAG[0] * k) as u32, (TAG[1] * k) as u32, k, (m.ps, m.desk), &|p| tag(p, &m), &DONE[2 + i])?; }
            let same = was.is_some_and(|l| { let mut a = l.0.clone(); a.hover = m.hover.clone(); a == m && l.1 == w && l.2 == h });
            if !same { draw(w, h, k, (m.ps, m.desk), &|p| panels(p, who, &m, w as f32 / k, h as f32 / k).map(|_| 0.0), &DONE[i])?; }
            last[i] = Some((m, w, h));
        }
    }
}
