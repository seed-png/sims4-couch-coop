//! Two views in one Sims 4. Loaded as dxgi.dll beside TS4_x64.exe; the real one is asked for everything it exports.
//! This first version only watches: with a file `cap` in %USERPROFILE%\SimsCouch it writes down what three frames gave
//! the graphics card as shader constants, and the picture.
#![allow(function_casts_as_integer, non_snake_case)]
mod proxy;
mod watch;
use std::ffi::c_void;
use windows::Win32::Foundation::HINSTANCE;

#[no_mangle]
extern "system" fn DllMain(_: HINSTANCE, why: u32, _: *mut c_void) -> i32 {
    if why == 1 {
        let exe = std::env::current_exe().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()).unwrap_or_default();
        if exe == "ts4_x64.exe" || exe == "demo.exe" {
            std::thread::spawn(watch::start);
        }
    }
    1
}
