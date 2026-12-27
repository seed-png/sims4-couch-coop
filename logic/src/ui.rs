//! What each player sees over their half: pointer, menu, needs. A side thread draws the texts, the game's thread only
//! puts the finished pictures on the screen.
use std::sync::{atomic::{AtomicBool, Ordering::*}, Condvar, Mutex};
use windows::core::*;
use windows::Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Imaging::*};
use windows::Win32::System::Com::*;
use windows_numerics::Vector2;

#[derive(Clone, PartialEq, Default)]
pub struct Row { pub id: String, pub label: String, pub off: String, pub inside: u32 }
#[derive(Clone, PartialEq, Default)]
pub struct Menu { pub title: String, pub text: String, pub rows: Vec<Row> }
#[derive(Clone, PartialEq, Default)]
pub struct Model { pub name: String, pub mood: String, pub needs: [i32; 6], pub doing: Vec<String>, pub clock: [i32; 5], pub hover: String, pub note: String, pub menu: Option<Menu>, pub at: usize, pub aim: Option<[f32; 3]>, pub jump: (i32, [f32; 2]), pub game: bool,
    /// 1 = a second controller could join, 2 = this player's controller is gone
    pub call: u8,
    /// holds a PlayStation controller: other signs on the buttons
    pub ps: bool }
impl Model {
    pub fn read(s: &str) -> Model {
        let mut m = Model { needs: [-1; 6], ..Default::default() };
        for l in s.lines() {
            let w: Vec<&str> = l.split('\t').collect();
            let g = |i: usize| w.get(i).copied().unwrap_or("").to_string();
            match w[0] {
                "S" => { m.name = g(1); m.mood = g(2); for (o, v) in m.needs.iter_mut().zip(g(3).split(',')) { *o = v.parse().unwrap_or(-1); } }
                "C" => for (o, v) in m.clock.iter_mut().zip(&w[1..]) { *o = v.parse().unwrap_or(0); },
                "Q" => m.doing.push(g(1)),
                "H" => m.hover = g(1),
                "A" => { let f = |i: usize| g(i).parse().unwrap_or(0.0); m.aim = Some([f(1), f(2), f(3)]); }
                "J" => { let f = |i: usize| g(i).parse().unwrap_or(0.0); m.jump = (g(1).parse().unwrap_or(0), [f(2), f(3)]); }
                "G" => m.game = true,
                "N" => m.note = g(1),
                "M" => m.menu = Some(Menu { title: g(1), ..Default::default() }),
                "T" => if let Some(x) = &mut m.menu { x.text = g(1); },
                "I" => if let Some(x) = &mut m.menu { x.rows.push(Row { id: g(1), label: g(2), off: g(3), inside: g(4).parse().unwrap_or(0) }); },
                _ => {}
            }
        }
        m
    }
}
/// A finished picture: size and premultiplied BGRA.
#[derive(Default)]
pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8>, pub n: u32, pub used: f32 }
struct Work { want: [Option<(Model, u32, u32)>; 2] }
static WORK: Mutex<Work> = Mutex::new(Work { want: [None, None] });
static WAKE: Condvar = Condvar::new();
/// 0/1 = the players' panels, 2/3 = the little name at their pointer
pub static DONE: [Mutex<Pixels>; 4] = [const { Mutex::new(Pixels { w: 0, h: 0, data: Vec::new(), n: 0, used: 0.0 }) }; 4];
static END: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
pub const TAG: [f32; 2] = [420.0, 44.0];

pub fn want(p: usize, m: &Model, w: u32, h: u32) {
    if !STARTED.swap(true, SeqCst) { std::thread::spawn(|| if let Err(e) = unsafe { work() } { crate::log(&format!("drawing texts: {e:?}")) }); }
    if let Ok(mut g) = WORK.lock() { g.want[p] = Some((m.clone(), w, h)); }
    WAKE.notify_one();
}
pub fn stop() { END.store(true, SeqCst); WAKE.notify_all(); }

