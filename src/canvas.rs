//! The canvas: draws the document with GPU textures (one per layer) and runs the tools.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use image::{GrayImage, RgbaImage, imageops};

use crate::app::{CanvasBg, Editor, GridMode, SelShape, Settings, ShapeFill, ShapeKind, Tab, Tool, layer_weight, with_alpha_lock};
use crate::doc::{BlendMode, Document, Frame, IRect, Layer, Selection, Target, composite_layers};
use crate::ops::atlas::{self, Guide};
use crate::ops::paint;
use crate::ops::transform::{self, Placement};
use crate::theme;

const TEX_OPTIONS: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Nearest,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::ClampToEdge,
    mipmap_mode: None,
};
const TEX_OPTIONS_SMOOTH: TextureOptions = TextureOptions { magnification: egui::TextureFilter::Linear, ..TEX_OPTIONS };

const GUIDE: Color32 = Color32::from_rgb(0xFF, 0x9F, 0x1C);
const BLOCK: Color32 = Color32::from_rgb(0xF0, 0x4D, 0x5E);
const GRID: Color32 = Color32::from_rgba_premultiplied(0, 150, 190, 150);
/// The whole layer: crop window in box-relative units (left, top, right, bottom).
pub const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

struct Entry {
    rev: u64,
    generation: u64,
    tex: TextureHandle,
}

/// GPU textures of layers and masks, re-uploaded only when they change.
#[derive(Default)]
pub struct Textures {
    layers: HashMap<u64, Entry>,
    /// (layer id, 0 = layer mask / adjustment id)
    masks: HashMap<(u64, u64), Entry>,
    checker_dark: Option<TextureHandle>,
    checker_light: Option<TextureHandle>,
    smooth: bool,
    /// Layers flattened on the CPU, for blend modes the GPU drawing cannot do.
    blend_group: Option<CompTex>,
    /// Corner preview of the final texture.
    preview: Option<CompTex>,
    /// Transform source of the layer being transformed: (layer id, source pointer, rev).
    source: Option<(u64, usize, u64, TextureHandle)>,
}

struct CompTex {
    key: u64,
    tex: TextureHandle,
    at: f64,
}

/// Changes whenever anything that affects how these layers look changes.
fn layers_key(layers: &[&Layer], w: u32, h: u32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (w, h).hash(&mut hs);
    for l in layers {
        (l.id, l.rev, l.generation, l.x, l.y, l.opacity.to_bits(), l.blend as u8, l.visible).hash(&mut hs);
    }
    hs.finish()
}

/// A texture made from `make`, remade when `key` changes but at most every `every` seconds.
#[allow(clippy::too_many_arguments)]
fn cached_tex(slot: &mut Option<CompTex>, ctx: &egui::Context, name: &str, key: u64, now: f64, every: f64, opts: TextureOptions, make: impl FnOnce() -> RgbaImage) -> egui::TextureId {
    match slot {
        Some(c) if c.key == key => c.tex.id(),
        Some(c) if now - c.at < every => {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
            c.tex.id()
        }
        _ => {
            let img = make();
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            match slot {
                Some(c) => {
                    c.tex.set(ci, opts);
                    c.key = key;
                    c.at = now;
                    c.tex.id()
                }
                None => {
                    let tex = ctx.load_texture(name, ci, opts);
                    let id = tex.id();
                    *slot = Some(CompTex { key, tex, at: now });
                    id
                }
            }
        }
    }
}

/// White with alpha = hidden amount: drawn black it is the mask thumbnail,
/// drawn red it is the "quick mask" overlay on the canvas.
fn mask_image(m: &GrayImage, r: IRect) -> egui::ColorImage {
    let mut px = Vec::with_capacity((r.w * r.h) as usize);
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            let a = 255 - m.get_pixel(x as u32, y as u32).0[0];
            px.push(Color32::from_rgba_unmultiplied(255, 255, 255, a));
        }
    }
    egui::ColorImage::new([r.w as usize, r.h as usize], px)
}

impl Textures {
    fn opts(&self) -> TextureOptions {
        if self.smooth { TEX_OPTIONS_SMOOTH } else { TEX_OPTIONS }
    }

    /// Switches between crisp and smooth magnification (re-uploads every texture).
    pub fn set_smooth(&mut self, smooth: bool) {
        if smooth != self.smooth {
            self.smooth = smooth;
            self.layers.clear();
            self.masks.clear();
        }
    }

    /// The unrotated pixels a transformed layer was drawn from (see [`Frame`]).
    pub fn source(&mut self, ctx: &egui::Context, l: &Layer) -> egui::TextureId {
        let Some(f) = l.frame() else { return self.layer(ctx, l) };
        let key = (l.id, Arc::as_ptr(&f.source) as usize, l.rev);
        if let Some(s) = &self.source
            && (s.0, s.1, s.2) == key
        {
            return s.3.id();
        }
        let mut tmp = l.clone();
        tmp.image = f.source.clone();
        tmp.mask = f.mask.clone();
        let size = [tmp.width() as usize, tmp.height() as usize];
        let all = IRect::new(0, 0, size[0] as i32, size[1] as i32);
        let ci = if tmp.is_plain() {
            egui::ColorImage::from_rgba_unmultiplied(size, tmp.image.as_raw())
        } else {
            egui::ColorImage::from_rgba_unmultiplied(size, &tmp.effective_rgba(all))
        };
        let tex = ctx.load_texture("transform-source", ci, self.opts());
        let id = tex.id();
        self.source = Some((key.0, key.1, key.2, tex));
        id
    }

    pub fn layer(&mut self, ctx: &egui::Context, l: &Layer) -> egui::TextureId {
        let opts = self.opts();
        let size = [l.width() as usize, l.height() as usize];
        let all = IRect::new(0, 0, size[0] as i32, size[1] as i32);
        let full = |l: &Layer| {
            if l.is_plain() {
                egui::ColorImage::from_rgba_unmultiplied(size, l.image.as_raw())
            } else {
                egui::ColorImage::from_rgba_unmultiplied(size, &l.effective_rgba(all))
            }
        };
        match self.layers.get_mut(&l.id) {
            Some(e) if e.rev == l.rev && e.tex.resolution() == size => {
                if e.generation != l.generation {
                    match l.dirty.map(|d| d.intersect(&all)) {
                        Some(d) if !d.is_empty() => {
                            let img = egui::ColorImage::from_rgba_unmultiplied([d.w as usize, d.h as usize], &l.effective_rgba(d));
                            e.tex.set_partial([d.x as usize, d.y as usize], img, opts);
                        }
                        _ => e.tex.set(full(l), opts),
                    }
                    e.generation = l.generation;
                }
                e.tex.id()
            }
            Some(e) => {
                e.tex.set(full(l), opts);
                e.rev = l.rev;
                e.generation = l.generation;
                e.tex.id()
            }
            None => {
                let tex = ctx.load_texture(format!("layer-{}", l.id), full(l), opts);
                let id = tex.id();
                self.layers.insert(l.id, Entry { rev: l.rev, generation: l.generation, tex });
                id
            }
        }
    }

    /// Texture of a mask (layer mask or adjustment mask), see [`mask_image`].
    pub fn mask(&mut self, ctx: &egui::Context, l: &Layer, t: Target) -> Option<egui::TextureId> {
        let m = l.target_mask(t)?;
        let key = (l.id, match t { Target::AdjustmentMask(id) => id, _ => 0 });
        let all = IRect::new(0, 0, m.width() as i32, m.height() as i32);
        let size = [m.width() as usize, m.height() as usize];
        let opts = self.opts();
        Some(match self.masks.get_mut(&key) {
            Some(e) if e.rev == l.rev && e.tex.resolution() == size => {
                if e.generation != l.generation {
                    match l.dirty.map(|d| d.intersect(&all)) {
                        Some(d) if !d.is_empty() => e.tex.set_partial([d.x as usize, d.y as usize], mask_image(m, d), opts),
                        _ => e.tex.set(mask_image(m, all), opts),
                    }
                    e.generation = l.generation;
                }
                e.tex.id()
            }
            Some(e) => {
                e.tex.set(mask_image(m, all), opts);
                e.rev = l.rev;
                e.generation = l.generation;
                e.tex.id()
            }
            None => {
                let tex = ctx.load_texture(format!("mask-{}-{}", key.0, key.1), mask_image(m, all), opts);
                let id = tex.id();
                self.masks.insert(key, Entry { rev: l.rev, generation: l.generation, tex });
                id
            }
        })
    }

    pub fn checker(&mut self, ctx: &egui::Context, light: bool) -> egui::TextureId {
        let slot = if light { &mut self.checker_light } else { &mut self.checker_dark };
        slot.get_or_insert_with(|| {
            let (a, b) = if light { (Color32::from_gray(0xFF), Color32::from_gray(0xCC)) } else { (Color32::from_gray(0x3A), Color32::from_gray(0x2C)) };
            let img = egui::ColorImage::new([2, 2], vec![a, b, b, a]);
            ctx.load_texture(
                "checker",
                img,
                TextureOptions { magnification: egui::TextureFilter::Nearest, wrap_mode: egui::TextureWrapMode::Repeat, ..TEX_OPTIONS },
            )
        })
        .id()
    }

    pub fn retain(&mut self, alive: &HashSet<u64>) {
        self.layers.retain(|id, _| alive.contains(id));
        self.masks.retain(|(id, _), _| alive.contains(id));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelMode {
    Replace,
    Add,
    Subtract,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    Move,
    Rotate,
    /// Corner or edge: signs of the local x / y direction (0 = that axis does not change).
    Scale(i8, i8),
}

/// Free transform in progress on one layer.
#[derive(Clone)]
pub struct TransformState {
    pub layer_id: u64,
    pub start: Placement,
    pub place: Placement,
    /// Where the layer pixels sit inside the box, in box units (`FULL` = they fill it).
    /// Changes only in crop mode, where resizing the box cuts or extends the layer.
    pub crop: [f32; 4],
}

impl TransformState {
    pub fn new(layer_id: u64, p: Placement) -> Self {
        Self { layer_id, start: p, place: p, crop: FULL }
    }
    pub fn changed(&self) -> bool {
        self.place != self.start || self.crop != FULL
    }
}

/// Keeps the layer pixels where they are in the document while the box goes from `from` to `to`
/// (same angle).
pub fn recrop(crop: [f32; 4], from: &Placement, to: &Placement) -> [f32; 4] {
    let conv = |u: f32, v: f32| {
        let (x, y) = from.to_doc((u - 0.5) * from.w, (v - 0.5) * from.h);
        let (lx, ly) = to.to_local(x, y);
        (lx / to.w + 0.5, ly / to.h + 0.5)
    };
    let (u0, v0) = conv(crop[0], crop[1]);
    let (u1, v1) = conv(crop[2], crop[3]);
    [u0, v0, u1, v1]
}

pub enum Drag {
    Pan,
    Move { layers: Vec<usize>, grab: Pos2, starts: Vec<(i32, i32)>, checkpointed: bool },
    Marquee { start: Pos2, current: Pos2 },
    Paint { last: (f32, f32) },
    Select { start: (i32, i32), current: (i32, i32), mode: SelMode },
    /// Freehand lasso: the points go into `Editor::lasso`.
    Lasso,
    Transform { handle: Handle, grab: Pos2, start: Placement, crop: [f32; 4] },
    /// Moving the selected pixels: they are lifted on the first movement.
    Float { grab: Pos2, lifted: bool },
    Gradient { start: Pos2, current: Pos2 },
    Shape { start: Pos2, current: Pos2 },
}

/// Selected pixels lifted out of their layer while the move tool drags them.
/// One edge of the selection outline, in document pixels.
/// Text being typed on the canvas: the layer, the cursor (a character index) and whether the
/// whole text is selected (typing replaces it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextCaret {
    pub layer: u64,
    pub pos: usize,
    pub all: bool,
}

/// From text space (the anchor at 0, 0) to document pixels, as the layer is drawn.
pub fn text_to_doc(l: &Layer, t: &crate::text::TextData, x: f32, y: f32) -> (f32, f32) {
    let (sx, sy) = (t.offset.0 as f32 + x, t.offset.1 as f32 + y);
    match l.frame() {
        None => (l.x as f32 + sx, l.y as f32 + sy),
        Some(f) => {
            let pl = l.placement();
            let (u, v) = (sx / f.source.width().max(1) as f32 - 0.5, sy / f.source.height().max(1) as f32 - 0.5);
            pl.to_doc(u * pl.w, v * pl.h)
        }
    }
}

/// Inverse of [`text_to_doc`].
fn doc_to_text(l: &Layer, t: &crate::text::TextData, x: f32, y: f32) -> (f32, f32) {
    let (sx, sy) = match l.frame() {
        None => (x - l.x as f32, y - l.y as f32),
        Some(f) => {
            let pl = l.placement();
            let (lx, ly) = pl.to_local(x, y);
            ((lx / pl.w.max(1e-3) + 0.5) * f.source.width() as f32, (ly / pl.h.max(1e-3) + 0.5) * f.source.height() as f32)
        }
    };
    (sx - t.offset.0 as f32, sy - t.offset.1 as f32)
}

/// The character boundary of the text nearest to a document point.
fn caret_at(l: &Layer, t: &crate::text::TextData, p: Pos2) -> usize {
    let (x, y) = doc_to_text(l, t, p.x, p.y);
    let lay = crate::text::carets(t);
    // Lines first (the baseline under / above the point), then the nearest place on it.
    let mid = (lay.ascent - lay.descent) / 2.0;
    lay.carets
        .iter()
        .enumerate()
        .min_by(|a, b| {
            let d = |c: &crate::text::Caret| ((c.y - mid - y) * 3.0).powi(2) + (c.x - x).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .map_or(0, |(i, _)| i)
}

/// A run of the selection outline, in document pixels.
pub type Polyline = Vec<(f32, f32)>;

pub struct Floating {
    pub layer_id: u64,
    pub img: RgbaImage,
    /// Where they were lifted from (document pixels) and how far they moved.
    pub x: i32,
    pub y: i32,
    pub dx: i32,
    pub dy: i32,
    tex: Option<TextureHandle>,
}

/// What the canvas still lets the user do while a window is open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    No,
    /// Zoom and pan only.
    Tools,
    All,
}

/// Visual feedback of the move tool for this frame.
#[derive(Default)]
struct MoveFeedback {
    guides: Vec<Guide>,
    blockers: Vec<IRect>,
    /// Where the user is trying to go when blocked.
    ghost: Option<IRect>,
}

struct Xf {
    origin: Pos2,
    zoom: f32,
}

impl Xf {
    fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.zoom
    }
    fn to_doc(&self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.zoom).to_pos2()
    }
    fn rect(&self, r: IRect) -> Rect {
        Rect::from_min_max(self.to_screen(r.x as f32, r.y as f32), self.to_screen(r.right() as f32, r.bottom() as f32))
    }
}

