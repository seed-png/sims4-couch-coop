//! Puts the players' pictures, pointers and player 2's plumbob on the finished picture.
use crate::{play, ui};
use std::{cell::RefCell, mem::ManuallyDrop};
use windows::core::*;
use windows::Win32::Graphics::{Direct3D::{Fxc::*, *}, Direct3D11::*, Dxgi::{Common::*, *}};
const HLSL: &str = r#"
cbuffer B : register(b0) { float4 v[60]; };
struct V { float4 p : SV_Position; float4 c : C; };
V box(uint i : SV_VertexID) { V o; float2 t = float2(i & 1, i >> 1); o.p = float4(lerp(v[0].xy, v[0].zw, t), 0, 1); o.c = float4(t, 0, 0); return o; }
V solid(uint i : SV_VertexID) { V o; o.p = float4(v[i * 2].xyz, 1); o.c = v[i * 2 + 1]; return o; }
Texture2D t : register(t0); SamplerState s : register(s0);
float4 pic(V i) : SV_Target { return t.Sample(s, i.c.xy); }
float4 col(V i) : SV_Target { return i.c; }
// the pointer: a ring, filled when it is on something
float4 ring(V i) : SV_Target {
  float d = length(i.c.xy * 2 - 1), a = fwidth(d);
  float outer = smoothstep(1, 1 - 2 * a, d), edge = smoothstep(.86 , .86 - 2 * a, d), in_ = smoothstep(.62, .62 - 2 * a, d), dot = smoothstep(.2, .2 - 2 * a, d);
  float dark = outer * .55 * (1 - in_), line_ = edge * (1 - in_);
  float4 o = float4(0, 0, 0, dark); o = lerp(o, float4(1, 1, 1, 1), line_);
  float f = max(dot, in_ * .35 * v[1].w); o = o * (1 - f) + float4(v[1].rgb, 1) * f; return o; }
