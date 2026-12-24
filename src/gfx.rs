//! Software rendering: tiny-skia for shapes/images, fontdue for text.
//! All drawing coordinates are *logical* (DPI-independent); the canvas scales them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba(r, g, b, 255)
    }
    pub fn alpha(self, f: f32) -> Self {
        Rgba(self.0, self.1, self.2, (self.3 as f32 * f.clamp(0.0, 1.0)).round() as u8)
    }
    pub fn mix(self, o: Rgba, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgba(l(self.0, o.0), l(self.1, o.1), l(self.2, o.2), l(self.3, o.3))
    }
    fn color(self) -> Color {
        Color::from_rgba8(self.0, self.1, self.2, self.3)
    }
}

pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
pub const GREEN: Rgba = Rgba::rgb(48, 209, 88);
pub const RED: Rgba = Rgba::rgb(255, 69, 58);

/// macOS accent colours (System Settings > Appearance).
pub const ACCENTS: [(&str, Rgba); 8] = [
    ("blue", Rgba::rgb(10, 122, 255)),
    ("purple", Rgba::rgb(165, 80, 167)),
    ("pink", Rgba::rgb(247, 79, 158)),
    ("red", Rgba::rgb(255, 82, 87)),
    ("orange", Rgba::rgb(247, 130, 27)),
    ("yellow", Rgba::rgb(240, 175, 0)),
    ("green", Rgba::rgb(98, 186, 70)),
    ("graphite", Rgba::rgb(140, 140, 144)),
];

thread_local! {
    static ACCENT: Cell<Rgba> = const { Cell::new(ACCENTS[0].1) };
    static SHADOW: Cell<f32> = const { Cell::new(1.0) };
    static SEGOE: Cell<bool> = const { Cell::new(false) };
}

/// Global look shared by every surface (all painting happens on the UI thread).
pub fn set_style(a: &crate::config::AppearanceCfg) {
    ACCENT.with(|c| c.set(ACCENTS.iter().find(|(n, _)| *n == a.accent).unwrap_or(&ACCENTS[0]).1));
    SHADOW.with(|c| c.set((a.shadow / 100.0).clamp(0.0, 2.0)));
    let segoe = a.font == "segoe";
    if SEGOE.with(|c| c.replace(segoe)) != segoe {
        ENGINE.with(|e| *e.borrow_mut() = None);
    }
}

pub fn accent() -> Rgba {
    ACCENT.with(|c| c.get())
}

/// Text / fill colours of the current theme.
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub text: Rgba,
    pub sub: Rgba,
    /// Neutral control fill (off buttons, slider tracks).
    pub fill: Rgba,
    pub hover: Rgba,
    pub sep: Rgba,
}

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            dark,
            text: WHITE.alpha(0.95),
            sub: WHITE.alpha(0.58),
            fill: WHITE.alpha(0.16),
            hover: WHITE.alpha(0.10),
            sep: WHITE.alpha(0.13),
        }
    } else {
        Theme {
            dark,
            text: Rgba(24, 24, 27, 255),
            sub: BLACK.alpha(0.56),
            fill: BLACK.alpha(0.11),
            hover: BLACK.alpha(0.06),
            sep: BLACK.alpha(0.12),
        }
    }
}

/// Font weight / family selector.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum W {
    Regular,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

type Glyph = Rc<(Metrics, Vec<u8>)>;

struct Engine {
    fonts: Vec<Font>,
    regular: usize,
    semibold: Option<usize>,
    bold: Option<usize>,
    fallbacks: Vec<usize>,
    cache: HashMap<(usize, char, u32), Glyph>,
}

fn load_font(fonts: &mut Vec<Font>, dir: &str, names: &[&str]) -> Option<usize> {
    names.iter().find_map(|n| add_font(fonts, std::fs::read(format!("{dir}{n}")).ok()?))
}

fn add_font(fonts: &mut Vec<Font>, bytes: impl std::ops::Deref<Target = [u8]>) -> Option<usize> {
    fonts.push(Font::from_bytes(bytes, FontSettings::default()).ok()?);
    Some(fonts.len() - 1)
}

/// Inter (SIL OFL 1.1), the closest freely licensed match to the macOS system font.
const INTER: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
];

