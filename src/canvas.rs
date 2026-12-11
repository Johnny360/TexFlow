//! The canvas: draws the document with GPU textures (one per layer) and runs the tools.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2, pos2, vec2};

use crate::app::{CanvasBg, Editor, Tab, Tool, layer_weight};
use crate::doc::{Document, IRect, Layer, Selection};
use crate::ops::{atlas, paint};
use crate::theme;

const TEX_OPTIONS: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Nearest,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::ClampToEdge,
    mipmap_mode: None,
};

const TEX_OPTIONS_SMOOTH: TextureOptions = TextureOptions { magnification: egui::TextureFilter::Linear, ..TEX_OPTIONS };

/// GPU textures of layers, re-uploaded only when a layer changes.
#[derive(Default)]
pub struct Textures {
    layers: HashMap<u64, (u64, TextureHandle)>,
    checker_dark: Option<TextureHandle>,
    checker_light: Option<TextureHandle>,
    smooth: bool,
}

impl Textures {
    /// Switches between crisp and smooth magnification (re-uploads every layer).
    pub fn set_smooth(&mut self, smooth: bool) {
        if smooth != self.smooth {
            self.smooth = smooth;
            self.layers.clear();
        }
    }

    pub fn layer(&mut self, ctx: &egui::Context, l: &mut Layer) -> egui::TextureId {
        let opts = if self.smooth { TEX_OPTIONS_SMOOTH } else { TEX_OPTIONS };
        let size = [l.width() as usize, l.height() as usize];
        let full = |l: &Layer| match &l.mask {
            None => egui::ColorImage::from_rgba_unmultiplied(size, l.image.as_raw()),
            Some(_) => egui::ColorImage::from_rgba_unmultiplied(size, &l.effective_rgba(IRect::new(0, 0, size[0] as i32, size[1] as i32))),
        };
        match self.layers.get_mut(&l.id) {
            Some((rev, tex)) if *rev == l.rev && tex.resolution() == size => {
                if let Some(d) = l.dirty.take() {
                    let d = d.intersect(&IRect::new(0, 0, size[0] as i32, size[1] as i32));
                    if !d.is_empty() {
                        let img = egui::ColorImage::from_rgba_unmultiplied([d.w as usize, d.h as usize], &l.effective_rgba(d));
                        tex.set_partial([d.x as usize, d.y as usize], img, opts);
                    }
                }
                tex.id()
            }
            Some((rev, tex)) => {
                tex.set(full(l), opts);
                *rev = l.rev;
                l.dirty = None;
                tex.id()
            }
            None => {
                let tex = ctx.load_texture(format!("layer-{}", l.id), full(l), opts);
                let id = tex.id();
                self.layers.insert(l.id, (l.rev, tex));
                l.dirty = None;
                id
            }
        }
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
    }
}

pub enum Drag {
    Pan,
    Move { layer: usize, grab: Pos2, start: (i32, i32) },
    Paint { last: (f32, f32) },
    Select { start: (i32, i32), current: (i32, i32) },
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

    let space = ctx.input(|i| i.key_down(egui::Key::Space));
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