"#;
struct Kit { dev: usize, ctx: ID3D11DeviceContext, vb: ID3D11VertexShader, vs: ID3D11VertexShader, pp: ID3D11PixelShader, pc: ID3D11PixelShader, pr: ID3D11PixelShader, cb: ID3D11Buffer, blend: ID3D11BlendState, raster: ID3D11RasterizerState, depth: ID3D11DepthStencilState, smp: ID3D11SamplerState, pics: [Option<(u32, u32, u32, ID3D11Texture2D, ID3D11ShaderResourceView)>; 4], used: [f32; 2] }
thread_local!(static KIT: RefCell<ManuallyDrop<Option<Kit>>> = const { RefCell::new(ManuallyDrop::new(None)) });
unsafe fn code(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let (mut b, mut e) = (None, None);
    if let Err(x) = D3DCompile(HLSL.as_ptr().cast(), HLSL.len(), None, None, None, entry, target, 0, 0, &mut b, Some(&mut e)) {
        if let Some(e) = e { crate::log(&String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer().cast(), e.GetBufferSize()))); }
        return Err(x);
    }
    let b = b.unwrap();
    Ok(std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec())
}
unsafe fn kit(d: &ID3D11Device) -> Result<Kit> {
    macro_rules! make { ($f:ident $(, $a:expr)*) => {{ let mut o = None; d.$f($($a,)* Some(&mut o))?; o.unwrap() }}; }
    let ps = |n| code(n, s!("ps_5_0"));
    let one = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: true.into(), SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: 15 };
    Ok(Kit {
        dev: d.as_raw() as usize,
        ctx: { let mut o = None; d.CreateDeferredContext(0, Some(&mut o))?; o.unwrap() },
        vb: make!(CreateVertexShader, &code(s!("box"), s!("vs_5_0"))?, None), vs: make!(CreateVertexShader, &code(s!("solid"), s!("vs_5_0"))?, None),
        pp: make!(CreatePixelShader, &ps(s!("pic"))?, None), pc: make!(CreatePixelShader, &ps(s!("col"))?, None), pr: make!(CreatePixelShader, &ps(s!("ring"))?, None),
        cb: make!(CreateBuffer, &D3D11_BUFFER_DESC { ByteWidth: 960, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None),
        blend: make!(CreateBlendState, &D3D11_BLEND_DESC { RenderTarget: [one; 8], ..Default::default() }),
        raster: make!(CreateRasterizerState, &D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), ..Default::default() }),
        depth: make!(CreateDepthStencilState, &D3D11_DEPTH_STENCIL_DESC::default()),
        smp: make!(CreateSamplerState, &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }),
        pics: [None, None, None, None], used: [0.0; 2],
    })
}
/// One player's half (or the whole screen): where it is, its pointer and what is seen from it.
pub struct Half { pub x: f32, pub w: f32, pub at: [f32; 2], pub on: bool, pub cam: Option<[[f32; 4]; 4]> }
pub unsafe fn draw(chain: &IDXGISwapChain, halves: &[Half], bob: Option<[f32; 3]>, time: f32) -> Result<()> {
    let dev: ID3D11Device = chain.GetDevice()?;
    let back: ID3D11Texture2D = chain.GetBuffer(0)?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    back.GetDesc(&mut d);
    let (w, h) = (d.Width as f32, d.Height as f32);
    KIT.with_borrow_mut(|k| {
        if k.as_ref().is_none_or(|k| k.dev != dev.as_raw() as usize) { **k = Some(kit(&dev)?); }
        let k = k.as_mut().unwrap();
        let x = k.ctx.clone();
        let mut view = None;
        dev.CreateRenderTargetView(&back, None, Some(&mut view))?;
        x.OMSetRenderTargets(Some(&[view]), None);
        x.OMSetBlendState(&k.blend, None, !0);
        x.OMSetDepthStencilState(&k.depth, 0);
        x.RSSetState(&k.raster);
        x.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }]));
        x.VSSetConstantBuffers(0, Some(&[Some(k.cb.clone())]));
        x.PSSetConstantBuffers(0, Some(&[Some(k.cb.clone())]));
        x.PSSetSamplers(0, Some(&[Some(k.smp.clone())]));
        let send = |v: &[f32]| { let mut b = [0f32; 240]; b[..v.len()].copy_from_slice(v); x.UpdateSubresource(&k.cb, 0, None, b.as_ptr().cast(), 0, 0); };
        let rect = |x0: f32, y0: f32, ww: f32, hh: f32| [x0 / w * 2.0 - 1.0, 1.0 - y0 / h * 2.0, (x0 + ww) / w * 2.0 - 1.0, 1.0 - (y0 + hh) / h * 2.0];
        for (i, p) in halves.iter().enumerate() {
            x.RSSetScissorRects(Some(&[windows::Win32::Foundation::RECT { left: p.x as i32, top: 0, right: (p.x + p.w) as i32, bottom: d.Height as i32 }]));
            // player 2's plumbob, seen from both halves
            if let (Some(b), Some(c)) = (bob, &p.cam) {
                let v = plumbob(b, c, p, w, h, time);
                if !v.is_empty() {
                    x.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                    x.VSSetShader(&k.vs, None);
                    x.PSSetShader(&k.pc, None);
                    for part in v.chunks(24 * 8) { send(part); x.Draw(part.len() as u32 / 8, 0); }
                }
            }
            x.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            x.VSSetShader(&k.vb, None);
            x.PSSetShader(&k.pp, None);
            for (slot, src) in [(i, &ui::DONE[i]), (2 + i, &ui::DONE[2 + i])] {
                if let Ok(s) = src.try_lock() {
                    if s.n > 0 && k.pics[slot].as_ref().is_none_or(|q| q.2 != s.n) {
                        if k.pics[slot].as_ref().is_none_or(|q| (q.0, q.1) != (s.w, s.h)) {
                            let mut t = None;
                            dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: s.w, Height: s.h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() }, None, Some(&mut t))?;
                            let (t, mut v) = (t.unwrap(), None);
                            dev.CreateShaderResourceView(&t, None, Some(&mut v))?;
                            k.pics[slot] = Some((s.w, s.h, 0, t, v.unwrap()));
                        }
                        let q = k.pics[slot].as_mut().unwrap();
                        x.UpdateSubresource(&q.3, 0, None, s.data.as_ptr().cast(), s.w * 4, 0);
                        q.2 = s.n;
                        if slot > 1 { k.used[slot - 2] = s.used; }
                    }
                }
                let Some(q) = &k.pics[slot] else { continue };
                let u = h / 1080.0;
                let r = if slot < 2 { rect(p.x, 0.0, q.0 as f32, q.1 as f32) } else {
                    if !p.on { continue }
                    // on the pointer's other side where the half ends
                    let mut px = p.x + p.at[0] * p.w + 20.0 * u;
                    if px + k.used[i] > p.x + p.w - 8.0 * u { px -= k.used[i] + 40.0 * u; }
                    // below the bar with time, speed and money, never over it
                    rect(px.round(), (p.at[1] * h - 22.0 * u).max((ui::BAR[1] + 4.0) * u).round(), q.0 as f32, q.1 as f32)
                };
                send(&r);
                x.PSSetShaderResources(0, Some(&[Some(q.4.clone())]));
                x.Draw(4, 0);
            }
            if p.on {
                let (r, c) = (13.0 * h / 1080.0, ui::COLOR[i]);
                let mut v = rect(p.x + p.at[0] * p.w - r, p.at[1] * h - r, r * 2.0, r * 2.0).to_vec();
                v.extend([(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 0.0]);
                send(&v);
                x.PSSetShader(&k.pr, None);
                x.Draw(4, 0);
            }
        }
        let mut list = None;
        x.FinishCommandList(false, Some(&mut list))?;
        dev.GetImmediateContext()?.ExecuteCommandList(&list.unwrap(), true);
        Ok(())
    })
}
/// A slim eight-sided gem with lit faces, turning slowly. Position is above the Sim's head.
fn plumbob(b: [f32; 3], c: &[[f32; 4]; 4], p: &Half, w: f32, h: f32, time: f32) -> Vec<f32> {
    let [hh, wide] = *play::LENS.lock().unwrap();
    let see = |q: [f32; 3]| {
        let r: [f32; 3] = std::array::from_fn(|k| q[k] - c[3][k]);
        let d = |a: usize| (0..3).map(|k| c[a][k] * r[k]).sum::<f32>();
        let z = -d(2);
        // the middle of the full picture stays in the middle of the half
        let (x, y) = (d(0) / (z * hh * wide) * w / 2.0 + p.x + p.w / 2.0, 0.5 - d(1) / (z * hh) / 2.0);
        ([x / w * 2.0 - 1.0, 1.0 - y * 2.0], z)
    };
    let (middle, z) = see(b);
    if z < 0.3 || !middle[0].is_finite() { return vec![] }
    const N: usize = 6;
    let (r, up, down) = (0.075, 0.13, 0.17);
    let ring: Vec<[f32; 3]> = (0..N).map(|i| { let a = i as f32 / N as f32 * std::f32::consts::TAU + time * 0.9; [b[0] + a.cos() * r, b[1], b[2] + a.sin() * r] }).collect();
    let mut faces: Vec<(f32, [f32; 24])> = vec![];
    for i in 0..N {
        for tip in [up, -down] {
            let t = [[b[0], b[1] + tip, b[2]], ring[i], ring[(i + 1) % N]];
            let (e, f) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let mut n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let mid = sub(t[1], b);
            let out = if n[0] * mid[0] + n[1] * mid[1] + n[2] * mid[2] < 0.0 { -1.0 } else { 1.0 };
            n = n.map(|v| v / l * out);
            let to = sub([c[3][0], c[3][1], c[3][2]], b);
            let tl = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
            let facing = (n[0] * to[0] + n[1] * to[1] + n[2] * to[2]) / tl;
            if facing <= 0.0 { continue }
            let lit = 0.45 + 0.5 * (n[0] * 0.35 + n[1] * 0.75 + n[2] * 0.55).max(0.0) + 0.45 * facing.powi(6);
            let k = ui::COLOR[1];
            let col = [(k >> 16 & 255) as f32, (k >> 8 & 255) as f32, (k & 255) as f32].map(|v| (v / 255.0 * lit + (lit - 1.0).max(0.0)).min(1.0) * 0.92);
            let mut o = [0f32; 24];
            for (j, q) in t.iter().enumerate() { let s = see(*q).0; o[j * 8..j * 8 + 8].copy_from_slice(&[s[0], s[1], 0.0, 0.0, col[0], col[1], col[2], 0.92]); }
            faces.push((facing, o));
        }
    }
    faces.into_iter().flat_map(|f| f.1).collect()
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
