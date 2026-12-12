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
    /// Bends the lines along a circle, in degrees of arc: positive bulges up (the top of a
    /// badge), negative curves down (the bottom). 0 = straight.
    pub arc: f32,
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
            arc: 0.0,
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

/// A place between two characters, for the text cursor: position from the anchor (on the
/// baseline) and the angle of the baseline there (radians; not 0 on arc text).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
}

/// Cursor positions of a text: one per character boundary (`content.chars().count() + 1`,
/// line breaks included), and the height of the cursor above and below the baseline.
pub struct CaretLayout {
    pub carets: Vec<Caret>,
    pub ascent: f32,
    pub descent: f32,
}

struct Laid {
    glyphs: Vec<ab_glyph::Glyph>,
    /// Advance of each glyph (its width on the line).
    advances: Vec<f32>,
    carets: Vec<(f32, f32)>,
    /// Horizontal middle of the lines and the radius of the arc (None: straight).
    arc: Option<(f32, f32)>,
}

fn scale_of(font: &FontVec, size: f32) -> PxScale {
    PxScale::from(size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0))
}

/// Lines from x = 0 on their baselines, moved for the alignment.
fn lay_out(t: &TextData, font: &FontVec) -> Laid {
    let size = t.size.max(1.0);
    let scale = scale_of(font, size);
    let sf = font.as_scaled(scale);
    let line_step = size * t.line_height.max(0.1);
    let lines: Vec<&str> = t.content.split('\n').collect();
    let (mut glyphs, mut advances, mut carets) = (Vec::new(), Vec::new(), Vec::new());
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (i, line) in lines.iter().enumerate() {
        let y = i as f32 * line_step;
        let mut x = 0.0;
        let mut prev = None;
        let (g0, c0) = (glyphs.len(), carets.len());
        for c in line.chars() {
            let id = font.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            carets.push((x, y));
            glyphs.push(id.with_scale_and_position(scale, point(x, y)));
            advances.push(sf.h_advance(id));
            x += sf.h_advance(id) + t.tracking;
            prev = Some(id);
        }
        let width = (x - if line.is_empty() { 0.0 } else { t.tracking }).max(0.0);
        carets.push((width, y));
        let shift = match t.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -width / 2.0,
            TextAlign::Right => -width,
        };
        for g in &mut glyphs[g0..] {
            g.position.x += shift;
        }
        for c in &mut carets[c0..] {
            c.0 += shift;
        }
        lo = lo.min(shift);
        hi = hi.max(shift + width);
    }
    let arc = (t.arc.abs() > 0.5 && hi > lo).then(|| ((lo + hi) / 2.0, (hi - lo).max(1.0) / t.arc.to_radians()));
    Laid { glyphs, advances, carets, arc }
}

/// A point of the straight layout on the arc: position and angle there.
fn bend(arc: Option<(f32, f32)>, x: f32, y: f32) -> (f32, f32, f32) {
    match arc {
        None => (x, y, 0.0),
        Some((cx, r)) => {
            let a = (x - cx) / r;
            let d = r - y;
            (cx + d * a.sin(), r - d * a.cos(), a)
        }
    }
}

/// Cursor positions of `t` (see [`CaretLayout`]).
pub fn carets(t: &TextData) -> CaretLayout {
    let Some((font, _)) = resolve(t) else { return CaretLayout { carets: vec![Caret { x: 0.0, y: 0.0, angle: 0.0 }], ascent: t.size, descent: 0.0 } };
    let laid = lay_out(t, &font);
    let sf = font.as_scaled(scale_of(&font, t.size.max(1.0)));
    let carets = laid.carets.iter().map(|&(x, y)| {
        let (x, y, angle) = bend(laid.arc, x, y);
        Caret { x, y, angle }
    });
    CaretLayout { carets: carets.collect(), ascent: sf.ascent(), descent: -sf.descent() }
}