    // ---- tools
    if !blocked && !matches!(ed.drag, Some(Drag::Pan)) {
        run_tool(&ctx, &resp, doc, ed, &xf);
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

    let ids: Vec<(egui::TextureId, Rect, f32)> = doc
        .layers
        .iter_mut()
        .filter(|l| l.visible)
        .map(|l| {
            let r = xf.rect(l.rect());
            let op = l.opacity;
            (ed.textures.layer(&ctx, l), r, op)
        })
        .collect();
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    for &(tx, ty) in &tiles {
        let off = vec2(tx as f32 * doc_rect.width(), ty as f32 * doc_rect.height());
        let clip = if tiles.len() > 1 { doc_rect.translate(off).intersect(rect) } else { rect };
        let p = painter.with_clip_rect(clip);
        for &(id, r, op) in &ids {
            p.image(id, r.translate(off), uv, Color32::WHITE.gamma_multiply(op));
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

    // Active layer outline when moving.
    if ed.tool == Tool::Move {
        if let Some(l) = doc.active_layer() {
            painter.rect_stroke(xf.rect(l.rect()), 0.0, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Outside);
        }
    }

    // Selection: marching ants around its bounds.
    let t = ctx.input(|i| i.time);
    let sel_rect = match &ed.drag {
        Some(Drag::Select { start, current }) => Some(IRect::from_points(*start, *current)),
        _ => doc.selection.as_ref().map(|s| s.bounds),
    };
    if let Some(r) = sel_rect {
        dashed_rect(&painter, xf.rect(r), t);
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }

    // Brush cursor.
    if let (Some(p), Tool::Brush | Tool::Eraser) = (hover, ed.tool) {
        let r = ed.settings.brush_size * view.zoom / 2.0;
        painter.circle_stroke(p, r.max(1.0), Stroke::new(2.5, Color32::from_black_alpha(160)));
        painter.circle_stroke(p, r.max(1.0), Stroke::new(1.0, Color32::WHITE));
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    } else if hover.is_some() {
        let icon = match (&ed.drag, ed.tool, space) {
            (Some(Drag::Pan), _, _) => egui::CursorIcon::Grabbing,
            (_, Tool::Hand, _) | (_, _, true) => egui::CursorIcon::Grab,
            (_, Tool::Move, _) => egui::CursorIcon::Move,
            _ => egui::CursorIcon::Crosshair,
        };
        ctx.set_cursor_icon(icon);
    }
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

/// Topmost visible, unlocked layer with a non-transparent pixel under `p`.
fn pick_layer(doc: &Document, p: Pos2) -> Option<usize> {
    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
    doc.layers.iter().enumerate().rev().find_map(|(i, l)| {
        let r = l.rect();
        let inside = l.visible && !l.locked && x >= r.x && y >= r.y && x < r.right() && y < r.bottom();
        (inside && l.image.get_pixel((x - r.x) as u32, (y - r.y) as u32).0[3] > 8).then_some(i)
    })
}

fn run_tool(ctx: &egui::Context, resp: &egui::Response, doc: &mut Document, ed: &mut Editor, xf: &Xf) {
    let pointer = resp.interact_pointer_pos().map(|p| xf.to_doc(p));
    let primary_pressed = resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked_by(egui::PointerButton::Primary);
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let shift = ctx.input(|i| i.modifiers.shift);
    let settings = ed.settings.clone();

    match ed.tool {
        Tool::Move => {
            if primary_pressed && ed.drag.is_none() {
                if let Some(p) = pointer {
                    if let Some(i) = pick_layer(doc, p) {
                        doc.active = i;
                    }
                    if let Some(l) = doc.active_layer().filter(|l| !l.locked) {
                        let start = (l.x, l.y);
                        let layer = doc.active;
                        doc.checkpoint("Mover camada");
                        ed.drag = Some(Drag::Move { layer, grab: p, start });
                    }
                }
            }
            if let (Some(Drag::Move { layer, grab, start }), Some(p)) = (&ed.drag, pointer) {
                let (layer, grab, start) = (*layer, *grab, *start);
                let mut dx = (p.x - grab.x).round() as i32;
                let mut dy = (p.y - grab.y).round() as i32;
                if shift {
                    if dx.abs() > dy.abs() { dy = 0 } else { dx = 0 }
                }
                let cur = doc.layers[layer].rect();
                let mut want = IRect::new(start.0 + dx, start.1 + dy, cur.w, cur.h);
                let others: Vec<IRect> = doc
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(i, l)| *i != layer && l.visible)
                    .map(|(_, l)| l.rect())
                    .collect();
                if settings.snap {
                    let mut targets = others.clone();
                    targets.push(doc.bounds());
                    let (x, y) = atlas::snap(want, &targets, (settings.snap_distance / xf.zoom).ceil() as i32);
                    want.x = x;
                    want.y = y;
                }
                if settings.no_overlap {
                    want = atlas::resolve_overlap(cur, want, &others);
                }
                let l = &mut doc.layers[layer];
                l.x = want.x;
                l.y = want.y;
            }
            if !primary_down && matches!(ed.drag, Some(Drag::Move { .. })) {
                ed.drag = None;
            }
        }

        Tool::Brush | Tool::Eraser => {
            let erase = ed.tool == Tool::Eraser;
            let brush = settings.brush();
            if primary_pressed && ed.drag.is_none() {
                if let Some(p) = pointer {
                    if doc.active_layer().is_some_and(|l| !l.locked) {
                        doc.checkpoint(if erase { "Apagar" } else { "Pintar" });
                        if let Some(l) = doc.active_layer_mut() {
                            l.touch();
                        }
                        stroke(doc, ed.edit_mask, &brush, settings.primary, erase, &[(p.x, p.y)]);
                        ed.drag = Some(Drag::Paint { last: (p.x, p.y) });
                    }
                }
            } else if let (Some(Drag::Paint { last }), Some(p)) = (&mut ed.drag, pointer) {
                let pts = brush.stroke_points(*last, (p.x, p.y));
                if (p.x, p.y) != *last {
                    stroke(doc, ed.edit_mask, &brush, settings.primary, erase, &pts);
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
                    if let Some(l) = doc.active_layer().filter(|l| !l.locked) {
                        let (lx, ly) = ((p.x.floor() as i32) - l.x, (p.y.floor() as i32) - l.y);
                        if lx >= 0 && ly >= 0 && (lx as u32) < l.width() && (ly as u32) < l.height() {
                            doc.checkpoint("Balde de tinta");
                            let l = doc.active_layer_mut().unwrap();
                            let w = layer_weight(&sel, l.x, l.y);
                            paint::flood_fill(l.image_mut(), lx as u32, ly as u32, settings.primary, settings.fill_tolerance, &w);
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
                if let Some(p) = pointer {
                    ed.drag = Some(Drag::Select { start: at(p), current: at(p) });
                }
            }
            if let (Some(Drag::Select { current, .. }), Some(p)) = (&mut ed.drag, pointer) {
                *current = at(p);
            }
            if !primary_down {
                if let Some(Drag::Select { start, current }) = ed.drag.take() {
                    doc.checkpoint("Selecionar");
                    doc.selection = Selection::rect(doc.width, doc.height, IRect::from_points(start, current));
                } else if resp.clicked_by(egui::PointerButton::Primary) && doc.selection.is_some() {
                    doc.checkpoint("Desmarcar");
                    doc.selection = None;
                }
            }
        }

        Tool::Hand => {}
    }
}

/// Paints brush stamps (document coordinates) into the active layer, or its mask.
fn stroke(doc: &mut Document, into_mask: bool, brush: &paint::Brush, color: [u8; 4], erase: bool, pts: &[(f32, f32)]) {
    let sel = doc.selection.clone();
    let Some(l) = doc.active_layer_mut() else { return };
    let (lx, ly) = (l.x, l.y);
    let w = layer_weight(&sel, lx, ly);
    let mut changed: Option<IRect> = None;
    for &(x, y) in pts {
        let (cx, cy) = (x - lx as f32, y - ly as f32);
        let r = if into_mask && l.mask.is_some() {
            let lum = (0.2126 * color[0] as f32 + 0.7152 * color[1] as f32 + 0.0722 * color[2] as f32) as u8;
            let value = if erase { 255 - lum } else { lum };
            brush.stamp_gray(l.mask_mut().unwrap(), cx, cy, value, &w)
        } else {
            brush.stamp_rgba(l.image_mut(), cx, cy, color, erase, &w)
        };
        changed = Some(changed.map_or(r, |c| c.union(&r)));
    }
    if let Some(c) = changed.filter(|c| !c.is_empty()) {
        l.mark_dirty(c);
    }
}