pub fn show(ui: &mut egui::Ui, tab: &mut Tab, ed: &mut Editor, blocked: Blocked) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let view = &mut tab.view;
    let doc = &mut tab.doc;
    let doc_size = vec2(doc.width as f32, doc.height as f32);

    if view.needs_fit && rect.width() > 10.0 {
        let z = ((rect.width() - 80.0) / doc_size.x).min((rect.height() - 80.0) / doc_size.y);
        view.zoom = z.clamp(0.02, 32.0);
        view.pan = Vec2::ZERO;
        view.needs_fit = false;
    }

    // ---- navigation: wheel zooms around the cursor, middle button / space / hand pans.
    let hover = resp.hover_pos();
    if let Some(p) = hover.filter(|_| blocked != Blocked::All) {
        let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = pinch * (scroll * 0.0015).exp();
        if (factor - 1.0).abs() > 1e-4 {
            let origin = rect.center() + view.pan - doc_size * view.zoom / 2.0;
            let d = (p - origin) / view.zoom;
            let new_zoom = (view.zoom * factor).clamp(0.02, 64.0);
            let new_origin = p - d * new_zoom;
            view.pan = new_origin - rect.center() + doc_size * new_zoom / 2.0;
            view.zoom = new_zoom;
        }
    }
    let xf = Xf { origin: rect.center() + view.pan - doc_size * view.zoom / 2.0, zoom: view.zoom };

    let space = ctx.input(|i| i.key_down(egui::Key::Space)) && !ctx.egui_wants_keyboard_input();
    let middle = ctx.input(|i| i.pointer.middle_down());
    if resp.drag_started() && blocked != Blocked::All && (middle || space || ed.tool == Tool::Hand || blocked == Blocked::Tools) {
        ed.drag = Some(Drag::Pan);
    }
    if let Some(Drag::Pan) = ed.drag {
        view.pan += ctx.input(|i| i.pointer.delta());
        if !ctx.input(|i| i.pointer.any_down()) {
            ed.drag = None;
        }
    }

    let doc_pos = hover.map(|p| xf.to_doc(p));
    ed.cursor_doc = doc_pos.map(|p| (p.x.floor() as i32, p.y.floor() as i32));

    // A mask target only makes sense while the active layer has that mask.
    let valid = match (ed.target, doc.active_layer()) {
        (Target::Pixels, _) => true,
        (Target::LayerMask, Some(l)) => l.mask.is_some(),
        (Target::AdjustmentMask(id), Some(l)) => l.adjustment(id).is_some(),
        _ => false,
    };
    if !valid {
        ed.target = Target::Pixels;
    }

    // The transform box follows the active layer.
    sync_transform(doc, ed);

    // ---- tools
    let mut feedback = MoveFeedback::default();
    if blocked == Blocked::No && !matches!(ed.drag, Some(Drag::Pan)) {
        run_tool(&ctx, &resp, doc, ed, &xf, &mut feedback);
    }
    // Right click: the layer under the pointer becomes the one the context menu acts on.
    if blocked == Blocked::No && resp.secondary_clicked()
        && let Some(i) = doc_pos.and_then(|p| pick_layer(doc, p))
            && !doc.is_selected(i) {
                doc.select_layer(i, false);
            }
    let now = ctx.input(|i| i.time);

    // ---- drawing
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::BG);
    let doc_rect = xf.rect(doc.bounds());

    let tiles: Vec<(i32, i32)> = if ed.settings.tile_preview {
        (-1..=1).flat_map(|ty| (-1..=1).map(move |tx| (tx, ty))).collect()
    } else {
        vec![(0, 0)]
    };

    // What shows through transparent pixels.
    let all_tiles = if ed.settings.tile_preview { doc_rect.expand2(doc_rect.size()) } else { doc_rect };
    let shown = all_tiles.intersect(rect);
    match ed.settings.canvas_bg {
        CanvasBg::Black => {
            painter.rect_filled(shown, 0.0, Color32::BLACK);
        }
        CanvasBg::White => {
            painter.rect_filled(shown, 0.0, Color32::WHITE);
        }
        bg => {
            // 8 screen px per square, whatever the zoom.
            let checker = ed.textures.checker(&ctx, bg == CanvasBg::CheckerLight);
            let sq = 16.0;
            painter.image(
                checker,
                shown,
                Rect::from_min_max(pos2(shown.min.x / sq, shown.min.y / sq), pos2(shown.max.x / sq, shown.max.y / sq)),
                Color32::WHITE,
            );
        }
    }

    let transforming = ed.transform.as_ref().map(|t| (t.layer_id, (t.place, t.crop)));
    let trans_idx = transforming.and_then(|(id, _)| doc.layers.iter().position(|l| l.id == id));
    // Blend modes other than Normal need the CPU: every layer up to the topmost one that uses
    // them is flattened into one image (the layer being transformed is drawn on its own).
    let group_top = doc.layers.iter().rposition(|l| l.visible && l.blend != BlendMode::Normal);
    let group_tex = group_top.map(|k| {
        let refs: Vec<&Layer> = doc.layers[..=k].iter().enumerate().filter(|(i, l)| l.visible && Some(*i) != trans_idx).map(|(_, l)| l).collect();
        let key = layers_key(&refs, doc.width, doc.height);
        let (w, h) = (doc.width, doc.height);
        let opts = ed.textures.opts();
        cached_tex(&mut ed.textures.blend_group, &ctx, "blend-group", key, now, 0.0, opts, || composite_layers(w, h, &refs))
    });
    #[allow(clippy::type_complexity)]
    let ids: Vec<(egui::TextureId, Rect, f32, Option<(Placement, [f32; 4])>)> = doc
        .layers
        .iter()
        .enumerate()
        .filter(|(i, l)| l.visible && (group_top.is_none_or(|k| *i > k) || Some(*i) == trans_idx))
        .map(|(_, l)| {
            let place = transforming.filter(|(id, _)| *id == l.id).map(|(_, p)| p);
            // While transforming, the box shows the pixels the result will be drawn from.
            let tex = if place.is_some() && l.frame().is_some() { ed.textures.source(&ctx, l) } else { ed.textures.layer(&ctx, l) };
            (tex, xf.rect(l.rect()), l.opacity, place)
        })
        .collect();
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    // "Hide outside": the layers are cut at the canvas border.
    let view_clip = if ed.settings.clip_outside { doc_rect.intersect(rect) } else { rect };
    for &(tx, ty) in &tiles {
        let off = vec2(tx as f32 * doc_rect.width(), ty as f32 * doc_rect.height());
        let clip = if tiles.len() > 1 { doc_rect.translate(off).intersect(rect) } else { view_clip };
        let p = painter.with_clip_rect(clip);
        if let Some(g) = group_tex {
            p.image(g, doc_rect.translate(off), uv, Color32::WHITE);
        }
        for &(id, r, op, place) in &ids {
            let tint = Color32::WHITE.gamma_multiply(op);
            match place {
                Some((pl, crop)) => draw_cropped(&p, id, &pl, crop, |x, y| xf.to_screen(x, y) + off, tint),
                None => {
                    p.image(id, r.translate(off), uv, tint);
                }
            }
        }
    }

    // Selected pixels being moved.
    if let Some(f) = &mut ed.floating {
        let tex = f.tex.get_or_insert_with(|| {
            let ci = egui::ColorImage::from_rgba_unmultiplied([f.img.width() as usize, f.img.height() as usize], f.img.as_raw());
            ctx.load_texture("floating", ci, TEX_OPTIONS)
        });
        let r = xf.rect(IRect::new(f.x + f.dx, f.y + f.dy, f.img.width() as i32, f.img.height() as i32));
        painter.with_clip_rect(view_clip).image(tex.id(), r, uv, Color32::WHITE);
    }

    // Mask being painted: red "quick mask" overlay where it hides / does not apply.
    if ed.target != Target::Pixels && ed.settings.mask_overlay
        && let Some(l) = doc.active_layer()
            && let Some(tex) = ed.textures.mask(&ctx, l, ed.target) {
                painter.image(tex, xf.rect(l.rect()), uv, Color32::from_rgba_unmultiplied(230, 40, 60, 120));
            }

    // Dim everything outside the document (layers can stick out while arranging an atlas).
    if tiles.len() == 1 {
        let dim = Color32::from_black_alpha(150);
        let r = rect;
        for part in [
            Rect::from_min_max(r.min, pos2(r.max.x, doc_rect.min.y)),
            Rect::from_min_max(pos2(r.min.x, doc_rect.max.y), r.max),
            Rect::from_min_max(pos2(r.min.x, doc_rect.min.y), pos2(doc_rect.min.x, doc_rect.max.y)),
            Rect::from_min_max(pos2(doc_rect.max.x, doc_rect.min.y), pos2(r.max.x, doc_rect.max.y)),
        ] {
            if part.is_positive() {
                painter.rect_filled(part, 0.0, dim);
            }
        }
    }
    painter.rect_stroke(doc_rect, 0.0, Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Outside);

    // Reference grid.
    if ed.settings.grid_show {
        let (xs, ys) = grid_lines(&ed.settings, doc.width, doc.height);
        let gap = |v: &[f32]| v.windows(2).map(|w| w[1] - w[0]).fold(f32::MAX, f32::min) * xf.zoom;
        if gap(&xs) >= 4.0 && gap(&ys) >= 4.0 {
            let (w, h) = (doc.width as f32, doc.height as f32);
            for &x in &xs {
                painter.line_segment([xf.to_screen(x, 0.0), xf.to_screen(x, h)], Stroke::new(1.0, GRID));
            }
            for &y in &ys {
                painter.line_segment([xf.to_screen(0.0, y), xf.to_screen(w, y)], Stroke::new(1.0, GRID));
            }
        }
    }

    // Selected layers outline when moving.
    if ed.tool == Tool::Move {
        for i in doc.selected_indices() {
            let w = if i == doc.active { 1.5 } else { 1.0 };
            painter.rect_stroke(xf.rect(doc.layers[i].rect()), 0.0, Stroke::new(w, theme::ACCENT), egui::StrokeKind::Outside);
        }
    }

    // Snap guides and collision feedback.
    if ed.settings.show_guides {
        for g in &feedback.guides {
            let (a, b) = if g.vertical {
                (xf.to_screen(g.pos as f32, g.from as f32), xf.to_screen(g.pos as f32, g.to as f32))
            } else {
                (xf.to_screen(g.from as f32, g.pos as f32), xf.to_screen(g.to as f32, g.pos as f32))
            };
            let ext = if g.vertical { vec2(0.0, 12.0) } else { vec2(12.0, 0.0) };
            painter.line_segment([a - ext, b + ext], Stroke::new(1.5, GUIDE));
        }
        if let Some(ghost) = feedback.ghost {
            let g = xf.rect(ghost);
            dashed_rect_colored(&painter, g, BLOCK);
            for b in &feedback.blockers {
                let br = xf.rect(*b);
                painter.rect_stroke(br, 0.0, Stroke::new(2.0, BLOCK), egui::StrokeKind::Inside);
                let c = br.intersect(g).center();
                painter.circle_filled(c, 13.0, BLOCK);
                painter.text(c, egui::Align2::CENTER_CENTER, icon::LOCK_SIMPLE, egui::FontId::proportional(14.0), Color32::WHITE);
            }
        }
    }

    // Layer marquee (move tool).
    if let Some(Drag::Marquee { start, current }) = &ed.drag {
        let r = Rect::from_two_pos(xf.to_screen(start.x, start.y), xf.to_screen(current.x, current.y));
        painter.rect(r, 0.0, theme::ACCENT.gamma_multiply(0.15), Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
    }

    // Transform box.
    if let Some(t) = &ed.transform {
        let c = t.place.corners().map(|c| xf.to_screen(c.0, c.1));
        for i in 0..4 {
            painter.line_segment([c[i], c[(i + 1) % 4]], Stroke::new(1.5, theme::ACCENT));
        }
        // Rotation knob on a stalk above the top edge.
        let (top, knob) = rotate_knob(&t.place, &xf);
        painter.line_segment([top, knob], Stroke::new(1.5, theme::ACCENT));
        painter.circle(knob, 6.0, Color32::WHITE, Stroke::new(1.5, theme::ACCENT));
        for (_, p) in handle_points(&t.place, &xf) {
            let r = Rect::from_center_size(p, vec2(9.0, 9.0));
            painter.rect(r, 2.0, Color32::WHITE, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Middle);
        }
        let (cx, cy) = (t.place.cx, t.place.cy);
        let c = xf.to_screen(cx, cy);
        painter.circle_stroke(c, 4.0, Stroke::new(1.0, theme::ACCENT));
    }

    // Selection: marching ants along its outline.
    let t = ctx.input(|i| i.time);
    match &ed.drag {
        Some(Drag::Select { start, current, .. }) => {
            let r = xf.rect(IRect::from_points(*start, *current));
            if ed.settings.sel_shape == SelShape::Ellipse {
                dashed_ellipse(&painter, r, t);
            } else {
                dashed_rect(&painter, r, t);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        _ => {
            if let Some(sel) = &doc.selection {
                let key = std::sync::Arc::as_ptr(&sel.mask) as usize;
                if ed.sel_edges.as_ref().is_none_or(|(k, _)| *k != key) {
                    ed.sel_edges = Some((key, chain_edges(selection_edges(&sel.mask, sel.bounds))));
                }
                let off = ed.floating.as_ref().map_or((0.0, 0.0), |f| (f.dx as f32, f.dy as f32));
                let lines = &ed.sel_edges.as_ref().unwrap().1;
                if lines.iter().map(Vec::len).sum::<usize>() > 60_000 {
                    dashed_rect(&painter, xf.rect(IRect { x: sel.bounds.x + off.0 as i32, y: sel.bounds.y + off.1 as i32, ..sel.bounds }), t);
                } else {
                    // Black line with white dashes that run along it ("marching ants"). The dashes
                    // follow each whole outline, so they keep their length at any zoom.
                    let phase = (t * 16.0) as f32 % 8.0;
                    for line in lines {
                        let pts: Vec<Pos2> = line.iter().map(|p| xf.to_screen(p.0 + off.0, p.1 + off.1)).collect();
                        painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.0, Color32::BLACK)));
                        painter.extend(egui::Shape::dashed_line_with_offset(&pts, Stroke::new(1.0, Color32::WHITE), &[4.0], &[4.0], phase));
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }

    // Text tool: a box around the text and the blinking cursor while typing.
    if ed.tool != Tool::Text || ed.text_caret.is_some_and(|c| doc.active_layer().is_none_or(|l| l.id != c.layer || l.text.is_none())) {
        ed.text_caret = None;
    }
    if ed.tool == Tool::Text
        && let Some(l) = doc.active_layer()
        && let Some(t) = &l.text
    {
        let corners = l.placement().corners().map(|c| xf.to_screen(c.0, c.1));
        let typing = ed.text_caret.filter(|c| c.layer == l.id);
        let col = if typing.is_some() { theme::ACCENT } else { Color32::from_white_alpha(140) };
        let mut ring = corners.to_vec();
        ring.push(corners[0]);
        if typing.is_some_and(|c| c.all) {
            painter.add(egui::Shape::convex_polygon(corners.to_vec(), theme::ACCENT.gamma_multiply(0.25), Stroke::NONE));
        }
        painter.extend(egui::Shape::dashed_line(&ring, Stroke::new(1.0, col), 5.0, 3.0));
        // The anchor: where the first line starts.
        let a = text_to_doc(l, t, 0.0, 0.0);
        painter.circle_filled(xf.to_screen(a.0, a.1), 2.5, col);
        if let Some(c) = typing
            && !c.all
        {
            let lay = crate::text::carets(t);
            if let Some(k) = lay.carets.get(c.pos.min(lay.carets.len().saturating_sub(1))) {
                let (s, co) = k.angle.sin_cos();
                let top = text_to_doc(l, t, k.x + lay.ascent * s, k.y - lay.ascent * co);
                let bottom = text_to_doc(l, t, k.x - lay.descent * s, k.y + lay.descent * co);
                let blink = (ctx.input(|i| i.time) * 1.6).fract() < 0.6;
                if blink {
                    let (a, b) = (xf.to_screen(top.0, top.1), xf.to_screen(bottom.0, bottom.1));
                    painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(160)));
                    painter.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
    }

    // Gradient line and shape outline while dragging.
    match &ed.drag {
        Some(Drag::Gradient { start, current }) => {
            let (a, b) = (xf.to_screen(start.x, start.y), xf.to_screen(current.x, current.y));
            painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(150)));
            painter.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
            let end = if ed.settings.gradient_to_clear { Color32::TRANSPARENT } else { crate::app::color32(ed.settings.secondary) };
            painter.circle(a, 6.0, crate::app::color32(ed.settings.primary), Stroke::new(1.5, Color32::WHITE));
            painter.circle(b, 6.0, end, Stroke::new(1.5, Color32::WHITE));
            if ed.settings.gradient_kind == crate::app::GradientKind::Radial {
                painter.circle_stroke(a, a.distance(b), Stroke::new(1.0, Color32::from_white_alpha(120)));
            }
        }
        Some(Drag::Shape { start, current }) => {
            let r = Rect::from_two_pos(xf.to_screen(start.x, start.y), xf.to_screen(current.x, current.y));
            let s = &ed.settings;
            let fill = match s.shape_fill {
                ShapeFill::None => Color32::TRANSPARENT,
                _ => crate::app::color32(s.shape_color).gamma_multiply(0.6),
            };
            let stroke = if s.shape_stroke { Stroke::new((s.shape_stroke_width * xf.zoom).max(1.0), crate::app::color32(s.shape_stroke_color)) } else { Stroke::new(1.0, theme::ACCENT) };
            if s.shape_kind == ShapeKind::Ellipse {
                painter.add(egui::Shape::ellipse_filled(r.center(), r.size() / 2.0, fill));
                painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() / 2.0, stroke));
            } else {
                painter.rect(r, s.shape_radius * xf.zoom, fill, stroke, egui::StrokeKind::Inside);
            }
        }
        _ => {}
    }

    // Lasso in progress.
    if !ed.lasso.is_empty() {
        let pts: Vec<Pos2> = ed.lasso.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.5, theme::ACCENT)));
        if let Some(h) = hover {
            painter.line_segment([*pts.last().unwrap(), h], Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.6)));
        }
        for (i, p) in pts.iter().enumerate() {
            let near_first = i == 0 && pts.len() > 2 && hover.is_some_and(|h| h.distance(*p) < 10.0);
            painter.circle(*p, if near_first { 7.0 } else { 3.5 }, if near_first { theme::ACCENT } else { Color32::WHITE }, Stroke::new(1.0, theme::ACCENT));
        }
    }

    // Painting a locked layer does nothing: say so where the user is looking.
    let locked = doc.active_layer().is_some_and(|l| l.locked) && matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Gradient | Tool::Transform);
    if let (Some(p), true) = (hover, locked) {
        ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
        let font = egui::FontId::proportional(12.0);
        let txt = tr!("{} Layer locked", "{} Camada travada", egui_phosphor::regular::LOCK);
        let g = painter.layout_no_wrap(txt, font, theme::WARN);
        let r = egui::Rect::from_min_size(p + egui::vec2(14.0, 14.0), g.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(r, 4.0, Color32::from_black_alpha(200));
        painter.galley(r.min + egui::vec2(6.0, 3.0), g, theme::WARN);
    } else if let (Some(p), Tool::Brush | Tool::Eraser) = (hover, ed.tool) {
        let r = ed.settings.brush_size * view.zoom / 2.0;
        painter.circle_stroke(p, r.max(1.0), Stroke::new(2.5, Color32::from_black_alpha(160)));
        painter.circle_stroke(p, r.max(1.0), Stroke::new(1.0, Color32::WHITE));
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    } else if let Some(h) = hover {
        let icon = match (&ed.drag, ed.tool, space) {
            (Some(Drag::Pan), _, _) => egui::CursorIcon::Grabbing,
            (_, Tool::Hand, _) | (_, _, true) => egui::CursorIcon::Grab,
            (_, Tool::Move, _) => egui::CursorIcon::Move,
            (_, Tool::Transform, _) => match ed.transform.as_ref().and_then(|t| hit_handle(&t.place, &xf, h)) {
                Some(Handle::Move) => egui::CursorIcon::Move,
                Some(Handle::Rotate) => {
                    // There is no system "rotate" cursor: draw a curved arrow instead.
                    let font = egui::FontId::proportional(20.0);
                    for d in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
                        painter.text(h + d, egui::Align2::CENTER_CENTER, icon::ARROW_CLOCKWISE, font.clone(), Color32::BLACK);
                    }
                    painter.text(h, egui::Align2::CENTER_CENTER, icon::ARROW_CLOCKWISE, font, Color32::WHITE);
                    egui::CursorIcon::None
                }
                Some(Handle::Scale(x, y)) if x != 0 && y != 0 => {
                    if x == y { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw }
                }
                Some(Handle::Scale(x, _)) if x != 0 => egui::CursorIcon::ResizeHorizontal,
                Some(Handle::Scale(..)) => egui::CursorIcon::ResizeVertical,
                None => egui::CursorIcon::Default,
            },
            (_, Tool::Text, _) => egui::CursorIcon::Text,
            _ => egui::CursorIcon::Crosshair,
        };
        ctx.set_cursor_icon(icon);
    }

    if ed.settings.show_preview {
        draw_preview(&painter, rect, doc, ed, &ctx, now);
    }

    target_badge(ui, rect, doc, ed);
    resp
}

