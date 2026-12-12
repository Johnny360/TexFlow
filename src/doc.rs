//! Document model: layers, selection and undo history.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use image::{GrayImage, Luma, Rgba, RgbaImage};

use crate::ops::adjust::Adjustments;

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

/// A non-destructive adjustment attached to a layer, limited by its own mask.
/// A layer can have several, e.g. one per tree in a vegetation atlas.
#[derive(Clone)]
pub struct Adjustment {
    pub id: u64,
    pub name: String,
    pub params: Adjustments,
    /// Where it applies (same size as the layer): 255 = fully, 0 = not at all. `None` = everywhere.
    pub mask: Option<Arc<GrayImage>>,
    pub visible: bool,
}

impl Adjustment {
    pub fn new(name: impl Into<String>, mask: Option<GrayImage>) -> Self {
        Self { id: next_id(), name: name.into(), params: Adjustments::default(), mask: mask.map(Arc::new), visible: true }
    }
}

/// How a layer mixes with what is below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    Add,
    Subtract,
    Darken,
    Lighten,
    Difference,
}

impl BlendMode {
    pub const ALL: [BlendMode; 10] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::Difference,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => tr!("Normal", "Normal"),
            BlendMode::Multiply => tr!("Multiply", "Multiplicar"),
            BlendMode::Screen => tr!("Screen", "Tela (clarear)"),
            BlendMode::Overlay => tr!("Overlay", "Sobrepor"),
            BlendMode::SoftLight => tr!("Soft light", "Luz suave"),
            BlendMode::Add => tr!("Add", "Adição"),
            BlendMode::Subtract => tr!("Subtract", "Subtração"),
            BlendMode::Darken => tr!("Darken", "Escurecer"),
            BlendMode::Lighten => tr!("Lighten", "Clarear"),
            BlendMode::Difference => tr!("Difference", "Diferença"),
        }
    }

    /// Short name for the layer row.
    pub fn short(self) -> &'static str {
        match self {
            BlendMode::Normal => tr!("Normal", "Normal"),
            BlendMode::Multiply => tr!("Multiply", "Multipl."),
            BlendMode::Screen => tr!("Screen", "Tela"),
            BlendMode::Overlay => tr!("Overlay", "Sobrepor"),
            BlendMode::SoftLight => tr!("Soft light", "Luz suave"),
            BlendMode::Add => tr!("Add", "Adição"),
            BlendMode::Subtract => tr!("Subtract", "Subtr."),
            BlendMode::Darken => tr!("Darken", "Escurecer"),
            BlendMode::Lighten => tr!("Lighten", "Clarear"),
            BlendMode::Difference => tr!("Difference", "Diferença"),
        }
    }

    /// Blends one channel (0..1): `b` below, `s` the layer.
    #[inline]
    pub fn mix(self, b: f32, s: f32) -> f32 {
        match self {
            BlendMode::Normal => s,
            BlendMode::Multiply => b * s,
            BlendMode::Screen => b + s - b * s,
            BlendMode::Overlay => {
                if b < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
            }
            BlendMode::SoftLight => (1.0 - 2.0 * s) * b * b + 2.0 * s * b,
            BlendMode::Add => (b + s).min(1.0),
            BlendMode::Subtract => (b - s).max(0.0),
            BlendMode::Darken => b.min(s),
            BlendMode::Lighten => b.max(s),
            BlendMode::Difference => (b - s).abs(),
        }
    }
}

/// What the brush and fills act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Pixels,
    LayerMask,
    /// The mask of the adjustment with this id.
    AdjustmentMask(u64),
}

/// The unrotated pixels a transformed layer was drawn from, and the box they fill. With it the
/// transform box opens again at the same angle, and later transforms start from the original
/// pixels instead of resampling the result again.
#[derive(Clone)]
pub struct Frame {
    pub source: Arc<RgbaImage>,
    pub mask: Option<Arc<GrayImage>>,
    /// Size and angle of the box; its centre is the centre of the layer.
    pub w: f32,
    pub h: f32,
    pub angle: f32,
}

