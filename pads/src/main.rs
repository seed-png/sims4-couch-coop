//! Two pretend controllers for testing. %USERPROFILE%\SimsCouch\pads holds one line per controller:
//! buttons(hex) lx ly rx ry lt rt  (sticks -1..1, triggers 0..1). Ends when the file is gone.
use vigem_client::*;
fn main() {
    let f = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("SimsCouch").join("pads");
    let mut p: Vec<Xbox360Wired<Client>> = (0..2).map(|_| Xbox360Wired::new(Client::connect().expect("driver"), TargetId::XBOX360_WIRED)).collect();
    for x in &mut p { x.plugin().unwrap(); x.wait_ready().unwrap(); std::thread::sleep(std::time::Duration::from_millis(300)); }
    // with a file `ds4` the second one is a PlayStation 4 controller
    let mut ps = f.with_file_name("ds4").exists().then(|| { let _ = p.pop(); let mut d = DualShock4Wired::new(Client::connect().expect("driver"), TargetId::DUALSHOCK4_WIRED); d.plugin().unwrap(); d.wait_ready().unwrap(); d });
    println!("ready");
    let mut gone = 0;
    loop {
        match std::fs::read_to_string(&f) {
            Err(_) => { gone += 1; if gone > 200 { return } }
            Ok(s) => { gone = 0;
                if let (Some(d), Some(l)) = (&mut ps, s.lines().nth(1)) {
                    let w: Vec<&str> = l.split_whitespace().collect();
                    if w.len() >= 7 {
                        let v: Vec<f32> = w[1..].iter().map(|x| x.parse().unwrap_or(0.0)).collect();
                        let b = u16::from_str_radix(w[0], 16).unwrap_or(0);
                        let mut o = match b & 15 { 1 => 0u16, 9 => 1, 8 => 2, 10 => 3, 2 => 4, 6 => 5, 4 => 6, 5 => 7, _ => 8 };
                        for (x, y) in [(0x1000, 0x20), (0x2000, 0x40), (0x4000, 0x10), (0x8000, 0x80), (0x100, 0x100), (0x200, 0x200), (0x20, 0x1000), (0x10, 0x2000), (0x40, 0x4000), (0x80, 0x8000)] { if b & x != 0 { o |= y; } }
                        let k = |v: f32| (128.0 + v * 127.0) as u8;
                        let _ = d.update(&DS4Report { thumb_lx: k(v[0]), thumb_ly: k(-v[1]), thumb_rx: k(v[2]), thumb_ry: k(-v[3]), buttons: o, special: 0, trigger_l: (v[4] * 255.0) as u8, trigger_r: (v[5] * 255.0) as u8 });
                    }
                } for (x, l) in p.iter_mut().zip(s.lines()) {
                let w: Vec<&str> = l.split_whitespace().collect();
                if w.len() < 7 { continue }
                let v: Vec<f32> = w[1..].iter().map(|x| x.parse().unwrap_or(0.0)).collect();
                let k = |v: f32| (v * 32767.0) as i16;
                let _ = x.update(&XGamepad { buttons: XButtons(u16::from_str_radix(w[0], 16).unwrap_or(0)), thumb_lx: k(v[0]), thumb_ly: k(v[1]), thumb_rx: k(v[2]), thumb_ry: k(v[3]), left_trigger: (v[4] * 255.0) as u8, right_trigger: (v[5] * 255.0) as u8 });
            } }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