/// Small picture of the final texture (repeated 2×2 when `preview_tiled`) in the canvas corner.
fn draw_preview(painter: &egui::Painter, rect: Rect, doc: &Document, ed: &mut Editor, ctx: &egui::Context, now: f64) {
    let refs: Vec<&Layer> = doc.layers.iter().filter(|l| l.visible).collect();
    let key = layers_key(&refs, doc.width, doc.height);
    let opts = TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::LINEAR };
    let (w, h) = (doc.width, doc.height);
    // Cheap enough while painting: at most a few times per second.
    let tex = cached_tex(&mut ed.textures.preview, ctx, "texture-preview", key, now, 0.25, opts, || {
        let img = composite_layers(w, h, &refs);
        let s = (256.0 / w.max(h) as f32).min(1.0);
        if s < 1.0 { imageops::thumbnail(&img, ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1)) } else { img }
    });
    let side = 190.0;
    let aspect = w as f32 / h.max(1) as f32;
    let size = if aspect >= 1.0 { vec2(side, side / aspect) } else { vec2(side * aspect, side) };
    let frame = Rect::from_min_size(rect.right_bottom() - size - vec2(16.0, 16.0), size).expand(6.0);
    painter.rect(frame.expand(1.0), 10.0, theme::PANEL, Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Outside);
    let r = frame.shrink(6.0);
    let checker = ed.textures.checker(ctx, ed.settings.canvas_bg == CanvasBg::CheckerLight);
    painter.image(checker, r, Rect::from_min_max(Pos2::ZERO, pos2(r.width() / 12.0, r.height() / 12.0)), Color32::WHITE);
    let n = if ed.settings.preview_tiled { 2.0 } else { 1.0 };
    painter.image(tex, r, Rect::from_min_max(Pos2::ZERO, pos2(n, n)), Color32::WHITE);
    painter.text(frame.left_top() + vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, if n > 1.0 { tr!("Preview 2×2", "Prévia 2×2") } else { tr!("Preview", "Prévia") }, egui::FontId::proportional(11.0), theme::TEXT_DIM);
}