#[derive(Clone)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    /// Pixels (straight, non-premultiplied alpha). Shared copy-on-write with the undo history.
    pub image: Arc<RgbaImage>,
    /// Optional layer mask (same size as `image`): 255 = visible, 0 = hidden.
    pub mask: Option<Arc<GrayImage>>,
    /// Non-destructive adjustments, applied in order.
    pub adjustments: Vec<Adjustment>,
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    pub locked: bool,
    /// Painting and fills keep the alpha of every pixel (recolour an icon without touching its shape).
    pub alpha_locked: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    /// Set on layers made with the shape tool: the shape is redrawn from this when it is edited
    /// or resized. Painting on the pixels turns the layer into a plain image.
    pub shape: Option<crate::ops::paint::ShapeStyle>,
    /// The layer keeps its place: it cannot be moved, and "Arrange atlas" leaves it where it is
    /// (the other layers go around it). `locked` locks everything.
    pub lock_move: bool,
    /// The layer keeps its size and angle (Transform only moves it; the atlas does not resize it).
    pub lock_size: bool,
    /// Set on text layers: the text is drawn again from this whenever it changes.
    pub text: Option<crate::text::TextData>,
    /// What the pixels were drawn from by the last transform (see [`Frame`]).
    pub frame: Option<Frame>,
    /// Changes whenever the pixels, masks or adjustments change (see [`Layer::touch`]).
    pub rev: u64,
    /// Changes on every partial change while painting (see [`Layer::mark_dirty`]).
    pub generation: u64,
    /// Region changed this frame, in layer pixels (for fast partial texture uploads while painting).
    pub dirty: Option<IRect>,
}

