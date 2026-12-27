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
