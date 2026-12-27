//! A stand-in for the game: two cameras in one little world, taken in turn.
use windows::{core::*, Win32::{Foundation::*, Graphics::{Direct3D::*, Direct3D::Fxc::*, Direct3D11::*, Dxgi::{Common::*, *}}, UI::WindowsAndMessaging::*}};
const HLSL: &str = r#"
cbuffer C : register(b0) { float4 eye, look; };
float4 vs(uint i : SV_VertexID, out float2 p : P) : SV_Position { p = float2(i >> 1, i & 1) * 4 - 1; return float4(p, 0, 1); }
float4 ps(float4 s : SV_Position, float2 p : P) : SV_Target {
  float3 f = normalize(look.xyz - eye.xyz), r = normalize(cross(float3(0,1,0), f)), d = normalize(f * 1.6 + r * p.x * 1.777 + cross(f, r) * p.y);
  float best = 1e9; float3 c = lerp(float3(.75,.86,.95), float3(.35,.6,.9), saturate(d.y));
  if (d.y < 0) { best = -eye.y / d.y; float3 h = eye.xyz + d * best; c = lerp((frac(floor(h.x) * .5 + floor(h.z) * .5) > 0) ? float3(.45,.7,.35) : float3(.4,.62,.3), c, saturate(best / 60)); }
  float3 at[3] = { float3(0,1,0), float3(9,1,3), float3(4,.7,-4) }, col[3] = { float3(.9,.35,.3), float3(.3,.45,.9), float3(.95,.8,.3) };
  for (int i = 0; i < 3; i++) { float3 o = eye.xyz - at[i]; float b = dot(o, d), q = b * b - dot(o, o) + at[i].y * at[i].y; if (q > 0 && -b - sqrt(q) > 0 && -b - sqrt(q) < best) { best = -b - sqrt(q); float3 n = normalize(o + d * best); c = col[i] * (.45 + .55 * saturate(dot(n, normalize(float3(.4,.8,-.4))))); } }
  return float4(c, 1);
}"#;
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
unsafe fn compile(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let (mut b, mut e) = (None, None);
    if D3DCompile(HLSL.as_ptr().cast(), HLSL.len(), None, None, None, entry, target, 0, 0, &mut b, Some(&mut e)).is_err() {
        let e = e.unwrap();
        panic!("{}", String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer().cast(), e.GetBufferSize())));
    }
    let b = b.unwrap();
    std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
}
fn main() -> Result<()> { unsafe {
    let frames: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(600);
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("simsdemo"), ..Default::default() });
    let win = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("simsdemo"), w!("two views test"), WS_POPUP, 40, 40, 960, 540, None, None, None, None)?;
    let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
    let d = DXGI_SWAP_CHAIN_DESC { BufferDesc: DXGI_MODE_DESC { Width: 960, Height: 540, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() }, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, OutputWindow: win, Windowed: true.into(), SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default() };
    let (mut chain, mut dev, mut ctx) = (None, None, None);
    D3D11CreateDeviceAndSwapChain(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&d), Some(&mut chain), Some(&mut dev), None, Some(&mut ctx)).ok();
    let (chain, dev, ctx) = (chain.unwrap(), dev.unwrap(), ctx.unwrap());
    let (vb, pb) = (compile(s!("vs"), s!("vs_5_0")), compile(s!("ps"), s!("ps_5_0")));
    let (mut vs, mut ps, mut cb) = (None, None, None);
    dev.CreateVertexShader(&vb, None, Some(&mut vs))?;
    dev.CreatePixelShader(&pb, None, Some(&mut ps))?;
    dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
    for n in 0..frames {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
        let t = n as f32 / 200.0;
        let c: [f32; 8] = if n % 2 == 0 { [6.0 * t.sin(), 2.5, -7.0 * t.cos(), 0.0, 0.0, 1.0, 0.0, 0.0] } else { [9.0, 7.0, -8.0, 0.0, 9.0, 0.5, 3.0, 0.0] };
        let b = cb.as_ref().unwrap();
        let mut p = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(b, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut p))?;
        std::ptr::copy_nonoverlapping(c.as_ptr(), p.pData.cast(), 8);
        ctx.Unmap(b, 0);
        let back: ID3D11Texture2D = chain.GetBuffer(0)?;
        let mut v = None;
        dev.CreateRenderTargetView(&back, None, Some(&mut v))?;
        ctx.OMSetRenderTargets(Some(&[v]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: 960.0, Height: 540.0, MaxDepth: 1.0, ..Default::default() }]));
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(vs.as_ref(), None);
        ctx.PSSetShader(ps.as_ref(), None);
        ctx.PSSetConstantBuffers(0, Some(&[cb.clone()]));
        ctx.Draw(3, 0);
        chain.Present(1, DXGI_PRESENT(0)).ok()?;
    }
    Ok(())
} }
