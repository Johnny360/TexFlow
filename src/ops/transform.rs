//! Geometry: free transform (scale + rotate), flips, tiling and polygon rasterization.

use image::{GrayImage, ImageBuffer, Luma, Pixel, Rgba, RgbaImage, imageops};

use crate::doc::IRect;

/// Where a transformed layer ends up, in document pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Centre.
    pub cx: f32,
    pub cy: f32,
    /// Size (always positive; flips are separate operations).
    pub w: f32,
    pub h: f32,
    /// Radians, clockwise on screen.
    pub angle: f32,
}

impl Placement {
    pub fn from_rect(r: IRect) -> Self {
        Self { cx: r.x as f32 + r.w as f32 / 2.0, cy: r.y as f32 + r.h as f32 / 2.0, w: r.w as f32, h: r.h as f32, angle: 0.0 }
    }

    /// Local (unrotated, relative to the centre) → document.
    pub fn to_doc(&self, lx: f32, ly: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        (self.cx + lx * c - ly * s, self.cy + lx * s + ly * c)
    }

    /// Document → local (unrotated, relative to the centre).
    pub fn to_local(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (x - self.cx, y - self.cy);
        (dx * c + dy * s, -dx * s + dy * c)
    }

    /// Corners: top-left, top-right, bottom-right, bottom-left.
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (hw, hh) = (self.w / 2.0, self.h / 2.0);
        [self.to_doc(-hw, -hh), self.to_doc(hw, -hh), self.to_doc(hw, hh), self.to_doc(-hw, hh)]
    }

    pub fn is_axis_aligned(&self) -> bool {
        self.angle.rem_euclid(std::f32::consts::TAU).abs() < 1e-4 || (self.angle.rem_euclid(std::f32::consts::TAU) - std::f32::consts::TAU).abs() < 1e-4
    }

    fn scaled_size(&self) -> (u32, u32) {
        (self.w.round().max(1.0) as u32, self.h.round().max(1.0) as u32)
    }

    /// Integer bounds of the result.
    pub fn bounds(&self) -> IRect {
        if self.is_axis_aligned() {
            let (w, h) = self.scaled_size();
            return IRect::new((self.cx - w as f32 / 2.0).round() as i32, (self.cy - h as f32 / 2.0).round() as i32, w as i32, h as i32);
        }
        let c = self.corners();
        let x0 = c.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor() as i32;
        let y0 = c.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() as i32;
        let x1 = c.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as i32;
        let y1 = c.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as i32;
        IRect::new(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
    }
}

/// Bilinear sample with transparent (zero) outside the image.
fn sample<const N: usize>(get: &impl Fn(i32, i32) -> [f32; N], u: f32, v: f32) -> [f32; N] {
    let (x0, y0) = (u.floor() as i32, v.floor() as i32);
    let (fx, fy) = (u - x0 as f32, v - y0 as f32);
    let (a, b, c, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
    let mut o = [0.0; N];
    for i in 0..N {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bot = c[i] + (d[i] - c[i]) * fx;
        o[i] = top + (bot - top) * fy;
    }
    o
}

/// Applies a placement to RGBA pixels. Returns the new image and its top-left position.
pub fn render_rgba(src: &RgbaImage, p: &Placement) -> (RgbaImage, i32, i32) {
    let (sw, sh) = p.scaled_size();
    let scaled = if (sw, sh) == src.dimensions() { src.clone() } else { imageops::resize(src, sw, sh, imageops::FilterType::CatmullRom) };
    let b = p.bounds();
    if p.is_axis_aligned() {
        return (scaled, b.x, b.y);
    }
    // Premultiplied sampling avoids dark fringes along transparent edges.
    let get = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= sw as i32 || y >= sh as i32 {
            return [0.0; 4];
        }
        let q = scaled.get_pixel(x as u32, y as u32).0;
        let a = q[3] as f32 / 255.0;
        [q[0] as f32 * a, q[1] as f32 * a, q[2] as f32 * a, a]
    };
    let out = RgbaImage::from_fn(b.w as u32, b.h as u32, |x, y| {
        let (lx, ly) = p.to_local(b.x as f32 + x as f32 + 0.5, b.y as f32 + y as f32 + 0.5);
        let s = sample(&get, lx + sw as f32 / 2.0 - 0.5, ly + sh as f32 / 2.0 - 0.5);
        if s[3] <= 1e-4 {
            return Rgba([0, 0, 0, 0]);
        }
        Rgba([(s[0] / s[3]).round().clamp(0.0, 255.0) as u8, (s[1] / s[3]).round().clamp(0.0, 255.0) as u8, (s[2] / s[3]).round().clamp(0.0, 255.0) as u8, (s[3] * 255.0).round() as u8])
    });
    (out, b.x, b.y)
}