/// Outline of a selection mask as horizontal and vertical segments (document pixels).
/// Joins outline pieces that share an end into continuous lines.
fn chain_edges(edges: Vec<[(f32, f32); 2]>) -> Vec<Polyline> {
    let key = |p: (f32, f32)| (p.0 as i32, p.1 as i32);
    let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, [a, b]) in edges.iter().enumerate() {
        at.entry(key(*a)).or_default().push(i);
        at.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line = vec![edges[start][0], edges[start][1]];
        let mut end = edges[start][1];
        while let Some(&next) = at.get(&key(end)).and_then(|v| v.iter().find(|&&j| !used[j])) {
            used[next] = true;
            let [a, b] = edges[next];
            end = if key(a) == key(end) { b } else { a };
            line.push(end);
        }
        out.push(line);
    }
    out
}

fn selection_edges(m: &GrayImage, b: IRect) -> Vec<[(f32, f32); 2]> {
    let (w, h) = (m.width() as i32, m.height() as i32);
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && m.get_pixel(x as u32, y as u32).0[0] >= 128;
    let mut out = Vec::new();
    for y in b.y..=b.bottom() {
        let mut run: Option<i32> = None;
        for x in b.x..=b.right() {
            let edge = x < b.right() && on(x, y - 1) != on(x, y);
            match (edge, run) {
                (true, None) => run = Some(x),
                (false, Some(s)) => {
                    out.push([(s as f32, y as f32), (x as f32, y as f32)]);
                    run = None;
                }
                _ => {}
            }
        }
    }
    for x in b.x..=b.right() {
        let mut run: Option<i32> = None;
        for y in b.y..=b.bottom() {
            let edge = y < b.bottom() && on(x - 1, y) != on(x, y);
            match (edge, run) {
                (true, None) => run = Some(y),
                (false, Some(s)) => {
                    out.push([(x as f32, s as f32), (x as f32, y as f32)]);
                    run = None;
                }
                _ => {}
            }
        }
    }
    out
}

fn dashed_ellipse(painter: &egui::Painter, r: Rect, t: f64) {
    let n = 72;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            r.center() + vec2(a.cos() * r.width() / 2.0, a.sin() * r.height() / 2.0)
        })
        .collect();
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.0, Color32::BLACK)));
    painter.extend(egui::Shape::dashed_line_with_offset(&pts, Stroke::new(1.0, Color32::WHITE), &[5.0], &[5.0], (t * 20.0) as f32 % 10.0));
}

/// Anti-aliased ellipse inside `r`, as a document-size mask.
pub fn ellipse_mask(w: u32, h: u32, r: IRect) -> Option<GrayImage> {
    let c = r.intersect(&IRect::new(0, 0, w as i32, h as i32));
    if c.is_empty() || r.w < 1 || r.h < 1 {
        return None;
    }
    let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
    let (rx, ry) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
    let mut m = GrayImage::new(w, h);
    for y in c.y..c.bottom() {
        for x in c.x..c.right() {
            let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let k = ((px / rx).powi(2) + (py / ry).powi(2)).sqrt();
            let d = (k - 1.0) * rx.min(ry);
            let v = (0.5 - d).clamp(0.0, 1.0);
            m.put_pixel(x as u32, y as u32, image::Luma([(v * 255.0).round() as u8]));
        }
    }
    Some(m)
}

/// Pill at the top-left of the canvas saying what the brush is painting into.
fn target_badge(ui: &mut egui::Ui, rect: Rect, doc: &Document, ed: &mut Editor) {
    let Some(l) = doc.active_layer() else { return };
    let text = match ed.target {
        Target::Pixels => return,
        Target::LayerMask if l.mask.is_some() => tr!("Editing the MASK of layer \"{}\"", "Editando a MÁSCARA da camada \"{}\"", l.name),
        Target::AdjustmentMask(id) => match l.adjustment(id) {
            Some(a) => tr!("Editing the MASK of adjustment \"{}\"", "Editando a MÁSCARA do ajuste \"{}\"", a.name),
            None => return,
        },
        _ => return,
    };
    egui::Area::new(egui::Id::unique("target-badge"))
        .fixed_pos(rect.min + vec2(12.0, 12.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new().fill(theme::ACCENT_DIM).stroke(Stroke::new(1.0, theme::ACCENT)).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::CIRCLE_HALF).color(theme::ACCENT).size(16.0));
                    ui.label(RichText::new(text).strong());
                });
                ui.horizontal(|ui| {
                    crate::widgets::help(ui, tr!("White brush: reveals / applies.\nEraser (or black brush): hides / removes.\nSelection + paint bucket: fills the whole area.", "Pincel branco: mostra / aplica.\nBorracha (ou pincel preto): esconde / remove.\nSeleção + balde: preenche a área toda."));
                    ui.checkbox(&mut ed.settings.mask_overlay, RichText::new(tr!("Show mask in red", "Mostrar máscara em vermelho")).small());
                    if ui.small_button(tr!("Back to pixels", "Voltar aos pixels")).clicked() {
                        ed.target = Target::Pixels;
                    }
                });
            });
        });
}

/// Draws the part of the layer that is inside its transform box.
fn draw_cropped(p: &egui::Painter, tex: egui::TextureId, pl: &Placement, crop: [f32; 4], to_screen: impl Fn(f32, f32) -> Pos2, tint: Color32) {
    let (u0, v0) = (crop[0].max(0.0), crop[1].max(0.0));
    let (u1, v1) = (crop[2].min(1.0), crop[3].min(1.0));
    if u1 <= u0 || v1 <= v0 {
        return;
    }
    let corners = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| {
        let (x, y) = pl.to_doc((u - 0.5) * pl.w, (v - 0.5) * pl.h);
        to_screen(x, y)
    });
    let uv = |u: f32, v: f32| pos2((u - crop[0]) / (crop[2] - crop[0]), (v - crop[1]) / (crop[3] - crop[1]));
    draw_quad(p, tex, corners, [uv(u0, v0), uv(u1, v0), uv(u1, v1), uv(u0, v1)], tint);
}

fn draw_quad(p: &egui::Painter, tex: egui::TextureId, c: [Pos2; 4], uvs: [Pos2; 4], tint: Color32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    for i in 0..4 {
        mesh.vertices.push(egui::epaint::Vertex { pos: c[i], uv: uvs[i], color: tint });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

fn dashed_rect(painter: &egui::Painter, r: Rect, t: f64) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let dash = 5.0;
    let phase = (t * 20.0) as f32 % (dash * 2.0);
    for w in pts.windows(2) {
        painter.line_segment([w[0], w[1]], Stroke::new(1.0, Color32::BLACK));
        let len = (w[1] - w[0]).length();
        let dir = (w[1] - w[0]) / len.max(1e-3);
        let mut s = -phase;
        while s < len {
            let a = s.max(0.0);
            let b = (s + dash).min(len);
            if b > a {
                painter.line_segment([w[0] + dir * a, w[0] + dir * b], Stroke::new(1.0, Color32::WHITE));
            }
            s += dash * 2.0;
        }
    }
}

fn dashed_rect_colored(painter: &egui::Painter, r: Rect, col: Color32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for w in pts.windows(2) {
        painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], Stroke::new(1.5, col), 6.0, 4.0));
    }
}

/// Topmost visible, unlocked layer with a non-transparent pixel under `p`.
fn pick_layer(doc: &Document, p: Pos2) -> Option<usize> {
    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
    doc.layers.iter().enumerate().rev().find_map(|(i, l)| {
        let r = l.rect();
        let inside = l.visible && !l.locked && x >= r.x && y >= r.y && x < r.right() && y < r.bottom();
        (inside && l.image.get_pixel((x - r.x) as u32, (y - r.y) as u32).0[3] > 8).then_some(i)
    })
}

/// Like [`pick_layer`], ignoring layer `skip`.
fn pick_other_layer(doc: &Document, p: Pos2, skip: usize) -> Option<usize> {
    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
    doc.layers.iter().enumerate().rev().find_map(|(i, l)| {
        let r = l.rect();
        let inside = i != skip && l.visible && !l.locked && x >= r.x && y >= r.y && x < r.right() && y < r.bottom();
        (inside && l.image.get_pixel((x - r.x) as u32, (y - r.y) as u32).0[3] > 8).then_some(i)
    })
}

/// Alpha of the layer being transformed at document point `p`, where it is shown right now.
fn transformed_alpha(l: &Layer, t: &TransformState, p: Pos2) -> u8 {
    let (lx, ly) = t.place.to_local(p.x, p.y);
    let (u, v) = (lx / t.place.w + 0.5, ly / t.place.h + 0.5);
    let c = t.crop;
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return 0;
    }
    let (su, sv) = ((u - c[0]) / (c[2] - c[0]), (v - c[1]) / (c[3] - c[1]));
    if !(0.0..1.0).contains(&su) || !(0.0..1.0).contains(&sv) {
        return 0;
    }
    let img = l.frame().map_or(&l.image, |f| &f.source);
    img.get_pixel(((su * img.width() as f32) as u32).min(img.width() - 1), ((sv * img.height() as f32) as u32).min(img.height() - 1)).0[3]
}

/// Lines of the reference grid, in document pixels (both borders included).
pub fn grid_lines(s: &Settings, w: u32, h: u32) -> (Vec<f32>, Vec<f32>) {
    let split = |size: u32, n: u32| (0..=n.clamp(1, 512)).map(|k| k as f32 * size as f32 / n.clamp(1, 512) as f32).collect::<Vec<f32>>();
    let cells = |size: u32, c: u32| {
        let c = c.max(1);
        let mut v: Vec<f32> = (0..=size / c).take(4097).map(|k| (k * c) as f32).collect();
        if v.last() != Some(&(size as f32)) {
            v.push(size as f32);
        }
        v
    };
    match s.grid_mode {
        GridMode::Divisions => (split(w, s.grid_cols), split(h, s.grid_rows)),
        GridMode::Cells => (cells(w, s.grid_cell), cells(h, s.grid_cell)),
    }
}

/// What a moving / resizing layer can stick to: other visible layers and the canvas (snap),
/// and the grid lines (grid snap). Layers in `skip` are ignored.
fn snap_targets(doc: &Document, skip: &[usize], s: &Settings) -> Vec<IRect> {
    let mut out = Vec::new();
    if s.snap {
        out.extend(doc.layers.iter().enumerate().filter(|(i, l)| !skip.contains(i) && l.visible).map(|(_, l)| l.rect()));
        out.push(doc.bounds());
    }
    if s.grid_show && s.grid_snap {
        let (xs, ys) = grid_lines(s, doc.width, doc.height);
        let (w, h) = (doc.width as i32, doc.height as i32);
        out.extend(xs.iter().map(|&x| IRect::new(x.round() as i32, 0, 0, h)));
        out.extend(ys.iter().map(|&y| IRect::new(0, y.round() as i32, w, 0)));
    }
    out
}

/// Sticks the edges being dragged to the nearest target edge (axis-aligned boxes only).
fn snap_scale(p: Placement, sx: i8, sy: i8, center: bool, keep: bool, targets: &[IRect], thr: f32) -> Placement {
    let xs: Vec<f32> = targets.iter().flat_map(|t| [t.x as f32, t.right() as f32]).collect();
    let ys: Vec<f32> = targets.iter().flat_map(|t| [t.y as f32, t.bottom() as f32]).collect();
    let near = |v: f32, list: &[f32]| list.iter().map(|&e| e - v).filter(|d| d.abs() <= thr).min_by(|a, b| a.abs().total_cmp(&b.abs()));
    let (l, r, t, b) = (p.cx - p.w / 2.0, p.cx + p.w / 2.0, p.cy - p.h / 2.0, p.cy + p.h / 2.0);
    // How much the size would grow to put a dragged edge on a target, and how far that edge moves.
    let grow = |s: i8, lo: f32, hi: f32, list: &[f32]| -> Option<(f32, f32)> {
        match (s, center) {
            (0, _) => None,
            (_, true) => {
                let a = near(hi, list).map(|d| (2.0 * d, d.abs()));
                let b = near(lo, list).map(|d| (-2.0 * d, d.abs()));
                [a, b].into_iter().flatten().min_by(|x, y| x.1.total_cmp(&y.1))
            }
            (s, false) if s > 0 => near(hi, list).map(|d| (d, d.abs())),
            _ => near(lo, list).map(|d| (-d, d.abs())),
        }
    };
    let gx = grow(sx, l, r, &xs);
    let gy = grow(sy, t, b, &ys);
    let (mut w, mut h) = (p.w, p.h);
    if keep {
        let ratio = p.w / p.h;
        match (gx, gy) {
            (Some(x), Some(y)) if x.1 <= y.1 => w += x.0,
            (_, Some(y)) => h += y.0,
            (Some(x), None) => w += x.0,
            (None, None) => {}
        }
        if w != p.w {
            h = w / ratio;
        } else if h != p.h {
            w = h * ratio;
        }
    } else {
        w += gx.map_or(0.0, |g| g.0);
        h += gy.map_or(0.0, |g| g.0);
    }
    let (w, h) = (w.round().max(1.0), h.round().max(1.0));
    let cx = if sx == 0 || center { p.cx } else if sx > 0 { l + w / 2.0 } else { r - w / 2.0 };
    let cy = if sy == 0 || center { p.cy } else if sy > 0 { t + h / 2.0 } else { b - h / 2.0 };
    Placement { cx, cy, w, h, ..p }
}

