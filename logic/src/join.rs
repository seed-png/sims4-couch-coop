//! The game draws player 1 and player 2 in turn, one whole picture each. We keep the middle of both and show them
//! side by side in every picture that reaches the screen.
use std::{mem::ManuallyDrop, cell::RefCell, sync::atomic::AtomicBool};
use windows::{core::*, Win32::Graphics::{Direct3D11::*, Dxgi::*}};
pub static ON: AtomicBool = AtomicBool::new(false);

struct Keep { desc: (u32, u32, i32), dev: usize, half: [ID3D11Texture2D; 2] }
thread_local!(static KEEP: RefCell<ManuallyDrop<Option<Keep>>> = const { RefCell::new(ManuallyDrop::new(None)) });

/// `player` = whose picture was just drawn: 0 left, 1 right.
pub unsafe fn halves(chain: &IDXGISwapChain, player: usize) -> Result<()> {
    let dev: ID3D11Device = chain.GetDevice()?;
    let ctx = dev.GetImmediateContext()?;
    let back: ID3D11Texture2D = chain.GetBuffer(0)?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    back.GetDesc(&mut d);
    if d.SampleDesc.Count != 1 { return Err(Error::new(windows::Win32::Foundation::E_NOTIMPL, "the picture is multisampled")); }
    let key = (d.Width, d.Height, d.Format.0);
    KEEP.with_borrow_mut(|k| {
        if k.as_ref().is_none_or(|k| k.desc != key || k.dev != dev.as_raw() as usize) {
            let make = || -> Result<ID3D11Texture2D> {
                let mut t = None;
                dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: d.Width / 2, MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_DEFAULT, BindFlags: 0, CPUAccessFlags: 0, MiscFlags: 0, ..d }, None, Some(&mut t))?;
                Ok(t.unwrap())
            };
            **k = Some(Keep { desc: key, dev: dev.as_raw() as usize, half: [make()?, make()?] });
        }
        let half = &k.as_ref().unwrap().half;
        let (w, q) = (d.Width / 2, d.Width / 4);
        let middle = D3D11_BOX { left: q, top: 0, front: 0, right: q + w, bottom: d.Height, back: 1 };
        ctx.CopySubresourceRegion(&half[player], 0, 0, 0, 0, &back, 0, Some(&middle));
        ctx.CopySubresourceRegion(&back, 0, 0, 0, 0, &half[0], 0, None);
        ctx.CopySubresourceRegion(&back, 0, w, 0, 0, &half[1], 0, None);
        Ok(())
    })
}

/// Lets the game draw its menus but keeps them off the picture. Leaving the drawing out would also lose the letters it
/// adds to its fonts on the way, and its texts would have holes later.
pub unsafe fn without(c: *mut std::ffi::c_void, whole: *mut std::ffi::c_void, draw: &dyn Fn()) {
    thread_local!(static COPY: RefCell<ManuallyDrop<Option<((u32, u32, i32), usize, ID3D11Texture2D)>>> = const { RefCell::new(ManuallyDrop::new(None)) });
    let (Some(ctx), Some(whole)) = (ID3D11DeviceContext::from_raw_borrowed(&c), ID3D11Texture2D::from_raw_borrowed(&whole)) else { return draw() };
    let kept = (|| -> Result<(ID3D11Texture2D, ID3D11Texture2D)> {
        let back = whole.clone();
        let mut d = D3D11_TEXTURE2D_DESC::default();
        back.GetDesc(&mut d);
        let (key, dev) = ((d.Width, d.Height, d.Format.0), ctx.GetDevice()?);
        COPY.with_borrow_mut(|k| {
            if k.as_ref().is_none_or(|k| k.0 != key || k.1 != dev.as_raw() as usize) {
                let mut t = None;
                dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, CPUAccessFlags: 0, MiscFlags: 0, ..d }, None, Some(&mut t))?;
                **k = Some((key, dev.as_raw() as usize, t.unwrap()));
            }
            let t = k.as_ref().unwrap().2.clone();
            ctx.CopyResource(&t, &back);
            Ok((back, t))
        })
    })();
    draw();
    match kept { Ok((back, t)) => ctx.CopyResource(&back, &t), Err(e) => { static ONCE: std::sync::Once = std::sync::Once::new(); ONCE.call_once(|| crate::log(&format!("menus not held back: {e:?}"))); } }
}
