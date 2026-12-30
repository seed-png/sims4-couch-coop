//! The game's own little pictures of things, read from the files in the player's game folder (nothing is copied or changed).
//! They are JPEGs under the thing's number; their see-through part is a PNG inside of them, after the letters ALFA.
use std::{collections::HashMap, fs::File, io::{Read, Seek, SeekFrom}, path::PathBuf, sync::Mutex};
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;

const FILES: [&str; 4] = ["thumbnailsdeltapack1", "thumbnailsdeltabg1", "thumbnails2", "thumbnails"];
const KIND: u32 = 0x3C2A8647;
/// file, where in it, how long, and how well its size fits
type Place = (u8, u32, u32, u8);
/// width, height, premultiplied BGRA
pub type Picture = (u32, u32, Vec<u8>);
struct Known { places: HashMap<u64, Place>, made: HashMap<u64, Option<Picture>> }
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn path(i: usize) -> Option<PathBuf> {
    let root = match std::env::var_os("COUCH_GAME") { Some(p) => PathBuf::from(p), None => std::env::current_exe().ok()?.ancestors().nth(3)?.to_path_buf() };
    Some(root.join("Data").join("Client").join(format!("{}.package", FILES[i])))
}
fn part(f: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; len];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}
/// The list of pictures at the end of one file.
fn list(i: usize, places: &mut HashMap<u64, Place>) -> Option<()> {
    let mut f = File::open(path(i)?).ok()?;
    let all = f.metadata().ok()?.len();
    let head = part(&mut f, 0, 96)?;
    let at = |b: &[u8], o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if &head[..4] != b"DBPF" { return None }
    let (n, size) = (at(&head, 36)?, at(&head, 44)? as usize);
    let start = match u64::from_le_bytes(head[64..72].try_into().unwrap()) { 0 => at(&head, 40)? as u64, x => x };
    if size > 64 << 20 || start + size as u64 > all { return None }
    let b = part(&mut f, start, size)?;
    let mut o = 4;
    // what is the same for every entry stands once at the beginning
    let same = at(&b, 0)?;
    let mut fixed = [None; 4];
    for (k, v) in fixed.iter_mut().enumerate() { if same >> k & 1 == 1 { *v = Some(at(&b, o)?); o += 4; } }
    for _ in 0..n {
        let mut v = [0u32; 8];
        for (k, x) in v.iter_mut().enumerate() { *x = match fixed.get(k).copied().flatten() { Some(y) => y, None => { o += 4; at(&b, o - 4)? } }; }
        if v[0] != KIND || v[7] & 0xffff != 0 { continue }
        // four sizes: 32, 64, 78 and 116 points
        let fits = [1, 2, 3, 4][(v[1] & 3) as usize];
        let id = (v[2] as u64) << 32 | v[3] as u64;
        let new = (i as u8, v[4], v[5] & 0x7fff_ffff, fits);
        places.entry(id).and_modify(|p| if fits > p.3 { *p = new }).or_insert(new);
    }
    Some(())
}
unsafe fn open(wic: &IWICImagingFactory, b: &[u8], as_: &GUID, each: u32) -> Result<Picture> {
    let s = wic.CreateStream()?;
    s.InitializeFromMemory(b)?;
    let f = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    f.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 || w > 512 || h > 512 { return Err(Error::from_hresult(HRESULT(-1))) }
    let c = wic.CreateFormatConverter()?;
    c.Initialize(&f, as_, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut d = vec![0; (w * h * each) as usize];
    c.CopyPixels(std::ptr::null(), w * each, &mut d)?;
    Ok((w, h, d))
}
fn load(wic: &IWICImagingFactory, p: Place) -> Option<Picture> {
    if p.2 > 1 << 20 { return None }
    let b = part(&mut File::open(path(p.0 as usize)?).ok()?, p.1 as u64, p.2 as usize)?;
    let (w, h, mut d) = unsafe { open(wic, &b, &GUID_WICPixelFormat32bppBGRA, 4) }.ok()?;
    if let Some(i) = b[..b.len().min(64)].windows(4).position(|x| x == b"ALFA") {
        let n = u32::from_be_bytes(b.get(i + 4..i + 8)?.try_into().ok()?) as usize;
        let (aw, ah, a) = unsafe { open(wic, b.get(i + 8..(i + 8).checked_add(n)?)?, &GUID_WICPixelFormat8bppGray, 1) }.ok()?;
        for y in 0..h { for x in 0..w { d[((y * w + x) * 4 + 3) as usize] = a[(y * ah / h * aw + x * aw / w) as usize]; } }
    }
    // a few things only have the yellow block that stands for a missing picture
    let (mut seen, mut yellow) = (0, 0);
    for q in d.chunks_exact(4).filter(|q| q[3] > 200) { seen += 1; if q[0] < 60 && q[1] > 150 && q[2] > 160 { yellow += 1; } }
    if yellow * 10 > seen * 8 { return None }
    for q in d.chunks_exact_mut(4) { for k in 0..3 { q[k] = (q[k] as u32 * q[3] as u32 / 255) as u8; } }
    Some((w, h, d))
}
/// The picture of a thing, or `None` if the game has none.
pub fn with<R>(wic: &IWICImagingFactory, id: u64, f: impl FnOnce(&Picture) -> R) -> Option<R> {
    let mut g = KNOWN.lock().ok()?;
    let k = g.get_or_insert_with(|| {
        let mut places = HashMap::new();
        for i in 0..FILES.len() { list(i, &mut places); }
        crate::log(&format!("pictures of things: {}", places.len()));
        Known { places, made: HashMap::new() }
    });
    if k.made.len() > 300 { k.made.clear(); }
    let place = k.places.get(&id).copied();
    k.made.entry(id).or_insert_with(|| load(wic, place?)).as_ref().map(f)
}