/// Writes a finished selection into the mask being edited, or makes it the selection.
/// On a mask: Shift adds, Alt subtracts; a plain selection adds too, except on a mask that still
/// covers everything, which it replaces (the first area you pick is the mask).
fn select_or_mask(doc: &mut Document, target: Target, to_mask: bool, new: GrayImage, mode: SelMode) {
    let editable = doc.active_layer().is_some_and(|l| !l.locked);
    if to_mask && target != Target::Pixels && editable {
        doc.checkpoint(tr!("Mask from selection", "Máscara pela seleção"));
        let (dw, dh) = (doc.width as i32, doc.height as i32);
        let l = doc.active_layer_mut().unwrap();
        let (lx, ly) = (l.x, l.y);
        if let Some(m) = l.target_mask_mut(target) {
            let full = m.pixels().all(|p| p.0[0] == 255);
            let mode = match mode {
                SelMode::Replace if full => SelMode::Replace,
                SelMode::Replace => SelMode::Add,
                m => m,
            };
            for (x, y, px) in m.enumerate_pixels_mut() {
                let (dx, dy) = (x as i32 + lx, y as i32 + ly);
                let s = if dx >= 0 && dy >= 0 && dx < dw && dy < dh { new.get_pixel(dx as u32, dy as u32).0[0] } else { 0 };
                px.0[0] = match mode {
                    SelMode::Replace => s,
                    SelMode::Add => px.0[0].max(s),
                    SelMode::Subtract => px.0[0].min(255 - s),
                };
            }
            l.touch();
            return;
        }
    }
    apply_selection(doc, new, mode);
}

fn sel_mode(ctx: &egui::Context) -> SelMode {
    ctx.input(|i| if i.modifiers.alt { SelMode::Subtract } else if i.modifiers.shift { SelMode::Add } else { SelMode::Replace })
}

/// Combines a new selection mask with the current selection.
pub fn apply_selection(doc: &mut Document, mut new: GrayImage, mode: SelMode) {
    if let Some(cur) = doc.selection.as_ref().filter(|_| mode != SelMode::Replace) {
        for (n, c) in new.pixels_mut().zip(cur.mask.pixels()) {
            n.0[0] = match mode {
                SelMode::Add => n.0[0].max(c.0[0]),
                _ => c.0[0].min(255 - n.0[0]),
            };
        }
    }
    doc.checkpoint(tr!("Select", "Selecionar"));
    doc.selection = Selection::from_mask(new);
}

/// Starts, keeps or ends the transform box depending on the tool and active layer.
fn sync_transform(doc: &mut Document, ed: &mut Editor) {
    if ed.tool != Tool::Transform {
        if ed.transform.is_some() {
            commit_transform(doc, ed);
        }
        return;
    }
    let active = doc.active_layer().filter(|l| !l.locked).map(|l| (l.id, l.placement()));
    match (&ed.transform, active) {
        (Some(t), Some((id, pl))) if t.layer_id == id => {
            // The layer was moved some other way (panel, undo…): follow it.
            if !t.changed() && pl != t.start {
                ed.transform = Some(TransformState::new(id, pl));
            }
        }
        (_, active) => {
            if ed.transform.is_some() {
                commit_transform(doc, ed);
            }
            ed.transform = active.map(|(id, pl)| TransformState::new(id, pl));
        }
    }
}

/// Applies the pending transform to the layer pixels (and its masks). The result keeps a
/// [`Frame`]: the next transform opens at the same angle and starts from the original pixels.
/// Shapes are drawn again at the new size and text at the new font size, so both stay editable.
pub fn commit_transform(doc: &mut Document, ed: &mut Editor) {
    let Some(t) = ed.transform.take() else { return };
    if !t.changed() {
        if ed.tool == Tool::Transform {
            ed.transform = Some(t);
        }
        return;
    }
    let Some(i) = doc.layers.iter().position(|l| l.id == t.layer_id) else { return };
    doc.checkpoint(tr!("Transform", "Transformar"));
    let l = &mut doc.layers[i];
    let mut place = t.place;
    let keep_frame = !l.has_adjustment_masks();
    let (base, base_mask) = match l.frame() {
        Some(f) => (f.source.clone(), f.mask.clone()),
        None => (l.image.clone(), l.mask.clone()),
    };
    let vector = l.is_vector();
    let crop = if vector { FULL } else { t.crop };
    let src: Arc<RgbaImage> = if let Some(st) = l.shape {
        Arc::new(paint::render_shape(place.w.round().max(1.0) as u32, place.h.round().max(1.0) as u32, &st))
    } else if let Some(text) = &mut l.text {
        // The vertical scale goes into the font size; only the width ratio stays a stretch.
        let k = (place.h / t.start.h.max(1e-3)).max(1e-3);
        let sy0 = t.start.h / base.height().max(1) as f32;
        let sx0 = t.start.w / base.width().max(1) as f32;
        text.size *= k * sy0;
        text.tracking *= k * sy0;
        let (img, off) = crate::text::render(text);
        text.offset = off;
        let sx = sx0 * (place.w / t.start.w.max(1e-3)) / (k * sy0);
        place.w = img.width() as f32 * sx;
        place.h = img.height() as f32;
        Arc::new(img)
    } else if crop == FULL {
        base
    } else {
        // Crop mode: scale the pixels to their own size, cut / pad them to the box.
        Arc::new(fit_to_box(&base, &place, crop))
    };
    let mask_src = base_mask.map(|m| if crop == FULL { m } else { Arc::new(fit_to_box(&m, &place, crop)) });
    let (img, x, y) = transform::render_rgba(&src, &place);
    l.image = Arc::new(img);
    l.mask = mask_src.as_ref().map(|m| Arc::new(transform::render_gray(m, &place)));
    for a in &mut l.adjustments {
        if let Some(m) = &a.mask {
            let m = if crop == FULL { (**m).clone() } else { fit_to_box(&**m, &place, crop) };
            a.mask = Some(Arc::new(transform::render_gray(&m, &place)));
        }
    }
    l.x = x;
    l.y = y;
    l.frame = keep_frame.then_some(Frame { source: src, mask: mask_src, w: place.w, h: place.h, angle: place.angle });
    l.touch();
    if ed.tool == Tool::Transform {
        // Keep the box on the result so the user can keep adjusting.
        ed.transform = Some(TransformState::new(l.id, l.placement()));
    }
}

/// Crop mode: the pixels scaled to their own part of the box, cut or padded to the whole box.
fn fit_to_box<P: image::Pixel<Subpixel = u8> + 'static>(img: &image::ImageBuffer<P, Vec<u8>>, place: &Placement, c: [f32; 4]) -> image::ImageBuffer<P, Vec<u8>> {
    let (bw, bh) = (place.w.round().max(1.0) as u32, place.h.round().max(1.0) as u32);
    let (cw, ch) = (((c[2] - c[0]) * place.w).round().max(1.0) as u32, ((c[3] - c[1]) * place.h).round().max(1.0) as u32);
    let (ox, oy) = ((c[0] * place.w).round() as i64, (c[1] * place.h).round() as i64);
    let s = if img.dimensions() == (cw, ch) { img.clone() } else { imageops::resize(img, cw, ch, imageops::FilterType::CatmullRom) };
    let mut out = image::ImageBuffer::new(bw, bh);
    imageops::replace(&mut out, &s, ox, oy);
    out
}

/// Throws the pending transform away.
pub fn cancel_transform(ed: &mut Editor) {
    if let Some(t) = &mut ed.transform {
        t.place = t.start;
        t.crop = FULL;
    }
}

fn handle_points(p: &Placement, xf: &Xf) -> Vec<(Handle, Pos2)> {
    let (hw, hh) = (p.w / 2.0, p.h / 2.0);
    [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)]
        .into_iter()
        .map(|(sx, sy)| {
            let (x, y) = p.to_doc(sx as f32 * hw, sy as f32 * hh);
            (Handle::Scale(sx, sy), xf.to_screen(x, y))
        })
        .collect()
}

/// Screen points of the top-edge middle and of the rotation knob above it (follows the angle).
fn rotate_knob(p: &Placement, xf: &Xf) -> (Pos2, Pos2) {
    let (tx, ty) = p.to_doc(0.0, -p.h / 2.0);
    let top = xf.to_screen(tx, ty);
    let up = vec2(p.angle.sin(), -p.angle.cos());
    (top, top + up * 26.0)
}

fn on_knob(p: &Placement, xf: &Xf, s: Pos2) -> bool {
    rotate_knob(p, xf).1.distance(s) <= 10.0
}

fn hit_handle(p: &Placement, xf: &Xf, s: Pos2) -> Option<Handle> {
    if on_knob(p, xf, s) {
        return Some(Handle::Rotate);
    }
    if let Some((h, _)) = handle_points(p, xf).into_iter().find(|(_, hp)| hp.distance(s) <= 8.0) {
        return Some(h);
    }
    let d = xf.to_doc(s);
    let (lx, ly) = p.to_local(d.x, d.y);
    let (hw, hh) = (p.w / 2.0, p.h / 2.0);
    if lx.abs() <= hw && ly.abs() <= hh {
        return Some(Handle::Move);
    }
    // Anywhere outside the box: rotate.
    Some(Handle::Rotate)
}

/// Close enough to the box that a drag outside it means "rotate", even over another layer.
fn near_box(p: &Placement, xf: &Xf, s: Pos2) -> bool {
    let d = xf.to_doc(s);
    let (lx, ly) = p.to_local(d.x, d.y);
    let m = 28.0 / xf.zoom;
    lx.abs() <= p.w / 2.0 + m && ly.abs() <= p.h / 2.0 + m
}

/// New placement while dragging a handle. `shift` keeps the proportion (or snaps rotation to 15°),
/// `center` scales from the centre.
fn drag_transform(handle: Handle, start: Placement, grab: Pos2, p: Pos2, shift: bool, center: bool) -> Placement {
    let mut out = start;
    match handle {
        Handle::Move => {
            out.cx = start.cx + (p.x - grab.x).round();
            out.cy = start.cy + (p.y - grab.y).round();
        }
        Handle::Rotate => {
            let a0 = (grab.y - start.cy).atan2(grab.x - start.cx);
            let a1 = (p.y - start.cy).atan2(p.x - start.cx);
            let mut a = start.angle + (a1 - a0);
            if shift {
                let step = 15f32.to_radians();
                a = (a / step).round() * step;
            }
            out.angle = a;
        }
        Handle::Scale(sx, sy) => {
            let (lx, ly) = start.to_local(p.x, p.y);
            let (hw, hh) = (start.w / 2.0, start.h / 2.0);
            // The fixed point: the opposite side, or the centre.
            let fx = if center { 0.0 } else { -(sx as f32) * hw };
            let fy = if center { 0.0 } else { -(sy as f32) * hh };
            let k = if center { 2.0 } else { 1.0 };
            let mut w = if sx != 0 { ((lx - fx) * sx as f32 * k).max(1.0) } else { start.w };
            let mut h = if sy != 0 { ((ly - fy) * sy as f32 * k).max(1.0) } else { start.h };
            if shift {
                let s = match (sx, sy) {
                    (0, _) => h / start.h,
                    (_, 0) => w / start.w,
                    _ => (w / start.w).max(h / start.h),
                };
                w = start.w * s;
                h = start.h * s;
            }
            w = w.round().max(1.0);
            h = h.round().max(1.0);
            let (ncx, ncy) = if center {
                (0.0, 0.0)
            } else {
                // New centre: midway between the fixed side and the dragged side.
                (if sx != 0 { fx + sx as f32 * w / 2.0 } else { 0.0 }, if sy != 0 { fy + sy as f32 * h / 2.0 } else { 0.0 })
            };
            let (dcx, dcy) = start.to_doc(ncx, ncy);
            out.cx = dcx;
            out.cy = dcy;
            out.w = w;
            out.h = h;
        }
    }
    out
}