/// Same as [`render_rgba`] for masks.
pub fn render_gray(src: &GrayImage, p: &Placement) -> GrayImage {
    let (sw, sh) = p.scaled_size();
    let scaled = if (sw, sh) == src.dimensions() { src.clone() } else { imageops::resize(src, sw, sh, imageops::FilterType::CatmullRom) };
    if p.is_axis_aligned() {
        return scaled;
    }
    let b = p.bounds();
    let get = |x: i32, y: i32| -> [f32; 1] {
        if x < 0 || y < 0 || x >= sw as i32 || y >= sh as i32 { [0.0] } else { [scaled.get_pixel(x as u32, y as u32).0[0] as f32] }
    };
    GrayImage::from_fn(b.w as u32, b.h as u32, |x, y| {
        let (lx, ly) = p.to_local(b.x as f32 + x as f32 + 0.5, b.y as f32 + y as f32 + 0.5);
        Luma([sample(&get, lx + sw as f32 / 2.0 - 0.5, ly + sh as f32 / 2.0 - 0.5)[0].round().clamp(0.0, 255.0) as u8])
    })
}

/// Repeats an image to fill `w` x `h` (clones side by side / below).
pub fn tile<P: Pixel>(src: &ImageBuffer<P, Vec<P::Subpixel>>, w: u32, h: u32) -> ImageBuffer<P, Vec<P::Subpixel>> {
    let (sw, sh) = src.dimensions();
    ImageBuffer::from_fn(w.max(1), h.max(1), |x, y| *src.get_pixel(x % sw, y % sh))
}

/// Tiles `src` into a `w`×`h` image whose pixel (0, 0) is source pixel (`ox`, `oy`) (wrapping).
pub fn tile_from<P: Pixel>(src: &ImageBuffer<P, Vec<P::Subpixel>>, ox: u32, oy: u32, w: u32, h: u32) -> ImageBuffer<P, Vec<P::Subpixel>> {
    let (sw, sh) = src.dimensions();
    ImageBuffer::from_fn(w.max(1), h.max(1), |x, y| *src.get_pixel((x + ox) % sw, (y + oy) % sh))
}

/// One axis of "repeat until the canvas is full": a layer at `pos` with `size` px, on a canvas
/// `canvas` px long. Returns (new position, new size, phase into the source) so the copies cover
/// the whole canvas on both sides while the original stays where it is.
pub fn fill_span(pos: i32, size: u32, canvas: u32) -> (i32, u32, u32) {
    let start = pos.min(0);
    let end = (canvas as i32).max(pos + size as i32);
    let phase = (start - pos).rem_euclid(size.max(1) as i32) as u32;
    (start, (end - start).max(1) as u32, phase)
}