impl Engine {
    fn load() -> Engine {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
        let mut fonts = Vec::new();
        let mut segoe = None;
        if SEGOE.with(|c| c.get()) {
            segoe = load_font(&mut fonts, &dir, &["segoeui.ttf"]);
        }
        let (regular, semibold, bold) = match segoe {
            Some(r) => (r, load_font(&mut fonts, &dir, &["seguisb.ttf"]), load_font(&mut fonts, &dir, &["segoeuib.ttf"])),
            None => {
                let mut f = |i: usize| add_font(&mut fonts, INTER[i]);
                (f(0).expect("bundled font"), f(1), f(2))
            }
        };
        // Scripts Inter doesn't cover come from the Windows fonts.
        let fallbacks = ["segoeui.ttf", "seguisym.ttf", "msyh.ttc", "malgun.ttf", "YuGothR.ttc", "LeelawUI.ttf", "Nirmala.ttf"]
            .iter()
            .filter_map(|n| load_font(&mut fonts, &dir, &[n]))
            .collect();
        Engine { fonts, regular, semibold, bold, fallbacks, cache: HashMap::new() }
    }

    fn pick(&self, c: char, w: W) -> usize {
        let primary = match w {
            W::Regular => self.regular,
            W::Semibold => self.semibold.unwrap_or(self.regular),
            W::Bold => self.bold.or(self.semibold).unwrap_or(self.regular),
        };
        if c == ' ' || self.fonts[primary].lookup_glyph_index(c) != 0 {
            return primary;
        }
        for &f in &self.fallbacks {
            if self.fonts[f].lookup_glyph_index(c) != 0 {
                return f;
            }
        }
        primary
    }

    fn glyph(&mut self, font: usize, c: char, px: f32) -> Glyph {
        let q = (px * 4.0).round() as u32;
        if let Some(g) = self.cache.get(&(font, c, q)) {
            return g.clone();
        }
        let (m, mut bmp) = self.fonts[font].rasterize(c, q as f32 / 4.0);
        // Slight gamma boost so light text on dark glass doesn't look thin.
        for v in bmp.iter_mut() {
            *v = ((*v as f32 / 255.0).powf(0.8) * 255.0).round() as u8;
        }
        let g = Rc::new((m, bmp));
        if self.cache.len() > 4000 {
            self.cache.clear();
        }
        self.cache.insert((font, c, q), g.clone());
        g
    }

    fn measure(&mut self, text: &str, px: f32, w: W) -> f32 {
        text.chars()
            .map(|c| {
                let f = self.pick(c, w);
                self.glyph(f, c, px).0.advance_width
            })
            .sum()
    }

    /// Draw text with its baseline at (x, baseline), physical pixels.
    fn draw(&mut self, pm: &mut Pixmap, text: &str, x: f32, baseline: f32, px: f32, w: W, col: Rgba) {
        let mut pen = x;
        for c in text.chars() {
            let f = self.pick(c, w);
            let g = self.glyph(f, c, px);
            let (m, bmp) = (&g.0, &g.1);
            let left = pen + m.xmin as f32;
            let top = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
            // Quarter-pixel horizontal positioning keeps the letter spacing even.
            let q = (left * 4.0).round() / 4.0;
            blit_coverage(pm, bmp, m.width, m.height, q.floor() as i32, top, q - q.floor(), col);
            pen += m.advance_width;
        }
    }
}

fn blit_coverage(pm: &mut Pixmap, bmp: &[u8], gw: usize, gh: usize, left: i32, top: i32, frac: f32, col: Rgba) {
    let f = (frac * 256.0) as u32;
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let data = pm.data_mut();
    for gy in 0..gh as i32 {
        let py = top + gy;
        if py < 0 || py >= ph {
            continue;
        }
        for gx in 0..gw as i32 + (f > 0) as i32 {
            let px = left + gx;
            if px < 0 || px >= pw {
                continue;
            }
            let at = |x: i32| if x < 0 || x >= gw as i32 { 0 } else { bmp[gy as usize * gw + x as usize] as u32 };
            let cov = (at(gx) * (256 - f) + at(gx - 1) * f) >> 8;
            if cov == 0 {
                continue;
            }
            let a = cov * col.3 as u32 / 255;
            if a == 0 {
                continue;
            }
            let inv = 255 - a;
            let i = ((py * pw + px) * 4) as usize;
            data[i] = ((col.0 as u32 * a + data[i] as u32 * inv) / 255) as u8;
            data[i + 1] = ((col.1 as u32 * a + data[i + 1] as u32 * inv) / 255) as u8;
            data[i + 2] = ((col.2 as u32 * a + data[i + 2] as u32 * inv) / 255) as u8;
            data[i + 3] = (a + data[i + 3] as u32 * inv / 255).min(255) as u8;
        }
    }
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        if e.is_none() {
            *e = Some(Engine::load());
        }
        f(e.as_mut().unwrap())
    })
}

pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    corners_path(x, y, w, h, [r; 4])
}

/// Rounded rect with a radius per corner: top-left, top-right, bottom-right, bottom-left.
pub fn corners_path(x: f32, y: f32, w: f32, h: f32, r: [f32; 4]) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let [a, b, c, d] = r.map(|r| r.min(w / 2.0).min(h / 2.0).max(0.0));
    let k = 1.0 - 0.552_284_8;
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + a, y);
    pb.line_to(x1 - b, y);
    pb.cubic_to(x1 - b * k, y, x1, y + b * k, x1, y + b);
    pb.line_to(x1, y1 - c);
    pb.cubic_to(x1, y1 - c * k, x1 - c * k, y1, x1 - c, y1);
    pb.line_to(x + d, y1);
    pb.cubic_to(x + d * k, y1, x, y1 - d * k, x, y1 - d);
    pb.line_to(x, y + a);
    pb.cubic_to(x, y + a * k, x + a * k, y, x + a, y);
    pb.close();
    pb.finish()
}

/// macOS-style squircle (superellipse, n = 5).
pub fn squircle_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (cx, cy, a, b) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    let e = 2.0 / 5.0;
    let steps = 120;
    let mut pb = PathBuilder::new();
    for i in 0..steps {
        let t = i as f32 / steps as f32 * std::f32::consts::TAU;
        let (s, c) = t.sin_cos();
        let px = cx + a * c.signum() * c.abs().powf(e);
        let py = cy + b * s.signum() * s.abs().powf(e);
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    pb.finish()
}

fn solid(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.color());
    p.anti_alias = true;
    p
}

pub struct Canvas {
    pub pm: Pixmap,
    pub s: f32,
}

impl Canvas {
    pub fn new(w: f32, h: f32, s: f32) -> Canvas {
        let pw = ((w * s).ceil() as u32).max(1);
        let ph = ((h * s).ceil() as u32).max(1);
        Canvas { pm: Pixmap::new(pw, ph).expect("pixmap"), s }
    }

    fn ts(&self) -> Transform {
        Transform::from_scale(self.s, self.s)
    }

    pub fn clear(&mut self) {
        self.pm.fill(Color::TRANSPARENT);
    }

    pub fn fill(&mut self, p: &Path, c: Rgba) {
        let ts = self.ts();
        self.pm.fill_path(p, &solid(c), FillRule::Winding, ts, None);
    }

    pub fn stroke(&mut self, p: &Path, width: f32, c: Rgba) {
        let ts = self.ts();
        let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        self.pm.stroke_path(p, &solid(c), &st, ts, None);
    }

    /// Vertical gradient over the bounds of `p`.
    pub fn fill_vgrad(&mut self, p: &Path, top: Rgba, bottom: Rgba) {
        let b = p.bounds();
        let Some(shader) = LinearGradient::new(
            Point::from_xy(b.x(), b.top()),
            Point::from_xy(b.x(), b.bottom()),
            vec![GradientStop::new(0.0, top.color()), GradientStop::new(1.0, bottom.color())],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let ts = self.ts();
        self.pm.fill_path(p, &paint, FillRule::Winding, ts, None);
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        if c.3 == 0 {
            return;
        }
        if let Some(p) = rrect_path(x, y, w, h, r) {
            let ts = self.ts();
            self.pm.fill_path(&p, &solid(c), FillRule::Winding, ts, None);
        }
    }

    pub fn rrect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba) {
        if let Some(p) = rrect_path(x, y, w, h, r) {
            let ts = self.ts();
            let st = Stroke { width, ..Default::default() };
            self.pm.stroke_path(&p, &solid(c), &st, ts, None);
        }
    }

