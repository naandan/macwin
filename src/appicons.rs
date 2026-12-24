//! Built-in app icons: original artwork in the macOS icon language (squircle, soft gradient,
//! one bold object) for the apps Windows ships with, and a tile treatment for all others.
//! Everything is rendered once to a pixmap; the Dock then only scales it.

use std::f32::consts::TAU;

use tiny_skia::Pixmap;

use crate::gfx::*;
use crate::symbols::{path, Sym};

const PX: f32 = 256.0;

const fn c(hex: u32) -> Rgba {
    Rgba::rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Icon for a process, or None when we have no artwork for it.
pub fn for_process(exe: &str) -> Option<Icon> {
    let art: fn(&mut Canvas) = match exe {
        "explorer.exe" => files,
        "notepad.exe" => notes,
        "calculatorapp.exe" | "calc.exe" | "calculator.exe" => calculator,
        "systemsettings.exe" | "control.exe" => settings,
        "windowsterminal.exe" | "wt.exe" | "cmd.exe" | "powershell.exe" | "pwsh.exe" | "conhost.exe" => terminal,
        "taskmgr.exe" => activity,
        "photos.exe" | "microsoft.photos.exe" => photos,
        "windowscamera.exe" => camera,
        "mspaint.exe" | "paintapp.exe" => paint,
        "winstore.app.exe" => store,
        "olk.exe" | "hxoutlook.exe" => mail,
        "hxcalendarappimm.exe" => calendar,
        "microsoft.media.player.exe" | "wmplayer.exe" => music,
        "snippingtool.exe" | "screenclippinghost.exe" => screenshot,
        "time.exe" => clock,
        _ => return None,
    };
    Some(render(art))
}

fn render(art: fn(&mut Canvas)) -> Icon {
    // Art is drawn on a 100x100 grid.
    let mut cv = Canvas::new(100.0, 100.0, PX / 100.0);
    art(&mut cv);
    // Rim light: bright on top, slightly dark at the bottom.
    cv.squircle_stroke(0.6, 0.6, 98.8, 98.8, 1.0, WHITE.alpha(0.22));
    Icon::new(cv.pm)
}

pub fn launchpad() -> Icon {
    render(draw_launchpad)
}
pub fn control_center() -> Icon {
    render(draw_control)
}
pub fn trash() -> Icon {
    let mut cv = Canvas::new(100.0, 100.0, PX / 100.0);
    draw_trash(&mut cv);
    Icon::new(cv.pm)
}
/// MacWin's own icon (About window, dialogs).
pub fn macwin() -> Icon {
    render(draw_macwin)
}
pub fn power(kind: Sym, top: Rgba, bottom: Rgba) -> Icon {
    let mut cv = Canvas::new(100.0, 100.0, PX / 100.0);
    cv.squircle_vgrad(0.0, 0.0, 100.0, 100.0, top, bottom);
    cv.sym(50.0, 50.0, kind, 56.0, WHITE);
    cv.squircle_stroke(0.6, 0.6, 98.8, 98.8, 1.0, WHITE.alpha(0.22));
    Icon::new(cv.pm)
}

fn base(cv: &mut Canvas, top: u32, bottom: u32) {
    cv.squircle_vgrad(0.0, 0.0, 100.0, 100.0, c(top), c(bottom));
}

fn soft(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32) {
    for i in 0..6 {
        let e = i as f32 * 0.9;
        cv.rrect(x - e, y - e + 2.0, w + 2.0 * e, h + 2.0 * e, r + e, BLACK.alpha(0.045));
    }
}

fn files(cv: &mut Canvas) {
    base(cv, 0x6fd0ff, 0x1673f0);
    // Back of the folder with its tab, a sheet of paper, then the front.
    soft(cv, 17.0, 28.0, 66.0, 48.0, 7.0);
    if let Some(p) = path("M17 33 C17 29.5 19.5 27 23 27 L38 27 C40.5 27 42 28 43.5 30 L46 33.4 L77 33.4 C80.5 33.4 83 36 83 39.4 L83 70 L17 70 Z") {
        cv.fill_vgrad(&p, c(0xdff1ff), c(0x9fd0fb));
    }
    cv.rrect(23.0, 37.5, 54.0, 20.0, 2.5, WHITE);
    cv.rrect_vgrad(17.0, 43.0, 66.0, 34.0, 6.5, c(0xffffff), c(0xcfe6fd));
    cv.rrect(41.0, 66.5, 18.0, 3.4, 1.7, c(0x5aa9f2));
}

fn notes(cv: &mut Canvas) {
    base(cv, 0xffffff, 0xf1f1ee);
    if let Some(sq) = squircle_path(0.0, 0.0, 100.0, 100.0) {
        // Yellow header clipped to the squircle.
        let mut top = Canvas::new(100.0, 100.0, cv.s);
        top.rrect_vgrad(0.0, 0.0, 100.0, 28.0, 0.0, c(0xffdc55), c(0xf9bd12));
        cv.layer(&top.pm, &sq, 1.0);
    }
    cv.rrect(0.6, 28.0, 98.8, 1.0, 0.0, BLACK.alpha(0.16));
    for i in 0..9 {
        cv.circle(12.0 + i as f32 * 9.5, 34.5, 1.3, BLACK.alpha(0.22));
    }
    for i in 0..3 {
        let y = 49.0 + i as f32 * 14.0;
        cv.rrect(14.0, y, if i == 2 { 44.0 } else { 72.0 }, 2.6, 1.3, BLACK.alpha(0.20));
    }
}

fn calculator(cv: &mut Canvas) {
    base(cv, 0x5b5b61, 0x2a2a2e);
    cv.rrect_vgrad(16.0, 14.0, 68.0, 20.0, 4.5, c(0xcfe0d4), c(0xa9c2b1));
    cv.text(79.0, 30.0, "42", 17.0, W::Semibold, c(0x26332b), Align::Right);
    for row in 0..3 {
        for col in 0..4 {
            let (x, y) = (16.0 + col as f32 * 17.8, 41.0 + row as f32 * 16.2);
            let (t, b) = if col == 3 { (0xffb340, 0xf58a07) } else { (0xb9b9bf, 0x8b8b92) };
            cv.rrect_vgrad(x, y, 14.6, 13.0, 4.0, c(t), c(b));
        }
    }
}

fn settings(cv: &mut Canvas) {
    base(cv, 0xe9e9ee, 0x9b9ba3);
    cv.circle(50.0, 52.0, 37.0, BLACK.alpha(0.16));
    cv.circle(50.0, 50.0, 37.0, c(0x5a5a62));
    // Outer cog.
    for i in 0..30 {
        let (s, co) = (i as f32 / 30.0 * TAU).sin_cos();
        cv.line(50.0 + s * 31.0, 50.0 - co * 31.0, 50.0 + s * 34.5, 50.0 - co * 34.5, 3.4, c(0xe2e2e8));
    }
    cv.arc(50.0, 50.0, 28.0, 0.0, TAU - 0.0001, 7.0, c(0xe2e2e8));
    for i in 0..3 {
        let (s, co) = (i as f32 / 3.0 * TAU).sin_cos();
        cv.line(50.0, 50.0, 50.0 + s * 26.0, 50.0 - co * 26.0, 6.0, c(0xe2e2e8));
    }
    cv.circle(50.0, 50.0, 10.5, c(0xe2e2e8));
    cv.circle(50.0, 50.0, 4.6, c(0x5a5a62));
}

fn terminal(cv: &mut Canvas) {
    base(cv, 0xd9d9de, 0x8e8e96);
    if let Some(p) = squircle_path(4.5, 4.5, 91.0, 91.0) {
        cv.fill_vgrad(&p, c(0x33343a), c(0x101114));
    }
    if let Some(p) = path("M21 27 L34 38 L21 49") {
        cv.stroke(&p, 5.4, WHITE);
    }
    cv.line(41.0, 50.0, 57.0, 50.0, 5.4, WHITE);
}

fn activity(cv: &mut Canvas) {
    base(cv, 0x3a3b41, 0x121317);
    for i in 1..5 {
        cv.line(8.0, i as f32 * 20.0, 92.0, i as f32 * 20.0, 0.7, WHITE.alpha(0.12));
        cv.line(i as f32 * 20.0, 8.0, i as f32 * 20.0, 92.0, 0.7, WHITE.alpha(0.12));
    }
    if let Some(p) = path("M8 56 L27 56 L34 42 L43 74 L54 22 L63 64 L69 52 L75 56 L92 56") {
        cv.stroke(&p, 8.0, c(0x35e06a).alpha(0.22));
        cv.stroke(&p, 3.8, c(0x4bf07c));
    }
}

fn photos(cv: &mut Canvas) {
    base(cv, 0xffffff, 0xf0f0f3);
    let petals = [0xf9a21b, 0xf4d91c, 0x8fce3c, 0x3dbb9d, 0x3f9be8, 0x7a68d8, 0xd05fb0, 0xf0584e];
    for (i, col) in petals.into_iter().enumerate() {
        let (s, co) = (i as f32 / 8.0 * TAU).sin_cos();
        cv.line(50.0 + s * 18.0, 50.0 - co * 18.0, 50.0 + s * 27.0, 50.0 - co * 27.0, 19.0, c(col).alpha(0.80));
    }
}

fn camera(cv: &mut Canvas) {
    base(cv, 0xe4e4e9, 0xaaaab2);
    soft(cv, 16.0, 32.0, 68.0, 42.0, 10.0);
    cv.rrect(37.0, 25.0, 26.0, 14.0, 5.0, c(0x3b3b41));
    cv.rrect_vgrad(16.0, 31.0, 68.0, 43.0, 10.0, c(0x55555c), c(0x26262a));
    cv.circle(50.0, 52.5, 16.5, c(0xd7d7dd));
    cv.circle(50.0, 52.5, 13.8, c(0x141519));
    cv.circle(50.0, 52.5, 9.0, c(0x2b4f86));
    cv.circle(46.0, 48.5, 3.2, WHITE.alpha(0.75));
    cv.circle(75.0, 39.5, 2.4, c(0xffd23c));
}

fn paint(cv: &mut Canvas) {
    base(cv, 0xffffff, 0xeaeaf0);
    // Palette.
    if let Some(p) = path("M50 18 C28 18 13 33 13 51 C13 69 28 83 48 83 C56 83 58 78 56 72 C54 66 58 61 65 61 L74 61 C82 61 87 56 87 48 C87 31 71 18 50 18 Z") {
        cv.fill_vgrad(&p, c(0xe9b97f), c(0xc98d4c));
    }
    for (x, y, col) in [(31.0, 47.0, 0xff4b45), (41.0, 32.0, 0xffc21a), (58.0, 29.5, 0x3cc75a), (73.0, 41.0, 0x2f8df5), (34.0, 65.0, 0x9a56dc)] {
        cv.circle(x, y, 6.4, c(col));
    }
}

fn store(cv: &mut Canvas) {
    base(cv, 0x35c3ff, 0x1766f0);
    if let Some(p) = path("M36 38 L36 33 C36 25 42 19 50 19 C58 19 64 25 64 33 L64 38") {
        cv.stroke(&p, 5.0, WHITE);
    }
    cv.rrect_vgrad(22.0, 36.0, 56.0, 43.0, 9.0, c(0xffffff), c(0xdcecff));
    if let Some(p) = path("M44 47 L62 57.5 L44 68 Z") {
        cv.fill(&p, c(0x1f7bf4));
        cv.stroke(&p, 3.0, c(0x1f7bf4));
    }
}

fn mail(cv: &mut Canvas) {
    base(cv, 0x4fc3ff, 0x1a63ee);
    soft(cv, 16.0, 29.0, 68.0, 44.0, 7.0);
    cv.rrect_vgrad(16.0, 29.0, 68.0, 44.0, 7.0, c(0xffffff), c(0xe3eefb));
    if let Some(p) = path("M19 33 L45 53.5 C48 56 52 56 55 53.5 L81 33") {
        cv.stroke(&p, 3.0, c(0x8fb9ea));
    }
}

fn calendar(cv: &mut Canvas) {
    base(cv, 0xffffff, 0xf3f3f5);
    let t = crate::util::clock();
    const D: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    cv.text(50.0, 27.0, D[(t.wday as usize).min(6)], 15.0, W::Semibold, c(0xff3b30), Align::Center);
    cv.text(50.0, 78.0, &t.day.to_string(), 58.0, W::Regular, c(0x1c1c1e), Align::Center);
}

fn music(cv: &mut Canvas) {
    base(cv, 0xff6b7d, 0xf5213f);
    cv.sym(49.0, 49.0, Sym::Music, 62.0, WHITE);
}

fn screenshot(cv: &mut Canvas) {
    base(cv, 0x6a6b73, 0x2c2d32);
    cv.sym(50.0, 50.0, Sym::Viewfinder, 62.0, WHITE);
}

fn clock(cv: &mut Canvas) {
    base(cv, 0x2e2e33, 0x0c0c0e);
    cv.circle(50.0, 50.0, 40.0, WHITE);
    for i in 0..12 {
        let (s, co) = (i as f32 / 12.0 * TAU).sin_cos();
        cv.line(50.0 + s * 33.0, 50.0 - co * 33.0, 50.0 + s * 36.0, 50.0 - co * 36.0, 2.4, c(0x1c1c1e));
    }
    cv.line(50.0, 50.0, 36.0, 35.0, 4.4, c(0x1c1c1e));
    cv.line(50.0, 50.0, 71.0, 37.0, 3.4, c(0x1c1c1e));
    cv.line(46.0, 41.0, 60.0, 74.0, 1.6, c(0xff9500));
    cv.circle(50.0, 50.0, 3.2, c(0xff9500));
}

fn draw_launchpad(cv: &mut Canvas) {
    base(cv, 0xeef0f5, 0xb9bfcc);
    let cols = [0xff5f57, 0xffbd2e, 0x33c748, 0x2f8df5, 0xa65fe0, 0xff4f8b, 0x35c5e8, 0xff9320, 0x7d8596];
    for (i, col) in cols.into_iter().enumerate() {
        let (x, y) = (18.5 + (i % 3) as f32 * 22.5, 18.5 + (i / 3) as f32 * 22.5);
        cv.rrect(x, y + 1.0, 18.0, 18.0, 5.2, BLACK.alpha(0.14));
        cv.rrect_vgrad(x, y, 18.0, 18.0, 5.2, c(col).mix(WHITE, 0.22), c(col));
    }
}

fn draw_control(cv: &mut Canvas) {
    base(cv, 0xa3a3ab, 0x5c5c65);
    let (x, w, h) = (20.0, 60.0, 25.0);
    cv.rrect(x, 22.0, w, h, h / 2.0, WHITE.alpha(0.34));
    cv.circle(x + h / 2.0, 22.0 + h / 2.0, 9.8, WHITE);
    cv.rrect(x, 53.0, w, h, h / 2.0, WHITE);
    cv.circle(x + w - h / 2.0, 53.0 + h / 2.0, 9.8, c(0x66666f));
}

fn draw_trash(cv: &mut Canvas) {
    // A translucent wire bin rather than a squircle, like the one at the end of the macOS Dock.
    for i in 0..5 {
        cv.rrect(24.0 - i as f32, 88.0 + i as f32 * 0.4, 52.0 + 2.0 * i as f32, 5.0, 2.5, BLACK.alpha(0.05));
    }
    if let Some(p) = path("M19 17 L81 17 L74.5 86 C74 90 71 92.5 67 92.5 L33 92.5 C29 92.5 26 90 25.5 86 Z") {
        cv.fill_vgrad(&p, Rgba(250, 251, 253, 225), Rgba(196, 201, 210, 235));
        cv.stroke(&p, 1.2, Rgba(255, 255, 255, 190));
    }
    for i in 0..7 {
        let t = i as f32 / 6.0;
        let (x0, x1) = (27.0 + 46.0 * t, 32.0 + 36.0 * t);
        cv.line(x0, 27.0, x1, 85.0, 1.8, Rgba(120, 127, 140, 120));
    }
    for y in [40.0, 55.0, 70.0] {
        let d = (y - 17.0) * 0.095;
        cv.line(21.5 + d, y, 78.5 - d, y, 1.3, Rgba(120, 127, 140, 90));
    }
    cv.rrect_vgrad(15.0, 9.0, 70.0, 10.0, 5.0, c(0xffffff), c(0xc6cbd4));
    cv.rrect_stroke(15.5, 9.5, 69.0, 9.0, 4.5, 1.0, BLACK.alpha(0.10));
}

fn draw_macwin(cv: &mut Canvas) {
    base(cv, 0x7a5cff, 0x1c8dff);
    cv.rrect_vgrad(15.0, 22.0, 70.0, 48.0, 7.0, c(0xffffff), c(0xdfe9ff));
    cv.rrect(15.0, 22.0, 70.0, 9.0, 4.0, c(0x20233a));
    cv.rrect(39.0, 26.0, 22.0, 9.0, 4.0, c(0x20233a));
    cv.rrect(25.0, 55.0, 50.0, 11.0, 4.0, c(0x9fb4e8));
    for (i, col) in [0xff5f57, 0xffbd2e, 0x33c748, 0x2f8df5].into_iter().enumerate() {
        cv.rrect(29.0 + i as f32 * 11.4, 57.2, 7.4, 6.6, 2.0, c(col));
    }
    cv.rrect(44.0, 70.0, 12.0, 8.0, 0.0, c(0xc9d8fb));
    cv.rrect(33.0, 77.0, 34.0, 3.8, 1.9, WHITE);
}

/// Bounds of the visible pixels and how much of that box is opaque.
fn visible(pm: &Pixmap) -> Option<(u32, u32, u32, u32, f32)> {
    let (w, h) = (pm.width(), pm.height());
    let d = pm.data();
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0u32);
    for y in 0..h {
        for x in 0..w {
            if d[((y * w + x) * 4 + 3) as usize] > 40 {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
                n += 1;
            }
        }
    }
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1, y1, n as f32 / ((x1 - x0) * (y1 - y0)) as f32))
}