struct Pen { d: ID2D1RenderTarget, w: IDWriteFactory, k: f32, ps: bool }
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
    /// a round button with its letter
    unsafe fn button(&self, b: &str, x: f32, y: f32, col: u32) -> Result<()> {
        let (k, r) = (self.k, 11.0);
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
const NEEDS: [&str; 6] = ["Hunger", "Energy", "Bladder", "Hygiene", "Fun", "Social"];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
unsafe fn panels(p: &Pen, who: usize, m: &Model, w: f32, h: f32) -> Result<()> {
    let own = c(COLOR[who], 1.0);
    // --- the Sim
    let (x, cw, ch) = (22.0, 330.0, if m.needs.iter().all(|v| *v < 0) { 52.0 } else { 122.0 });
    let y = h - 22.0 - ch;
    p.block(x, y, cw, ch, 14.0, PANEL)?;
    p.block(x + 14.0, y + 17.0, 4.0, 18.0, 2.0, own)?;
    let nw = p.text(&m.name, x + 26.0, y + 11.0, 170.0, 20.0, true, WHITE)?;
    p.text(&m.mood, x + 36.0 + nw, y + 15.5, cw - nw - 50.0, 15.0, false, SOFT)?;
    for (i, v) in m.needs.iter().enumerate() {
        if *v < 0 { continue }
        let (bx, by) = (x + 16.0 + (i / 3) as f32 * 156.0, y + 46.0 + (i % 3) as f32 * 23.0);
        p.text(NEEDS[i], bx, by, 60.0, 13.5, false, SOFT)?;
        let f = *v as f32 / 100.0;
        let col = if f > 0.5 { 0x63d471 } else if f > 0.25 { 0xf2c14e } else { 0xf0635a };
        p.block(bx + 60.0, by + 6.5, 82.0, 7.0, 3.5, c(0xffffff, 0.16))?;
        p.block(bx + 60.0, by + 6.5, (82.0 * f).max(7.0), 7.0, 3.5, c(col, 1.0))?;
    }
    // --- what the Sim does, the current one lowest
    for (i, d) in m.doing.iter().take(4).enumerate() {
        let yy = y - 34.0 * (i + 1) as f32 + 2.0;
        let l = p.width(&p.layout(d, 15.0, i == 0, 250.0, 1.0)?)?;
        p.block(x, yy, l + 34.0, 28.0, 14.0, if i == 0 { PANEL } else { c(0x10161c, 0.55) })?;
        p.block(x + 12.0, yy + 11.0, 6.0, 6.0, 3.0, if i == 0 { own } else { c(0xffffff, 0.35) })?;
        p.text(d, x + 24.0, yy + 3.0, 254.0, 15.0, i == 0, if i == 0 { WHITE } else { SOFT })?;
    }
    // --- time and money
    let [hh, mm, day, speed, money] = m.clock;
    let t = format!("{} {}:{:02} {}", DAYS[day.rem_euclid(7) as usize], (hh + 11) % 12 + 1, mm, if hh < 12 { "AM" } else { "PM" });
    let s = ["Paused", "", "Fast", "Faster"][speed.clamp(0, 3) as usize];
    let cash: String = { let d = money.to_string(); let n = d.len(); d.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect() };
    let all = format!("{t}    \u{a7}{cash}{}{s}", if s.is_empty() { "" } else { "    " });
    let l = p.width(&p.layout(&all, 15.0, false, 360.0, 1.0)?)?;
    p.block(w - 22.0 - l - 28.0, 22.0, l + 28.0, 32.0, 16.0, PANEL)?;
    p.text(&all, w - 22.0 - l - 14.0, 27.0, 364.0, 15.0, false, WHITE)?;
    if !m.note.is_empty() {
        let l = p.width(&p.layout(&m.note, 17.0, false, w - 120.0, 1.0)?)?;
        p.block((w - l) / 2.0 - 20.0, 74.0, l + 40.0, 40.0, 20.0, PANEL)?;
        p.text(&m.note, (w - l) / 2.0, 82.0, l + 4.0, 17.0, false, WHITE)?;
    }
    if m.call > 0 {
        let t = if m.call == 1 { "Player 2: press       to join" } else { "Controller lost. Press       to carry on" };
        let l = p.width(&p.layout(t, 18.0, true, 500.0, 1.0)?)?;
        let (bx, by) = ((w - l) / 2.0, 124.0);
        p.block(bx - 20.0, by - 9.0, l + 40.0, 44.0, 22.0, PANEL)?;
        p.text(t, bx, by, l + 6.0, 18.0, true, WHITE)?;
        // the pause button: three lines
        let at = p.width(&p.layout(if m.call == 1 { "Player 2: press " } else { "Controller lost. Press " }, 18.0, true, 500.0, 1.0)?)?;
        p.block(bx + at, by + 1.0, 24.0, 24.0, 12.0, c(0xf4f7f8, 1.0))?;
        for i in 0..3 { p.block(bx + at + 7.0, by + 7.5 + i as f32 * 4.5, 10.0, 2.0, 1.0, c(0x10161c, 1.0))?; }
    }
    // --- the menu
    if let Some(u) = &m.menu {
        const SHOW: usize = 9;
        let (mw, rh) = (430.0, 44.0);
        let tl = p.layout(&u.text, 16.0, false, mw - 44.0, 12.0)?;
        let mut tm = DWRITE_TEXT_METRICS::default();
        tl.GetMetrics(&mut tm)?;
        let th = if u.text.is_empty() { 0.0 } else { tm.height / p.k + 16.0 };
        let n = u.rows.len().min(SHOW);
        let from = m.at.saturating_sub(SHOW / 2).min(u.rows.len().saturating_sub(SHOW));
        let mh = 62.0 + th + n as f32 * rh + 46.0;
        let (x, y) = if u.text.is_empty() { (w - 22.0 - mw, (h - mh) / 2.0) } else { ((w - mw) / 2.0, (h - mh) / 2.0) };
        p.block(x, y, mw, mh, 18.0, c(0x10161c, 0.90))?;
        p.text(&u.title, x + 22.0, y + 15.0, mw - 44.0, 21.0, true, WHITE)?;
        if th > 0.0 { p.d.DrawTextLayout(Vector2 { X: (x + 22.0) * p.k, Y: (y + 54.0) * p.k }, &tl, &p.brush(c(0xd5dde1, 1.0))?, D2D1_DRAW_TEXT_OPTIONS_CLIP); }
        for (i, r) in u.rows.iter().enumerate().skip(from).take(n) {
            let yy = y + 56.0 + th + (i - from) as f32 * rh;
            let on = i == m.at;
            if on { p.block(x + 10.0, yy, mw - 20.0, rh - 4.0, 10.0, own)?; }
            let col = if !r.off.is_empty() { if on { c(0x10161c, 0.7) } else { c(0x7d8a92, 1.0) } } else if on { c(0x0c1216, 1.0) } else { WHITE };
            p.text(&r.label, x + 24.0, yy + 8.0, mw - 84.0, 17.0, on, col)?;
            if r.inside > 0 { p.text("\u{203a}", x + mw - 36.0, yy + 2.0, 20.0, 24.0, true, col)?; }
        }
        if u.rows.len() > n {
            let (ty, tall) = (y + 58.0 + th, n as f32 * rh - 8.0);
            p.block(x + mw - 6.0, ty, 3.0, tall, 1.5, c(0xffffff, 0.12))?;
            p.block(x + mw - 6.0, ty + tall * from as f32 / u.rows.len() as f32, 3.0, tall * n as f32 / u.rows.len() as f32, 1.5, c(0xffffff, 0.5))?;
        }
        let yy = y + mh - 36.0;
        let why = u.rows.get(m.at).map_or("", |r| r.off.as_str());
        if why.is_empty() {
            p.button("A", x + 22.0, yy, 0x7bd88f)?;
            p.text("Choose", x + 50.0, yy, 80.0, 15.0, false, SOFT)?;
            if u.text.is_empty() { p.button("B", x + 124.0, yy, 0xf0776c)?; p.text("Back", x + 152.0, yy, 80.0, 15.0, false, SOFT)?; }
        } else { p.text(why, x + 22.0, yy, mw - 44.0, 14.5, false, c(0xf2c14e, 1.0))?; }
    }
    Ok(())
}
unsafe fn tag(p: &Pen, m: &Model) -> Result<f32> {
    if m.hover.is_empty() || m.menu.is_some() { return Ok(0.0) }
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
    let draw = |w: u32, h: u32, k: f32, ps: bool, f: &dyn Fn(&Pen) -> Result<f32>, out: &Mutex<Pixels>| -> Result<()> {
        let b = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let d = d2.CreateWicBitmapRenderTarget(&b, &D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() })?;
        d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        d.BeginDraw();
        d.Clear(None);
        let used = f(&Pen { d: d.clone(), w: dw.clone(), k, ps })?;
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
            let Some((m, w, h)) = j else { continue };
            let k = h as f32 / 1080.0;
            let was = last[i].as_ref();
            // the name at the pointer changes often and is small; the panels only when something in them changed
            if was.is_none_or(|l| l.0.hover != m.hover || l.0.menu.is_some() != m.menu.is_some() || l.0.ps != m.ps || l.2 != h) { draw((TAG[0] * k) as u32, (TAG[1] * k) as u32, k, m.ps, &|p| tag(p, &m), &DONE[2 + i])?; }
            let same = was.is_some_and(|l| { let mut a = l.0.clone(); a.hover = m.hover.clone(); a == m && l.1 == w && l.2 == h });
            if !same { draw(w, h, k, m.ps, &|p| panels(p, i, &m, w as f32 / k, h as f32 / k).map(|_| 0.0), &DONE[i])?; }
            last[i] = Some((m, w, h));
        }
    }
}
