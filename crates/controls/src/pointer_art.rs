//! The plug-in's own cursor (`[mouse] cursor = vice`): an arrow with a broad head, a violet to
//! pink to orange gradient, a white outline, a thin purple border and a soft shadow. Drawn at the
//! window's scale (Windows' own arrow stays 32 pixels on a 4K picture), from a signed distance to
//! its outline, 4 x 4 samples a pixel, so its edges are smooth at any size.

use alloc::vec::Vec;

/// The cursor's size in pixels for a picture `height` pixels high: 24 at 1080, larger above, in
/// steps of 4.
pub fn size_for(height: i32) -> u32 {
    let s = (24.0 * height.max(0) as f32 / 1080.0 + 0.5) as u32;
    (s.clamp(24, 72) + 2) / 4 * 4
}

fn sqrt(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut x = f32::from_bits((v.to_bits() >> 1) + 0x1FBD_1DF5);
    for _ in 0..3 {
        x = 0.5 * (x + v / x);
    }
    x
}

/// Distance from `p` to a capsule from `a` to `b` of radius `r` (negative inside).
fn capsule(p: (f32, f32), a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
    let (pa, ba) = ((p.0 - a.0, p.1 - a.1), (b.0 - a.0, b.1 - a.1));
    let h = ((pa.0 * ba.0 + pa.1 * ba.1) / (ba.0 * ba.0 + ba.1 * ba.1)).clamp(0.0, 1.0);
    let (x, y) = (pa.0 - ba.0 * h, pa.1 - ba.1 * h);
    sqrt(x * x + y * y) - r
}

/// The Vice arrow: a broad head, a short wide tail.
const VICE: [(f32, f32); 7] = [(5.0, 3.0), (5.4, 22.4), (11.2, 17.8), (17.4, 27.6), (20.8, 24.6), (16.1, 16.9), (21.7, 16.4)];
const VICE_HOT: (f32, f32) = (5.0, 3.0);
/// The white outline and the purple border beyond it (32nds).
const VICE_WHITE: f32 = 1.55;
const VICE_BORDER: f32 = 0.75;
/// The gradient along the arrow, tip to tail: violet, magenta, pink, orange, amber.
const VICE_STOPS: [(f32, (f32, f32, f32)); 5] = [
    (0.0, (0.42, 0.27, 0.96)),
    (0.32, (0.80, 0.22, 0.80)),
    (0.55, (0.99, 0.27, 0.58)),
    (0.80, (1.0, 0.52, 0.26)),
    (1.0, (1.0, 0.74, 0.28)),
];
const VICE_PURPLE: (f32, f32, f32) = (0.40, 0.13, 0.55);

fn vice_shape(p: (f32, f32)) -> f32 {
    let n = VICE.len();
    let mut d = f32::MAX;
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (VICE[i], VICE[(i + n - 1) % n]);
        d = d.min(capsule(p, a, b, 0.0));
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    // Corners softened a little.
    (if inside { -d } else { d }) - 0.25
}

/// One sample of the Vice arrow: colour and alpha (straight).
fn vice_sample(p: (f32, f32), aa: f32) -> ((f32, f32, f32), f32) {
    let d = vice_shape(p);
    let cover = |e: f32| ((aa - e) / (2.0 * aa)).clamp(0.0, 1.0);
    let fill = cover(d);
    let white = cover(d - VICE_WHITE);
    let border = cover(d - VICE_WHITE - VICE_BORDER);
    // Along the arrow from the tip (down and right).
    let t = (((p.0 - 5.0) * 0.55 + (p.1 - 3.0) * 0.83) / 26.0).clamp(0.0, 1.0);
    let mut g = VICE_STOPS[0].1;
    for w in VICE_STOPS.windows(2) {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t >= t0 && t <= t1 {
            let k = (t - t0) / (t1 - t0);
            g = (c0.0 + (c1.0 - c0.0) * k, c0.1 + (c1.1 - c0.1) * k, c0.2 + (c1.2 - c0.2) * k);
        }
    }
    // Layers from the outside in: the border, the white, the gradient.
    let mut c = VICE_PURPLE;
    c = (c.0 + (1.0 - c.0) * white / border.max(1e-6).min(1.0), c.1 + (1.0 - c.1) * white / border.max(1e-6).min(1.0), c.2 + (1.0 - c.2) * white / border.max(1e-6).min(1.0));
    let k = if white > 0.0 { fill / white } else { 0.0 };
    c = (c.0 + (g.0 - c.0) * k, c.1 + (g.1 - c.1) * k, c.2 + (g.2 - c.2) * k);
    let a = border;
    // The soft shadow below right.
    let ds = vice_shape((p.0 - 0.9, p.1 - 1.5)) - VICE_WHITE - VICE_BORDER;
    let shadow = ((2.6 - ds) / 5.2).clamp(0.0, 1.0);
    let shadow = shadow * shadow * 0.42;
    let out = a + shadow * (1.0 - a);
    if out <= 0.0 {
        return ((0.0, 0.0, 0.0), 0.0);
    }
    ((c.0 * a / out, c.1 * a / out, c.2 * a / out), out)
}

