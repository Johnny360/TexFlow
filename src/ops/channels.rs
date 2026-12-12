//! Channel tools: split a channel out to its own layer, or pack grayscale maps into RGBA channels
//! (e.g. an ORM texture: AO in R, Roughness in G, Metallic in B).

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    R,
    G,
    B,
    A,
    /// Perceptual luminance of RGB.
    Luma,
}

impl Channel {
    pub const ALL: [Channel; 5] = [Channel::R, Channel::G, Channel::B, Channel::A, Channel::Luma];

    pub fn label(self) -> &'static str {
        match self {
            Channel::R => tr!("Red (R)", "Vermelho (R)"),
            Channel::G => tr!("Green (G)", "Verde (G)"),
            Channel::B => tr!("Blue (B)", "Azul (B)"),
            Channel::A => "Alpha (A)",
            Channel::Luma => tr!("Luminance", "Luminância"),
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Channel::R => "R",
            Channel::G => "G",
            Channel::B => "B",
            Channel::A => "A",
            Channel::Luma => "Lum",
        }
    }

    pub fn read(self, p: &Rgba<u8>) -> u8 {
        let [r, g, b, a] = p.0;
        match self {
            Channel::R => r,
            Channel::G => g,
            Channel::B => b,
            Channel::A => a,
            Channel::Luma => (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32).round() as u8,
        }
    }
}

/// Copies one channel into an opaque grayscale image.
pub fn extract(img: &RgbaImage, ch: Channel) -> RgbaImage {
    let mut out = RgbaImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let v = ch.read(p);
        out.put_pixel(x, y, Rgba([v, v, v, 255]));
    }
    out
}

/// Where one output channel of a pack comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PackSource {
    /// A constant value (0..=255).
    Constant(u8),
    /// Channel `channel` of the source image at index `image`.
    Image { image: usize, channel: Channel, invert: bool },
}

/// Packs four sources into one RGBA image. Sources of a different size are sampled with
/// nearest-neighbour scaling to the output size.
pub fn pack(width: u32, height: u32, images: &[&RgbaImage], sources: [PackSource; 4]) -> RgbaImage {
    let mut out = RgbaImage::new(width, height);
    for (x, y, p) in out.enumerate_pixels_mut() {
        for (i, src) in sources.iter().enumerate() {
            p.0[i] = match *src {
                PackSource::Constant(v) => v,
                PackSource::Image { image, channel, invert } => match images.get(image) {
                    Some(img) => {
                        let sx = (x as u64 * img.width() as u64 / width as u64) as u32;
                        let sy = (y as u64 * img.height() as u64 / height as u64) as u32;
                        let v = channel.read(img.get_pixel(sx, sy));
                        if invert { 255 - v } else { v }
                    }
                    None => 0,
                },
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_orm() {
        let ao = RgbaImage::from_pixel(2, 2, Rgba([10, 10, 10, 255]));
        let rough = RgbaImage::from_pixel(2, 2, Rgba([20, 20, 20, 255]));
        let metal = RgbaImage::from_pixel(1, 1, Rgba([30, 30, 30, 255]));
        let src = |i| PackSource::Image { image: i, channel: Channel::R, invert: false };
        let out = pack(2, 2, &[&ao, &rough, &metal], [src(0), src(1), src(2), PackSource::Constant(255)]);
        assert_eq!(out.get_pixel(1, 1).0, [10, 20, 30, 255]);
    }
}
