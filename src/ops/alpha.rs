//! Background removal by color ("color to alpha").
//!
//! Made for cases like a white icon on a black background: instead of cutting pixels out,
//! each pixel is "un-mixed" from the background color, so anti-aliased edges and glows keep
//! their softness. Sliders control how aggressive it is, and "smooth" + "hardness" clean up
//! jagged (pixelated) edges.

use image::{GrayImage, Luma, Rgba, Rgba32FImage, RgbaImage, imageops};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorToAlpha {
    /// Background color to remove (0..1).
    pub color: [f32; 3],
    /// Distances below this become fully transparent (0..1).
    pub transparency_threshold: f32,
    /// Distances above this stay fully opaque (0..1).
    pub opacity_threshold: f32,
    /// Remove the background tint from semi-transparent pixels (keeps edges clean).
    pub unmix: bool,
    /// Edge smoothing radius in pixels (0 = off). Rounds off jagged, pixelated edges.
    pub smooth: f32,
    /// 0 = soft edge, 1 = crisp edge. Combined with `smooth` gives smooth *and* firm edges.
    pub hardness: f32,
}

impl Default for ColorToAlpha {
    fn default() -> Self {
        Self {
            color: [0.0, 0.0, 0.0],
            transparency_threshold: 0.0,
            opacity_threshold: 1.0,
            unmix: true,
            smooth: 0.0,
            hardness: 0.0,
        }
    }
}

impl ColorToAlpha {
    /// Alpha (0..1) a pixel should get, before multiplying with its existing alpha.
    fn alpha_for(&self, c: [f32; 3]) -> f32 {
        // How far the pixel is from the background, relative to how far it *could* be (GIMP-style).
        let mut a: f32 = 0.0;
        for i in 0..3 {
            let bg = self.color[i];
            let d = c[i] - bg;
            let room = if d > 0.0 { 1.0 - bg } else { bg };
            if room > 1e-6 {
                a = a.max(d.abs() / room);
            }
        }
        let t0 = self.transparency_threshold;
        let t1 = self.opacity_threshold.max(t0 + 1e-4);
        ((a - t0) / (t1 - t0)).clamp(0.0, 1.0)
    }

    /// Contrast curve around 50% alpha: makes a blurred edge firm again without the jaggies.
    fn shape(&self, a: f32) -> f32 {
        if self.hardness <= 0.0 {
            return a;
        }
        let k = 1.0 + self.hardness * 3.0;
        ((a - 0.5) * k + 0.5).clamp(0.0, 1.0)
    }

    /// Un-mixed colors with their new alpha, premultiplied (so blurring creates no dark halos),
    /// smoothed when requested.
    fn premultiplied(&self, img: &RgbaImage) -> Rgba32FImage {
        let mut out = Rgba32FImage::new(img.width(), img.height());
        for (x, y, p) in img.enumerate_pixels() {
            let c = [p.0[0] as f32 / 255.0, p.0[1] as f32 / 255.0, p.0[2] as f32 / 255.0];
            let a = self.alpha_for(c) * p.0[3] as f32 / 255.0;
            let mut col = c;
            if self.unmix && a > 1e-4 {
                let au = self.alpha_for(c).max(1e-4);
                for i in 0..3 {
                    col[i] = ((c[i] - self.color[i]) / au + self.color[i]).clamp(0.0, 1.0);
                }
            }
            out.put_pixel(x, y, Rgba([col[0] * a, col[1] * a, col[2] * a, a]));
        }
        if self.smooth > 0.05 { imageops::blur(&out, self.smooth) } else { out }
    }

    /// Applies to the pixels directly. `weight(x, y)` (0..1) limits where it applies (selection).
    pub fn apply(&self, img: &mut RgbaImage, weight: &(dyn Fn(u32, u32) -> f32 + Sync)) {
        let pm = self.premultiplied(img);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let k = weight(x, y);
            if k <= 0.0 {
                continue;
            }
            let q = pm.get_pixel(x, y).0;
            let a = q[3];
            let src = [p.0[0] as f32 / 255.0, p.0[1] as f32 / 255.0, p.0[2] as f32 / 255.0, p.0[3] as f32 / 255.0];
            let col = if a > 1e-4 { [q[0] / a, q[1] / a, q[2] / a] } else { [src[0], src[1], src[2]] };
            let new = [col[0], col[1], col[2], self.shape(a)];
            for i in 0..4 {
                let v = src[i] + (new[i].clamp(0.0, 1.0) - src[i]) * k;
                p.0[i] = (v * 255.0).round() as u8;
            }
        }
    }

    /// Non-destructive version: builds a layer mask instead of changing the pixels.
    pub fn to_mask(&self, img: &RgbaImage) -> GrayImage {
        let pm = self.premultiplied(img);
        let mut m = GrayImage::new(img.width(), img.height());
        for (x, y, q) in pm.enumerate_pixels() {
            m.put_pixel(x, y, Luma([(self.shape(q.0[3]) * 255.0).round() as u8]));
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn white_icon_on_black_keeps_soft_edges() {
        let mut img = RgbaImage::new(3, 1);
        img.put_pixel(0, 0, Rgba([0, 0, 0, 255])); // background
        img.put_pixel(1, 0, Rgba([128, 128, 128, 255])); // anti-aliased edge
        img.put_pixel(2, 0, Rgba([255, 255, 255, 255])); // icon
        ColorToAlpha::default().apply(&mut img, &|_, _| 1.0);
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        let edge = img.get_pixel(1, 0).0;
        assert!((edge[3] as i32 - 128).abs() <= 1);
        assert!(edge[0] >= 254, "edge should become white, half transparent: {edge:?}");
        assert_eq!(img.get_pixel(2, 0).0, [255, 255, 255, 255]);
    }

    #[test]
    fn smoothing_softens_jagged_edge_without_dark_halo() {
        // Hard-edged white square on black: no anti-aliasing at all.
        let mut img = RgbaImage::from_fn(16, 16, |x, y| {
            if (4..12).contains(&x) && (4..12).contains(&y) { Rgba([255, 255, 255, 255]) } else { Rgba([0, 0, 0, 255]) }
        });
        let p = ColorToAlpha { smooth: 1.0, ..Default::default() };
        p.apply(&mut img, &|_, _| 1.0);
        let outside = img.get_pixel(3, 8).0;
        assert!(outside[3] > 10 && outside[3] < 245, "edge should be partially transparent: {outside:?}");
        assert!(outside[0] > 240, "edge must stay white, not grey: {outside:?}");
        assert_eq!(img.get_pixel(0, 0).0[3], 0);

        // Hardness makes the same smoothed edge firmer.
        let mut hard = RgbaImage::from_fn(16, 16, |x, y| {
            if (4..12).contains(&x) && (4..12).contains(&y) { Rgba([255, 255, 255, 255]) } else { Rgba([0, 0, 0, 255]) }
        });
        ColorToAlpha { smooth: 1.0, hardness: 0.6, ..Default::default() }.apply(&mut hard, &|_, _| 1.0);
        assert!(hard.get_pixel(2, 8).0[3] < img.get_pixel(2, 8).0[3]);
    }
}