/// The cursor: `size` x `size` pixels, `0xAARRGGBB`, top row first (4 x 4 samples a pixel); and
/// the hot spot in pixels.
pub fn draw(size: u32) -> (Vec<u32>, (u16, u16)) {
    let unit = 32.0 / size as f32;
    const N: u32 = 4;
    let mut px = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..N {
                for sx in 0..N {
                    let p = ((x as f32 + (sx as f32 + 0.5) / N as f32) * unit, (y as f32 + (sy as f32 + 0.5) / N as f32) * unit);
                    let (c, al) = vice_sample(p, unit / N as f32 * 0.5);
                    r += c.0 * al;
                    g += c.1 * al;
                    b += c.2 * al;
                    a += al;
                }
            }
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            let un = |v: f32| if a > 0.0 { v / a } else { 0.0 };
            px.push(q(a / (N * N) as f32) << 24 | q(un(r)) << 16 | q(un(g)) << 8 | q(un(b)));
        }
    }
    (px, ((VICE_HOT.0 / unit) as u16, (VICE_HOT.1 / unit) as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_the_picture() {
        assert_eq!(size_for(1080), 24);
        assert_eq!(size_for(1440), 32);
        assert_eq!(size_for(2160), 48);
        assert_eq!(size_for(600), 24);
        assert_eq!(size_for(10_000), 72);
    }

    #[test]
    fn the_arrow_is_solid_with_its_gradient_outline_and_a_clear_corner() {
        for size in [24, 32, 48] {
            let (px, hot) = draw(size);
            if let Some(dir) = std::env::var_os("TK_CURSOR_DUMP") {
                let out: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
                let _ = std::fs::write(alloc::format!("{}/vice{size}.bgra", dir.to_string_lossy()), out);
            }
            assert_eq!(px.len(), (size * size) as usize);
            let s = size as f32 / 32.0;
            let at = |x: f32, y: f32| px[((y * s) as u32 * size + (x * s) as u32) as usize];
            let (near_tip, near_tail) = (at(7.5, 8.0), at(16.5, 24.0));
            assert_eq!(near_tip >> 24, 0xFF, "{size}: solid near the tip");
            assert_eq!(near_tail >> 24, 0xFF, "{size}: solid in the tail");
            // Violet (more blue than green) near the tip, orange (more red, less blue) in the tail.
            assert!(near_tip & 0xFF > (near_tip >> 8) & 0xFF, "{size}: violet near the tip ({near_tip:08x})");
            assert!(near_tail & 0xFF < (near_tail >> 16) & 0xFF, "{size}: orange in the tail ({near_tail:08x})");
            // Left of the head's edge: the white outline.
            let row = (12.0 * s) as u32;
            let first = (0..size).position(|x| px[(row * size + x) as usize] >> 24 > 0xE0).unwrap() as u32;
            let white = (first..first + 3).map(|x| px[(row * size + x) as usize] & 0xFF).max().unwrap();
            assert!(white > 0xC0, "{size}: the white outline ({white:02x})");
            assert_eq!(px[(size - 1) as usize] >> 24, 0, "{size}: the top right clear");
            assert_eq!(hot, ((VICE_HOT.0 * s) as u16, (VICE_HOT.1 * s) as u16));
        }
    }
}
