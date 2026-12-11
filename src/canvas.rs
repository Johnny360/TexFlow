//! The canvas: draws the document with GPU textures (one per layer) and runs the tools.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use image::GrayImage;

use crate::app::{CanvasBg, Editor, Tab, Tool, layer_weight};
use crate::doc::{Document, IRect, Layer, Selection, Target};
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
}

pub enum Drag {
    Pan,
    Move { layers: Vec<usize>, grab: Pos2, starts: Vec<(i32, i32)>, checkpointed: bool },
    Marquee { start: Pos2, current: Pos2 },
    Paint { last: (f32, f32) },
    Select { start: (i32, i32), current: (i32, i32), mode: SelMode },
    Transform { handle: Handle, grab: Pos2, start: Placement },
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

pub fn show(ui: &mut egui::Ui, tab: &mut Tab, ed: &mut Editor, blocked: bool) {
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
    if let Some(p) = hover.filter(|_| !blocked) {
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
    if resp.drag_started() && (middle || space || ed.tool == Tool::Hand) {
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
    if !blocked && !matches!(ed.drag, Some(Drag::Pan)) {
        run_tool(&ctx, &resp, doc, ed, &xf, &mut feedback);
    }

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

    let transforming = ed.transform.as_ref().map(|t| (t.layer_id, t.place));
    let ids: Vec<(egui::TextureId, Rect, f32, Option<Placement>)> = doc
        .layers
        .iter()
        .filter(|l| l.visible)
        .map(|l| {
            let place = transforming.filter(|(id, _)| *id == l.id).map(|(_, p)| p);
            (ed.textures.layer(&ctx, l), xf.rect(l.rect()), l.opacity, place)
        })
        .collect();
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    for &(tx, ty) in &tiles {
        let off = vec2(tx as f32 * doc_rect.width(), ty as f32 * doc_rect.height());
        let clip = if tiles.len() > 1 { doc_rect.translate(off).intersect(rect) } else { rect };
        let p = painter.with_clip_rect(clip);
        for &(id, r, op, place) in &ids {
            let tint = Color32::WHITE.gamma_multiply(op);
            match place {
                Some(pl) => draw_quad(&p, id, pl.corners().map(|c| xf.to_screen(c.0, c.1) + off), tint),
                None => {
                    p.image(id, r.translate(off), uv, tint);
                }
            }
        }
    }

    // Mask being painted: red "quick mask" overlay where it hides / does not apply.
    if ed.target != Target::Pixels && ed.settings.mask_overlay {
        if let Some(l) = doc.active_layer() {
            if let Some(tex) = ed.textures.mask(&ctx, l, ed.target) {
                painter.image(tex, xf.rect(l.rect()), uv, Color32::from_rgba_unmultiplied(230, 40, 60, 120));
            }
        }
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
        for (_, p) in handle_points(&t.place, &xf) {
            let r = Rect::from_center_size(p, vec2(9.0, 9.0));
            painter.rect(r, 2.0, Color32::WHITE, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Middle);
        }
        let (cx, cy) = (t.place.cx, t.place.cy);
        let c = xf.to_screen(cx, cy);
        painter.circle_stroke(c, 4.0, Stroke::new(1.0, theme::ACCENT));
    }

    // Selection: marching ants around its bounds.
    let t = ctx.input(|i| i.time);
    let sel_rect = match &ed.drag {
        Some(Drag::Select { start, current, .. }) => Some(IRect::from_points(*start, *current)),
        _ => doc.selection.as_ref().map(|s| s.bounds),
    };
    if let Some(r) = sel_rect {
        dashed_rect(&painter, xf.rect(r), t);
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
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
    let locked = doc.active_layer().is_some_and(|l| l.locked) && matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Transform);
    if let (Some(p), true) = (hover, locked) {
        ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
        let font = egui::FontId::proportional(12.0);
        let txt = format!("{} Camada travada", egui_phosphor::regular::LOCK);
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
                Some(Handle::Rotate) => egui::CursorIcon::Alias,
                Some(Handle::Scale(x, y)) if x != 0 && y != 0 => {
                    if x == y { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw }
                }
                Some(Handle::Scale(x, _)) if x != 0 => egui::CursorIcon::ResizeHorizontal,
                Some(Handle::Scale(..)) => egui::CursorIcon::ResizeVertical,
                None => egui::CursorIcon::Default,
            },
            _ => egui::CursorIcon::Crosshair,
        };
        ctx.set_cursor_icon(icon);
    }

    target_badge(ui, rect, doc, ed);
}

/// Pill at the top-left of the canvas saying what the brush is painting into.
fn target_badge(ui: &mut egui::Ui, rect: Rect, doc: &Document, ed: &mut Editor) {
    let Some(l) = doc.active_layer() else { return };
    let text = match ed.target {
        Target::Pixels => return,
        Target::LayerMask if l.mask.is_some() => format!("Editando a MÁSCARA da camada \"{}\"", l.name),
        Target::AdjustmentMask(id) => match l.adjustment(id) {
            Some(a) => format!("Editando a MÁSCARA do ajuste \"{}\"", a.name),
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
                    crate::widgets::help(ui, "Pincel branco: mostra / aplica.\nBorracha (ou pincel preto): esconde / remove.\nSeleção + balde: preenche a área toda.");
                    ui.checkbox(&mut ed.settings.mask_overlay, RichText::new("Mostrar máscara em vermelho").small());
                    if ui.small_button("Voltar aos pixels").clicked() {
                        ed.target = Target::Pixels;
                    }
                });
            });
        });
}

