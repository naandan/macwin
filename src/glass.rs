//! "Liquid Glass" material. DWM blur does not work for layered windows on every machine,
//! so we blur the desktop wallpaper ourselves and let each glass surface show the part of
//! it that lies underneath, slightly magnified (lens), tinted, with sheen and edge highlights.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;

use tiny_skia::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{Config, GlassCfg};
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

/// Never an icon: Explorer hands one out while it has no thumbnail yet.
fn picture(p: &str) -> Option<Pixmap> {
    crate::sys::picture(p, 1600).map(|x| x.0).or_else(|| util::thumbnail(p, 1600)).filter(|pm| pm.data().chunks_exact(4).step_by(97).all(|p| p[3] == 255))
}

fn load_wallpaper() -> Option<Pixmap> {
    let is_image = |p: &str| {
        let l = p.to_ascii_lowercase();
        [".jpg", ".jpeg", ".png", ".bmp", ".webp", ".jfif", ".gif", ".tif", ".tiff"].iter().any(|e| l.ends_with(e))
    };
    if let Some(p) = wallpaper_spi().filter(|p| is_image(p) && Path::new(p).exists()) {
        if let Some(pm) = picture(&p) {
            return Some(pm);
        }
    }
    // The transcoded copy is always the current wallpaper (JPEG without an extension).
    let tmp = std::env::temp_dir().join("macwin_wallpaper.jpg");
    std::fs::copy(transcoded(), &tmp).ok()?;
    picture(&tmp.to_string_lossy())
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

/// Blur level → (downscale factor, box radius at that scale).
fn blur_params(blur: f32) -> (i32, i32) {
    let phys = blur.clamp(0.0, 100.0) * 0.64;
    let div = if blur < 1.0 {
        1
    } else if blur < 10.0 {
        2
    } else if blur < 50.0 {
        4
    } else {
        8
    };
    (div, if blur < 1.0 { 0 } else { ((phys / div as f32).round() as i32).max(1) })
}

/// Wallpaper scaled to cover the monitor at 1/`div` resolution, blurred and re-saturated.
fn build(img: &Icon, mon: RECT, blur: f32, vibrancy: f32) -> Option<Backdrop> {
    let (mw, mh) = (mon.right - mon.left, mon.bottom - mon.top);
    let (div, radius) = blur_params(blur);
    let (tw, th) = ((mw / div).max(8) as u32, (mh / div).max(8) as u32);
    let mut small = Pixmap::new(tw, th)?;
    let cover = |p: &Pixmap| (tw as f32 / p.width() as f32).max(th as f32 / p.height() as f32);
    let big = img.level(f32::MAX);
    let img = img.level(big.width() as f32 * cover(big));
    let k = cover(img);
    // "Fill" placement: cover the monitor, centred.
    let tx = (tw as f32 - img.width() as f32 * k) / 2.0;
    let ty = (th as f32 - img.height() as f32 * k) / 2.0;
    let shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::from_row(k, 0.0, 0.0, k, tx, ty));
    let paint = Paint { shader, ..Default::default() };
    small.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, tw as f32, th as f32)?, &paint, Transform::identity(), None);
    if radius > 0 {
        box_blur(&mut small, radius, 3);
    }
    let sat = (vibrancy / 100.0).clamp(0.0, 2.0);
    for p in small.data_mut().chunks_exact_mut(4) {
        let a = p[3] as f32;
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        let f = |c: f32| (l + (c - l) * sat).clamp(0.0, a) as u8;
        p[0] = f(r);
        p[1] = f(g);
        p[2] = f(b);
    }
    Some(Backdrop { pm: small, rect: (mon.left, mon.top, mw, mh) })
}

/// Glass of one kind of surface: the wallpaper at its blur level plus the tint strength.
#[derive(Clone, Default)]
pub struct Material {
    pub bd: Option<Rc<Backdrop>>,
    /// 0..1
    pub opacity: f32,
}

#[derive(Clone, Default)]
pub struct Materials {
    pub dock: Material,
    pub menubar: Material,
    pub cc: Material,
    pub notch: Material,
    pub menus: Material,
    pub widgets: Material,
}

/// Keeps the wallpaper and its blurred versions, so changing a setting doesn't reload it.
#[derive(Default)]
pub struct Store {
    img: Option<Icon>,
    key: String,
    cache: HashMap<(i32, i32, i32), Option<Rc<Backdrop>>>,
}