impl Layer {
    pub fn new(name: impl Into<String>, image: RgbaImage) -> Self {
        Self {
            id: next_id(),
            name: name.into(),
            image: Arc::new(image),
            mask: None,
            adjustments: Vec::new(),
            x: 0,
            y: 0,
            visible: true,
            locked: false,
            alpha_locked: false,
            opacity: 1.0,
            blend: BlendMode::Normal,
            shape: None,
            lock_move: false,
            lock_size: false,
            text: None,
            frame: None,
            rev: next_id(),
            generation: 0,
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
        self.generation = next_id();
        self.dirty = Some(match self.dirty {
            Some(d) => d.union(&r),
            None => r,
        });
    }

    pub fn image_mut(&mut self) -> &mut RgbaImage {
        self.shape = None;
        self.text = None;
        self.frame = None;
        Arc::make_mut(&mut self.image)
    }

    /// Redraws a shape layer at `w`×`h` from its style (nothing for other layers).
    /// Adjustment masks follow the pixels only one transform at a time: with them the layer
    /// keeps no [`Frame`].
    pub fn has_adjustment_masks(&self) -> bool {
        self.adjustments.iter().any(|a| a.mask.is_some())
    }

    /// The frame, when it still describes the pixels.
    pub fn frame(&self) -> Option<&Frame> {
        self.frame.as_ref().filter(|_| !self.has_adjustment_masks())
    }

    /// Box of the transform tool for this layer: rotated when the layer was rotated before.
    pub fn placement(&self) -> crate::ops::transform::Placement {
        let r = self.rect();
        match self.frame() {
            Some(f) => crate::ops::transform::Placement { cx: r.x as f32 + r.w as f32 / 2.0, cy: r.y as f32 + r.h as f32 / 2.0, w: f.w, h: f.h, angle: f.angle },
            None => crate::ops::transform::Placement::from_rect(r),
        }
    }

    /// The layer may not be moved.
    pub fn fixed_position(&self) -> bool {
        self.locked || self.lock_move
    }

    /// The layer may not be scaled or rotated.
    pub fn fixed_size(&self) -> bool {
        self.locked || self.lock_size
    }

    /// True for layers drawn from data (shapes and text), which stay editable.
    pub fn is_vector(&self) -> bool {
        self.shape.is_some() || self.text.is_some()
    }

    /// Angle of the layer (radians): 0 unless it was rotated with Transform.
    pub fn angle(&self) -> f32 {
        self.frame().map_or(0.0, |f| f.angle)
    }

    /// Turns a shape or text layer to `angle` (radians) around its centre, redrawing it from its
    /// data (no quality loss).
    pub fn set_angle(&mut self, angle: f32) {
        if !self.is_vector() || self.has_adjustment_masks() {
            return;
        }
        if self.frame.is_none() {
            if angle == 0.0 {
                return;
            }
            let (w, h) = (self.width() as f32, self.height() as f32);
            self.frame = Some(Frame { source: self.image.clone(), mask: self.mask.clone(), w, h, angle: 0.0 });
        }
        if let Some(f) = &mut self.frame {
            f.angle = angle;
        }
        self.refresh();
    }

    /// Draws a shape or text layer again from its data, keeping its place, size and angle.
    pub fn refresh(&mut self) {
        use crate::ops::transform::{Placement, render_gray, render_rgba};
        let r = self.rect();
        let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
        let frame = self.frame().cloned();
        let src = if let Some(st) = self.shape {
            let (w, h) = frame.as_ref().map_or((self.width(), self.height()), |f| (f.w.round().max(1.0) as u32, f.h.round().max(1.0) as u32));
            crate::ops::paint::render_shape(w.max(1), h.max(1), &st)
        } else if let Some(t) = &mut self.text {
            let (img, off) = crate::text::render(t);
            if frame.is_none() {
                // Keep the anchor (start of the first baseline) where it was.
                let (ax, ay) = (self.x + t.offset.0, self.y + t.offset.1);
                t.offset = off;
                self.x = ax - off.0;
                self.y = ay - off.1;
            } else {
                t.offset = off;
            }
            img
        } else {
            return;
        };
        match frame {
            Some(f) => {
                // Same scale as before for text (its box follows the new text size).
                let (w, h) = if self.text.is_some() {
                    let (sx, sy) = (f.w / f.source.width().max(1) as f32, f.h / f.source.height().max(1) as f32);
                    (src.width() as f32 * sx, src.height() as f32 * sy)
                } else {
                    (f.w, f.h)
                };
                let place = Placement { cx, cy, w, h, angle: f.angle };
                let (img, x, y) = render_rgba(&src, &place);
                self.image = Arc::new(img);
                self.mask = f.mask.as_ref().map(|m| Arc::new(render_gray(m, &place)));
                self.x = x;
                self.y = y;
                self.frame = Some(Frame { source: Arc::new(src), mask: f.mask, w, h, angle: f.angle });
            }
            None => {
                let (w, h) = src.dimensions();
                if self.shape.is_some() {
                    // A resized shape keeps its centre.
                    self.x = (cx - w as f32 / 2.0).round() as i32;
                    self.y = (cy - h as f32 / 2.0).round() as i32;
                }
                self.image = Arc::new(src);
                let resize = |m: &GrayImage| image::imageops::resize(m, w, h, image::imageops::FilterType::Triangle);
                if let Some(m) = &self.mask {
                    self.mask = Some(Arc::new(resize(m)));
                }
                for a in &mut self.adjustments {
                    if let Some(m) = &a.mask {
                        a.mask = Some(Arc::new(resize(m)));
                    }
                }
            }
        }
        self.touch();
    }

    pub fn adjustment(&self, id: u64) -> Option<&Adjustment> {
        self.adjustments.iter().find(|a| a.id == id)
    }
    pub fn adjustment_mut(&mut self, id: u64) -> Option<&mut Adjustment> {
        self.adjustments.iter_mut().find(|a| a.id == id)
    }

    /// The mask a target paints into, created (fully white) when it does not exist yet.
    pub fn target_mask_mut(&mut self, t: Target) -> Option<&mut GrayImage> {
        let (w, h) = (self.width(), self.height());
        let slot = match t {
            Target::Pixels => return None,
            Target::LayerMask => {
                // The painted mask no longer matches the one the frame keeps.
                self.frame = None;
                &mut self.mask
            }
            Target::AdjustmentMask(id) => &mut self.adjustment_mut(id)?.mask,
        };
        Some(Arc::make_mut(slot.get_or_insert_with(|| Arc::new(GrayImage::from_pixel(w, h, Luma([255]))))))
    }

    pub fn target_mask(&self, t: Target) -> Option<&Arc<GrayImage>> {
        match t {
            Target::Pixels => None,
            Target::LayerMask => self.mask.as_ref(),
            Target::AdjustmentMask(id) => self.adjustment(id)?.mask.as_ref(),
        }
    }

    /// True when the pixels are displayed as they are (no mask, no visible adjustment).
    pub fn is_plain(&self) -> bool {
        self.mask.is_none() && !self.adjustments.iter().any(|a| a.visible && !a.params.is_identity())
    }

    /// One pixel as displayed: adjustments applied, layer mask in alpha (opacity not included).
    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let mut p = self.image.get_pixel(x, y).0;
        let mut adjusted = false;
        let mut c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
        for a in &self.adjustments {
            if !a.visible || a.params.is_identity() {
                continue;
            }
            let k = a.mask.as_ref().map_or(1.0, |m| m.get_pixel(x, y).0[0] as f32 / 255.0);
            if k > 0.0 {
                let d = a.params.apply_rgb(c);
                for i in 0..3 {
                    c[i] += (d[i] - c[i]) * k;
                }
                adjusted = true;
            }
        }
        if adjusted {
            for i in 0..3 {
                p[i] = (c[i] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        if let Some(m) = &self.mask {
            p[3] = (p[3] as u32 * m.get_pixel(x, y).0[0] as u32 / 255) as u8;
        }
        p
    }

    /// Pixels of a region as they are displayed.
    pub fn effective_rgba(&self, region: IRect) -> Vec<u8> {
        use rayon::prelude::*;
        let w = region.w.max(0) as usize;
        let mut out = vec![0u8; w * region.h.max(0) as usize * 4];
        if w == 0 {
            return out;
        }
        out.par_chunks_mut(w * 4).enumerate().for_each(|(row, dst)| {
            let y = (region.y + row as i32) as u32;
            for i in 0..w {
                let p = self.pixel((region.x + i as i32) as u32, y);
                dst[i * 4..i * 4 + 4].copy_from_slice(&p);
            }
        });
        out
    }

    /// Applies a function to the pixels and every mask (used by resize, flip, tile…).
    pub fn map_all(&mut self, f_rgba: impl Fn(&RgbaImage) -> RgbaImage, f_gray: impl Fn(&GrayImage) -> GrayImage) {
        // Flipped or resampled pixels no longer match the text or the transform source.
        self.text = None;
        self.frame = None;
        self.image = Arc::new(f_rgba(&self.image));
        if let Some(m) = &self.mask {
            self.mask = Some(Arc::new(f_gray(m)));
        }
        for a in &mut self.adjustments {
            if let Some(m) = &a.mask {
                a.mask = Some(Arc::new(f_gray(m)));
            }
        }
        self.touch();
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
    /// (label, gesture) of the last merged checkpoint: changes from one slider drag are one step.
    merge: Option<(String, u64)>,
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
    /// Extra layers selected together with the active one (ids), for moving or arranging several.
    pub selected: Vec<u64>,
    pub dirty: bool,
    /// Goes up with every change (undo and redo included): autosave compares it.
    pub edits: u64,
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
            selected: Vec::new(),
            dirty: false,
            edits: 0,
            history: History::default(),
        }
    }

    /// The document without its undo history (cheap: images are shared), to save it in the
    /// background.
    pub fn copy_for_save(&self) -> Document {
        Document {
            name: self.name.clone(),
            path: self.path.clone(),
            width: self.width,
            height: self.height,
            layers: self.layers.clone(),
            active: self.active,
            selection: self.selection.clone(),
            selected: self.selected.clone(),
            dirty: self.dirty,
            edits: self.edits,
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

    /// Indices of the selected layers (always includes the active one), bottom to top.
    pub fn selected_indices(&self) -> Vec<usize> {
        (0..self.layers.len()).filter(|&i| i == self.active || self.selected.contains(&self.layers[i].id)).collect()
    }

    pub fn is_selected(&self, i: usize) -> bool {
        i == self.active || self.layers.get(i).is_some_and(|l| self.selected.contains(&l.id))
    }

    /// Makes `i` the active layer; with `add` the previous selection is kept (multi-select).
    pub fn select_layer(&mut self, i: usize, add: bool) {
        if add {
            if let Some(cur) = self.layers.get(self.active)
                && !self.selected.contains(&cur.id) {
                    self.selected.push(cur.id);
                }
        } else {
            self.selected.clear();
        }
        self.active = i;
    }

    /// Removes `i` from a multi-selection.
    pub fn deselect_layer(&mut self, i: usize) {
        let id = self.layers[i].id;
        self.selected.retain(|&s| s != id);
        if i == self.active
            && let Some(j) = (0..self.layers.len()).rev().find(|&j| self.selected.contains(&self.layers[j].id)) {
                self.active = j;
                let id = self.layers[j].id;
                self.selected.retain(|&s| s != id);
            }
    }

    /// Saves the current state so it can be undone. Call before every change.
    pub fn checkpoint(&mut self, label: &str) {
        self.history.merge = None;
        self.history.undo.push(self.snapshot(label));
        if self.history.undo.len() > MAX_HISTORY {
            self.history.undo.remove(0);
        }
        self.history.redo.clear();
        self.dirty = true;
        self.edits += 1;
    }

    /// Like [`Self::checkpoint`], but repeated calls with the same label during one gesture
    /// (one mouse press, see `Editor::gesture`) make a single undo step.
    pub fn checkpoint_merge(&mut self, label: &str, gesture: u64) {
        let key = (label.to_owned(), gesture);
        if self.history.merge.as_ref() == Some(&key) && self.undo_label() == Some(label) {
            self.dirty = true;
            self.edits += 1;
            return;
        }
        self.checkpoint(label);
        self.history.merge = Some(key);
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
        self.edits += 1;
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo.last().map(|s| s.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo.last().map(|s| s.label.as_str())
    }

    pub fn undo(&mut self) {
        self.history.merge = None;
        if let Some(s) = self.history.undo.pop() {
            let label = s.label.clone();
            self.history.redo.push(self.snapshot(&label));
            self.restore(s);
        }
    }

    pub fn redo(&mut self) {
        self.history.merge = None;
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

/// Composites layers (bottom to top, with blend modes, opacity and masks) onto a transparent canvas.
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
                let s = l.pixel(lx, ly);
                let sa = s[3] as f32 / 255.0 * l.opacity;
                if sa <= 0.0 {
                    continue;
                }
                let i = x as usize * 4;
                let d = &mut row[i..i + 4];
                let da = d[3] as f32 / 255.0;
                let oa = sa + da * (1.0 - sa);
                for c in 0..3 {
                    let mut sc = s[c] as f32 / 255.0;
                    let dc = d[c] as f32 / 255.0;
                    if l.blend != BlendMode::Normal {
                        // Where there is something below, the layer shows the blended colour.
                        sc = (1.0 - da) * sc + da * l.blend.mix(dc, sc);
                    }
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
    fn separate_slider_drags_are_separate_steps() {
        let mut d = Document::with_layer("t", Layer::filled("bg", 1, 1, [0, 0, 0, 255]));
        for (gesture, v) in [(1, 10u8), (1, 20), (2, 30), (2, 40)] {
            d.checkpoint_merge("Editar", gesture);
            d.layers[0].image_mut().put_pixel(0, 0, Rgba([v, 0, 0, 255]));
        }
        d.undo();
        assert_eq!(d.layers[0].image.get_pixel(0, 0).0[0], 20, "only the second drag is undone");
        d.undo();
        assert_eq!(d.layers[0].image.get_pixel(0, 0).0[0], 0);
    }

    #[test]
    fn multiply_darkens_what_is_below() {
        let bg = Layer::filled("bg", 1, 1, [200, 100, 50, 255]);
        let mut top = Layer::filled("top", 1, 1, [128, 128, 128, 255]);
        top.blend = BlendMode::Multiply;
        let out = composite_layers(1, 1, &[&bg, &top]);
        assert_eq!(out.get_pixel(0, 0).0, [100, 50, 25, 255]);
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

    #[test]
    fn adjustment_applies_only_inside_its_mask() {
        let mut l = Layer::filled("a", 2, 1, [100, 100, 100, 255]);
        let mut m = GrayImage::new(2, 1);
        m.put_pixel(1, 0, Luma([255]));
        let mut a = Adjustment::new("aj", Some(m));
        a.params.invert = true;
        l.adjustments.push(a);
        assert_eq!(l.pixel(0, 0), [100, 100, 100, 255]);
        assert_eq!(l.pixel(1, 0), [155, 155, 155, 255]);
        let img = composite_layers(2, 1, &[&l]);
        assert_eq!(img.get_pixel(1, 0).0, [155, 155, 155, 255]);
    }
}
