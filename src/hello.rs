//! The handwritten "hello" that greets the user in the notch, drawn as one growing pen stroke.

use crate::gfx::*;

/// Height of the drawing's own coordinate space.
pub const H: f32 = 66.0;

/// One continuous stroke: start point, then cubic segments (c1, c2, end).
const START: (f32, f32) = (4.0, 58.0);
const CURVE: [[f32; 6]; 21] = [
    // h
    [13.0, 50.0, 27.0, 26.0, 26.0, 12.0],
    [25.0, 4.0, 18.0, 5.0, 17.0, 15.0],
    [16.0, 30.0, 14.5, 45.0, 14.0, 60.0],
    [16.0, 46.0, 22.0, 34.0, 29.0, 34.0],
    [36.0, 34.0, 33.0, 46.0, 32.0, 52.0],
    [31.0, 59.0, 35.0, 61.5, 41.0, 58.0],
    // e
    [49.0, 53.0, 58.0, 45.0, 57.0, 38.0],
    [56.0, 32.0, 46.5, 33.0, 45.5, 45.0],
    [44.5, 57.0, 51.0, 62.0, 59.0, 59.0],
    // l
    [69.0, 54.0, 80.0, 27.0, 79.0, 13.0],
    [78.0, 4.0, 71.0, 5.0, 70.0, 16.0],
    [69.0, 30.0, 67.0, 45.0, 69.0, 53.0],
    [70.5, 61.0, 76.0, 61.5, 81.0, 57.0],
    // l
    [91.0, 49.0, 101.0, 27.0, 100.0, 13.0],
    [99.0, 4.0, 92.0, 5.0, 91.0, 16.0],
    [90.0, 30.0, 88.0, 45.0, 90.0, 53.0],
    [91.5, 61.0, 98.0, 61.0, 103.0, 53.0],
    // o
    [106.0, 40.0, 112.0, 34.0, 119.0, 34.0],
    [128.0, 34.5, 129.0, 46.0, 126.0, 52.0],
    [122.0, 62.0, 107.0, 63.0, 106.0, 50.0],
    [105.5, 36.0, 124.0, 33.0, 141.0, 37.0],
];

fn points() -> Vec<(f32, f32)> {
    let mut v = vec![START];
    let mut p = START;
    for [ax, ay, bx, by, x, y] in CURVE {
        for i in 1..=14 {
            let t = i as f32 / 14.0;
            let u = 1.0 - t;
            let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            v.push((f(p.0, ax, bx, x), f(p.1, ay, by, y)));
        }
        p = (x, y);
    }
    v
}

/// Optical centre: halfway between the middle of the outline and the centre of the ink. The
/// thin tails and tall loops would otherwise make the word look off-centre.
const CX: f32 = 70.0;
const CY: f32 = 36.2;

/// Draw the first `progress` (0..1) of the word, scaled to height `h`, centred at (cx, cy).
pub fn draw(cv: &mut Canvas, cx: f32, cy: f32, h: f32, progress: f32) {
    let pts = points();
    let k = h / H;
    let map = |p: (f32, f32)| (cx + (p.0 - CX) * k, cy + (p.1 - CY) * k);
    let total: f32 = pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    let mut left = total * progress.clamp(0.0, 1.0);
    for w in pts.windows(2) {
        if left <= 0.0 {
            break;
        }
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        let t = (left / len.max(0.001)).min(1.0);
        left -= len;
        let end = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        let (a, b) = (map(w[0]), map(end));
        cv.line(a.0, a.1, b.0, b.1, 5.2 * k, WHITE);
    }
}