/// Rasterizes a closed polygon (document pixels) into an anti-aliased mask.
pub fn fill_polygon(w: u32, h: u32, pts: &[(f32, f32)]) -> GrayImage {
    const SUB: usize = 4;
    let mut cov = vec![0f32; (w * h) as usize];
    if pts.len() < 3 {
        return GrayImage::new(w, h);
    }
    let y_min = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
    let y_max = (pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil().max(0.0) as u32).min(h);
    let mut xs = Vec::new();
    for y in y_min..y_max {
        for s in 0..SUB {
            let sy = y as f32 + (s as f32 + 0.5) / SUB as f32;
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.1 <= sy) != (b.1 <= sy) {
                    xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for span in xs.chunks(2) {
                let [x0, x1] = [span[0].clamp(0.0, w as f32), span.get(1).copied().unwrap_or(span[0]).clamp(0.0, w as f32)];
                if x1 <= x0 {
                    continue;
                }
                let row = (y * w) as usize;
                let (p0, p1) = (x0.floor() as u32, x1.floor() as u32);
                let k = 1.0 / SUB as f32;
                if p0 == p1 {
                    cov[row + p0.min(w - 1) as usize] += (x1 - x0) * k;
                    continue;
                }
                cov[row + p0 as usize] += (p0 as f32 + 1.0 - x0) * k;
                for px in p0 + 1..p1 {
                    cov[row + px as usize] += k;
                }
                if p1 < w {
                    cov[row + p1 as usize] += (x1 - p1 as f32) * k;
                }
            }
        }
    }
    GrayImage::from_fn(w, h, |x, y| Luma([(cov[(y * w + x) as usize].clamp(0.0, 1.0) * 255.0).round() as u8]))
}

#[cfg(test)]
mod tests {

    #[test]
    fn fill_span_covers_both_sides() {
        // 100 px layer at x = 150 on a 512 canvas: starts at 0 and the original keeps its phase.
        let (start, size, phase) = fill_span(150, 100, 512);
        assert_eq!((start, size, phase), (0, 512, 50));
        assert_eq!((start + 150 - start + phase as i32) % 100, 0, "doc x 150 shows source x 0");
        // Already at the corner.
        assert_eq!(fill_span(0, 128, 512), (0, 512, 0));
        // Partly off to the left: keeps the start, still reaches the right edge.
        assert_eq!(fill_span(-20, 100, 512), (-20, 532, 0));
        // Bigger than the canvas: unchanged.
        assert_eq!(fill_span(0, 600, 512), (0, 600, 0));
    }

    use super::*;

    #[test]
    fn scale_only_keeps_axis_aligned_bounds() {
        let src = RgbaImage::from_pixel(10, 10, Rgba([255, 0, 0, 255]));
        let p = Placement { cx: 50.0, cy: 50.0, w: 20.0, h: 40.0, angle: 0.0 };
        let (img, x, y) = render_rgba(&src, &p);
        assert_eq!((img.width(), img.height(), x, y), (20, 40, 40, 30));
    }

    #[test]
    fn rotate_90_swaps_size() {
        let src = RgbaImage::from_pixel(20, 10, Rgba([0, 255, 0, 255]));
        let p = Placement { cx: 10.0, cy: 5.0, w: 20.0, h: 10.0, angle: std::f32::consts::FRAC_PI_2 };
        let (img, _, _) = render_rgba(&src, &p);
        assert_eq!((img.width(), img.height()), (10, 20));
        assert_eq!(img.get_pixel(5, 10).0, [0, 255, 0, 255]);
    }

    #[test]
    fn tiles_repeat() {
        let src = RgbaImage::from_fn(2, 1, |x, _| if x == 0 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
        let t = tile(&src, 5, 2);
        assert_eq!(t.get_pixel(4, 1).0, [255, 0, 0, 255]);
        assert_eq!(t.get_pixel(3, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn polygon_covers_inside_and_softens_edges() {
        let m = fill_polygon(10, 10, &[(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)]);
        assert_eq!(m.get_pixel(5, 5).0[0], 255);
        assert_eq!(m.get_pixel(0, 0).0[0], 0);
        let half = fill_polygon(10, 10, &[(2.5, 2.0), (8.0, 2.0), (8.0, 8.0), (2.5, 8.0)]);
        let v = half.get_pixel(2, 5).0[0];
        assert!((100..=155).contains(&v), "partially covered pixel should be ~50%: {v}");
    }
}
