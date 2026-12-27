//! The real dxgi.dll of Windows does the work.
use std::sync::OnceLock;
use windows::{core::*, Win32::System::LibraryLoader::*};
type F = unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;

fn real(name: &std::ffi::CStr) -> Option<F> {
    static LIB: OnceLock<usize> = OnceLock::new();
    unsafe {
        let lib = *LIB.get_or_init(|| {
            let dir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
            LoadLibraryW(&HSTRING::from(format!("{dir}\\System32\\dxgi.dll"))).map(|h| h.0 as usize).unwrap_or(0)
        });
        GetProcAddress(windows::Win32::Foundation::HMODULE(lib as *mut _), PCSTR(name.as_ptr().cast())).map(|f| std::mem::transmute(f))
    }
}

// eight arguments are passed on whatever the function takes: the callee reads only its own
macro_rules! pass { ($($n:ident $c:literal)*) => { $(
    #[no_mangle]
    unsafe extern "system" fn $n(a: usize, b: usize, c: usize, d: usize, e: usize, f: usize, g: usize, h: usize) -> usize {
        real($c).map_or(0, |r| r(a, b, c, d, e, f, g, h))
    }
)* } }
pass! {
    ApplyCompatResolutionQuirking c"ApplyCompatResolutionQuirking"
    CompatString c"CompatString"
    CompatValue c"CompatValue"
    DXGID3D10CreateDevice c"DXGID3D10CreateDevice"
    DXGID3D10CreateLayeredDevice c"DXGID3D10CreateLayeredDevice"
    DXGID3D10GetLayeredDeviceSize c"DXGID3D10GetLayeredDeviceSize"
    DXGID3D10RegisterLayers c"DXGID3D10RegisterLayers"
    DXGIDeclareAdapterRemovalSupport c"DXGIDeclareAdapterRemovalSupport"
    DXGIDisableVBlankVirtualization c"DXGIDisableVBlankVirtualization"
    DXGIDumpJournal c"DXGIDumpJournal"
    DXGIGetDebugInterface1 c"DXGIGetDebugInterface1"
    DXGIReportAdapterConfiguration c"DXGIReportAdapterConfiguration"
    PIXBeginCapture c"PIXBeginCapture"
    PIXEndCapture c"PIXEndCapture"
    PIXGetCaptureState c"PIXGetCaptureState"
    SetAppCompatStringPointer c"SetAppCompatStringPointer"
    UpdateHMDEmulationStatus c"UpdateHMDEmulationStatus"
}

// the game asks for its graphics factory here: from it we learn which picture chain is really the game's
macro_rules! factory { ($($n:ident $c:literal $out:ident)*) => { $(
    #[no_mangle]
    unsafe extern "system" fn $n(a: usize, b: usize, c: usize) -> usize {
        let r = real($c).map_or(0x8000_4005, |r| r(a, b, c, 0, 0, 0, 0, 0));
        let _ = (a, b, c);
        crate::watch::factory(stringify!($n), r as i32, $out!(b c));
        r
    }
)* } }
macro_rules! second { ($b:ident $c:ident) => { $b } }
macro_rules! third { ($b:ident $c:ident) => { $c } }
factory! {
    CreateDXGIFactory c"CreateDXGIFactory" second
    CreateDXGIFactory1 c"CreateDXGIFactory1" second
    CreateDXGIFactory2 c"CreateDXGIFactory2" third
}