fn draw_quad(p: &egui::Painter, tex: egui::TextureId, c: [Pos2; 4], tint: Color32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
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
    doc.checkpoint("Selecionar");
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
    let active = doc.active_layer().filter(|l| !l.locked).map(|l| (l.id, l.rect()));
    match (&ed.transform, active) {
        (Some(t), Some((id, r))) if t.layer_id == id => {
            // The layer was moved some other way (panel, undo…): follow it.
            if t.place == t.start && Placement::from_rect(r) != t.start {
                let p = Placement::from_rect(r);
                ed.transform = Some(TransformState { layer_id: id, start: p, place: p });
            }
        }
        (_, active) => {
            if ed.transform.is_some() {
                commit_transform(doc, ed);
            }
            ed.transform = active.map(|(id, r)| {
                let p = Placement::from_rect(r);
                TransformState { layer_id: id, start: p, place: p }
            });
        }
    }
}

/// Applies the pending transform to the layer pixels (and its masks).
pub fn commit_transform(doc: &mut Document, ed: &mut Editor) {
    let Some(t) = ed.transform.take() else { return };
    if t.place == t.start {
        if ed.tool == Tool::Transform {
            ed.transform = Some(t);
        }
        return;
    }
    let Some(i) = doc.layers.iter().position(|l| l.id == t.layer_id) else { return };
    doc.checkpoint("Transformar");
    let l = &mut doc.layers[i];
    let (img, x, y) = transform::render_rgba(&l.image, &t.place);
    let place = t.place;
    l.map_all(|_| img.clone(), |m| transform::render_gray(m, &place));
    l.x = x;
    l.y = y;
    if ed.tool == Tool::Transform {
        // Keep the box on the result so the user can keep adjusting.
        let p = Placement::from_rect(l.rect());
        ed.transform = Some(TransformState { layer_id: l.id, start: p, place: p });
    }
}