impl Store {
    /// Reload the wallpaper if it (or the monitor) changed. Returns true when it did.
    pub fn refresh(&mut self, mon: RECT) -> bool {
        let key = format!("{}|{},{},{},{}", wallpaper_key(), mon.left, mon.top, mon.right, mon.bottom);
        if key == self.key {
            return false;
        }
        let img = load_wallpaper().map(Icon::new);
        if img.is_none() && self.img.is_some() && wallpaper_spi().is_some() {
            return false; // still being written: keep the old picture and try again
        }
        self.key = key;
        self.img = img;
        self.cache.clear();
        true
    }

    pub fn set_wallpaper(&mut self, pm: Pixmap) {
        self.img = Some(Icon::new(pm));
        self.cache.clear();
    }

    fn material(&mut self, mon: RECT, g: GlassCfg, vibrancy: f32) -> Material {
        let (div, radius) = blur_params(g.blur);
        let img = self.img.as_ref();
        let bd = self
            .cache
            .entry((div, radius, vibrancy.round() as i32))
            .or_insert_with(|| img.and_then(|i| build(i, mon, g.blur, vibrancy)).map(Rc::new))
            .clone();
        Material { bd, opacity: (g.opacity / 100.0).clamp(0.0, 1.0) }
    }

    pub fn materials(&mut self, mon: RECT, cfg: &Config) -> Materials {
        if self.cache.len() > 24 {
            self.cache.clear();
        }
        let v = cfg.appearance.vibrancy;
        let g = &cfg.glass;
        Materials {
            dock: self.material(mon, g.dock, v),
            menubar: self.material(mon, g.menubar, v),
            cc: self.material(mon, g.control_center, v),
            notch: self.material(mon, g.notch, v),
            menus: self.material(mon, g.menus, v),
            widgets: self.material(mon, g.widgets, v),
        }
    }
}

fn tint(dark: bool) -> Rgba {
    if dark {
        Rgba(26, 26, 29, 255)
    } else {
        Rgba(247, 247, 250, 255)
    }
}

/// Fill `path` with glass. `origin` = the window's screen position (physical).
pub fn fill(cv: &mut Canvas, m: &Material, origin: (i32, i32), path: &tiny_skia::Path, dark: bool, lens: f32) {
    let t = tint(dark);
    match &m.bd {
        Some(b) => {
            cv.backdrop_fill(&b.pm, b.rect, origin, path, lens);
            cv.fill(path, t.alpha(m.opacity));
        }
        // No wallpaper (solid colour desktop): plain translucent panel.
        None => cv.fill(path, t.alpha(0.55 + 0.45 * m.opacity)),
    }
}

/// Glass rounded rect with the thin light edge macOS panels have.
pub fn rrect(cv: &mut Canvas, m: &Material, origin: (i32, i32), x: f32, y: f32, w: f32, h: f32, r: f32, dark: bool) {
    let Some(path) = rrect_path(x, y, w, h, r) else { return };
    fill(cv, m, origin, &path, dark, 1.04);
    edge(cv, x, y, w, h, r, dark);
}

pub fn edge(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, dark: bool) {
    cv.rrect_stroke(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (r - 0.5).max(0.0), 1.0, WHITE.alpha(if dark { 0.17 } else { 0.55 }));
    cv.rrect_stroke(x - 0.3, y - 0.3, w + 0.6, h + 0.6, r + 0.3, 0.6, BLACK.alpha(if dark { 0.45 } else { 0.18 }));
}

/// A lighter glass "chip" drawn on top of a glass panel (tiles, buttons).
pub fn chip(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, dark: bool, hover: bool) {
    let (base, over, line) = if dark { (0.09, 0.15, 0.09) } else { (0.52, 0.80, 0.55) };
    cv.rrect(x, y, w, h, r, WHITE.alpha(if hover { over } else { base }));
    cv.rrect_stroke(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, WHITE.alpha(line));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_grows_with_the_setting() {
        assert_eq!(blur_params(0.0).1, 0);
        let mut last = 0;
        for b in 0..=100 {
            let (div, r) = blur_params(b as f32);
            assert!(div * r + 4 >= last, "blur {b} got weaker");
            last = last.max(div * r);
        }
    }

    #[test]
    fn backdrop_covers_the_monitor() {
        let mut st = Store::default();
        let mut pm = Pixmap::new(400, 300).unwrap();
        pm.fill(Color::from_rgba8(200, 40, 40, 255));
        st.set_wallpaper(pm);
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        for blur in [0.0, 5.0, 30.0, 100.0] {
            let m = st.material(mon, GlassCfg { blur, opacity: 50.0 }, 100.0);
            let b = m.bd.unwrap();
            assert!(b.pm.data().chunks_exact(4).all(|p| p[3] == 255));
        }
    }
}
