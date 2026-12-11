//! Color adjustments (brightness, contrast, hue, saturation, gamma, levels, invert…).

use image::RgbaImage;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Adjustments {
    /// -1..1
    pub brightness: f32,
    /// -1..1
    pub contrast: f32,
    /// stops, -4..4
    pub exposure: f32,
    /// degrees, -180..180
    pub hue: f32,
    /// -1..1 (-1 = grayscale)
    pub saturation: f32,
    /// 0.1..5
    pub gamma: f32,
    /// input black / white points, 0..1
    pub levels_in: (f32, f32),
    pub invert: bool,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            exposure: 0.0,
            hue: 0.0,
            saturation: 0.0,
            gamma: 1.0,
            levels_in: (0.0, 1.0),
            invert: false,
        }
    }
}

impl Adjustments {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    pub fn apply_rgb(&self, mut c: [f32; 3]) -> [f32; 3] {
        let (lo, hi) = self.levels_in;
        let range = (hi - lo).max(1e-4);
        let exp = 2f32.powf(self.exposure);
        let contrast = if self.contrast >= 0.0 {
            1.0 + self.contrast * 3.0
        } else {
            1.0 + self.contrast
        };
        for v in c.iter_mut() {
            *v = ((*v - lo) / range).clamp(0.0, 1.0);
            *v *= exp;
            *v += self.brightness;
            *v = (*v - 0.5) * contrast + 0.5;
            *v = v.clamp(0.0, 1.0).powf(1.0 / self.gamma.max(0.01));
        }
        if self.hue != 0.0 || self.saturation != 0.0 {
            let (mut h, mut s, l) = rgb_to_hsl(c);
            h = (h + self.hue / 360.0).rem_euclid(1.0);
            s = (s * (1.0 + self.saturation)).clamp(0.0, 1.0);
            c = hsl_to_rgb(h, s, l);
        }
        if self.invert {
            for v in c.iter_mut() {
                *v = 1.0 - *v;
            }
        }
        c
    }

    /// Applies the adjustments to `img`. `weight(x, y)` (0..1) limits where they apply (selection).
    pub fn apply(&self, img: &mut RgbaImage, weight: &(dyn Fn(u32, u32) -> f32 + Sync)) {
        let w = img.width() as usize;
        img.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let k = weight(x as u32, y as u32);
                if k <= 0.0 {
                    continue;
                }
                let p = &mut row[x * 4..x * 4 + 4];
                let src = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
                let dst = self.apply_rgb(src);
                for i in 0..3 {
                    let v = src[i] + (dst[i] - src[i]) * k;
                    p[i] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
}

pub fn rgb_to_hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    if s == 0.0 {
        return [l, l, l];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_keeps_colors() {
        let a = Adjustments::default();
        let c = a.apply_rgb([0.2, 0.5, 0.9]);
        for (x, y) in c.iter().zip([0.2, 0.5, 0.9]) {
            assert!((x - y).abs() < 1e-4);
        }
    }

    #[test]
    fn hsl_roundtrip() {
        let c = [0.3, 0.6, 0.1];
        let (h, s, l) = rgb_to_hsl(c);
        let back = hsl_to_rgb(h, s, l);
        for (x, y) in c.iter().zip(back) {
            assert!((x - y).abs() < 1e-4);
        }
    }
}