/// Throws the pending transform away.
pub fn cancel_transform(ed: &mut Editor) {
    if let Some(t) = &mut ed.transform {
        t.place = t.start;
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

fn hit_handle(p: &Placement, xf: &Xf, s: Pos2) -> Option<Handle> {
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

    match ed.tool {
        Tool::Move => {
            if pressed && ed.drag.is_none() {
                if let Some(p) = origin {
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
                            let layers: Vec<usize> = doc.selected_indices().into_iter().filter(|&i| !doc.layers[i].locked).collect();
                            let starts = layers.iter().map(|&i| (doc.layers[i].x, doc.layers[i].y)).collect();
                            ed.drag = Some(Drag::Move { layers, grab: p, starts, checkpointed: false });
                        }
                        // Ctrl+drag or a drag on empty space selects layers with a rectangle.
                        _ => ed.drag = Some(Drag::Marquee { start: p, current: p }),
                    }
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
                    doc.checkpoint("Mover camada");
                    *checkpointed = true;
                }
                if !layers.is_empty() {
                    // The selected layers move as one block.
                    let rect_at = |k: usize, i: usize| IRect { x: starts[k].0, y: starts[k].1, ..doc.layers[i].rect() };
                    let group0 = (1..layers.len()).fold(rect_at(0, layers[0]), |acc, k| acc.union(&rect_at(k, layers[k])));
                    let current = layers[1..].iter().fold(doc.layers[layers[0]].rect(), |acc, &i| acc.union(&doc.layers[i].rect()));
                    let mut want = IRect { x: group0.x + dx, y: group0.y + dy, ..group0 };
                    let others: Vec<IRect> = doc.layers.iter().enumerate().filter(|(i, l)| !layers.contains(i) && l.visible).map(|(_, l)| l.rect()).collect();
                    let mut targets = others.clone();
                    targets.push(doc.bounds());
                    if settings.snap {
                        let (x, y) = atlas::snap(want, &targets, (settings.snap_distance / xf.zoom).ceil() as i32);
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
                    if settings.snap {
                        fb.guides = atlas::aligned_edges(want, &targets);
                    }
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
            if let Some(t) = &ed.transform {
                if pressed && ed.drag.is_none() {
                    if let (Some(p), Some(s)) = (origin, ctx.input(|i| i.pointer.press_origin())) {
                        if let Some(h) = hit_handle(&t.place, xf, s) {
                            ed.drag = Some(Drag::Transform { handle: h, grab: p, start: t.place });
                        }
                    }
                }
                if let (Some(Drag::Transform { handle, grab, start }), Some(p)) = (&ed.drag, pointer) {
                    // The chain button keeps the proportion on corners; Shift does it anywhere.
                    let corner = matches!(handle, Handle::Scale(x, y) if *x != 0 && *y != 0);
                    let keep = shift || (corner && ed.settings.transform_keep_ratio);
                    let place = drag_transform(*handle, *start, *grab, p, keep, ctrl || alt);
                    if let Some(t) = &mut ed.transform {
                        t.place = place;
                    }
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
            if pressed && ed.drag.is_none() {
                if let Some(p) = origin {
                    if doc.active_layer().is_some_and(|l| !l.locked) {
                        doc.checkpoint(if ed.target != Target::Pixels { "Pintar máscara" } else if erase { "Apagar" } else { "Pintar" });
                        stroke(doc, ed.target, &brush, settings.primary, erase, &[(p.x, p.y)]);
                        ed.drag = Some(Drag::Paint { last: (p.x, p.y) });
                    }
                }
            }
            if let (Some(Drag::Paint { last }), Some(p)) = (&mut ed.drag, pointer) {
                if (p.x, p.y) != *last {
                    let pts = brush.stroke_points(*last, (p.x, p.y));
                    stroke(doc, ed.target, &brush, settings.primary, erase, &pts);
                    *last = (p.x, p.y);
                }
            }
            if !primary_down && matches!(ed.drag, Some(Drag::Paint { .. })) {
                ed.drag = None;
            }
        }

        Tool::Fill => {
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = pointer {
                    let sel = doc.selection.clone();
                    let target = ed.target;
                    if let Some(l) = doc.active_layer().filter(|l| !l.locked) {
                        let (lx, ly) = ((p.x.floor() as i32) - l.x, (p.y.floor() as i32) - l.y);
                        if lx >= 0 && ly >= 0 && (lx as u32) < l.width() && (ly as u32) < l.height() {
                            doc.checkpoint("Balde de tinta");
                            let l = doc.active_layer_mut().unwrap();
                            let w = layer_weight(&sel, l.x, l.y);
                            if target == Target::Pixels {
                                paint::flood_fill(l.image_mut(), lx as u32, ly as u32, settings.primary, settings.fill_tolerance, &w);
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
        }

        Tool::Eyedropper => {
            if resp.clicked_by(egui::PointerButton::Primary) || (primary_down && resp.dragged()) {
                if let Some(p) = pointer {
                    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
                    if x >= 0 && y >= 0 && x < doc.width as i32 && y < doc.height as i32 {
                        let c = doc.composite().get_pixel(x as u32, y as u32).0;
                        ed.settings.primary = [c[0], c[1], c[2], 255];
                    }
                }
            }
        }

        Tool::Select => {
            let at = |p: Pos2| (p.x.round() as i32, p.y.round() as i32);
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(p) = origin {
                    ed.drag = Some(Drag::Select { start: at(p), current: at(p), mode: sel_mode(ctx) });
                }
            }
            if let (Some(Drag::Select { current, .. }), Some(p)) = (&mut ed.drag, pointer) {
                *current = at(p);
            }
            if !primary_down {
                if let Some(Drag::Select { start, current, mode }) = ed.drag.take() {
                    let r = IRect::from_points(start, current);
                    if let Some(s) = Selection::rect(doc.width, doc.height, r) {
                        apply_selection(doc, (*s.mask).clone(), mode);
                    }
                } else if resp.clicked_by(egui::PointerButton::Primary) && doc.selection.is_some() {
                    doc.checkpoint("Desmarcar");
                    doc.selection = None;
                }
            }
        }

        Tool::Lasso => {
            let screen = resp.interact_pointer_pos();
            let mut close = false;
            if resp.double_clicked() && ed.lasso.len() >= 3 {
                close = true;
            } else if resp.clicked_by(egui::PointerButton::Primary) {
                if let (Some(p), Some(s)) = (pointer, screen) {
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
            } else if resp.dragged_by(egui::PointerButton::Primary) {
                // Dragging draws freehand.
                if let (Some(p), Some(s)) = (pointer, screen) {
                    if ed.lasso.is_empty() {
                        ed.lasso_mode = sel_mode(ctx);
                    }
                    if ed.lasso.last().is_none_or(|l| xf.to_screen(l.x, l.y).distance(s) > 4.0) {
                        ed.lasso.push(p);
                    }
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
                    apply_selection(doc, m, ed.lasso_mode);
                }
            }
        }

        Tool::Hand => {}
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
    let mut changed: Option<IRect> = None;
    for &(x, y) in pts {
        let (cx, cy) = (x - lx as f32, y - ly as f32);
        let r = match l.target_mask_mut(target) {
            Some(m) => brush.stamp_gray(m, cx, cy, if erase { 0 } else { luminance(color) }, &w),
            None => brush.stamp_rgba(l.image_mut(), cx, cy, color, erase, &w),
        };
        changed = Some(changed.map_or(r, |c| c.union(&r)));
    }
    if let Some(c) = changed.filter(|c| !c.is_empty()) {
        l.mark_dirty(c);
    }
}