    pub fn rrect_vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Rgba, bottom: Rgba) {
        if let Some(p) = rrect_path(x, y, w, h, r) {
            self.fill_vgrad(&p, top, bottom);
        }
    }

    pub fn squircle_vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, top: Rgba, bottom: Rgba) {
        if let Some(p) = squircle_path(x, y, w, h) {
            self.fill_vgrad(&p, top, bottom);
        }
    }

    pub fn squircle_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, c: Rgba) {
        if let Some(p) = squircle_path(x, y, w, h) {
            let ts = self.ts();
            let st = Stroke { width, ..Default::default() };
            self.pm.stroke_path(&p, &solid(c), &st, ts, None);
        }
    }

    /// Soft shadow for a squircle tile.
    pub fn squircle_shadow(&mut self, x: f32, y: f32, w: f32, h: f32, blur: f32, alpha: f32, dy: f32) {
        let alpha = alpha * SHADOW.with(|c| c.get());
        let n = 6;
        for i in 0..n {
            let t = (i + 1) as f32 / n as f32;
            let e = blur * (1.0 - t);
            let a = alpha / n as f32 * (0.4 + t);
            if let Some(p) = squircle_path(x - e, y - e + dy, w + 2.0 * e, h + 2.0 * e) {
                let ts = self.ts();
                self.pm.fill_path(&p, &solid(BLACK.alpha(a)), FillRule::Winding, ts, None);
            }
        }
    }

    /// Fill `path` (logical) with a screen-space backdrop image.
    /// `bd_rect` = screen rect (physical) the backdrop covers, `origin` = this window's screen position.
    /// `lens` > 1 magnifies around the path's centre, like light bending through glass.
    pub fn backdrop_fill(&mut self, bd: &Pixmap, bd_rect: (i32, i32, i32, i32), origin: (i32, i32), path: &Path, lens: f32) {
        let s = self.s;
        let sx = bd_rect.2 as f32 / bd.width() as f32 / s;
        let sy = bd_rect.3 as f32 / bd.height() as f32 / s;
        let tx = (bd_rect.0 - origin.0) as f32 / s;
        let ty = (bd_rect.1 - origin.1) as f32 / s;
        let b = path.bounds();
        let (cx, cy) = (b.x() + b.width() / 2.0, b.y() + b.height() / 2.0);
        let ts = Transform::from_row(sx * lens, 0.0, 0.0, sy * lens, cx + (tx - cx) * lens, cy + (ty - cy) * lens);
        let shader = Pattern::new(bd.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, ts);
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let t = self.ts();
        self.pm.fill_path(path, &paint, FillRule::Winding, t, None);
    }

    /// Composite another canvas of the same size, clipped to `path` (logical).
    pub fn layer(&mut self, other: &Pixmap, path: &Path, opacity: f32) {
        let k = 1.0 / self.s;
        let shader = Pattern::new(other.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, opacity.clamp(0.0, 1.0), Transform::from_scale(k, k));
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let t = self.ts();
        self.pm.fill_path(path, &paint, FillRule::Winding, t, None);
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(p) = pb.finish() {
            let ts = self.ts();
            let st = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
            self.pm.stroke_path(&p, &solid(c), &st, ts, None);
        }
    }

    /// Arc stroke; angles in radians, 0 = 12 o'clock, clockwise.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, c: Rgba) {
        if sweep.abs() < 0.001 {
            return;
        }
        let steps = ((sweep.abs() * r / 2.0).ceil() as usize).clamp(8, 360);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let a = start + sweep * i as f32 / steps as f32;
            let (px, py) = (cx + r * a.sin(), cy - r * a.cos());
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(p) = pb.finish() {
            let ts = self.ts();
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.pm.stroke_path(&p, &solid(c), &st, ts, None);
        }
    }

    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Rgba) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        pb.close();
        if let Some(p) = pb.finish() {
            let ts = self.ts();
            self.pm.fill_path(&p, &solid(c), FillRule::Winding, ts, None);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            let ts = self.ts();
            self.pm.fill_path(&p, &solid(c), FillRule::Winding, ts, None);
        }
    }

    /// Cheap soft shadow: stacked translucent rounded rects.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, blur: f32, alpha: f32, dy: f32) {
        let alpha = alpha * SHADOW.with(|c| c.get());
        let n = 14;
        for i in 0..n {
            let t = (i + 1) as f32 / n as f32;
            let e = blur * (1.0 - t);
            let a = alpha / n as f32 * (0.4 + t);
            self.rrect(x - e, y - e + dy, w + 2.0 * e, h + 2.0 * e, r + e, BLACK.alpha(a));
        }
    }

    pub fn image(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32) {
        if let Some(p) = rrect_path(x, y, w, h, r) {
            self.image_path(img, &p, x, y, w, h, opacity);
        }
    }

    /// Draw an icon, picking the mip level closest to its size on screen.
    pub fn icon(&mut self, img: &Icon, x: f32, y: f32, sz: f32, opacity: f32) {
        self.image(img.level(sz * self.s), x, y, sz, sz, 0.0, opacity);
    }

    /// Image stretched over (x, y, w, h), clipped to `p`.
    pub fn image_path(&mut self, img: &Pixmap, p: &Path, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        let sx = w / img.width() as f32;
        let sy = h / img.height() as f32;
        let shader = Pattern::new(
            img.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bicubic,
            opacity.clamp(0.0, 1.0),
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
        );
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let ts = self.ts();
        self.pm.fill_path(p, &paint, FillRule::Winding, ts, None);
    }

    pub fn measure(&self, text: &str, size: f32, w: W) -> f32 {
        let s = self.s;
        with_engine(|e| e.measure(text, size * s, w)) / s
    }

    /// Draws text; returns its logical width.
    pub fn text(&mut self, x: f32, baseline: f32, text: &str, size: f32, w: W, c: Rgba, align: Align) -> f32 {
        let s = self.s;
        let pm = &mut self.pm;
        with_engine(|e| {
            let width = e.measure(text, size * s, w);
            let px = match align {
                Align::Left => x * s,
                Align::Center => x * s - width / 2.0,
                Align::Right => x * s - width,
            };
            e.draw(pm, text, px, baseline * s, size * s, w, c);
            width / s
        })
    }

    /// Text truncated with an ellipsis to fit `max_w`.
    pub fn text_fit(&mut self, x: f32, baseline: f32, text: &str, size: f32, w: W, c: Rgba, max_w: f32) {
        let t = self.elide(text, size, w, max_w);
        self.text(x, baseline, &t, size, w, c, Align::Left);
    }

    pub fn elide(&self, text: &str, size: f32, w: W, max_w: f32) -> String {
        if self.measure(text, size, w) <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut n = chars.len();
        while n > 0 {
            n -= 1;
            let s: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
            if self.measure(&s, size, w) <= max_w {
                return s;
            }
        }
        "…".into()
    }
}