fn run_tool(ctx: &egui::Context, resp: &egui::Response, doc: &mut Document, ed: &mut Editor, xf: &Xf, fb: &mut MoveFeedback) {
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos()).map(|p| xf.to_doc(p));
    let pressed = resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked_by(egui::PointerButton::Primary);
    // Where the button went down: a drag is only reported after the pointer moved a little,
    // so starting there avoids losing the first part of strokes and moves.
    let origin = ctx.input(|i| i.pointer.press_origin()).map(|p| xf.to_doc(p)).or(pointer);
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let (shift, ctrl, alt) = ctx.input(|i| (i.modifiers.shift, i.modifiers.command, i.modifiers.alt));
    let settings = ed.settings.clone();

    // Double-click on an image with Move: free transform for that layer.
    // With Transform, a double-click inside the box applies it (like Photoshop).
    if resp.double_clicked_by(egui::PointerButton::Primary) {
        match ed.tool {
            Tool::Move => {
                if let Some(i) = pointer.and_then(|p| pick_layer(doc, p)) {
                    ed.drag = None;
                    doc.select_layer(i, false);
                    ed.tool = Tool::Transform;
                    return;
                }
            }
            Tool::Transform => {
                let inside = ed.transform.as_ref().zip(resp.hover_pos()).is_some_and(|(t, s)| hit_handle(&t.place, xf, s) == Some(Handle::Move));
                if inside {
                    ed.drag = None;
                    commit_transform(doc, ed);
                    return;
                }
            }
            _ => {}
        }
    }

    // Painting turns a shape or text layer into plain pixels: ask first (unless told not to).
    let paints = matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Gradient) && ed.target == Target::Pixels;
    if paints
        && settings.warn_rasterize
        && ed.drag.is_none()
        && (pressed || resp.drag_started_by(egui::PointerButton::Primary))
        && let Some(l) = doc.active_layer().filter(|l| l.is_vector() && !l.locked)
    {
        ed.rasterize_prompt = Some(l.id);
        return;
    }

    match ed.tool {
        Tool::Move => {
            // Pressing inside the selection drags those pixels of the active layer.
            let in_sel = |p: Pos2| doc.selection.as_ref().is_some_and(|s| s.weight(p.x.floor() as i32, p.y.floor() as i32) > 0.0);
            let movable = ed.target == Target::Pixels && doc.active_layer().is_some_and(|l| l.visible && !l.locked);
            if pressed && ed.drag.is_none() && movable && !shift && !ctrl && origin.is_some_and(in_sel) {
                ed.drag = Some(Drag::Float { grab: origin.unwrap(), lifted: false });
            }
            if let (Some(Drag::Float { grab, lifted }), Some(p)) = (&mut ed.drag, pointer) {
                let (mut dx, mut dy) = ((p.x - grab.x).round() as i32, (p.y - grab.y).round() as i32);
                if shift {
                    if dx.abs() > dy.abs() { dy = 0 } else { dx = 0 }
                }
                if !*lifted && (dx != 0 || dy != 0) {
                    *lifted = true;
                    ed.floating = lift_selection(doc);
                }
                if let Some(f) = &mut ed.floating {
                    f.dx = dx;
                    f.dy = dy;
                }
            }
            if !primary_down && matches!(ed.drag, Some(Drag::Float { .. })) {
                ed.drag = None;
                if let Some(f) = ed.floating.take() {
                    drop_floating(doc, f);
                }
            }
            if pressed && ed.drag.is_none()
                && let Some(p) = origin {
                    // A transparent spot inside a selected layer's box still grabs that layer.
                    let inside_selected = || {
                        doc.selected_indices().into_iter().rev().find(|&i| {
                            let r = doc.layers[i].rect();
                            doc.layers[i].visible && (p.x.floor() as i32) >= r.x && (p.y.floor() as i32) >= r.y && (p.x.floor() as i32) < r.right() && (p.y.floor() as i32) < r.bottom()
                        })
                    };
                    let hit = pick_layer(doc, p).or_else(|| if ctrl { None } else { inside_selected() });
                    match hit {
                        // Shift+click: add / remove a layer from the selection.
                        Some(i) if shift => {
                            if doc.is_selected(i) && doc.selected_indices().len() > 1 {
                                doc.deselect_layer(i);
                            } else {
                                doc.select_layer(i, true);
                            }
                        }
                        Some(i) if !ctrl => {
                            if doc.is_selected(i) {
                                doc.active = i;
                                let id = doc.layers[i].id;
                                doc.selected.retain(|&s| s != id);
                                // keep the previous active one in the group
                            } else {
                                doc.select_layer(i, false);
                            }
                            let layers: Vec<usize> = doc.selected_indices().into_iter().filter(|&i| !doc.layers[i].fixed_position()).collect();
                            let starts = layers.iter().map(|&i| (doc.layers[i].x, doc.layers[i].y)).collect();
                            ed.drag = Some(Drag::Move { layers, grab: p, starts, checkpointed: false });
                        }
                        // Ctrl+drag or a drag on empty space selects layers with a rectangle.
                        _ => ed.drag = Some(Drag::Marquee { start: p, current: p }),
                    }
                }
            if let (Some(Drag::Marquee { current, .. }), Some(p)) = (&mut ed.drag, pointer) {
                *current = p;
            }
            if let (Some(Drag::Move { layers, grab, starts, checkpointed }), Some(p)) = (&mut ed.drag, pointer) {
                let mut dx = (p.x - grab.x).round() as i32;
                let mut dy = (p.y - grab.y).round() as i32;
                if shift {
                    if dx.abs() > dy.abs() { dy = 0 } else { dx = 0 }
                }
                if (dx != 0 || dy != 0) && !*checkpointed && !layers.is_empty() {
                    doc.checkpoint(tr!("Move layer", "Mover camada"));
                    *checkpointed = true;
                }
                if !layers.is_empty() {
                    // The selected layers move as one block.
                    let rect_at = |k: usize, i: usize| IRect { x: starts[k].0, y: starts[k].1, ..doc.layers[i].rect() };
                    let group0 = (1..layers.len()).fold(rect_at(0, layers[0]), |acc, k| acc.union(&rect_at(k, layers[k])));
                    let current = layers[1..].iter().fold(doc.layers[layers[0]].rect(), |acc, &i| acc.union(&doc.layers[i].rect()));
                    let mut want = IRect { x: group0.x + dx, y: group0.y + dy, ..group0 };
                    let others: Vec<IRect> = doc.layers.iter().enumerate().filter(|(i, l)| !layers.contains(i) && l.visible).map(|(_, l)| l.rect()).collect();
                    let targets = snap_targets(doc, layers, &settings);
                    if !targets.is_empty() {
                        let (x, y) = atlas::snap(want, &targets, (Settings::SNAP_DISTANCE / xf.zoom).ceil() as i32);
                        want.x = x;
                        want.y = y;
                    }
                    if settings.no_overlap {
                        // Layers it already covered when the drag began (a background, a pasted copy)
                        // must not trap it: only the free ones block.
                        let solid: Vec<IRect> = others.iter().copied().filter(|o| !o.intersects(&group0)).collect();
                        let (r, blockers) = atlas::resolve_overlap(current, want, &solid);
                        if r != want {
                            fb.ghost = Some(want);
                            fb.blockers = blockers.iter().map(|&b| solid[b]).collect();
                        }
                        want = r;
                    }
                    fb.guides = atlas::aligned_edges(want, &targets);
                    let (mx, my) = (want.x - group0.x, want.y - group0.y);
                    for (k, &i) in layers.iter().enumerate() {
                        doc.layers[i].x = starts[k].0 + mx;
                        doc.layers[i].y = starts[k].1 + my;
                    }
                }
            }
            if !primary_down {
                match ed.drag.take() {
                    Some(Drag::Marquee { start, current }) => {
                        let r = IRect::from_points((start.x.floor() as i32, start.y.floor() as i32), (current.x.ceil() as i32, current.y.ceil() as i32));
                        let hits: Vec<usize> = (0..doc.layers.len())
                            .filter(|&i| doc.layers[i].visible && !doc.layers[i].locked && doc.layers[i].rect().intersects(&r))
                            .collect();
                        if !(shift || ctrl) {
                            doc.selected.clear();
                        }
                        if let Some(&top) = hits.last() {
                            for &i in &hits {
                                doc.select_layer(i, true);
                            }
                            doc.select_layer(top, true);
                            let id = doc.layers[top].id;
                            doc.selected.retain(|&s| s != id);
                        }
                    }
                    Some(Drag::Move { .. }) | None => {}
                    other => ed.drag = other,
                }
            }
        }

        Tool::Transform => {
            if pressed && ed.drag.is_none()
                && let (Some(t), Some(p), Some(s)) = (ed.transform.clone(), origin, ctx.input(|i| i.pointer.press_origin())) {
                    let handle = hit_handle(&t.place, xf, s);
                    // A click on another layer's pixels picks that layer (like auto-select), unless it
                    // is on a handle, on the visible pixels of this layer, or right next to the box.
                    let active = doc.layers.iter().position(|l| l.id == t.layer_id);
                    let other = active.and_then(|a| pick_other_layer(doc, p, a));
                    let own = active.is_some_and(|a| transformed_alpha(&doc.layers[a], &t, p) > 8);
                    let switch = match handle {
                        Some(Handle::Scale(..)) => None,
                        Some(Handle::Move) if own => None,
                        Some(Handle::Rotate) if near_box(&t.place, xf, s) || on_knob(&t.place, xf, s) => None,
                        _ => other,
                    };
                    if let Some(i) = switch {
                        commit_transform(doc, ed);
                        doc.select_layer(i, false);
                        let pl = doc.layers[i].placement();
                        ed.transform = Some(TransformState::new(doc.layers[i].id, pl));
                        ed.drag = Some(Drag::Transform { handle: Handle::Move, grab: p, start: pl, crop: FULL });
                    } else if let Some(h) = handle {
                        // Locked position: no moving; locked size: no scaling or rotating.
                        let allowed = active.map(|a| &doc.layers[a]).is_none_or(|l| match h {
                            Handle::Move => !l.fixed_position(),
                            Handle::Rotate | Handle::Scale(..) => !l.fixed_size(),
                        });
                        if allowed {
                            ed.drag = Some(Drag::Transform { handle: h, grab: p, start: t.place, crop: t.crop });
                        }
                    }
                }
            if let (Some(Drag::Transform { handle, grab, start, crop }), Some(p), Some(t)) = (&ed.drag, pointer, &ed.transform) {
                // The chain button keeps the proportion on corners; Shift does it anywhere.
                let corner = matches!(handle, Handle::Scale(x, y) if *x != 0 && *y != 0);
                let keep = shift || (corner && settings.transform_keep_ratio);
                let center = ctrl || alt;
                let mut place = drag_transform(*handle, *start, *grab, p, keep, center);
                // Snap to the canvas, other layers and the grid while moving or resizing.
                let skip: Vec<usize> = doc.layers.iter().position(|l| l.id == t.layer_id).into_iter().collect();
                let targets = snap_targets(doc, &skip, &settings);
                if !targets.is_empty() && place.is_axis_aligned() {
                    let thr = Settings::SNAP_DISTANCE / xf.zoom;
                    match *handle {
                        Handle::Move => {
                            let b = place.bounds();
                            let (x, y) = atlas::snap(b, &targets, thr.ceil() as i32);
                            place.cx += (x - b.x) as f32;
                            place.cy += (y - b.y) as f32;
                        }
                        Handle::Scale(sx, sy) => place = snap_scale(place, sx, sy, center, keep, &targets, thr),
                        Handle::Rotate => {}
                    }
                    fb.guides = atlas::aligned_edges(place.bounds(), &targets);
                }
                let new_crop = if settings.transform_crop && matches!(handle, Handle::Scale(..)) { recrop(*crop, start, &place) } else { *crop };
                if let Some(t) = &mut ed.transform {
                    t.place = place;
                    t.crop = new_crop;
                }
            }
            if !primary_down && matches!(ed.drag, Some(Drag::Transform { .. })) {
                ed.drag = None;
            }
            if !ctx.egui_wants_keyboard_input() {
                let (enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                if enter {
                    commit_transform(doc, ed);
                } else if esc {
                    cancel_transform(ed);
                }
            }
        }

        Tool::Brush | Tool::Eraser => {
            let erase = ed.tool == Tool::Eraser;
            let brush = settings.brush();
            if pressed && ed.drag.is_none()
                && let Some(p) = origin
                    && doc.active_layer().is_some_and(|l| !l.locked) {
                        doc.checkpoint(if ed.target != Target::Pixels { tr!("Paint mask", "Pintar máscara") } else if erase { tr!("Erase", "Apagar") } else { tr!("Paint", "Pintar") });
                        stroke(doc, ed.target, &brush, settings.primary, erase, &[(p.x, p.y)]);
                        ed.drag = Some(Drag::Paint { last: (p.x, p.y) });
                    }
            if let (Some(Drag::Paint { last }), Some(p)) = (&mut ed.drag, pointer)
                && (p.x, p.y) != *last {
                    let pts = brush.stroke_points(*last, (p.x, p.y));
                    stroke(doc, ed.target, &brush, settings.primary, erase, &pts);
                    *last = (p.x, p.y);
                }
            if !primary_down && matches!(ed.drag, Some(Drag::Paint { .. })) {
                ed.drag = None;
            }
        }

        Tool::Fill => {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = pointer {
                    let sel = doc.selection.clone();
                    let target = ed.target;
                    if let Some(l) = doc.active_layer().filter(|l| !l.locked) {
                        let (lx, ly) = ((p.x.floor() as i32) - l.x, (p.y.floor() as i32) - l.y);
                        if lx >= 0 && ly >= 0 && (lx as u32) < l.width() && (ly as u32) < l.height() {
                            doc.checkpoint(tr!("Paint bucket", "Balde de tinta"));
                            let l = doc.active_layer_mut().unwrap();
                            let w = layer_weight(&sel, l.x, l.y);
                            if target == Target::Pixels {
                                let keep = l.alpha_locked;
                                with_alpha_lock(l.image_mut(), keep, |img| paint::flood_fill(img, lx as u32, ly as u32, settings.primary, settings.fill_tolerance, &w));
                            } else if let Some(m) = l.target_mask_mut(target) {
                                // On a mask the bucket fills the selection (or everything) with the colour's brightness.
                                let v = luminance(settings.primary) as f32;
                                for (x, y, px) in m.enumerate_pixels_mut() {
                                    let k = w(x, y);
                                    px.0[0] = (px.0[0] as f32 + (v - px.0[0] as f32) * k).round() as u8;
                                }
                            }
                            l.touch();
                        }
                    }
                }
        }

        Tool::Eyedropper => {
            if (resp.clicked_by(egui::PointerButton::Primary) || (primary_down && resp.dragged()))
                && let Some(p) = pointer {
                    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
                    if x >= 0 && y >= 0 && x < doc.width as i32 && y < doc.height as i32 {
                        let c = doc.composite().get_pixel(x as u32, y as u32).0;
                        ed.settings.primary = [c[0], c[1], c[2], 255];
                    }
                }
        }

        Tool::Select => {
            let at = |p: Pos2| (p.x.round() as i32, p.y.round() as i32);
            let shape = settings.sel_shape;
            match shape {
                SelShape::Rect | SelShape::Ellipse => {
                    if resp.drag_started_by(egui::PointerButton::Primary)
                        && let Some(p) = origin {
                            ed.drag = Some(Drag::Select { start: at(p), current: at(p), mode: sel_mode(ctx) });
                        }
                    if let (Some(Drag::Select { current, .. }), Some(p)) = (&mut ed.drag, pointer) {
                        *current = at(p);
                    }
                    if !primary_down {
                        if let Some(Drag::Select { start, current, mode }) = ed.drag.take() {
                            let r = IRect::from_points(start, current);
                            let m = if shape == SelShape::Rect { Selection::rect(doc.width, doc.height, r).map(|s| (*s.mask).clone()) } else { ellipse_mask(doc.width, doc.height, r) };
                            if let Some(m) = m {
                                select_or_mask(doc, ed.target, settings.sel_to_mask, m, mode);
                            }
                        } else if resp.clicked_by(egui::PointerButton::Primary) && doc.selection.is_some() {
                            doc.checkpoint(tr!("Deselect", "Desmarcar"));
                            doc.selection = None;
                        }
                    }
                }
                SelShape::Lasso => {
                    let screen = resp.interact_pointer_pos();
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        ed.lasso.clear();
                        ed.lasso_mode = sel_mode(ctx);
                        if let Some(p) = origin {
                            ed.lasso.push(p);
                        }
                        ed.drag = Some(Drag::Lasso);
                    }
                    if let (Some(Drag::Lasso), Some(p), Some(s)) = (&ed.drag, pointer, screen)
                        && ed.lasso.last().is_none_or(|l| xf.to_screen(l.x, l.y).distance(s) > 3.0) {
                            ed.lasso.push(p);
                        }
                    if !primary_down {
                        if matches!(ed.drag, Some(Drag::Lasso)) {
                            ed.drag = None;
                            let pts: Vec<(f32, f32)> = ed.lasso.drain(..).map(|p| (p.x, p.y)).collect();
                            if pts.len() >= 3 {
                                let m = transform::fill_polygon(doc.width, doc.height, &pts);
                                select_or_mask(doc, ed.target, settings.sel_to_mask, m, ed.lasso_mode);
                            }
                        } else if resp.clicked_by(egui::PointerButton::Primary) && doc.selection.is_some() {
                            doc.checkpoint(tr!("Deselect", "Desmarcar"));
                            doc.selection = None;
                        }
                    }
                }
                SelShape::Polygon => {
                    let screen = resp.interact_pointer_pos();
                    let mut close = false;
                    if resp.double_clicked() && ed.lasso.len() >= 3 {
                        close = true;
                    } else if resp.clicked_by(egui::PointerButton::Primary)
                        && let (Some(p), Some(s)) = (pointer, screen) {
                            let first = ed.lasso.first().map(|f| xf.to_screen(f.x, f.y));
                            if ed.lasso.len() >= 3 && first.is_some_and(|f| f.distance(s) < 10.0) {
                                close = true;
                            } else {
                                if ed.lasso.is_empty() {
                                    ed.lasso_mode = sel_mode(ctx);
                                }
                                ed.lasso.push(p);
                            }
                        }
                    if !ed.lasso.is_empty() && !ctx.egui_wants_keyboard_input() {
                        let (enter, esc, back) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Backspace)));
                        if enter {
                            close = true;
                        } else if esc {
                            ed.lasso.clear();
                        } else if back {
                            ed.lasso.pop();
                        }
                    }
                    if close {
                        let pts: Vec<(f32, f32)> = ed.lasso.drain(..).map(|p| (p.x, p.y)).collect();
                        if pts.len() >= 3 {
                            let m = transform::fill_polygon(doc.width, doc.height, &pts);
                            select_or_mask(doc, ed.target, settings.sel_to_mask, m, ed.lasso_mode);
                        }
                    }
                }
            }
        }

        Tool::Gradient => {
            if resp.drag_started_by(egui::PointerButton::Primary) && doc.active_layer().is_some_and(|l| !l.locked)
                && let Some(p) = origin {
                    ed.drag = Some(Drag::Gradient { start: p, current: p });
                }
            if let (Some(Drag::Gradient { start, current }), Some(p)) = (&mut ed.drag, pointer) {
                *current = if shift { snap_45(*start, p) } else { p };
            }
            if !primary_down
                && let Some(Drag::Gradient { start, current }) = ed.drag.take()
                    && start.distance(current) >= 1.0 {
                        apply_gradient(doc, ed.target, &settings, start, current);
                    }
        }

        Tool::Shape => {
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = origin {
                    let p = p.round();
                    ed.drag = Some(Drag::Shape { start: p, current: p });
                }
            if let (Some(Drag::Shape { start, current }), Some(p)) = (&mut ed.drag, pointer) {
                let mut q = p.round();
                if shift {
                    // Square / circle.
                    let d = (q.x - start.x).abs().max((q.y - start.y).abs());
                    q = pos2(start.x + d * (q.x - start.x).signum(), start.y + d * (q.y - start.y).signum());
                }
                *current = q;
            }
            if !primary_down
                && let Some(Drag::Shape { start, current }) = ed.drag.take() {
                    let r = IRect::from_points((start.x as i32, start.y as i32), (current.x as i32, current.y as i32));
                    if r.w >= 2 && r.h >= 2 {
                        add_shape_layer(doc, &settings, r);
                    }
                }
        }

        Tool::Text => {
            if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = pointer
            {
                // A click on a text layer edits it; anywhere else starts a new text.
                let (px, py) = (p.x.floor() as i32, p.y.floor() as i32);
                let hit = doc.layers.iter().rposition(|l| {
                    let r = l.rect();
                    l.visible && l.text.is_some() && px >= r.x && py >= r.y && px < r.x + r.w && py < r.y + r.h
                });
                match hit {
                    Some(i) => {
                        doc.select_layer(i, false);
                        let l = &doc.layers[i];
                        let t = l.text.as_ref().unwrap();
                        // Double-click selects the whole text.
                        let all = resp.double_clicked_by(egui::PointerButton::Primary);
                        ed.text_caret = Some(TextCaret { layer: l.id, pos: caret_at(l, t, p), all });
                    }
                    // A click outside the text being typed just ends it; the next one starts a new text.
                    None if ed.text_caret.is_some() => ed.text_caret = None,
                    None => {
                        add_text_layer(doc, &settings, p);
                        let l = &doc.layers[doc.active];
                        let n = l.text.as_ref().map_or(0, |t| t.content.chars().count());
                        ed.text_caret = Some(TextCaret { layer: l.id, pos: n, all: true });
                    }
                }
            }
        }

        Tool::Hand => {}
    }
}