/// Draws the text. Returns the image and where the anchor sits inside it.
pub fn render(t: &TextData) -> (RgbaImage, (i32, i32)) {
    let empty = || (RgbaImage::new(1, 1), (0, 0));
    let Some((font, _)) = resolve(t) else { return empty() };
    let laid = lay_out(t, &font);
    // Each glyph: its coverage, where its top-left sits, and (arc text) its turn.
    struct Placed {
        cov: Vec<f32>,
        w: u32,
        h: u32,
        /// Straight: top-left in layout space. Arc: the baseline middle in layout space.
        at: (f32, f32),
        /// Arc: offset of the bitmap from the baseline middle, and the angle.
        turn: Option<((f32, f32), f32)>,
    }
    let mut placed = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (g, adv) in laid.glyphs.iter().zip(&laid.advances) {
        let pos = g.position;
        // Straight text keeps the fraction of a pixel of each glyph's place (even spacing).
        let base = if laid.arc.is_none() { (pos.x.floor(), pos.y.floor()) } else { (pos.x, pos.y) };
        let frac = if laid.arc.is_none() { point(pos.x - base.0, pos.y - base.1) } else { point(0.0, 0.0) };
        let local = g.id.with_scale_and_position(g.scale, frac);
        let Some(o) = font.outline_glyph(local) else { continue };
        let b = o.px_bounds();
        let (w, h) = (b.width().ceil().max(1.0) as u32, b.height().ceil().max(1.0) as u32);
        let mut cov = vec![0f32; (w * h) as usize];
        o.draw(|gx, gy, c| {
            if gx < w && gy < h {
                cov[(gy * w + gx) as usize] = c;
            }
        });
        match laid.arc {
            None => {
                let at = (base.0 + b.min.x, base.1 + b.min.y);
                x0 = x0.min(at.0);
                y0 = y0.min(at.1);
                x1 = x1.max(at.0 + w as f32);
                y1 = y1.max(at.1 + h as f32);
                placed.push(Placed { cov, w, h, at, turn: None });
            }
            Some(_) => {
                let (mx, my, a) = bend(laid.arc, pos.x + adv / 2.0, pos.y);
                let off = (b.min.x - adv / 2.0, b.min.y);
                let (sa, ca) = a.sin_cos();
                for (cx, cy) in [(0.0, 0.0), (w as f32, 0.0), (0.0, h as f32), (w as f32, h as f32)] {
                    let (qx, qy) = (off.0 + cx, off.1 + cy);
                    let (px, py) = (mx + qx * ca - qy * sa, my + qx * sa + qy * ca);
                    x0 = x0.min(px);
                    y0 = y0.min(py);
                    x1 = x1.max(px);
                    y1 = y1.max(py);
                }
                placed.push(Placed { cov, w, h, at: (mx, my), turn: Some((off, a)) });
            }
        }
    }
    if placed.is_empty() {
        return empty();
    }
    let pad = 2.0;
    let (ox, oy) = ((-x0 + pad).ceil(), (-y0 + pad).ceil());
    let (w, h) = ((x1 + ox + pad).ceil().max(1.0) as u32, (y1 + oy + pad).ceil().max(1.0) as u32);
    let mut cov = vec![0f32; (w * h) as usize];
    for p in &placed {
        match p.turn {
            None => {
                let (bx, by) = ((p.at.0 + ox).round() as i32, (p.at.1 + oy).round() as i32);
                for gy in 0..p.h {
                    for gx in 0..p.w {
                        let (px, py) = (bx + gx as i32, by + gy as i32);
                        if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                            let k = (py as u32 * w + px as u32) as usize;
                            cov[k] = (cov[k] + p.cov[(gy * p.w + gx) as usize]).min(1.0);
                        }
                    }
                }
            }
            Some((off, a)) => {
                // Each output pixel looks up the turned glyph (bilinear).
                let (sa, ca) = a.sin_cos();
                let (mx, my) = (p.at.0 + ox, p.at.1 + oy);
                let r = (p.w as f32).hypot(p.h as f32) + off.0.abs().max(off.1.abs()) + 2.0;
                let (px0, py0) = (((mx - r).floor() as i32).max(0), ((my - r).floor() as i32).max(0));
                let (px1, py1) = (((mx + r).ceil() as i32).min(w as i32 - 1), ((my + r).ceil() as i32).min(h as i32 - 1));
                let sample = |u: f32, v: f32| -> f32 {
                    let (u, v) = (u - 0.5, v - 0.5);
                    let (iu, iv) = (u.floor(), v.floor());
                    let (fu, fv) = (u - iu, v - iv);
                    let at = |x: i32, y: i32| if x >= 0 && y >= 0 && (x as u32) < p.w && (y as u32) < p.h { p.cov[(y as u32 * p.w + x as u32) as usize] } else { 0.0 };
                    let (iu, iv) = (iu as i32, iv as i32);
                    let top = at(iu, iv) * (1.0 - fu) + at(iu + 1, iv) * fu;
                    let bottom = at(iu, iv + 1) * (1.0 - fu) + at(iu + 1, iv + 1) * fu;
                    top * (1.0 - fv) + bottom * fv
                };
                for py in py0..=py1 {
                    for px in px0..=px1 {
                        let (dx, dy) = (px as f32 + 0.5 - mx, py as f32 + 0.5 - my);
                        let (qx, qy) = (dx * ca + dy * sa, -dx * sa + dy * ca);
                        let c = sample(qx - off.0, qy - off.1);
                        if c > 0.0 {
                            let k = (py as u32 * w + px as u32) as usize;
                            cov[k] = (cov[k] + c).min(1.0);
                        }
                    }
                }
            }
        }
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

    #[test]
    fn one_caret_per_character_boundary() {
        let t = TextData { content: "ab\ncd".into(), size: 30.0, ..Default::default() };
        let c = carets(&t).carets;
        assert_eq!(c.len(), 6);
        assert!(c[1].x > c[0].x && c[2].x > c[1].x);
        assert_eq!(c[3].x, 0.0);
        assert!(c[3].y > c[2].y);
    }

    #[test]
    fn arc_text_bends() {
        let flat = TextData { content: "ROUND BADGE TEXT".into(), size: 40.0, align: TextAlign::Center, ..Default::default() };
        let bent = TextData { arc: 120.0, ..flat.clone() };
        let (a, _) = render(&flat);
        let (b, _) = render(&bent);
        assert!(b.height() > a.height() * 2, "{:?} vs {:?}", a.dimensions(), b.dimensions());
        assert!(b.pixels().any(|p| p.0[3] > 200));
        // The ends drop below the middle (top of a badge).
        let c = carets(&bent).carets;
        assert!(c[0].y > c[8].y && c.last().unwrap().y > c[8].y);
    }
}