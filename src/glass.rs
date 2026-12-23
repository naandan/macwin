//! "Liquid Glass" material. DWM blur does not work for layered windows on every machine,
//! so we blur the desktop wallpaper ourselves and let each glass surface show the part of
//! it that lies underneath, slightly magnified (lens), tinted, with sheen and edge highlights.

use std::ffi::c_void;
use std::path::Path;

use tiny_skia::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::util;

pub struct Backdrop {
    pub pm: Pixmap,
    /// Screen rect (left, top, w, h) in physical pixels.
    pub rect: (i32, i32, i32, i32),
}

fn wallpaper_spi() -> Option<String> {
    let mut buf = [0u16; 520];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let s = String::from_utf16_lossy(&buf[..n]);
    (!s.is_empty()).then_some(s)
}

fn transcoded() -> String {
    std::env::var("APPDATA").unwrap_or_default() + r"\Microsoft\Windows\Themes\TranscodedWallpaper"
}

/// Changes whenever the wallpaper changes (path + modification time).
pub fn wallpaper_key() -> String {
    let mtime = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default();
    let spi = wallpaper_spi().unwrap_or_default();
    format!("{spi}|{}|{}", mtime(&spi), mtime(&transcoded()))
}

fn load_wallpaper() -> Option<Pixmap> {
    let is_image = |p: &str| {
        let l = p.to_ascii_lowercase();
        [".jpg", ".jpeg", ".png", ".bmp", ".webp", ".jfif", ".gif", ".tif", ".tiff"].iter().any(|e| l.ends_with(e))
    };
    if let Some(p) = wallpaper_spi().filter(|p| is_image(p) && Path::new(p).exists()) {
        if let Some(pm) = util::load_icon(&p, 1600, true) {
            return Some(pm);
        }
    }
    // The transcoded copy is always the current wallpaper (JPEG without an extension).
    let tmp = std::env::temp_dir().join("macwin_wallpaper.jpg");
    std::fs::copy(transcoded(), &tmp).ok()?;
    util::load_icon(&tmp.to_string_lossy(), 1600, true)
}

fn box_blur(pm: &mut Pixmap, r: i32, passes: usize) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    let mut tmp = vec![0u8; data.len()];
    for _ in 0..passes {
        for horizontal in [true, false] {
            let (outer, inner) = if horizontal { (h, w) } else { (w, h) };
            for o in 0..outer {
                let idx = |i: i32| -> usize {
                    let i = i.clamp(0, inner - 1);
                    (if horizontal { o * w + i } else { i * w + o }) as usize * 4
                };
                let mut acc = [0i32; 4];
                for i in -r..=r {
                    let p = idx(i);
                    for c in 0..4 {
                        acc[c] += data[p + c] as i32;
                    }
                }
                let n = 2 * r + 1;
                for i in 0..inner {
                    let p = idx(i);
                    for c in 0..4 {
                        tmp[p + c] = (acc[c] / n) as u8;
                    }
                    let (add, sub) = (idx(i + r + 1), idx(i - r));
                    for c in 0..4 {
                        acc[c] += data[add + c] as i32 - data[sub + c] as i32;
                    }
                }
            }
            data.copy_from_slice(&tmp);
        }
    }
}

/// Blurred, saturated, screen-sized (at 1/8 resolution) copy of the wallpaper.
pub fn build(mon: RECT) -> Option<Backdrop> {
    let img = load_wallpaper()?;
    let (mw, mh) = (mon.right - mon.left, mon.bottom - mon.top);
    let (tw, th) = (((mw / 8).max(8)) as u32, ((mh / 8).max(8)) as u32);
    let mut small = Pixmap::new(tw, th)?;
    // "Fill" placement: cover the monitor, centred.
    let k = (tw as f32 / img.width() as f32).max(th as f32 / img.height() as f32);
    let tx = (tw as f32 - img.width() as f32 * k) / 2.0;
    let ty = (th as f32 - img.height() as f32 * k) / 2.0;
    let shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, Transform::from_row(k, 0.0, 0.0, k, tx, ty));
    let paint = Paint { shader, ..Default::default() };
    small.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, tw as f32, th as f32)?, &paint, Transform::identity(), None);
    box_blur(&mut small, 3, 3);
    // Vibrancy: boost saturation like Apple's materials.
    for p in small.data_mut().chunks_exact_mut(4) {
        let a = p[3] as f32;
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        let sat = 1.45;
        let f = |c: f32| (l + (c - l) * sat).clamp(0.0, a) as u8;
        p[0] = f(r);
        p[1] = f(g);
        p[2] = f(b);
    }
    Some(Backdrop { pm: small, rect: (mon.left, mon.top, mw, mh) })
}

/// How strongly the glass is tinted.
#[derive(Clone, Copy)]
pub enum Tint {
    /// Bars and docks: mostly clear.
    Clear,
    /// Panels with lots of text (Control Center, widgets).
    Regular,
}

/// Draw a glass rounded rect. `origin` = the window's screen position (physical).
pub fn rrect(cv: &mut Canvas, bd: Option<&Backdrop>, origin: (i32, i32), x: f32, y: f32, w: f32, h: f32, r: f32, dark: bool, tint: Tint) {
    let Some(path) = rrect_path(x, y, w, h, r) else { return };
    match bd {
        Some(b) => cv.backdrop_fill(&b.pm, b.rect, origin, &path, 1.06),
        None => cv.rrect(x, y, w, h, r, if dark { Rgba(44, 44, 50, 235) } else { Rgba(236, 236, 242, 240) }),
    }
    let t = match (tint, dark) {
        (Tint::Clear, true) => BLACK.alpha(0.22),
        (Tint::Clear, false) => WHITE.alpha(0.30),
        (Tint::Regular, true) => Rgba(18, 18, 22, 255).alpha(0.48),
        (Tint::Regular, false) => WHITE.alpha(0.55),
    };
    cv.rrect(x, y, w, h, r, t);
    // Sheen on the upper half.
    let sheen = if dark { 0.10 } else { 0.28 };
    cv.rrect_vgrad(x, y, w, h * 0.6, r, WHITE.alpha(sheen), WHITE.alpha(0.0));
    // Specular edge: bright on top, faint at the bottom.
    let (top, bottom) = if dark { (WHITE.alpha(0.42), WHITE.alpha(0.07)) } else { (WHITE.alpha(0.95), WHITE.alpha(0.25)) };
    cv.rrect_stroke_vgrad(x + 0.6, y + 0.6, w - 1.2, h - 1.2, (r - 0.6).max(0.0), 1.2, top, bottom);
    // Hairline outside for definition on bright backgrounds.
    cv.rrect_stroke(x - 0.4, y - 0.4, w + 0.8, h + 0.8, r + 0.4, 0.8, BLACK.alpha(if dark { 0.35 } else { 0.10 }));
}

/// A lighter glass "chip" drawn on top of a glass panel (tiles, buttons).
pub fn chip(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, dark: bool, hover: bool) {
    let base = if dark { WHITE.alpha(if hover { 0.16 } else { 0.09 }) } else { WHITE.alpha(if hover { 0.75 } else { 0.50 }) };
    cv.rrect(x, y, w, h, r, base);
    let (top, bottom) = if dark { (WHITE.alpha(0.22), WHITE.alpha(0.03)) } else { (WHITE.alpha(0.9), WHITE.alpha(0.2)) };
    cv.rrect_stroke_vgrad(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, top, bottom);
}