/// Shift-constrained end point: multiples of 45°.
fn snap_45(a: Pos2, b: Pos2) -> Pos2 {
    let d = b - a;
    let step = std::f32::consts::FRAC_PI_4;
    let ang = (d.y.atan2(d.x) / step).round() * step;
    a + vec2(ang.cos(), ang.sin()) * d.length()
}

fn apply_gradient(doc: &mut Document, target: Target, s: &Settings, a: Pos2, b: Pos2) {
    if doc.active_layer().is_none_or(|l| l.locked) {
        return;
    }
    let sel = doc.selection.clone();
    doc.checkpoint(tr!("Gradient", "Degradê"));
    let l = doc.active_layer_mut().unwrap();
    let (lx, ly) = (l.x as f32, l.y as f32);
    let w = layer_weight(&sel, l.x, l.y);
    let c1 = if s.gradient_to_clear { [s.primary[0], s.primary[1], s.primary[2], 0] } else { s.secondary };
    let g = paint::Gradient { a: (a.x - lx, a.y - ly), b: (b.x - lx, b.y - ly), radial: s.gradient_kind == crate::app::GradientKind::Radial, c0: s.primary, c1 };
    if target == Target::Pixels {
        let keep = l.alpha_locked;
        with_alpha_lock(l.image_mut(), keep, |img| g.apply_rgba(img, &w));
    } else if let Some(m) = l.target_mask_mut(target) {
        g.apply_gray(m, &w);
    }
    l.touch();
}

/// Draws the shape into a new layer of its own.
fn add_shape_layer(doc: &mut Document, s: &Settings, r: IRect) {
    let Some(st) = s.shape_style() else { return };
    let img = paint::render_shape(r.w as u32, r.h as u32, &st);
    doc.checkpoint(tr!("Shape", "Forma"));
    let mut l = Layer::new(doc.next_layer_name(tr!("Shape", "Forma")), img);
    l.x = r.x;
    l.y = r.y;
    l.shape = Some(st);
    doc.add_layer(l);
    doc.selected.clear();
}

/// A new text layer whose first baseline starts at `p`.
fn add_text_layer(doc: &mut Document, s: &Settings, p: Pos2) {
    let mut t = s.text.clone();
    t.content = tr!("Text", "Texto").to_owned();
    let (img, off) = crate::text::render(&t);
    t.offset = off;
    doc.checkpoint(tr!("Text", "Texto"));
    let mut l = Layer::new(doc.next_layer_name(tr!("Text", "Texto")), img);
    l.x = p.x.round() as i32 - off.0;
    l.y = p.y.round() as i32 - off.1;
    l.text = Some(t);
    doc.add_layer(l);
    doc.selected.clear();
}

/// Takes the selected pixels out of the active layer (they float while being moved).
fn lift_selection(doc: &mut Document) -> Option<Floating> {
    let sel = doc.selection.clone()?;
    let l = doc.active_layer()?;
    let r = sel.bounds.intersect(&l.rect());
    if r.is_empty() {
        return None;
    }
    let mut img = RgbaImage::new(r.w as u32, r.h as u32);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (dx, dy) = (r.x + x as i32, r.y + y as i32);
        let mut px = l.image.get_pixel((dx - l.x) as u32, (dy - l.y) as u32).0;
        px[3] = (px[3] as f32 * sel.weight(dx, dy)).round() as u8;
        *p = image::Rgba(px);
    }
    let id = l.id;
    doc.checkpoint(tr!("Move selection", "Mover seleção"));
    crate::app::clear_selection_pixels(doc);
    Some(Floating { layer_id: id, img, x: r.x, y: r.y, dx: 0, dy: 0, tex: None })
}