/// Put a Windows icon on a macOS squircle. Icons that already fill a square are cropped to
/// the squircle, everything else is trimmed and centred on a light tile.
pub fn tile(img: &Pixmap) -> Icon {
    let mut cv = Canvas::new(100.0, 100.0, PX / 100.0);
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let (x0, y0, x1, y1, cover) = visible(img).unwrap_or((0, 0, img.width(), img.height(), 0.0));
    let (bw, bh) = ((x1 - x0) as f32, (y1 - y0) as f32);
    let square = (bw / bh - 1.0).abs() < 0.04;
    let full = square && cover > 0.93;
    // A full icon covers the tile even if it is a touch narrower than it is high.
    let k = if full { 101.0 / bw.min(bh) } else { 70.0 / bw.max(bh) };
    let (x, y) = (50.0 - (x0 as f32 + bw / 2.0) * k, 50.0 - (y0 as f32 + bh / 2.0) * k);
    // The pattern repeats its outermost pixels: without an empty rim, icons that touch the
    // edge of their bitmap would be smeared over the tile as stripes.
    let rim = if full { 0 } else { 2u32 };
    let mut padded = Pixmap::new(img.width() + 2 * rim, img.height() + 2 * rim).expect("icon size");
    padded.draw_pixmap(rim as i32, rim as i32, img.as_ref(), &Default::default(), Default::default(), None);
    let (img, iw, ih, x, y) = (&padded, iw + 2.0 * rim as f32, ih + 2.0 * rim as f32, x - rim as f32 * k, y - rim as f32 * k);
    if let Some(sq) = squircle_path(0.0, 0.0, 100.0, 100.0) {
        cv.fill_vgrad(&sq, c(0xffffff), c(0xe6e7ec));
        cv.image_path(img, &sq, x, y, iw * k, ih * k, 1.0);
    }
    cv.squircle_stroke(0.5, 0.5, 99.0, 99.0, 1.0, BLACK.alpha(0.08));
    Icon::new(cv.pm)
}

