//! Text layers: system fonts (fontdb) rasterized with ab_glyph.
//!
//! A text layer keeps its [`TextData`]; the pixels are drawn again whenever it changes. The
//! *anchor* is the start of the first line's baseline (or its centre / end for centred and
//! right-aligned text), so editing never makes the text jump.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use image::RgbaImage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextData {
    pub content: String,
    /// Family name, or the PostScript name of a font from a PSD.
    pub font: String,
    pub weight: u16,
    pub italic: bool,
    /// Em size in pixels.
    pub size: f32,
    pub color: [u8; 4],
    pub align: TextAlign,
    /// Distance between baselines, in multiples of the size.
    pub line_height: f32,
    /// Extra space between letters, in pixels.
    pub tracking: f32,
    /// Where the anchor sits inside the layer image (pixels from its top-left corner).
    pub offset: (i32, i32),
}

impl Default for TextData {
    fn default() -> Self {
        Self {
            content: String::new(),
            font: default_family(),
            weight: 400,
            italic: false,
            size: 64.0,
            color: [255, 255, 255, 255],
            align: TextAlign::Left,
            line_height: 1.2,
            tracking: 0.0,
            offset: (0, 0),
        }
    }
}

fn default_family() -> String {
    if cfg!(windows) { "Arial" } else { "DejaVu Sans" }.to_owned()
}

struct Fonts {
    db: fontdb::Database,
    loaded: HashMap<fontdb::ID, Arc<FontVec>>,
    families: Vec<String>,
}

static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();

/// True once the system fonts are loaded (see [`warm_up`]).
pub fn ready() -> bool {
    FONTS.get().is_some()
}

fn fonts() -> &'static Mutex<Fonts> {
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|f| f.0.clone())).collect();
        families.sort_by_key(|f| f.to_lowercase());
        families.dedup();
        Mutex::new(Fonts { db, loaded: HashMap::new(), families })
    })
}

/// Loads the system fonts in the background, so the text tool opens without a pause.
pub fn warm_up() {
    std::thread::spawn(|| {
        fonts();
    });
}

/// Names of the installed font families, sorted.
pub fn families() -> Vec<String> {
    fonts().lock().map(|f| f.families.clone()).unwrap_or_default()
}

/// The face used for `t`, and whether it is the font asked for (false: a fallback).
fn find(f: &Fonts, t: &TextData) -> Option<(fontdb::ID, bool)> {
    let style = if t.italic { fontdb::Style::Italic } else { fontdb::Style::Normal };
    let query = |db: &fontdb::Database, family: fontdb::Family| {
        db.query(&fontdb::Query { families: &[family], weight: fontdb::Weight(t.weight), stretch: fontdb::Stretch::Normal, style })
    };
    let by_family = query(&f.db, fontdb::Family::Name(&t.font));
    // PSD files name fonts by their PostScript name ("Arial-BoldMT").
    let by_ps = || f.db.faces().find(|face| face.post_script_name.eq_ignore_ascii_case(&t.font)).map(|face| face.id);
    let found = by_family.or_else(by_ps);
    let id = found.or_else(|| query(&f.db, fontdb::Family::SansSerif)).or_else(|| f.db.faces().next().map(|face| face.id))?;
    Some((id, found.is_some()))
}

fn resolve(t: &TextData) -> Option<(Arc<FontVec>, bool)> {
    let mut f = fonts().lock().ok()?;
    let (id, exact) = find(&f, t)?;
    if let Some(font) = f.loaded.get(&id) {
        return Some((font.clone(), exact));
    }
    let font = f.db.with_face_data(id, |data, index| FontVec::try_from_vec_and_index(data.to_vec(), index).ok()).flatten()?;
    let font = Arc::new(font);
    f.loaded.insert(id, font.clone());
    Some((font, exact))
}

/// The family `t` is drawn with, and whether it is the font asked for (false: a fallback,
/// because that font is not installed).
pub fn used_family(t: &TextData) -> Option<(String, bool)> {
    let f = fonts().lock().ok()?;
    let (id, exact) = find(&f, t)?;
    let name = f.db.face(id)?.families.first()?.0.clone();
    Some((name, exact))
}

/// Draws the text. Returns the image and where the anchor sits inside it.
pub fn render(t: &TextData) -> (RgbaImage, (i32, i32)) {
    let empty = || (RgbaImage::new(1, 1), (0, 0));
    let Some((font, _)) = resolve(t) else { return empty() };
    let size = t.size.max(1.0);
    let scale = PxScale::from(size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0));
    let sf = font.as_scaled(scale);
    let line_step = size * t.line_height.max(0.1);

    // Lay out each line from x = 0 on its baseline, then move it for the alignment.
    let lines: Vec<&str> = t.content.split('\n').collect();
    let mut glyphs = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let y = i as f32 * line_step;
        let mut x = 0.0;
        let mut prev = None;
        let start = glyphs.len();
        for c in line.chars() {
            let id = font.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            glyphs.push(id.with_scale_and_position(scale, point(x, y)));
            x += sf.h_advance(id) + t.tracking;
            prev = Some(id);
        }
        let width = (x - if line.is_empty() { 0.0 } else { t.tracking }).max(0.0);
        let shift = match t.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -width / 2.0,
            TextAlign::Right => -width,
        };
        for g in &mut glyphs[start..] {
            g.position.x += shift;
        }
    }
    let outlined: Vec<_> = glyphs.into_iter().filter_map(|g| font.outline_glyph(g)).collect();
    if outlined.is_empty() {
        return empty();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for g in &outlined {
        let b = g.px_bounds();
        x0 = x0.min(b.min.x);
        y0 = y0.min(b.min.y);
        x1 = x1.max(b.max.x);
        y1 = y1.max(b.max.y);
    }
    let pad = 2.0;
    let (ox, oy) = ((-x0 + pad).ceil(), (-y0 + pad).ceil());
    let (w, h) = ((x1 + ox + pad).ceil().max(1.0) as u32, (y1 + oy + pad).ceil().max(1.0) as u32);
    let mut cov = vec![0f32; (w * h) as usize];
    for g in &outlined {
        let b = g.px_bounds();
        let (bx, by) = ((b.min.x + ox) as i32, (b.min.y + oy) as i32);
        g.draw(|gx, gy, c| {
            let (px, py) = (bx + gx as i32, by + gy as i32);
            if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                let k = (py as u32 * w + px as u32) as usize;
                cov[k] = (cov[k] + c).min(1.0);
            }
        });
    }
    let [r, g, b, a] = t.color;
    let img = RgbaImage::from_fn(w, h, |x, y| {
        let c = cov[(y * w + x) as usize];
        image::Rgba([r, g, b, (a as f32 * c).round() as u8])
    });
    (img, (ox as i32, oy as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_something_and_anchor_is_inside() {
        let t = TextData { content: "Hi\nthere".into(), size: 32.0, ..Default::default() };
        let (img, (ax, ay)) = render(&t);
        assert!(img.width() > 20 && img.height() > 40, "{:?}", img.dimensions());
        assert!(img.pixels().any(|p| p.0[3] > 200));
        assert!(ax >= 0 && (ax as u32) < img.width() && ay > 0 && (ay as u32) < img.height());
    }

    #[test]
    fn centred_text_is_around_the_anchor() {
        let t = TextData { content: "WWWW".into(), size: 40.0, align: TextAlign::Center, ..Default::default() };
        let (img, (ax, _)) = render(&t);
        let mid = img.width() as i32 / 2;
        assert!((ax - mid).abs() <= 3, "anchor {ax}, middle {mid}");
    }
}