/// Puts the moved pixels back into their layer (growing it when they went past its border)
/// and moves the selection with them.
fn drop_floating(doc: &mut Document, f: Floating) {
    let Some(i) = doc.layers.iter().position(|l| l.id == f.layer_id) else { return };
    let dest = IRect::new(f.x + f.dx, f.y + f.dy, f.img.width() as i32, f.img.height() as i32);
    let l = &mut doc.layers[i];
    let need = l.rect().union(&dest);
    if need != l.rect() {
        let (ox, oy) = ((l.x - need.x) as i64, (l.y - need.y) as i64);
        let (nw, nh) = (need.w as u32, need.h as u32);
        let mut img = RgbaImage::new(nw, nh);
        imageops::replace(&mut img, &*l.image, ox, oy);
        l.image = std::sync::Arc::new(img);
        // Masks grow too: the new area of the layer mask is visible, adjustments do not reach it.
        if let Some(m) = &l.mask {
            let mut g = GrayImage::from_pixel(nw, nh, image::Luma([255]));
            imageops::replace(&mut g, &**m, ox, oy);
            l.mask = Some(std::sync::Arc::new(g));
        }
        for a in &mut l.adjustments {
            if let Some(m) = &a.mask {
                let mut g = GrayImage::new(nw, nh);
                imageops::replace(&mut g, &**m, ox, oy);
                a.mask = Some(std::sync::Arc::new(g));
            }
        }
        l.x = need.x;
        l.y = need.y;
    }
    let (lx, ly) = (l.x, l.y);
    let img = l.image_mut();
    for (x, y, p) in f.img.enumerate_pixels() {
        let (tx, ty) = (dest.x + x as i32 - lx, dest.y + y as i32 - ly);
        let d = img.get_pixel_mut(tx as u32, ty as u32);
        let mut c = d.0;
        let s = p.0;
        let sa = s[3] as f32 / 255.0;
        if sa > 0.0 {
            let da = c[3] as f32 / 255.0;
            let oa = sa + da * (1.0 - sa);
            for k in 0..3 {
                c[k] = ((s[k] as f32 * sa + c[k] as f32 * da * (1.0 - sa)) / oa.max(1e-6)).round() as u8;
            }
            c[3] = (oa * 255.0).round() as u8;
            d.0 = c;
        }
    }
    l.touch();
    if let Some(sel) = &doc.selection {
        let mut m = GrayImage::new(doc.width, doc.height);
        imageops::replace(&mut m, &*sel.mask, f.dx as i64, f.dy as i64);
        doc.selection = Selection::from_mask(m);
    }
}

pub fn luminance(c: [u8; 4]) -> u8 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).round() as u8
}

/// Paints brush stamps (document coordinates) into the active layer or one of its masks.
fn stroke(doc: &mut Document, target: Target, brush: &paint::Brush, color: [u8; 4], erase: bool, pts: &[(f32, f32)]) {
    let sel = doc.selection.clone();
    let Some(l) = doc.active_layer_mut() else { return };
    let (lx, ly) = (l.x, l.y);
    let w = layer_weight(&sel, lx, ly);
    let keep_alpha = l.alpha_locked;
    let mut changed: Option<IRect> = None;
    for &(x, y) in pts {
        let (cx, cy) = (x - lx as f32, y - ly as f32);
        let r = match l.target_mask_mut(target) {
            Some(m) => brush.stamp_gray(m, cx, cy, if erase { 0 } else { luminance(color) }, &w),
            None if keep_alpha => {
                // Transparency locked: only the colour of the pixels changes.
                let img = l.image_mut();
                let (iw, ih) = (img.width() as i32, img.height() as i32);
                let rad = brush.size / 2.0 + 2.0;
                let (x0, x1) = (((cx - rad).floor() as i32).clamp(0, iw), ((cx + rad).ceil() as i32).clamp(0, iw));
                let (y0, y1) = (((cy - rad).floor() as i32).clamp(0, ih), ((cy + rad).ceil() as i32).clamp(0, ih));
                let saved: Vec<u8> = (y0..y1).flat_map(|py| (x0..x1).map(move |px| (px, py))).map(|(px, py)| img.get_pixel(px as u32, py as u32).0[3]).collect();
                let r = brush.stamp_rgba(img, cx, cy, color, erase, &w);
                let mut k = 0;
                for py in y0..y1 {
                    for px in x0..x1 {
                        img.get_pixel_mut(px as u32, py as u32).0[3] = saved[k];
                        k += 1;
                    }
                }
                r
            }
            None => brush.stamp_rgba(l.image_mut(), cx, cy, color, erase, &w),
        };
        changed = Some(changed.map_or(r, |c| c.union(&r)));
    }
    if let Some(c) = changed.filter(|c| !c.is_empty()) {
        l.mark_dirty(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    #[test]
    fn resize_snaps_dragged_edge_to_canvas() {
        // Box 0..600 wide, dragging the right edge to 515: it sticks to the 512 canvas edge.
        let p = Placement { cx: 257.5, cy: 50.0, w: 515.0, h: 100.0, angle: 0.0 };
        let canvas = [IRect::new(0, 0, 512, 512)];
        let s = snap_scale(p, 1, 0, false, false, &canvas, 8.0);
        assert_eq!((s.cx - s.w / 2.0, s.w, s.h), (0.0, 512.0, 100.0));
        // Keeping the proportion scales the other side too.
        let k = snap_scale(p, 1, 1, false, true, &canvas, 8.0);
        assert_eq!(k.w, 512.0);
        assert_eq!(k.h, (512.0f32 * 100.0 / 515.0).round());
        // Far away: untouched.
        let far = snap_scale(Placement { w: 400.0, cx: 200.0, ..p }, 1, 0, false, false, &canvas, 8.0);
        assert_eq!(far.w, 400.0);
    }

    #[test]
    fn crop_keeps_pixels_in_place() {
        let from = Placement { cx: 50.0, cy: 50.0, w: 100.0, h: 100.0, angle: 0.0 };
        // Right edge pulled in to x = 60: the box is 60 wide, the pixels still span 0..100.
        let to = Placement { cx: 30.0, cy: 50.0, w: 60.0, h: 100.0, angle: 0.0 };
        let c = recrop(FULL, &from, &to);
        assert!((c[0] - 0.0).abs() < 1e-5 && (c[2] - 100.0 / 60.0).abs() < 1e-5, "{c:?}");
    }

    #[test]
    fn rotated_layer_reopens_rotated_and_shape_stays_editable() {
        let mut doc = Document::new("t", 200, 200);
        let st = paint::ShapeStyle { ellipse: false, radius: 0.0, fill: Some(([255, 0, 0, 255], [0, 0, 255, 255])), stroke: None, angle: 90.0, radial: false };
        let mut l = Layer::new("s", paint::render_shape(60, 40, &st));
        l.x = 70;
        l.y = 80;
        l.shape = Some(st);
        doc.add_layer(l);
        let id = doc.layers[doc.active].id;
        let mut ed = Editor::new(Settings::default());
        ed.tool = Tool::Transform;
        let from = doc.layers[doc.active].placement();
        let to = Placement { w: 120.0, angle: 0.5, ..from };
        ed.transform = Some(TransformState { layer_id: id, start: from, place: to, crop: FULL });
        commit_transform(&mut doc, &mut ed);
        let l = &doc.layers[doc.active];
        assert!(l.shape.is_some(), "still a shape");
        let p = l.placement();
        assert!((p.angle - 0.5).abs() < 1e-5 && (p.w - 120.0).abs() < 1e-3 && (p.h - 40.0).abs() < 1e-3, "{p:?}");
        assert_eq!(ed.transform.as_ref().map(|t| t.place.angle), Some(0.5));
        // Editing the style redraws it at the same size and angle.
        let l = &mut doc.layers[doc.active];
        l.shape = Some(paint::ShapeStyle { radial: true, ..st });
        l.refresh();
        let p = doc.layers[doc.active].placement();
        assert!((p.angle - 0.5).abs() < 1e-5 && (p.w - 120.0).abs() < 1e-3, "{p:?}");
        // Painting turns it into plain pixels with a straight box.
        doc.layers[doc.active].image_mut();
        assert_eq!(doc.layers[doc.active].placement().angle, 0.0);
    }

    #[test]
    fn rotated_text_maps_both_ways_and_finds_its_caret() {
        let mut doc = Document::new("t", 400, 400);
        let mut s = Settings::default();
        s.text.size = 40.0;
        add_text_layer(&mut doc, &s, pos2(100.0, 200.0));
        let l = &mut doc.layers[doc.active];
        l.text.as_mut().unwrap().content = "Hello".into();
        l.refresh();
        l.set_angle(0.6);
        let l = &doc.layers[doc.active];
        assert!((l.angle() - 0.6).abs() < 1e-5);
        let t = l.text.as_ref().unwrap();
        let p = text_to_doc(l, t, 12.0, -5.0);
        let back = doc_to_text(l, t, p.0, p.1);
        assert!((back.0 - 12.0).abs() < 0.01 && (back.1 + 5.0).abs() < 0.01, "{back:?}");
        // A click on the end of the word puts the cursor after the last letter.
        let lay = crate::text::carets(t);
        let end = lay.carets[5];
        let q = text_to_doc(l, t, end.x, end.y - 10.0);
        assert_eq!(caret_at(l, t, pos2(q.0, q.1)), 5);
    }

    #[test]
    fn selection_outline_is_one_closed_line() {
        let m = GrayImage::from_fn(10, 10, |x, y| image::Luma([if (2..6).contains(&x) && (3..8).contains(&y) { 255 } else { 0 }]));
        let lines = chain_edges(selection_edges(&m, IRect::new(0, 0, 10, 10)));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].first(), lines[0].last());
    }

    #[test]
    fn text_keeps_its_baseline_when_edited() {
        let mut doc = Document::new("t", 400, 200);
        let mut s = Settings::default();
        s.text.size = 32.0;
        add_text_layer(&mut doc, &s, pos2(50.0, 100.0));
        let l = &doc.layers[doc.active];
        let t = l.text.clone().unwrap();
        assert_eq!((l.x + t.offset.0, l.y + t.offset.1), (50, 100));
        let l = &mut doc.layers[doc.active];
        l.text.as_mut().unwrap().content = "Longer text\nand a second line".into();
        l.refresh();
        let l = &doc.layers[doc.active];
        let t = l.text.as_ref().unwrap();
        assert_eq!((l.x + t.offset.0, l.y + t.offset.1), (50, 100));
        assert!(l.height() > 32);
    }

    #[test]
    fn crop_mode_commit_cuts_instead_of_stretching() {
        let mut doc = Document::new("t", 100, 100);
        let img = RgbaImage::from_fn(100, 100, |x, _| if x < 50 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
        doc.add_layer(Layer::new("a", img));
        let id = doc.layers[doc.active].id;
        let mut ed = Editor::new(Settings::default());
        let from = Placement::from_rect(doc.layers[doc.active].rect());
        let to = Placement { cx: 30.0, cy: 50.0, w: 60.0, h: 100.0, angle: 0.0 };
        ed.transform = Some(TransformState { layer_id: id, start: from, place: to, crop: recrop(FULL, &from, &to) });
        commit_transform(&mut doc, &mut ed);
        let l = &doc.layers[doc.active];
        assert_eq!((l.x, l.width(), l.height()), (0, 60, 100));
        assert_eq!(l.image.get_pixel(10, 10).0, [255, 0, 0, 255]);
        assert_eq!(l.image.get_pixel(55, 10).0, [0, 0, 255, 255]);
    }

    #[test]
    fn grid_lines_divide_the_canvas() {
        let s = Settings { grid_mode: GridMode::Divisions, grid_cols: 4, grid_rows: 2, ..Settings::default() };
        let (xs, ys) = grid_lines(&s, 512, 256);
        assert_eq!(xs, vec![0.0, 128.0, 256.0, 384.0, 512.0]);
        assert_eq!(ys, vec![0.0, 128.0, 256.0]);
        let s = Settings { grid_mode: GridMode::Cells, grid_cell: 100, ..Settings::default() };
        assert_eq!(grid_lines(&s, 250, 100).0, vec![0.0, 100.0, 200.0, 250.0]);
    }

    #[test]
    fn selections_add_up_in_an_adjustment_mask() {
        let mut doc = Document::new("t", 10, 10);
        doc.add_layer(Layer::new("a", RgbaImage::from_pixel(10, 10, Rgba([9, 9, 9, 255]))));
        let a = crate::doc::Adjustment::new("aj", None);
        let id = a.id;
        doc.layers[doc.active].adjustments.push(a);
        let t = Target::AdjustmentMask(id);
        let left = GrayImage::from_fn(10, 10, |x, _| Luma([if x < 3 { 255 } else { 0 }]));
        let right = GrayImage::from_fn(10, 10, |x, _| Luma([if x >= 7 { 255 } else { 0 }]));
        // First area replaces the "everywhere" mask, the second one is added.
        select_or_mask(&mut doc, t, true, left, SelMode::Replace);
        select_or_mask(&mut doc, t, true, right, SelMode::Replace);
        let m = doc.layers[doc.active].adjustment(id).unwrap().mask.clone().unwrap();
        assert_eq!([m.get_pixel(1, 0).0[0], m.get_pixel(5, 0).0[0], m.get_pixel(8, 0).0[0]], [255, 0, 255]);
        assert!(doc.selection.is_none());
    }
}