/// Fallback when an app has no icon at all: its initial.
pub fn letter(name: &str) -> Icon {
    let mut cv = Canvas::new(100.0, 100.0, PX / 100.0);
    base(&mut cv, 0x9aa6bd, 0x5a667f);
    let l: String = name.chars().take(1).collect::<String>().to_uppercase();
    cv.text(50.0, 69.0, &l, 54.0, W::Semibold, WHITE, Align::Center);
    Icon::new(cv.pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_trims_and_fills() {
        // Small off-centre blob: ends up centred on a white tile.
        let mut pm = Pixmap::new(64, 64).unwrap();
        for y in 4..14 {
            for x in 4..24 {
                pm.data_mut()[((y * 64 + x) * 4) as usize..][..4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let t = tile(&pm);
        let l = t.level(PX);
        let px = |x: u32, y: u32| l.pixel(x, y).unwrap();
        assert!(px(128, 128).red() > 200 && px(128, 128).green() < 80);
        assert!(px(128, 40).green() > 200);
        assert_eq!(px(0, 0).alpha(), 0);
    }

    /// Pixels of the tile that belong to neither the icon nor the empty tile.
    fn stripes(img: &Pixmap) -> usize {
        let blank = tile(&Pixmap::new(img.width(), img.height()).unwrap());
        let t = tile(img);
        let (t, blank) = (t.level(PX), blank.level(PX));
        let (w, h) = (img.width(), img.height());
        let (x0, y0, x1, y1, cover) = visible(img).unwrap();
        let (bw, bh) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let full = (bw / bh - 1.0).abs() < 0.04 && cover > 0.93;
        let k = if full { 101.0 / bw.min(bh) } else { 70.0 / bw.max(bh) } * PX / 100.0;
        // Where the whole bitmap ends up, and a little for smoothing.
        let left = PX / 2.0 - (x0 as f32 + bw / 2.0) * k;
        let top = PX / 2.0 - (y0 as f32 + bh / 2.0) * k;
        let m = 2.0 * k + 1.0;
        let inside = |x: f32, y: f32| x > left - m && x < left + w as f32 * k + m && y > top - m && y < top + h as f32 * k + m;
        let mut n = 0;
        for y in 0..t.height() {
            for x in 0..t.width() {
                let (a, b) = (t.pixel(x, y).unwrap(), blank.pixel(x, y).unwrap());
                let d = a.red().abs_diff(b.red()).max(a.green().abs_diff(b.green())).max(a.blue().abs_diff(b.blue()));
                n += (d > 2 && !inside(x as f32, y as f32)) as usize;
            }
        }
        n
    }

    #[test]
    fn no_stripes_whatever_the_shape() {
        let red = Rgba::rgb(220, 30, 30);
        for size in [16.0f32, 32.0, 48.0, 64.0, 192.0, 256.0] {
            for shape in 0..8 {
                let mut cv = Canvas::new(size, size, 1.0);
                let half = size / 2.0;
                match shape {
                    0 => cv.circle(half, half, half, red),
                    1 => cv.rrect(0.0, size * 0.2, size, size * 0.6, 0.0, red),
                    2 => cv.rrect(size * 0.3, 0.0, size * 0.4, size, 0.0, red),
                    3 => cv.rrect(0.0, 0.0, size, size, size * 0.3, red),
                    4 => cv.rrect(0.0, 0.0, half, half, 0.0, red),
                    5 => cv.rrect(0.0, half - 1.0, size, 2.0, 0.0, red),
                    6 => cv.line(0.0, 0.0, size, size, 3.0, red),
                    _ => cv.circle(half, half, half, red.alpha(0.5)),
                }
                assert_eq!(stripes(&cv.pm), 0, "shape {shape} at {size}");
            }
        }
        // Not quite square: still covers the tile from edge to edge.
        let mut cv = Canvas::new(100.0, 100.0, 1.0);
        cv.rrect(0.0, 0.0, 97.0, 100.0, 0.0, red);
        let t = tile(&cv.pm);
        for (x, y) in [(3, 128), (252, 128), (128, 3), (128, 252)] {
            assert!(t.level(PX).pixel(x, y).unwrap().green() < 80, "gap at {x},{y}");
        }
    }

    #[test]
    fn small_icons_in_a_frame_are_noticed() {
        let red = Rgba::rgb(220, 30, 30);
        for size in [96.0f32, 192.0, 256.0] {
            let mut cv = Canvas::new(size, size, 1.0);
            cv.rrect(size / 2.0 - 24.0, size / 2.0 - 24.0, 48.0, 48.0, 0.0, red);
            assert!(!crate::util::framed(&cv.pm));
            cv.rrect_stroke(1.5, 1.5, size - 3.0, size - 3.0, 2.0, 1.0, BLACK.alpha(0.3));
            assert!(crate::util::framed(&cv.pm), "{size}");
            // Ordinary shapes that reach the edges.
            let mut cv = Canvas::new(size, size, 1.0);
            cv.circle(size / 2.0, size / 2.0, size / 2.0, red);
            assert!(!crate::util::framed(&cv.pm));
            let mut cv = Canvas::new(size, size, 1.0);
            cv.rrect(0.0, 0.0, size, size, 8.0, red);
            assert!(!crate::util::framed(&cv.pm));
        }
    }

    /// The real icons of everything installed on this PC.
    #[test]
    fn no_stripes_on_installed_apps() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut paths = Vec::new();
        for (name, id, target) in crate::util::apps_folder() {
            paths.push((name.clone(), format!("shell:AppsFolder\\{id}")));
            paths.extend(target.filter(|t| t.to_ascii_lowercase().ends_with(".exe")).map(|t| (name, t)));
        }
        let mut tiles = Vec::new();
        let mut bad = Vec::new();
        for (name, path) in &paths {
            for size in [96, 192, 256] {
                let Some(pm) = crate::util::load_icon(path, size, false) else { continue };
                if visible(&pm).is_some() && (stripes(&pm) > 0 || crate::util::framed(&pm)) {
                    bad.push(format!("{name} at {size}: {path}"));
                }
                if size == 192 {
                    tiles.push(tile(&pm));
                }
            }
        }
        println!("{} apps and programs, {} icons", paths.len(), tiles.len());
        // All of them on one picture, to look at.
        if let Ok(f) = std::env::var("MACWIN_ICON_SHEET") {
            let mut cv = Canvas::new(20.0 * 52.0, tiles.len().div_ceil(20) as f32 * 52.0, 1.0);
            cv.rrect(0.0, 0.0, 9999.0, 9999.0, 0.0, Rgba::rgb(60, 70, 100));
            for (i, t) in tiles.iter().enumerate() {
                cv.icon(t, (i % 20) as f32 * 52.0 + 2.0, (i / 20) as f32 * 52.0 + 2.0, 48.0, 1.0);
            }
            cv.pm.save_png(f).unwrap();
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn known_apps_have_art() {
        assert!(for_process("explorer.exe").is_some());
        assert!(for_process("chrome.exe").is_none());
    }
}