/// Build a pixmap from premultiplied BGRA pixels (Windows DIB / WinRT layout).
pub fn pixmap_from_bgra(bgra: &[u8], w: u32, h: u32, force_opaque: bool) -> Option<Pixmap> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for p in bgra.chunks_exact(4) {
        let a = if force_opaque { 255 } else { p[3] };
        rgba.extend_from_slice(&[p[2].min(a), p[1].min(a), p[0].min(a), a]);
    }
    Pixmap::from_vec(rgba, IntSize::from_wh(w, h)?)
}

/// Critically-damped-ish spring used for the island's fluid resizing.
#[derive(Clone, Copy, Default, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    pub fn new(x: f32) -> Self {
        Spring { x, v: 0.0 }
    }
    /// Returns true while still moving.
    pub fn step(&mut self, target: f32, dt: f32, k: f32, c: f32) -> bool {
        let mut t = dt;
        while t > 0.0 {
            let h = t.min(1.0 / 240.0);
            let a = k * (target - self.x) - c * self.v;
            self.v += a * h;
            self.x += self.v * h;
            t -= h;
        }
        if (target - self.x).abs() < 0.05 && self.v.abs() < 0.5 {
            self.x = target;
            self.v = 0.0;
            false
        } else {
            true
        }
    }
}

/// Exponential approach; returns true while still moving.
pub fn approach(cur: &mut f32, target: f32, dt: f32, speed: f32) -> bool {
    let n = *cur + (target - *cur) * (1.0 - (-speed * dt).exp());
    if (n - target).abs() < 0.002 {
        let moved = *cur != target;
        *cur = target;
        moved
    } else {
        *cur = n;
        true
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Half-size copy (2x2 box filter on premultiplied pixels).
pub fn halve(src: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (src.width() / 2, src.height() / 2);
    let mut out = Pixmap::new(w.max(1), h.max(1))?;
    if w == 0 || h == 0 {
        return None;
    }
    let sw = src.width() as usize * 4;
    let d = src.data();
    for (i, o) in out.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        let p = y * 2 * sw + x * 8;
        for c in 0..4 {
            o[c] = ((d[p + c] as u32 + d[p + 4 + c] as u32 + d[p + sw + c] as u32 + d[p + sw + 4 + c] as u32 + 2) / 4) as u8;
        }
    }
    Some(out)
}

/// An image with pre-filtered smaller versions, so shrinking it stays smooth.
#[derive(Clone)]
pub struct Icon(Arc<Vec<Pixmap>>);

impl Icon {
    pub fn new(pm: Pixmap) -> Icon {
        let mut v = vec![pm];
        while v.last().is_some_and(|p| p.width() >= 48 && p.height() >= 48) {
            let Some(h) = halve(v.last().unwrap()) else { break };
            v.push(h);
        }
        Icon(Arc::new(v))
    }

    /// Smallest level that is still at least `px` wide.
    pub fn level(&self, px: f32) -> &Pixmap {
        self.0.iter().rev().find(|p| p.width() as f32 >= px * 0.95).unwrap_or(&self.0[0])
    }
}
