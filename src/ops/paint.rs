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

/// Paints `c` (0..255 per channel, alpha included) over a pixel with strength `k` (source-over).
#[inline]
fn over(p: &mut [u8; 4], c: [f32; 4], k: f32) {
    let sa = k * c[3] / 255.0;
    if sa <= 0.0 {
        return;
    }
    let da = p[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    for i in 0..3 {
        let v = (c[i] * sa + p[i] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
        p[i] = v.round().clamp(0.0, 255.0) as u8;
    }
    p[3] = (oa * 255.0).round() as u8;
}

/// A linear or radial gradient between two colours, in image pixels.
#[derive(Clone, Copy, Debug)]
pub struct Gradient {
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub radial: bool,
    pub c0: [u8; 4],
    pub c1: [u8; 4],
}

impl Gradient {
    /// Position along the gradient (0 at `a`, 1 at `b`) of the pixel centre (x, y).
    pub fn t(&self, x: f32, y: f32) -> f32 {
        let (dx, dy) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let (px, py) = (x + 0.5 - self.a.0, y + 0.5 - self.a.1);
        let t = if self.radial { ((px * px + py * py) / len2).sqrt() } else { (px * dx + py * dy) / len2 };
        t.clamp(0.0, 1.0)
    }

    pub fn color(&self, t: f32) -> [f32; 4] {
        // Interpolate premultiplied, so fading to transparent does not go grey.
        let (a0, a1) = (self.c0[3] as f32, self.c1[3] as f32);
        let a = a0 + (a1 - a0) * t;
        let mut out = [0.0, 0.0, 0.0, a];
        for i in 0..3 {
            let v = self.c0[i] as f32 * a0 + (self.c1[i] as f32 * a1 - self.c0[i] as f32 * a0) * t;
            out[i] = if a > 0.0 { v / a } else { self.c0[i] as f32 + (self.c1[i] as f32 - self.c0[i] as f32) * t };
        }
        out
    }

    pub fn apply_rgba(&self, img: &mut RgbaImage, weight: &dyn Fn(u32, u32) -> f32) {
        for (x, y, p) in img.enumerate_pixels_mut() {
            let k = weight(x, y);
            if k > 0.0 {
                over(&mut p.0, self.color(self.t(x as f32, y as f32)), k);
            }
        }
    }

    /// On a mask: the brightness of the gradient colours.
    pub fn apply_gray(&self, img: &mut GrayImage, weight: &dyn Fn(u32, u32) -> f32) {
        let lum = |c: [f32; 4]| (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) * c[3] / 255.0;
        for (x, y, p) in img.enumerate_pixels_mut() {
            let k = weight(x, y);
            if k > 0.0 {
                let v = lum(self.color(self.t(x as f32, y as f32)));
                p.0[0] = (p.0[0] as f32 + (v - p.0[0] as f32) * k).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// How a shape is drawn by [`render_shape`]. Kept on shape layers so they stay editable.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShapeStyle {
    pub ellipse: bool,
    /// Corner radius of rectangles.
    pub radius: f32,
    /// Fill colours at the top and at the bottom (equal for a solid fill).
    pub fill: Option<([u8; 4], [u8; 4])>,
    /// Border colour and width, drawn inside the shape.
    pub stroke: Option<([u8; 4], f32)>,
    /// Direction of a gradient fill in degrees: 0 = top to bottom, 90 = left to right.
    #[serde(default)]
    pub angle: f32,
    /// Gradient from the centre out, instead of along `angle`.
    #[serde(default)]
    pub radial: bool,
}

/// Draws an anti-aliased rectangle or ellipse filling a `w`×`h` image.
pub fn render_shape(w: u32, h: u32, st: &ShapeStyle) -> RgbaImage {
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    // Signed distance to the edge: negative inside.
    let dist = |x: f32, y: f32| -> f32 {
        let (px, py) = (x - hw, y - hh);
        if st.ellipse {
            let (rx, ry) = (hw.max(0.5), hh.max(0.5));
            let k = ((px / rx).powi(2) + (py / ry).powi(2)).sqrt();
            let g = ((px / (rx * rx)).powi(2) + (py / (ry * ry)).powi(2)).sqrt();
            if g < 1e-6 { -rx.min(ry) } else { k * (k - 1.0) / g }
        } else {
            let r = st.radius.clamp(0.0, hw.min(hh));
            let (qx, qy) = (px.abs() - (hw - r), py.abs() - (hh - r));
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            outside + qx.max(qy).min(0.0) - r
        }
    };
    let cov = |d: f32| (0.5 - d).clamp(0.0, 1.0);
    let dir = (st.angle.to_radians().sin(), st.angle.to_radians().cos());
    let mut img = RgbaImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let d = dist(x as f32 + 0.5, y as f32 + 0.5);
        let outer = cov(d);
        if outer <= 0.0 {
            continue;
        }
        let inner = st.stroke.map_or(outer, |(_, sw)| cov(d + sw.max(0.0)));
        if let Some((first, second)) = st.fill {
            let t = if first == second {
                0.0
            } else {
                let (px, py) = (x as f32 + 0.5 - hw, y as f32 + 0.5 - hh);
                if st.radial {
                    ((px / hw.max(0.5)).powi(2) + (py / hh.max(0.5)).powi(2)).sqrt().min(1.0)
                } else {
                    let (dx, dy) = (dir.0, dir.1);
                    let extent = (hw * dx.abs() + hh * dy.abs()).max(0.5);
                    ((px * dx + py * dy) / extent * 0.5 + 0.5).clamp(0.0, 1.0)
                }
            };
            let g = Gradient { a: (0.0, 0.0), b: (0.0, 1.0), radial: false, c0: first, c1: second };
            over(&mut p.0, g.color(t), inner);
        }
        if let Some((c, _)) = st.stroke {
            over(&mut p.0, c.map(|v| v as f32), (outer - inner).max(0.0));
        }
    }
    img
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    #[test]
    fn gradient_goes_from_first_to_second_colour() {
        let g = Gradient { a: (0.0, 0.0), b: (10.0, 0.0), radial: false, c0: [0, 0, 0, 255], c1: [255, 255, 255, 255] };
        let mut img = RgbaImage::new(10, 1);
        g.apply_rgba(&mut img, &|_, _| 1.0);
        assert!(img.get_pixel(0, 0).0[0] < 20 && img.get_pixel(9, 0).0[0] > 235);
        assert_eq!(img.get_pixel(5, 0).0[3], 255);
    }

    #[test]
    fn stroked_rect_is_hollow() {
        let st = ShapeStyle { ellipse: false, radius: 0.0, fill: None, stroke: Some(([255, 0, 0, 255], 2.0)), angle: 0.0, radial: false };
        let img = render_shape(10, 10, &st);
        assert_eq!(img.get_pixel(0, 5).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(5, 5).0[3], 0);
    }

    #[test]
    fn ellipse_leaves_corners_empty() {
        let st = ShapeStyle { ellipse: true, radius: 0.0, fill: Some(([0, 255, 0, 255], [0, 255, 0, 255])), stroke: None, angle: 0.0, radial: false };
        let img = render_shape(20, 20, &st);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(10, 10).0, [0, 255, 0, 255]);
    }

    #[test]
    fn gradient_angle_turns_the_fill() {
        let st = ShapeStyle { ellipse: false, radius: 0.0, fill: Some(([255, 0, 0, 255], [0, 0, 255, 255])), stroke: None, angle: 90.0, radial: false };
        let img = render_shape(40, 20, &st);
        // 90°: left to right, so the left column is red and the right one blue, top and bottom alike.
        assert!(img.get_pixel(0, 0).0[0] > 200 && img.get_pixel(0, 19).0[0] > 200);
        assert!(img.get_pixel(39, 0).0[2] > 200 && img.get_pixel(39, 19).0[2] > 200);
        let st = ShapeStyle { angle: 0.0, ..st };
        let img = render_shape(40, 20, &st);
        assert!(img.get_pixel(0, 0).0[0] > 200 && img.get_pixel(39, 0).0[0] > 200);
        assert!(img.get_pixel(0, 19).0[2] > 200);
    }
}