//! Document model: layers, selection and undo history.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use image::{GrayImage, Luma, Rgba, RgbaImage};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Returns a new, globally unique number. Used for layer ids and revisions.
pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Integer rectangle in document pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn intersects(&self, o: &IRect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        IRect::new(x, y, (r - x).max(0), (b - y).max(0))
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        IRect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> IRect {
        let x = a.0.min(b.0);
        let y = a.1.min(b.1);
        IRect::new(x, y, (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }
}

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    /// Pixels (straight, non-premultiplied alpha). Shared copy-on-write with the undo history.
    pub image: Arc<RgbaImage>,
    /// Optional layer mask (same size as `image`): 255 = visible, 0 = hidden.
    pub mask: Option<Arc<GrayImage>>,
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    /// Changes whenever the pixels or mask change (see [`Layer::touch`]).
    pub rev: u64,
    /// Region changed since the last texture upload, in layer pixels (for fast partial uploads while painting).
    pub dirty: Option<IRect>,
}

impl Layer {
    pub fn new(name: impl Into<String>, image: RgbaImage) -> Self {
        Self {
            id: next_id(),
            name: name.into(),
            image: Arc::new(image),
            mask: None,
            x: 0,
            y: 0,
            visible: true,
            locked: false,
            opacity: 1.0,
            rev: next_id(),
            dirty: None,
        }
    }

    pub fn filled(name: impl Into<String>, w: u32, h: u32, color: [u8; 4]) -> Self {
        Self::new(name, RgbaImage::from_pixel(w, h, Rgba(color)))
    }

    pub fn width(&self) -> u32 {
        self.image.width()
    }
    pub fn height(&self) -> u32 {
        self.image.height()
    }
    pub fn rect(&self) -> IRect {
        IRect::new(self.x, self.y, self.width() as i32, self.height() as i32)
    }

    /// Marks the whole layer as changed.
    pub fn touch(&mut self) {
        self.rev = next_id();
        self.dirty = None;
    }

    /// Marks a region (layer pixels) as changed without forcing a full re-upload.
    pub fn mark_dirty(&mut self, r: IRect) {
        self.dirty = Some(match self.dirty {
            Some(d) => d.union(&r),
            None => r,
        });
    }

    pub fn image_mut(&mut self) -> &mut RgbaImage {
        Arc::make_mut(&mut self.image)
    }

    pub fn mask_mut(&mut self) -> Option<&mut GrayImage> {
        self.mask.as_mut().map(Arc::make_mut)
    }

    /// Pixels as they are displayed: mask applied to alpha.
    pub fn effective_rgba(&self, region: IRect) -> Vec<u8> {
        let mut out = Vec::with_capacity((region.w * region.h * 4) as usize);
        for y in region.y..region.bottom() {
            for x in region.x..region.right() {
                let p = self.image.get_pixel(x as u32, y as u32).0;
                let a = match &self.mask {
                    Some(m) => (p[3] as u32 * m.get_pixel(x as u32, y as u32).0[0] as u32 / 255) as u8,
                    None => p[3],
                };
                out.extend_from_slice(&[p[0], p[1], p[2], a]);
            }
        }
        out
    }
}

/// A selection: per-pixel weight over the document plus its bounding box.
#[derive(Clone)]
pub struct Selection {
    pub mask: Arc<GrayImage>,
    pub bounds: IRect,
}

impl Selection {
    pub fn rect(doc_w: u32, doc_h: u32, r: IRect) -> Option<Self> {
        let r = r.intersect(&IRect::new(0, 0, doc_w as i32, doc_h as i32));
        if r.is_empty() {
            return None;
        }
        let mut m = GrayImage::new(doc_w, doc_h);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                m.put_pixel(x as u32, y as u32, Luma([255]));
            }
        }
        Some(Self { mask: Arc::new(m), bounds: r })
    }

    pub fn from_mask(mask: GrayImage) -> Option<Self> {
        let bounds = mask_bounds(&mask)?;
        Some(Self { mask: Arc::new(mask), bounds })
    }

    /// Selection weight (0..=1) at a document pixel.
    pub fn weight(&self, x: i32, y: i32) -> f32 {
        if x < 0 || y < 0 || x >= self.mask.width() as i32 || y >= self.mask.height() as i32 {
            return 0.0;
        }
        self.mask.get_pixel(x as u32, y as u32).0[0] as f32 / 255.0
    }

    pub fn inverted(&self) -> Option<Self> {
        let mut m = (*self.mask).clone();
        for p in m.pixels_mut() {
            p.0[0] = 255 - p.0[0];
        }
        Self::from_mask(m)
    }
}

