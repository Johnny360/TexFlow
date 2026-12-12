//! Seamless (tileable) texture creation.
//!
//! Uses a cross-fade of the overlapping borders: the end of the image is blended into its
//! start, so the right edge flows into the left edge (and/or bottom into top). Works on the whole
//! layer or only on a region, which is how a trim sheet with several strips (wall, windows, roof…)
//! is made tileable strip by strip.

use image::{RgbaImage, imageops};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
    Both,
}

impl Axis {
    pub fn label(self) -> &'static str {
        match self {
            Axis::Horizontal => "Horizontal",
            Axis::Vertical => "Vertical",
            Axis::Both => tr!("Both", "Ambos"),
        }
    }
    pub fn h(self) -> bool {
        matches!(self, Axis::Horizontal | Axis::Both)
    }
    pub fn v(self) -> bool {
        matches!(self, Axis::Vertical | Axis::Both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamlessParams {
    pub axis: Axis,
    /// Fraction of the size used for blending (0.02..0.5).
    pub overlap: f32,
    /// Scale the result back to the original size (otherwise it gets smaller by the overlap).
    pub keep_size: bool,
}

impl Default for SeamlessParams {
    fn default() -> Self {
        Self { axis: Axis::Horizontal, overlap: 0.15, keep_size: true }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn blend_h(src: &RgbaImage, overlap: f32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w < 4 {
        return src.clone();
    }
    let ov = ((w as f32 * overlap).round() as u32).clamp(1, w / 2);
    let tw = w - ov;
    let mut out = RgbaImage::new(tw, h);
    for y in 0..h {
        for x in 0..tw {
            let p = if x < ov {
                let t = smooth((x as f32 + 0.5) / ov as f32);
                lerp(src.get_pixel(tw + x, y).0, src.get_pixel(x, y).0, t)
            } else {
                src.get_pixel(x, y).0
            };
            out.put_pixel(x, y, image::Rgba(p));
        }
    }
    out
}

fn lerp(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let mut o = [0u8; 4];
    for i in 0..4 {
        o[i] = (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    }
    o
}

/// Makes `src` tileable along the chosen axis.
pub fn make_seamless(src: &RgbaImage, p: SeamlessParams) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut img = src.clone();
    if p.axis.h() {
        img = blend_h(&img, p.overlap);
    }
    if p.axis.v() {
        img = imageops::rotate90(&blend_h(&imageops::rotate270(&img), p.overlap));
    }
    if p.keep_size && img.dimensions() != (w, h) {
        img = imageops::resize(&img, w, h, imageops::FilterType::CatmullRom);
    }
    img
}

/// Shifts the image with wrap-around (handy to check or paint over seams).
pub fn offset_wrap(src: &RgbaImage, dx: i32, dy: i32) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(w, h);
    for (x, y, p) in src.enumerate_pixels() {
        let nx = (x as i32 + dx).rem_euclid(w as i32) as u32;
        let ny = (y as i32 + dy).rem_euclid(h as i32) as u32;
        out.put_pixel(nx, ny, *p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_edges_match() {
        // A gradient is the worst case for tiling: left = black, right = white.
        let src = RgbaImage::from_fn(100, 4, |x, _| {
            let v = (x * 255 / 99) as u8;
            image::Rgba([v, v, v, 255])
        });
        let out = make_seamless(&src, SeamlessParams { keep_size: false, ..Default::default() });
        let w = out.width();
        let left = out.get_pixel(0, 0).0[0] as i32;
        let right = out.get_pixel(w - 1, 0).0[0] as i32;
        // Neighbouring pixels across the seam differ by about one gradient step, not 255.
        assert!((left - right).abs() <= 8, "left={left} right={right}");
    }
}
