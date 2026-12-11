//! Painting: round brush stamps, flood fill and solid fills.

use image::{GrayImage, RgbaImage};

use crate::doc::IRect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    /// Diameter in pixels.
    pub size: f32,
    /// 0 = very soft, 1 = hard edge.
    pub hardness: f32,
    /// Strength per stamp, 0..1.
    pub flow: f32,
}

impl Default for Brush {
    fn default() -> Self {
        Self { size: 24.0, hardness: 0.7, flow: 0.8 }
    }
}

impl Brush {
    fn falloff(&self, d: f32, r: f32) -> f32 {
        if d >= r {
            return 0.0;
        }
        let hard = self.hardness.clamp(0.0, 0.999);
        let t = d / r;
        if t <= hard {
            1.0
        } else {
            let k = (t - hard) / (1.0 - hard);
            1.0 - k * k * (3.0 - 2.0 * k)
        }
    }

    fn bounds(&self, cx: f32, cy: f32, w: u32, h: u32) -> IRect {
        let r = self.size / 2.0;
        let x0 = ((cx - r).floor() as i32).max(0);
        let y0 = ((cy - r).floor() as i32).max(0);
        let x1 = ((cx + r).ceil() as i32 + 1).min(w as i32);
        let y1 = ((cy + r).ceil() as i32 + 1).min(h as i32);
        IRect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
    }

    /// Paints one stamp centred at (cx, cy) in image pixels. `erase` lowers alpha instead.
    /// `weight(x, y)` limits painting (selection). Returns the changed region.
    pub fn stamp_rgba(&self, img: &mut RgbaImage, cx: f32, cy: f32, color: [u8; 4], erase: bool, weight: &dyn Fn(u32, u32) -> f32) -> IRect {
        let b = self.bounds(cx, cy, img.width(), img.height());
        let r = self.size / 2.0;
        for y in b.y..b.bottom() {
            for x in b.x..b.right() {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let k = self.falloff(d, r) * self.flow * weight(x as u32, y as u32);
                if k <= 0.0 {
                    continue;
                }
                let p = img.get_pixel_mut(x as u32, y as u32);
                if erase {
                    p.0[3] = (p.0[3] as f32 * (1.0 - k)).round() as u8;
                } else {
                    let sa = k * color[3] as f32 / 255.0;
                    let da = p.0[3] as f32 / 255.0;
                    let oa = sa + da * (1.0 - sa);
                    for c in 0..3 {
                        let v = (color[c] as f32 * sa + p.0[c] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
                        p.0[c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                    p.0[3] = (oa * 255.0).round() as u8;
                }
            }
        }
        b
    }

    /// Paints into a layer mask: moves values toward `value` (255 reveals, 0 hides).
    pub fn stamp_gray(&self, img: &mut GrayImage, cx: f32, cy: f32, value: u8, weight: &dyn Fn(u32, u32) -> f32) -> IRect {
        let b = self.bounds(cx, cy, img.width(), img.height());
        let r = self.size / 2.0;
        for y in b.y..b.bottom() {
            for x in b.x..b.right() {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let k = self.falloff(d, r) * self.flow * weight(x as u32, y as u32);
                if k > 0.0 {
                    let p = img.get_pixel_mut(x as u32, y as u32);
                    p.0[0] = (p.0[0] as f32 + (value as f32 - p.0[0] as f32) * k).round() as u8;
                }
            }
        }
        b
    }

    /// Stamp positions along a segment, spaced by a fraction of the brush size.
    pub fn stroke_points(&self, from: (f32, f32), to: (f32, f32)) -> Vec<(f32, f32)> {
        let spacing = (self.size * 0.15).max(0.5);
        let len = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        let n = (len / spacing).ceil().max(1.0) as usize;
        (1..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
            })
            .collect()
    }
}

/// Fills the contiguous area of similar color starting at (x, y). Returns the changed bounds.
pub fn flood_fill(img: &mut RgbaImage, x: u32, y: u32, color: [u8; 4], tolerance: u8, weight: &dyn Fn(u32, u32) -> f32) -> Option<IRect> {
    let (w, h) = img.dimensions();
    if x >= w || y >= h {
        return None;
    }
    let target = img.get_pixel(x, y).0;
    let similar = |p: [u8; 4]| (0..4).all(|i| (p[i] as i32 - target[i] as i32).abs() <= tolerance as i32);
    let mut seen = vec![false; (w * h) as usize];
    let mut stack = vec![(x, y)];
    let mut bounds: Option<IRect> = None;
    while let Some((px, py)) = stack.pop() {
        let i = (py * w + px) as usize;
        if seen[i] || !similar(img.get_pixel(px, py).0) {
            continue;
        }
        seen[i] = true;
        let k = weight(px, py);
        if k > 0.0 {
            let p = img.get_pixel_mut(px, py);
            for c in 0..4 {
                p.0[c] = (p.0[c] as f32 + (color[c] as f32 - p.0[c] as f32) * k).round() as u8;
            }
        }
        let r = IRect::new(px as i32, py as i32, 1, 1);
        bounds = Some(bounds.map_or(r, |b| b.union(&r)));
        if px > 0 { stack.push((px - 1, py)); }
        if px + 1 < w { stack.push((px + 1, py)); }
        if py > 0 { stack.push((px, py - 1)); }
        if py + 1 < h { stack.push((px, py + 1)); }
    }
    bounds
}

/// Fills the whole image (weighted by `weight`) with a solid color.
pub fn fill(img: &mut RgbaImage, color: [u8; 4], weight: &dyn Fn(u32, u32) -> f32) {
    for (x, y, p) in img.enumerate_pixels_mut() {
        let k = weight(x, y);
        if k > 0.0 {
            for c in 0..4 {
                p.0[c] = (p.0[c] as f32 + (color[c] as f32 - p.0[c] as f32) * k).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn flood_fill_stops_at_border() {
        let mut img = RgbaImage::from_pixel(5, 1, Rgba([0, 0, 0, 255]));
        img.put_pixel(2, 0, Rgba([255, 255, 255, 255]));
        flood_fill(&mut img, 0, 0, [255, 0, 0, 255], 0, &|_, _| 1.0);
        assert_eq!(img.get_pixel(1, 0).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(3, 0).0, [0, 0, 0, 255]);
    }
}