pub fn mask_bounds(m: &GrayImage) -> Option<IRect> {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (x, y, p) in m.enumerate_pixels() {
        if p.0[0] > 0 {
            x0 = x0.min(x as i32);
            y0 = y0.min(y as i32);
            x1 = x1.max(x as i32);
            y1 = y1.max(y as i32);
        }
    }
    (x0 <= x1).then(|| IRect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

#[derive(Clone)]
struct Snapshot {
    label: String,
    width: u32,
    height: u32,
    layers: Vec<Layer>,
    active: usize,
    selection: Option<Selection>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

const MAX_HISTORY: usize = 64;

pub struct Document {
    pub name: String,
    pub path: Option<std::path::PathBuf>,
    pub width: u32,
    pub height: u32,
    /// Bottom to top.
    pub layers: Vec<Layer>,
    pub active: usize,
    pub selection: Option<Selection>,
    pub dirty: bool,
    history: History,
}

impl Document {
    pub fn new(name: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            name: name.into(),
            path: None,
            width,
            height,
            layers: Vec::new(),
            active: 0,
            selection: None,
            dirty: false,
            history: History::default(),
        }
    }

    pub fn with_layer(name: impl Into<String>, layer: Layer) -> Self {
        let mut d = Self::new(name, layer.width(), layer.height());
        d.layers.push(layer);
        d
    }

    pub fn bounds(&self) -> IRect {
        IRect::new(0, 0, self.width as i32, self.height as i32)
    }

    pub fn active_layer(&self) -> Option<&Layer> {
        self.layers.get(self.active)
    }
    pub fn active_layer_mut(&mut self) -> Option<&mut Layer> {
        self.layers.get_mut(self.active)
    }

    /// Saves the current state so it can be undone. Call before every change.
    pub fn checkpoint(&mut self, label: &str) {
        self.history.undo.push(self.snapshot(label));
        if self.history.undo.len() > MAX_HISTORY {
            self.history.undo.remove(0);
        }
        self.history.redo.clear();
        self.dirty = true;
    }

    /// Drops the last checkpoint without restoring it (used when a dialog with live preview is cancelled
    /// after the caller already put the original pixels back).
    pub fn discard_checkpoint(&mut self) {
        self.history.undo.pop();
    }

    fn snapshot(&self, label: &str) -> Snapshot {
        Snapshot {
            label: label.to_owned(),
            width: self.width,
            height: self.height,
            layers: self.layers.clone(),
            active: self.active,
            selection: self.selection.clone(),
        }
    }

    fn restore(&mut self, s: Snapshot) {
        self.width = s.width;
        self.height = s.height;
        self.layers = s.layers;
        self.active = s.active.min(self.layers.len().saturating_sub(1));
        self.selection = s.selection;
        // Painting changes pixels without changing `rev`; force a fresh upload of everything restored.
        for l in &mut self.layers {
            l.touch();
        }
        self.dirty = true;
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo.last().map(|s| s.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo.last().map(|s| s.label.as_str())
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.history.undo.pop() {
            let label = s.label.clone();
            self.history.redo.push(self.snapshot(&label));
            self.restore(s);
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.history.redo.pop() {
            let label = s.label.clone();
            self.history.undo.push(self.snapshot(&label));
            self.restore(s);
        }
    }

    pub fn add_layer(&mut self, layer: Layer) {
        let at = if self.layers.is_empty() { 0 } else { self.active + 1 };
        self.layers.insert(at, layer);
        self.active = at;
    }

    /// Unique-ish layer name like "Camada 3".
    pub fn next_layer_name(&self, base: &str) -> String {
        let mut n = self.layers.len() + 1;
        loop {
            let name = format!("{base} {n}");
            if !self.layers.iter().any(|l| l.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// Flattens all visible layers into one image the size of the document.
    pub fn composite(&self) -> RgbaImage {
        let refs: Vec<&Layer> = self.layers.iter().filter(|l| l.visible).collect();
        composite_layers(self.width, self.height, &refs)
    }
}

/// Composites layers (bottom to top, "normal" blending with opacity and masks) onto a transparent canvas.
pub fn composite_layers(width: u32, height: u32, layers: &[&Layer]) -> RgbaImage {
    use rayon::prelude::*;
    let mut out = RgbaImage::new(width, height);
    let w = width as usize;
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let y = y as i32;
        for l in layers {
            if y < l.y || y >= l.y + l.height() as i32 {
                continue;
            }
            let ly = (y - l.y) as u32;
            let x0 = l.x.max(0);
            let x1 = (l.x + l.width() as i32).min(width as i32);
            for x in x0..x1 {
                let lx = (x - l.x) as u32;
                let s = l.image.get_pixel(lx, ly).0;
                let mut sa = s[3] as f32 / 255.0 * l.opacity;
                if let Some(m) = &l.mask {
                    sa *= m.get_pixel(lx, ly).0[0] as f32 / 255.0;
                }
                if sa <= 0.0 {
                    continue;
                }
                let i = x as usize * 4;
                let d = &mut row[i..i + 4];
                let da = d[3] as f32 / 255.0;
                let oa = sa + da * (1.0 - sa);
                for c in 0..3 {
                    let sc = s[c] as f32 / 255.0;
                    let dc = d[c] as f32 / 255.0;
                    let oc = (sc * sa + dc * da * (1.0 - sa)) / oa.max(1e-6);
                    d[c] = (oc * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                d[3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_respects_offset_and_opacity() {
        let mut a = Layer::filled("a", 2, 2, [255, 0, 0, 255]);
        a.x = 1;
        a.opacity = 0.5;
        let out = composite_layers(4, 2, &[&a]);
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
        assert_eq!(out.get_pixel(1, 0).0, [255, 0, 0, 128]);
        assert_eq!(out.get_pixel(3, 1).0[3], 0);
    }

    #[test]
    fn undo_redo_roundtrip() {
        let mut d = Document::with_layer("t", Layer::filled("bg", 4, 4, [0, 0, 0, 255]));
        d.checkpoint("pintar");
        d.layers[0].image_mut().put_pixel(0, 0, Rgba([255, 255, 255, 255]));
        d.undo();
        assert_eq!(d.layers[0].image.get_pixel(0, 0).0, [0, 0, 0, 255]);
        d.redo();
        assert_eq!(d.layers[0].image.get_pixel(0, 0).0, [255, 255, 255, 255]);
    }
}
