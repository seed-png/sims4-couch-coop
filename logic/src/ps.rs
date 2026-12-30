//! PlayStation 4 and 5 controllers, read straight from Windows (cable or Bluetooth). Windows' own controller functions
//! only know Xbox ones. The places of the buttons in the reports are publicly documented by the community (psdevwiki,
//! Linux hid-playstation notes); here they are turned into the same buttons as an Xbox controller.
use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering::*}, Mutex};
use std::time::Instant;
use windows::core::HSTRING;
use windows::Win32::{Foundation::*, Storage::FileSystem::*, System::IO::CancelIoEx, UI::Input::{XboxController::*, *}};
#[derive(Clone, Copy)]
struct Slot { on: bool, five: bool, wire: bool, pad: XINPUT_GAMEPAD, file: usize, at: Option<Instant> }
const NONE: Slot = Slot { on: false, five: false, wire: false, pad: XINPUT_GAMEPAD { wButtons: XINPUT_GAMEPAD_BUTTON_FLAGS(0), bLeftTrigger: 0, bRightTrigger: 0, sThumbLX: 0, sThumbLY: 0, sThumbRX: 0, sThumbRY: 0 }, file: 0, at: None };
static SLOTS: [Mutex<Slot>; 4] = [const { Mutex::new(NONE) }; 4];
static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static END: AtomicBool = AtomicBool::new(false);
static BEGAN: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicUsize = AtomicUsize::new(0);
/// The first number for these controllers; Xbox ones have 0 to 3.
pub const FIRST: u32 = 8;
pub fn start() {
    if BEGAN.swap(true, SeqCst) { return }
    BUSY.fetch_add(1, SeqCst);
    std::thread::spawn(|| {
        while !END.load(SeqCst) {
            unsafe { look(); }
            for _ in 0..15 { if !END.load(SeqCst) { std::thread::sleep(std::time::Duration::from_millis(100)); } }
        }
        BUSY.fetch_sub(1, SeqCst);
    });
}
pub fn stop() {
    END.store(true, SeqCst);
    let t = Instant::now();
    while BUSY.load(SeqCst) > 0 && t.elapsed().as_secs() < 3 {
        for s in &SLOTS { let f = s.lock().unwrap().file; if f != 0 { unsafe { let _ = CancelIoEx(HANDLE(f as _), None); } } }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
/// is this the number of a PlayStation controller?
pub fn is(id: u32) -> bool { (FIRST..FIRST + 4).contains(&id) }
pub fn any() -> bool { SLOTS.iter().any(|s| s.lock().unwrap().on) }
pub fn state(id: u32) -> Option<XINPUT_GAMEPAD> {
    let s = SLOTS.get(id.checked_sub(FIRST)? as usize)?.lock().unwrap();
    s.on.then_some(s.pad)
}
unsafe fn look() {
    let one = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0u32;
    GetRawInputDeviceList(None, &mut n, one);
    let mut all = vec![RAWINPUTDEVICELIST::default(); n as usize + 8];
    n = all.len() as u32;
    let n = GetRawInputDeviceList(Some(all.as_mut_ptr()), &mut n, one);
    if n == u32::MAX { return }
    for d in &all[..n as usize] {
        if d.dwType != RIM_TYPEHID { continue }
        let mut i = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
        let mut l = i.cbSize;
        if GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some((&raw mut i).cast()), &mut l) == u32::MAX { continue }
        let h = i.Anonymous.hid;
        if h.dwVendorId != 0x054c || h.usUsagePage != 1 || h.usUsage != 5 { continue }
        let five = match h.dwProductId { 0x05c4 | 0x09cc | 0x0ba0 => false, 0x0ce6 | 0x0df2 => true, _ => continue };
        let mut b = [0u16; 512];
        let mut l = 512;
        if GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICENAME, Some(b.as_mut_ptr().cast()), &mut l) == u32::MAX { continue }
        let name = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
        if NAMES.lock().unwrap().contains(&name) { continue }
        let Some(k) = SLOTS.iter().position(|s| !s.lock().unwrap().on) else { return };
        let Ok(f) = CreateFileW(&HSTRING::from(&name), (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { continue };
        let wire = !name.to_lowercase().contains("00001124"); // that long name is Bluetooth's
        *SLOTS[k].lock().unwrap() = Slot { on: true, five, wire, file: f.0 as usize, ..NONE };
        NAMES.lock().unwrap().push(name.clone());
        crate::log(&format!("PlayStation {} controller, {}", if five { 5 } else { 4 }, if wire { "cable" } else { "Bluetooth" }));
        BUSY.fetch_add(1, SeqCst);
        let f = f.0 as usize;
        std::thread::spawn(move || {
            let mut b = [0u8; 600];
            while !END.load(SeqCst) {
                let mut n = 0;
                if unsafe { ReadFile(HANDLE(f as _), Some(&mut b), Some(&mut n), None) }.is_err() { break }
                if let Some(p) = understand(&b[..n as usize], five) { let mut s = SLOTS[k].lock().unwrap(); s.pad = p; s.at = Some(Instant::now()); }
            }
            *SLOTS[k].lock().unwrap() = NONE;
            unsafe { let _ = CloseHandle(HANDLE(f as _)); }
            NAMES.lock().unwrap().retain(|x| *x != name);
            BUSY.fetch_sub(1, SeqCst);
        });
    }
}
fn understand(b: &[u8], five: bool) -> Option<XINPUT_GAMEPAD> {
    // where the sticks begin, where the buttons, where the triggers
    let (s, k, t) = match (*b.first()?, five) {
        (0x01, true) if b.len() > 20 && b[11..].iter().any(|v| *v != 0) => (1, 8, 5), // PS5, cable
        (0x31, true) => (2, 9, 6),                                                     // PS5, Bluetooth, full
        (0x11, false) => (3, 7, 10),                                                   // PS4, Bluetooth, full
        (0x01, _) => (1, 5, 8),                                                        // PS4 cable, and both in Bluetooth's short form
        _ => return None,
    };
    if b.len() < t.max(k + 1) + 2 { return None }
    let (x, y) = (b[k], b[k + 1]);
    let mut o = 0u16;
    // the cross: 0 = up, then clockwise, 8 = none
    o |= [1, 1 | 8, 8, 8 | 2, 2, 2 | 4, 4, 4 | 1].get((x & 15) as usize).copied().unwrap_or(0);
    for (bit, to) in [(0x20, 0x1000), (0x40, 0x2000), (0x10, 0x4000), (0x80, 0x8000)] { if x & bit != 0 { o |= to; } }
    for (bit, to) in [(0x01, 0x0100), (0x02, 0x0200), (0x10, 0x0020), (0x20, 0x0010), (0x40, 0x0040), (0x80, 0x0080)] { if y & bit != 0 { o |= to; } }
    let a = |v: u8| ((v as i32 - 128) * 257).clamp(-32767, 32767) as i16;
    let up = |v: u8| ((127 - v as i32) * 257).clamp(-32767, 32767) as i16;
    Some(XINPUT_GAMEPAD { wButtons: XINPUT_GAMEPAD_BUTTON_FLAGS(o), bLeftTrigger: b[t], bRightTrigger: b[t + 1], sThumbLX: a(b[s]), sThumbLY: up(b[s + 1]), sThumbRX: a(b[s + 2]), sThumbRY: up(b[s + 3]) })
}
/// A short shake, and the light in the player's colour (by cable; over Bluetooth it stays as it is).
pub fn feel(id: u32, strength: f32, color: u32) {
    let Some(m) = id.checked_sub(FIRST).and_then(|k| SLOTS.get(k as usize)) else { return };
    let s = *m.lock().unwrap();
    if !s.on || !s.wire { return }
    let (v, rgb) = ((strength * 255.0) as u8, [(color >> 16) as u8, (color >> 8) as u8, color as u8]);
    let mut b = if s.five { vec![0u8; 48] } else { vec![0u8; 32] };
    if s.five { b[0] = 2; b[1] = 3; b[2] = 4; b[3] = v; b[45..48].copy_from_slice(&rgb); } else { b[0] = 5; b[1] = 3; b[4] = v; b[6..9].copy_from_slice(&rgb); }
    // on its own thread: a slow controller must not hold the game up
    std::thread::spawn(move || unsafe { let mut n = 0; let _ = WriteFile(HANDLE(s.file as _), Some(&b), Some(&mut n), None); });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports() {
        let mut b = [0u8; 64];
        (b[0], b[1], b[2], b[3], b[4]) = (1, 255, 0, 128, 127);
        (b[5], b[6], b[8]) = (0x20 | 2, 0x20, 200); // cross + right, options, left trigger
        let p = understand(&b, false).unwrap();
        assert_eq!(p.wButtons.0, 0x1000 | 8 | 16);
        assert_eq!((p.sThumbLX, p.sThumbLY, p.sThumbRX, p.sThumbRY, p.bLeftTrigger), (32639, 32639, 0, 0, 200));
        let mut b = [0u8; 78];
        (b[0], b[2], b[3], b[4], b[5], b[9], b[10], b[7]) = (0x31, 128, 127, 128, 255, 8 | 0x80, 2, 90); // triangle, R1, right trigger
        let p = understand(&b, true).unwrap();
        assert_eq!((p.wButtons.0, p.sThumbRY, p.bRightTrigger), (0x8200, -32767, 90));
    }
}
