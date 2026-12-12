//! Dialogs. Adjustments and background removal preview live on the canvas; seamless shows its own
//! tiled preview. Cancelling always puts the original pixels back.

use std::sync::Arc;

use egui::{Align2, Color32, Id, RichText, TextureHandle, TextureOptions, vec2};
use egui_phosphor::regular as icon;
use image::{GrayImage, RgbaImage};

use crate::app::{TexFlowApp, layer_weight};
use crate::doc::{Document, IRect, Layer};
use crate::ops::adjust::Adjustments;
use crate::ops::alpha::ColorToAlpha;
use crate::ops::channels::{self, Channel, PackSource};
use crate::ops::seamless::{self, Axis, SeamlessParams};
use crate::ops::atlas;
use crate::ops::transform;
use crate::{theme, widgets};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Transparent,
    White,
    Black,
    Primary,
}

/// Pixels of the layers as they were when a live-preview dialog opened.
pub struct Originals {
    tab: usize,
    layers: Vec<(Arc<RgbaImage>, Option<Arc<GrayImage>>)>,
}

impl Originals {
    fn capture(app: &mut TexFlowApp, label: &str) -> Option<Self> {
        let tab = app.active;
        let doc = &mut app.tabs.get_mut(tab)?.doc;
        doc.active_layer()?;
        doc.checkpoint(label);
        let layers = doc.layers.iter().map(|l| (l.image.clone(), l.mask.clone())).collect();
        Some(Self { tab, layers })
    }

    fn restore(&self, doc: &mut Document) {
        for (l, (img, mask)) in doc.layers.iter_mut().zip(&self.layers) {
            if !Arc::ptr_eq(&l.image, img) || l.mask.as_ref().map(Arc::as_ptr) != mask.as_ref().map(Arc::as_ptr) {
                l.image = img.clone();
                l.mask = mask.clone();
                l.touch();
            }
        }
    }
}

pub struct AdjustState {
    orig: Originals,
    params: Adjustments,
    all_layers: bool,
    use_selection: bool,
    /// Keep it as an editable adjustment entry on the layer instead of changing the pixels.
    non_destructive: bool,
    applied: Option<(Adjustments, bool, bool)>,
}

pub struct ColorToAlphaState {
    orig: Originals,
    params: ColorToAlpha,
    color_u8: [u8; 3],
    as_mask: bool,
    use_selection: bool,
    applied: Option<(ColorToAlpha, bool, bool)>,
}

pub struct SeamlessState {
    tab: usize,
    layer: usize,
    /// Region of the layer (layer pixels) that is made tileable.
    region: IRect,
    from_selection: bool,
    params: SeamlessParams,
    new_layer: bool,
    result: Option<RgbaImage>,
    tex: Option<TextureHandle>,
    computed: Option<SeamlessParams>,
}

/// Where one channel of a packed texture comes from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackSrc {
    /// A layer of the document (by id).
    Layer(u64),
    /// An image opened from disk (index into `PackState::files`).
    File(usize),
    Constant,
}

pub struct PackRow {
    src: PackSrc,
    channel: Channel,
    invert: bool,
    constant: u8,
    /// What this channel usually holds in the chosen layout ("AO", "Roughness"…).
    hint: &'static str,
}

pub struct PackState {
    rows: [PackRow; 4],
    width: u32,
    height: u32,
    files: Vec<(String, Arc<RgbaImage>)>,
    /// Result as a new tab instead of a new layer.
    new_doc: bool,
    has_doc: bool,
    /// Previews: R, G, B, A and the colour result.
    previews: Vec<TextureHandle>,
    preview_key: u64,
}

/// Common channel layouts: (name, tip, [(hint, words to look for in layer names, invert, default value)]).
type PackLayout = (&'static str, &'static str, [(&'static str, &'static [&'static str], bool, u8); 4]);
fn pack_layouts() -> [PackLayout; 3] {
    [
        (
            "ORM (Unreal, glTF, Godot)",
            "R = Ambient Occlusion · G = Roughness · B = Metallic",
            [("AO", &["ao", "occlusion", "oclus"], false, 255), ("Roughness", &["rough", "rugos"], false, 128), ("Metallic", &["metal"], false, 0), ("", &[], false, 255)],
        ),
        (
            "Mask map (Unity HDRP)",
            tr!("R = Metallic · G = AO · B = Detail mask · A = Smoothness (inverted roughness)", "R = Metallic · G = AO · B = Detail mask · A = Smoothness (roughness invertido)"),
            [("Metallic", &["metal"], false, 0), ("AO", &["ao", "occlusion", "oclus"], false, 255), ("Detail mask", &["detail", "detalhe"], false, 255), ("Smoothness", &["smooth", "rough", "rugos"], true, 128)],
        ),
        (
            "Metallic + Smoothness (Unity URP)",
            tr!("R = Metallic · A = Smoothness (inverted roughness)", "R = Metallic · A = Smoothness (roughness invertido)"),
            [("Metallic", &["metal"], false, 0), ("", &[], false, 0), ("", &[], false, 0), ("Smoothness", &["smooth", "rough", "rugos"], true, 128)],
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtlasMode {
    /// Pack as tightly as possible.
    Compact,
    /// Horizontal strips stacked top to bottom (trim sheet).
    Rows,
    /// Vertical strips side by side.
    Columns,
    /// Same-size cells.
    Grid,
}

impl AtlasMode {
    const ALL: [AtlasMode; 4] = [AtlasMode::Compact, AtlasMode::Rows, AtlasMode::Columns, AtlasMode::Grid];
    fn label(self) -> &'static str {
        match self {
            AtlasMode::Compact => tr!("Compact", "Compacto"),
            AtlasMode::Rows => tr!("Horizontal strips", "Faixas horizontais"),
            AtlasMode::Columns => tr!("Vertical strips", "Faixas verticais"),
            AtlasMode::Grid => tr!("Grid", "Grade"),
        }
    }
    fn hint(self) -> &'static str {
        match self {
            AtlasMode::Compact => tr!("Packs everything into the smallest possible space.", "Encaixa tudo no menor espaço possível."),
            AtlasMode::Rows => tr!("One texture below the other, each spanning the full width (a trim sheet that repeats horizontally in Blender).", "Uma textura embaixo da outra, cada uma ocupando a largura toda (trim sheet que repete na horizontal no Blender)."),
            AtlasMode::Columns => tr!("One texture next to the other, each spanning the full height (repeats vertically).", "Uma textura ao lado da outra, cada uma ocupando a altura toda (repete na vertical)."),
            AtlasMode::Grid => tr!("Same-size cells, in rows and columns.", "Células do mesmo tamanho, em linhas e colunas."),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            AtlasMode::Compact => icon::SQUARES_FOUR,
            AtlasMode::Rows => icon::ROWS,
            AtlasMode::Columns => icon::COLUMNS,
            AtlasMode::Grid => icon::GRID_NINE,
        }
    }
}

/// How a strip or cell is filled when the texture is smaller than its slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    /// Clones side by side until the slot is full.
    Repeat,
    /// Scaled (keeping the proportion) to the slot.
    Stretch,
}

pub struct AtlasState {
    keep_size: bool,
    mode: AtlasMode,
    fill: Fill,
    /// With `Fill::Repeat`: 0 = copies at the original size, N = scaled so N copies fill exactly.
    repeats: u32,
    /// Grid columns, 0 = automatic.
    cols: u32,
    only_selected: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub struct RepeatState {
    axis: Axis,
    fill_canvas: bool,
    nx: u32,
    ny: u32,
    only_selected: bool,
    grow_canvas: bool,
}

/// The Repeat window: its options, and the layers as they were while the preview is shown.
pub struct RepeatDialog {
    st: RepeatState,
    preview: bool,
    tab: usize,
    /// Layers (by id) and canvas size before the preview, and the options it was made with.
    shown: Option<(Vec<Layer>, (u32, u32), RepeatState)>,
}

impl RepeatDialog {
    fn restore(&mut self, doc: &mut Document) {
        if let Some((layers, (w, h), _)) = self.shown.take() {
            for l in layers {
                if let Some(slot) = doc.layers.iter_mut().find(|x| x.id == l.id) {
                    *slot = l;
                    slot.touch();
                }
            }
            doc.width = w;
            doc.height = h;
        }
    }
}

/// Repeats the layers as set in `st` (no undo step: the caller makes it).
fn apply_repeat(doc: &mut Document, st: &RepeatState) {
    let idx = if st.only_selected { doc.selected_indices() } else { vec![doc.active] };
    let (dw, dh) = (doc.width as i32, doc.height as i32);
    for i in idx {
        let l = &mut doc.layers[i];
        if l.locked {
            continue;
        }
        let (w, h) = (l.width(), l.height());
        // (position, size, phase) per axis.
        let ((nx, nw, ox), (ny, nh, oy)) = if st.fill_canvas {
            // Both sides of the layer, left/up included, without moving the original.
            (
                if st.axis.h() { transform::fill_span(l.x, w, dw as u32) } else { (l.x, w, 0) },
                if st.axis.v() { transform::fill_span(l.y, h, dh as u32) } else { (l.y, h, 0) },
            )
        } else {
            ((l.x, if st.axis.h() { w * st.nx } else { w }, 0), (l.y, if st.axis.v() { h * st.ny } else { h }, 0))
        };
        l.map_all(|img| transform::tile_from(img, ox, oy, nw, nh), |m| transform::tile_from(m, ox, oy, nw, nh));
        l.x = nx;
        l.y = ny;
    }
    if !st.fill_canvas && st.grow_canvas {
        grow_canvas(doc);
    }
}

pub enum Dialog {
    NewDoc { name: String, width: u32, height: u32, bg: Background },
    Adjust(Box<AdjustState>),
    ColorToAlpha(Box<ColorToAlphaState>),
    Seamless(Box<SeamlessState>),
    Pack(Box<PackState>),
    Atlas(AtlasState),
    Repeat(Box<RepeatDialog>),
    /// Save the adjustments of the active layer (or only `only`) as a reusable preset.
    SavePreset { name: String, only: Option<u64> },
    ResizeImage { width: u32, height: u32, keep_ratio: bool, nearest: bool },
    CanvasSize { width: u32, height: u32, center: bool },
    ConfirmClose(usize),
    ConfirmQuit,
    /// Painting on a shape or text layer turns it into pixels: confirm first.
    Rasterize { layer: u64, dont_ask: bool },
    /// A newer TexFlow is on GitHub.
    Update(Box<UpdateDialog>),
    /// Autosaved documents of a TexFlow that closed without saving them.
    Recover(Box<crate::recovery::Orphans>),
}

pub struct UpdateDialog {
    pub release: crate::update::Release,
    pub stage: UpdateStage,
}

pub enum UpdateStage {
    /// What is new, Download / Not now.
    Info,
    /// These documents must be saved (or closed) first.
    Unsaved(Vec<String>),
    Downloading(Arc<crate::update::Download>),
    /// Installed: restart now or later.
    Ready,
    /// Message, and whether the page on GitHub is the way out (no permission to write).
    Failed(String),
}

impl Dialog {
    pub fn update(release: crate::update::Release, stage: UpdateStage) -> Self {
        Dialog::Update(Box::new(UpdateDialog { release, stage }))
    }
}

/// Release notes (Markdown) as plain labels: headings bold, list items with a bullet.
fn release_notes(ui: &mut egui::Ui, md: &str) {
    for line in md.lines() {
        let t = line.trim();
        if t.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        let clean = |s: &str| s.replace("**", "").replace('`', "");
        if let Some(h) = t.strip_prefix("### ").or_else(|| t.strip_prefix("## ")).or_else(|| t.strip_prefix("# ")) {
            ui.add_space(4.0);
            ui.label(RichText::new(clean(h)).strong());
        } else if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("•").color(theme::ACCENT));
                ui.label(RichText::new(clean(item)).color(theme::TEXT_DIM));
            });
        } else {
            ui.label(RichText::new(clean(t)).color(theme::TEXT_DIM));
        }
    }
}

enum Recover {
    Open,
    Discard,
    Later,
}

/// A button that only reacts to the mouse (Enter does not press it by accident).
fn wide_button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let b = if primary {
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(theme::ACCENT)
    } else {
        egui::Button::new(text)
    };
    ui.add(b.min_size(vec2(96.0, 30.0))).clicked()
}

impl Dialog {
    pub fn new_document() -> Self {
        Dialog::NewDoc { name: tr!("Untitled", "Sem título").into(), width: 1024, height: 1024, bg: Background::Transparent }
    }
    pub fn atlas(doc: &Document) -> Self {
        Dialog::Atlas(AtlasState { keep_size: true, mode: AtlasMode::Compact, fill: Fill::None, repeats: 0, cols: 0, only_selected: doc.selected_indices().len() > 1 })
    }
    pub fn repeat(doc: &Document, tab: usize) -> Self {
        let st = RepeatState { axis: Axis::Horizontal, fill_canvas: true, nx: 2, ny: 2, only_selected: doc.selected_indices().len() > 1, grow_canvas: true };
        Dialog::Repeat(Box::new(RepeatDialog { st, preview: true, tab, shown: None }))
    }
    pub fn resize_image(doc: &Document) -> Self {
        Dialog::ResizeImage { width: doc.width, height: doc.height, keep_ratio: true, nearest: false }
    }
    pub fn canvas_size(doc: &Document) -> Self {
        Dialog::CanvasSize { width: doc.width, height: doc.height, center: true }
    }
    /// Channel packing, from the layers of `doc` and / or images opened from disk.
    pub fn pack(doc: Option<&Document>) -> Self {
        let row = || PackRow { src: PackSrc::Constant, channel: Channel::Luma, invert: false, constant: 255, hint: "" };
        let mut st = PackState {
            rows: [row(), row(), row(), row()],
            width: doc.map_or(1024, |d| d.width),
            height: doc.map_or(1024, |d| d.height),
            files: Vec::new(),
            new_doc: doc.is_none(),
            has_doc: doc.is_some(),
            previews: Vec::new(),
            preview_key: 0,
        };
        let layers: Vec<(u64, String)> = doc.map(|d| d.layers.iter().map(|l| (l.id, l.name.clone())).collect()).unwrap_or_default();
        apply_layout(&mut st, &pack_layouts()[0], &layers);
        Dialog::Pack(Box::new(st))
    }

    /// Floating windows leave the canvas usable for zoom and pan; the rest are modal.
    pub fn is_modal(&self) -> bool {
        !matches!(self, Dialog::Adjust(_) | Dialog::ColorToAlpha(_) | Dialog::Repeat(_))
    }
}

/// Sets the hints of a channel layout and picks the layers whose names match.
fn apply_layout(st: &mut PackState, layout: &PackLayout, layers: &[(u64, String)]) {
    for (row, (hint, words, invert, value)) in st.rows.iter_mut().zip(layout.2) {
        row.hint = hint;
        row.invert = invert;
        row.constant = value;
        row.channel = Channel::Luma;
        let found = layers.iter().rev().find(|(_, n)| {
            let n = n.to_lowercase();
            words.iter().any(|w| n.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(w)) || (w.len() > 3 && n.contains(w)))
        });
        row.src = match found {
            Some((id, _)) => PackSrc::Layer(*id),
            None => PackSrc::Constant,
        };
    }
}

pub fn open_adjust(app: &mut TexFlowApp) -> Option<Dialog> {
    app.settle();
    let orig = Originals::capture(app, tr!("Image adjustments", "Ajustes de imagem"))?;
    let use_selection = app.tabs[orig.tab].doc.selection.is_some();
    Some(Dialog::Adjust(Box::new(AdjustState { orig, params: Adjustments::default(), all_layers: false, use_selection, non_destructive: true, applied: None })))
}

pub fn open_color_to_alpha(app: &mut TexFlowApp) -> Option<Dialog> {
    app.settle();
    let orig = Originals::capture(app, tr!("Remove background", "Remover fundo"))?;
    let doc = &app.tabs[orig.tab].doc;
    let use_selection = doc.selection.is_some();
    let color_u8 = doc.active_layer().map(detect_background).unwrap_or([0, 0, 0]);
    let params = ColorToAlpha { color: color_u8.map(|c| c as f32 / 255.0), ..Default::default() };
    Some(Dialog::ColorToAlpha(Box::new(ColorToAlphaState { orig, params, color_u8, as_mask: false, use_selection, applied: None })))
}

pub fn open_seamless(app: &mut TexFlowApp) -> Option<Dialog> {
    app.settle();
    let tab = app.active;
    let doc = &app.tabs.get(tab)?.doc;
    let l = doc.active_layer()?;
    let full = IRect::new(0, 0, l.width() as i32, l.height() as i32);
    let sel = doc.selection.as_ref().map(|s| IRect { x: s.bounds.x - l.x, y: s.bounds.y - l.y, ..s.bounds }.intersect(&full));
    let from_selection = sel.is_some_and(|r| !r.is_empty() && r != full);
    Some(Dialog::Seamless(Box::new(SeamlessState {
        tab,
        layer: doc.active,
        region: if from_selection { sel.unwrap() } else { full },
        from_selection,
        params: SeamlessParams::default(),
        new_layer: false,
        result: None,
        tex: None,
        computed: None,
    })))
}

/// Most common corner color: a good guess for the background of an icon.
fn detect_background(l: &Layer) -> [u8; 3] {
    let (w, h) = (l.width() - 1, l.height() - 1);
    let corners = [(0, 0), (w, 0), (0, h), (w, h)].map(|(x, y)| {
        let p = l.image.get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    });
    *corners.iter().max_by_key(|c| corners.iter().filter(|o| o == c).count()).unwrap()
}

/// A window that can be dragged anywhere and does not block zooming or panning the canvas.
/// Returns true when it was closed with its X.
fn side_window(ctx: &egui::Context, id: &str, title: &str, ic: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut open = true;
    let frame = egui::Frame::window(&ctx.global_style()).fill(theme::PANEL).inner_margin(16).corner_radius(14);
    egui::Window::new(RichText::new(format!("{ic}  {title}")).strong())
        .id(Id::unique("side-window").with(id))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(frame)
        .default_pos(ctx.content_rect().right_top() + vec2(-700.0, 110.0))
        .show(ctx, |ui| {
            ui.set_width(360.0);
            add(ui);
        });
    !open
}

fn center_modal(ctx: &egui::Context, id: &str, title: &str, ic: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let id = Id::unique(id);
    let frame = egui::Frame::popup(&ctx.global_style()).fill(theme::PANEL).inner_margin(18).corner_radius(14);
    let r = egui::Modal::new(id).backdrop_color(Color32::from_black_alpha(120)).frame(frame).show(ctx, |ui| {
        title_row(ui, ic, title);
        add(ui);
    });
    r.should_close()
}

fn title_row(ui: &mut egui::Ui, ic: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(ic).size(18.0).color(theme::ACCENT));
        ui.label(RichText::new(title).heading().strong());
    });
    ui.add_space(8.0);
}

#[derive(PartialEq)]
enum Outcome {
    Open,
    Ok,
    Cancel,
}

fn buttons(ui: &mut egui::Ui, ok: &str) -> Outcome {
    ui.add_space(12.0);
    let mut out = Outcome::Open;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let primary = egui::Button::new(RichText::new(ok).color(Color32::WHITE).strong()).fill(theme::ACCENT).min_size(vec2(96.0, 30.0));
        if ui.add(primary).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            out = Outcome::Ok;
        }
        if ui.add(egui::Button::new(tr!("Cancel", "Cancelar")).min_size(vec2(86.0, 30.0))).clicked() {
            out = Outcome::Cancel;
        }
    });
    out
}

/// One slider row: label of fixed width, the bar filling the row, a fixed-width number and a reset
/// button slot that is always reserved, so nothing moves or grows while the value changes.
pub fn slider_row(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, reset: f32, suffix: &str) -> bool {
    let mut changed = false;
    let h = ui.spacing().interact_size.y;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(92.0, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(92.0);
            ui.add(egui::Label::new(label).truncate());
        });
        let w = (ui.available_width() - 18.0 - ui.spacing().item_spacing.x).max(60.0);
        ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            changed |= widgets::slider_fill(ui, v, range, suffix).changed();
        });
        let (r, resp) = ui.allocate_exact_size(vec2(18.0, h), egui::Sense::click());
        if *v != reset {
            let col = if resp.hovered() { theme::TEXT } else { theme::TEXT_DIM };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::ARROW_COUNTER_CLOCKWISE, egui::FontId::proportional(12.0), col);
            if resp.on_hover_text(tr!("Reset", "Restaurar")).clicked() {
                *v = reset;
                changed = true;
            }
        }
    });
    changed
}

/// The adjustment sliders, shared by the dialog and the adjustment entries of the layers panel.
pub fn adjustment_sliders(ui: &mut egui::Ui, _id: impl std::hash::Hash + std::fmt::Debug, p: &mut Adjustments) -> bool {
    let mut c = false;
    ui.spacing_mut().item_spacing.y = 4.0;
    c |= slider_row(ui, tr!("Brightness", "Brilho"), &mut p.brightness, -1.0..=1.0, 0.0, "");
    c |= slider_row(ui, tr!("Contrast", "Contraste"), &mut p.contrast, -1.0..=1.0, 0.0, "");
    c |= slider_row(ui, tr!("Exposure", "Exposição"), &mut p.exposure, -4.0..=4.0, 0.0, "");
    c |= slider_row(ui, tr!("Hue", "Matiz"), &mut p.hue, -180.0..=180.0, 0.0, "°");
    c |= slider_row(ui, tr!("Saturation", "Saturação"), &mut p.saturation, -1.0..=1.0, 0.0, "");
    c |= slider_row(ui, tr!("Gamma", "Gama"), &mut p.gamma, 0.1..=4.0, 1.0, "");
    c |= slider_row(ui, tr!("Levels: black", "Níveis: preto"), &mut p.levels_in.0, 0.0..=1.0, 0.0, "");
    c |= slider_row(ui, tr!("Levels: white", "Níveis: branco"), &mut p.levels_in.1, 0.0..=1.0, 1.0, "");
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(92.0, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(92.0);
            ui.label(tr!("Invert", "Inverter"));
        });
        c |= ui.checkbox(&mut p.invert, "").changed();
    });
    c
}

pub fn show(app: &mut TexFlowApp, ctx: &egui::Context) {
    let Some(mut dialog) = app.dialog.take() else { return };
    // Operations work on the layer as it looks: a pending transform is applied first.
    if dialog.is_modal() {
        app.settle();
    }
    let keep = match &mut dialog {
        Dialog::NewDoc { name, width, height, bg } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "new-doc", tr!("New document", "Novo documento"), icon::FILE_PLUS, |ui| {
                egui::Grid::new("nd").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                    ui.label(tr!("Name", "Nome"));
                    ui.text_edit_singleline(name);
                    ui.end_row();
                    ui.label(tr!("Size", "Tamanho"));
                    ui.horizontal(|ui| {
                        widgets::num(ui, egui::DragValue::new(width).range(1..=16384).suffix(" px"), "16384 px");
                        ui.label("×");
                        widgets::num(ui, egui::DragValue::new(height).range(1..=16384).suffix(" px"), "16384 px");
                    });
                    ui.end_row();
                    ui.label(tr!("Presets", "Predefinições"));
                    ui.horizontal_wrapped(|ui| {
                        for s in [256, 512, 1024, 2048, 4096] {
                            if ui.selectable_label(*width == s && *height == s, format!("{s}")).clicked() {
                                *width = s;
                                *height = s;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(tr!("Background", "Fundo"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(bg, Background::Transparent, tr!("Transparent", "Transparente"));
                        ui.selectable_value(bg, Background::White, tr!("White", "Branco"));
                        ui.selectable_value(bg, Background::Black, tr!("Black", "Preto"));
                        ui.selectable_value(bg, Background::Primary, tr!("Primary color", "Cor primária"));
                    });
                    ui.end_row();
                });
                out = buttons(ui, tr!("Create", "Criar"));
            });
            if out == Outcome::Ok {
                let color = match bg {
                    Background::Transparent => [0, 0, 0, 0],
                    Background::White => [255, 255, 255, 255],
                    Background::Black => [0, 0, 0, 255],
                    Background::Primary => app.ed.settings.primary,
                };
                let doc = Document::with_layer(name.clone(), Layer::filled(tr!("Background", "Fundo"), *width, *height, color));
                app.add_tab(doc);
            }
            out == Outcome::Open && !closed
        }

        Dialog::Adjust(s) => {
            let mut out = Outcome::Open;
            let has_sel = app.tabs.get(s.orig.tab).is_some_and(|t| t.doc.selection.is_some());
            let closed = side_window(ctx, "adjust", tr!("Image adjustments", "Ajustes de imagem"), icon::SLIDERS_HORIZONTAL, |ui| {
                adjustment_sliders(ui, "dialog", &mut s.params);

                ui.add_space(10.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        theme::section(ui, tr!("Apply to", "Aplicar em"));
                        ui.add_space(2.0);
                        // Two halves of one segmented control.
                        ui.columns(2, |c| {
                            let w = c[0].available_width();
                            c[0].add_sized([w, 28.0], egui::Button::selectable(!s.all_layers, tr!("Active layer", "Camada ativa"))).clicked().then(|| s.all_layers = false);
                            c[1].add_sized([w, 28.0], egui::Button::selectable(s.all_layers, tr!("All layers", "Todas as camadas"))).clicked().then(|| s.all_layers = true);
                        });
                        ui.add_space(2.0);
                        ui.add_enabled(has_sel, egui::Checkbox::new(&mut s.use_selection, tr!("Only inside the selection", "Somente dentro da seleção")))
                            .on_disabled_hover_text(tr!("Make a selection (M) to adjust only part of the image", "Crie uma seleção (M) para ajustar só uma parte"));
                        ui.checkbox(&mut s.non_destructive, tr!("As an editable adjustment (non-destructive)", "Como ajuste editável (não destrutivo)"))
                            .on_hover_text(tr!("Stays in the layer list with its own mask: you can change the values, paint where it applies or remove it later", "Fica na lista de camadas com a sua própria máscara: dá para mudar os valores, pintar onde ele age ou removê-lo depois"));
                    });
                });
                out = buttons(ui, tr!("Apply", "Aplicar"));
            });
            let doc = &mut app.tabs[s.orig.tab].doc;
            let state = (s.params, s.all_layers, s.use_selection && has_sel);
            if s.applied != Some(state) {
                s.orig.restore(doc);
                let sel = if state.2 { doc.selection.clone() } else { None };
                let active = doc.active;
                for (i, l) in doc.layers.iter_mut().enumerate() {
                    if (state.1 || i == active) && !s.params.is_identity() {
                        let mut img = (*s.orig.layers[i].0).clone();
                        s.params.apply(&mut img, &layer_weight(&sel, l.x, l.y));
                        l.image = Arc::new(img);
                        l.touch();
                    }
                }
                s.applied = Some(state);
            }
            if out == Outcome::Ok && s.non_destructive && !s.params.is_identity() {
                // Pixels back to the originals; the same look comes from adjustment entries.
                let doc = &mut app.tabs[s.orig.tab].doc;
                s.orig.restore(doc);
                let sel = if state.2 { doc.selection.clone() } else { None };
                let active = doc.active;
                let mut created = None;
                for (i, l) in doc.layers.iter_mut().enumerate() {
                    if state.1 || i == active {
                        let mask = sel.as_ref().map(|_| {
                            let w = layer_weight(&sel, l.x, l.y);
                            GrayImage::from_fn(l.width(), l.height(), |x, y| image::Luma([(w(x, y) * 255.0).round() as u8]))
                        });
                        let mut a = crate::doc::Adjustment::new(tr!("Adjustment {}", "Ajuste {}", l.adjustments.len() + 1), mask);
                        a.params = s.params;
                        if i == active {
                            created = Some(a.id);
                        }
                        l.adjustments.push(a);
                        l.touch();
                    }
                }
                app.ed.adj_open = created;
                if let Some(id) = created {
                    app.ed.target = crate::doc::Target::AdjustmentMask(id);
                }
                return;
            }
            finish_live(app, s.orig.tab, &s.orig, out, closed)
        }

        Dialog::ColorToAlpha(s) => {
            let mut out = Outcome::Open;
            let has_sel = app.tabs.get(s.orig.tab).is_some_and(|t| t.doc.selection.is_some());
            let closed = side_window(ctx, "c2a", tr!("Remove background by color", "Remover fundo por cor"), icon::MAGIC_WAND, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Icons and logos", "Ícones e logos")).small().color(theme::TEXT_DIM));
                    widgets::help(ui, tr!("A white icon on a black background becomes white with transparency, without destroying the edges.\n\nTransparency / Opacity: how much disappears and how much stays solid.\nSmooth + Hardness: a smooth but firm edge.\nCreate mask: does not change the pixels (can be adjusted later).", "Um ícone branco em fundo preto vira branco com transparência, sem destruir as bordas.\n\nTransparência / Opacidade: o quanto some e o quanto fica sólido.\nSuavizar + Rigidez: borda lisa, mas firme.\nCriar máscara: não altera os pixels (dá para ajustar depois)."));
                });
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(92.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(92.0);
                        ui.label(tr!("Background color", "Cor do fundo"));
                    });
                    let mut c = [s.color_u8[0], s.color_u8[1], s.color_u8[2], 255];
                    if widgets::color_button(ui, &mut c, vec2(40.0, 22.0), tr!("Color that becomes transparent", "Cor que vira transparente")) {
                        s.color_u8 = [c[0], c[1], c[2]];
                    }
                    for (c, name) in [([0, 0, 0], tr!("Black", "Preto")), ([255, 255, 255], tr!("White", "Branco"))] {
                        if ui.small_button(name).clicked() {
                            s.color_u8 = c;
                        }
                    }
                });
                let p = &mut s.params;
                slider_row(ui, tr!("Transparency", "Transparência"), &mut p.transparency_threshold, 0.0..=1.0, ColorToAlpha::default().transparency_threshold, "");
                slider_row(ui, tr!("Opacity", "Opacidade"), &mut p.opacity_threshold, 0.0..=1.0, ColorToAlpha::default().opacity_threshold, "");
                slider_row(ui, tr!("Smooth", "Suavizar"), &mut p.smooth, 0.0..=4.0, ColorToAlpha::default().smooth, " px");
                slider_row(ui, tr!("Hardness", "Rigidez"), &mut p.hardness, 0.0..=1.0, ColorToAlpha::default().hardness, "");
                ui.checkbox(&mut p.unmix, tr!("Clean edges (removes the background color from them)", "Limpar bordas (remove a cor do fundo delas)"));
                ui.add_space(8.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section(ui, tr!("Mode", "Modo"));
                    ui.radio_value(&mut s.as_mask, false, tr!("Change the pixels", "Alterar os pixels"));
                    ui.radio_value(&mut s.as_mask, true, tr!("Create mask (non-destructive — can be adjusted later)", "Criar máscara (não destrutivo — dá para ajustar depois)"));
                    ui.add_enabled(has_sel && !s.as_mask, egui::Checkbox::new(&mut s.use_selection, tr!("Only inside the selection", "Somente dentro da seleção")));
                });
                out = buttons(ui, tr!("Apply", "Aplicar"));
            });
            s.params.color = s.color_u8.map(|c| c as f32 / 255.0);
            let doc = &mut app.tabs[s.orig.tab].doc;
            let state = (s.params, s.as_mask, s.use_selection && has_sel);
            if s.applied != Some(state) {
                s.orig.restore(doc);
                let sel = if state.2 { doc.selection.clone() } else { None };
                let active = doc.active;
                let l = &mut doc.layers[active];
                let orig = &s.orig.layers[active].0;
                if s.as_mask {
                    l.mask = Some(Arc::new(s.params.to_mask(orig)));
                } else {
                    let mut img = (**orig).clone();
                    s.params.apply(&mut img, &layer_weight(&sel, l.x, l.y));
                    l.image = Arc::new(img);
                }
                l.touch();
                s.applied = Some(state);
            }
            finish_live(app, s.orig.tab, &s.orig, out, closed)
        }

        Dialog::Seamless(s) => seamless_dialog(app, ctx, s),

        Dialog::Pack(s) => pack_dialog(app, ctx, s),

        Dialog::SavePreset { name, only } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "save-preset", tr!("Save adjustment preset", "Salvar preset de ajuste"), icon::BOOKMARK_SIMPLE, |ui| {
                ui.label(RichText::new(tr!("Stored in TexFlow: use it on any other texture from Image → Adjustment presets.", "Fica guardado no TexFlow: use em qualquer outra textura pelo menu Imagem → Presets de ajuste.")).small().color(theme::TEXT_DIM));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(tr!("Name", "Nome"));
                    ui.add(egui::TextEdit::singleline(name).desired_width(240.0)).request_focus();
                });
                out = buttons(ui, tr!("Save", "Salvar"));
            });
            if out == Outcome::Ok {
                let items: Vec<(String, Adjustments)> = app
                    .tab()
                    .and_then(|t| t.doc.active_layer())
                    .map(|l| l.adjustments.iter().filter(|a| only.is_none_or(|id| id == a.id)).map(|a| (a.name.clone(), a.params)).collect())
                    .unwrap_or_default();
                if items.is_empty() {
                    app.error(tr!("The active layer has no adjustments to save", "A camada ativa não tem ajustes para salvar"));
                } else {
                    let name = if name.trim().is_empty() { "Preset".to_owned() } else { name.trim().to_owned() };
                    app.ed.settings.presets.retain(|p| p.name != name);
                    app.ed.settings.presets.push(crate::app::AdjPreset { name: name.clone(), items });
                    app.toast(tr!("Preset \"{name}\" saved", "Preset \"{name}\" salvo";));
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::Atlas(st) => {
            let mut out = Outcome::Open;
            let n_sel = app.tab().map_or(0, |t| t.doc.selected_indices().len());
            let closed = center_modal(ctx, "atlas", tr!("Arrange as atlas", "Organizar como atlas"), icon::SQUARES_FOUR, |ui| {
                ui.horizontal(|ui| {
                    for m in AtlasMode::ALL {
                        ui.selectable_value(&mut st.mode, m, format!("{} {}", m.icon(), m.label())).on_hover_text(m.hint());
                    }
                    widgets::help(ui, tr!("Compact: packs everything into the smallest space.\nHorizontal strips: one below the other, spanning the width (a trim sheet that repeats horizontally in Blender).\nVertical strips: side by side, spanning the height.\nGrid: same-size cells.\n\nFill → Repeat: clones the texture until the strip is full. With N repeats it is scaled down to fit exactly (stays seamless).", "Compacto: encaixa tudo no menor espaço.\nFaixas horizontais: uma embaixo da outra, ocupando a largura (trim sheet que repete na horizontal no Blender).\nFaixas verticais: lado a lado, ocupando a altura.\nGrade: células do mesmo tamanho.\n\nPreencher → Repetir: clona a textura até encher a faixa. Com N repetições ela é reduzida para caber exata (continua seamless)."));
                });
                ui.add_space(8.0);
                let set = &mut app.ed.settings;
                egui::Grid::new("atlas").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    ui.label(tr!("Layers", "Camadas"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut st.only_selected, false, tr!("All visible", "Todas visíveis"));
                        ui.add_enabled_ui(n_sel > 1, |ui| {
                            ui.selectable_value(&mut st.only_selected, true, tr!("Selected only ({n_sel})", "Só as selecionadas ({n_sel})";));
                        })
                        .response
                        .on_disabled_hover_text(tr!("Shift+click layers (or drag a rectangle with the Move tool) to select several", "Shift+clique nas camadas (ou arraste um retângulo com a ferramenta Mover) para selecionar várias"));
                    });
                    ui.end_row();
                    if st.mode == AtlasMode::Grid {
                        ui.label(tr!("Columns", "Colunas"));
                        ui.horizontal(|ui| {
                            widgets::num(ui, egui::DragValue::new(&mut st.cols).range(0..=64), "64");
                            ui.label(RichText::new(if st.cols == 0 { tr!("automatic", "automático") } else { "" }).small().color(theme::TEXT_DIM));
                        });
                        ui.end_row();
                    }
                    if st.mode != AtlasMode::Compact {
                        ui.label(tr!("Fill", "Preencher"));
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut st.fill, Fill::None, tr!("None", "Não"));
                            ui.selectable_value(&mut st.fill, Fill::Repeat, tr!("Repeat (clones)", "Repetir (clones)"));
                            ui.selectable_value(&mut st.fill, Fill::Stretch, tr!("Stretch", "Esticar"));
                        });
                        ui.end_row();
                        if st.fill == Fill::Repeat {
                            ui.label(tr!("Repeats", "Repetições"));
                            ui.horizontal(|ui| {
                                widgets::num(ui, egui::DragValue::new(&mut st.repeats).range(0..=64), "64");
                                ui.label(
                                    RichText::new(if st.repeats == 0 { tr!("at original size (the last one is cut)", "no tamanho original (corta a última)") } else { tr!("scales the texture down to fit exactly", "reduz a textura para caber exata") })
                                        .small()
                                        .color(theme::TEXT_DIM),
                                );
                            });
                            ui.end_row();
                        }
                    }
                    ui.label(tr!("Padding", "Espaçamento"));
                    widgets::num(ui, egui::DragValue::new(&mut set.atlas_padding).range(0..=256).suffix(" px"), "256 px");
                    ui.end_row();
                    ui.label(tr!("Size", "Tamanho"));
                    ui.checkbox(&mut st.keep_size, tr!("keep the current canvas size if it fits", "manter o tamanho atual da tela se couber"));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut set.atlas_power_of_two, tr!("power of 2 when enlarging (512, 1024, 2048…)", "potência de 2 ao aumentar (512, 1024, 2048…)"));
                    ui.end_row();
                });
                out = buttons(ui, tr!("Arrange", "Organizar"));
            });
            if out == Outcome::Ok {
                let (pad, pot) = (app.ed.settings.atlas_padding, app.ed.settings.atlas_power_of_two);
                if let Some(doc) = app.doc_mut() {
                    arrange_atlas(doc, st, pad, pot);
                }
                if let Some(t) = app.tab_mut() {
                    t.view.needs_fit = true;
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::Repeat(rd) => {
            let mut out = Outcome::Open;
            let tab = rd.tab;
            if app.tabs.get(tab).is_none() {
                return;
            }
            let n_sel = app.tabs[tab].doc.selected_indices().len();
            // A side window that can be moved away from the image; the preview shows the result.
            let closed = side_window(ctx, "repeat", tr!("Repeat / clone", "Repetir / clonar"), icon::REPEAT, |ui| {
                let st = &mut rd.st;
                egui::Grid::new("repeat").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    ui.label(tr!("Direction", "Direção"));
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut st.axis, Axis::Horizontal, tr!("{} Side by side", "{} Ao lado", icon::ARROWS_HORIZONTAL));
                        ui.selectable_value(&mut st.axis, Axis::Vertical, tr!("{} Below", "{} Embaixo", icon::ARROWS_VERTICAL));
                        ui.selectable_value(&mut st.axis, Axis::Both, tr!("{} Both (tile)", "{} Os dois (tile)", icon::GRID_FOUR));
                    });
                    ui.end_row();
                    // Label at the top of its row, next to the first option.
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(tr!("Amount", "Quantidade")).extend());
                    });
                    ui.vertical(|ui| {
                        ui.radio_value(&mut st.fill_canvas, true, tr!("Until the canvas is filled", "Até preencher a tela"));
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut st.fill_canvas, false, tr!("Copies:", "Cópias:"));
                            ui.add_enabled_ui(!st.fill_canvas, |ui| {
                                if st.axis.h() {
                                    widgets::num(ui, egui::DragValue::new(&mut st.nx).range(1..=64).prefix("↔ "), "↔ 64");
                                }
                                if st.axis.v() {
                                    widgets::num(ui, egui::DragValue::new(&mut st.ny).range(1..=64).prefix("↕ "), "↕ 64");
                                }
                            });
                        });
                        ui.add_enabled_ui(!st.fill_canvas, |ui| {
                            ui.checkbox(&mut st.grow_canvas, tr!("Enlarge canvas to fit", "Aumentar a tela para caber"));
                        });
                    });
                    ui.end_row();
                    if n_sel > 1 {
                        ui.label(tr!("Layers", "Camadas"));
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut st.only_selected, false, tr!("Active only", "Só a ativa"));
                            ui.selectable_value(&mut st.only_selected, true, tr!("Selected ({n_sel})", "As selecionadas ({n_sel})";));
                        });
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.checkbox(&mut rd.preview, tr!("{} Preview on the canvas", "{} Prévia na tela", icon::EYE));
                out = buttons(ui, tr!("Repeat", "Repetir"));
            });
            let doc = &mut app.tabs[tab].doc;
            let want = (rd.preview && out == Outcome::Open && !closed).then_some(rd.st);
            if rd.shown.as_ref().map(|s| s.2) != want {
                rd.restore(doc);
                if let Some(st) = want {
                    let ids: Vec<u64> = doc.layers.iter().map(|l| l.id).collect();
                    let before = doc.layers.clone();
                    let size = (doc.width, doc.height);
                    apply_repeat(doc, &st);
                    // Keep only the layers the preview changed.
                    let changed = before.into_iter().zip(&ids).filter(|(l, _)| doc.layers.iter().any(|x| x.id == l.id && (x.rev != l.rev || x.x != l.x || x.y != l.y))).map(|(l, _)| l).collect();
                    rd.shown = Some((changed, size, st));
                }
            }
            if out == Outcome::Ok {
                rd.restore(doc);
                doc.checkpoint(tr!("Repeat", "Repetir"));
                apply_repeat(doc, &rd.st);
            }
            out == Outcome::Open && !closed
        }

        Dialog::ResizeImage { width, height, keep_ratio, nearest } => {
            let mut out = Outcome::Open;
            let (ow, oh) = app.tab().map_or((1, 1), |t| (t.doc.width, t.doc.height));
            let closed = center_modal(ctx, "resize-image", tr!("Image size", "Redimensionar imagem"), icon::CORNERS_OUT, |ui| {

                ui.horizontal(|ui| {
                    let rw = widgets::num(ui, egui::DragValue::new(width).range(1..=16384).suffix(" px"), "16384 px");
                    ui.label("×");
                    let rh = widgets::num(ui, egui::DragValue::new(height).range(1..=16384).suffix(" px"), "16384 px");
                    if *keep_ratio && rw.changed() {
                        *height = ((*width as f32 * oh as f32 / ow as f32).round() as u32).max(1);
                    }
                    if *keep_ratio && rh.changed() {
                        *width = ((*height as f32 * ow as f32 / oh as f32).round() as u32).max(1);
                    }
                });
                ui.horizontal(|ui| {
                    for pct in [25u32, 50, 200] {
                        if ui.small_button(format!("{pct}%")).clicked() {
                            *width = (ow * pct / 100).max(1);
                            *height = (oh * pct / 100).max(1);
                        }
                    }
                    for s in [512u32, 1024, 2048] {
                        if ui.small_button(format!("{s}")).clicked() {
                            *width = s;
                            *height = if *keep_ratio { ((s as f32 * oh as f32 / ow as f32).round() as u32).max(1) } else { s };
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(keep_ratio, tr!("Keep aspect ratio", "Manter proporção"));
                    widgets::help(ui, tr!("Scales the whole document (all layers, masks and positions).\nFor a single layer, use the Transform tool (T).", "Muda a escala do documento inteiro (todas as camadas, máscaras e posições).\nPara uma camada só, use a ferramenta Transformar (T)."));
                });
                ui.checkbox(nearest, tr!("Pixel art (no smoothing)", "Pixel art (sem suavizar)"));
                out = buttons(ui, tr!("Resize", "Redimensionar"));
            });
            if out == Outcome::Ok {
                let (w, h, nearest) = (*width, *height, *nearest);
                if let Some(doc) = app.doc_mut() {
                    resize_document(doc, w, h, nearest);
                }
                if let Some(t) = app.tab_mut() {
                    t.view.needs_fit = true;
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::CanvasSize { width, height, center } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "canvas-size", tr!("Canvas size", "Tamanho da tela"), icon::CROP, |ui| {
                ui.horizontal(|ui| {
                    widgets::num(ui, egui::DragValue::new(width).range(1..=16384).suffix(" px"), "16384 px");
                    ui.label("×");
                    widgets::num(ui, egui::DragValue::new(height).range(1..=16384).suffix(" px"), "16384 px");
                });
                ui.checkbox(center, tr!("Center content", "Centralizar conteúdo"));
                out = buttons(ui, tr!("Apply", "Aplicar"));
            });
            if out == Outcome::Ok {
                if let Some(doc) = app.doc_mut() {
                    doc.checkpoint(tr!("Canvas size", "Tamanho da tela"));
                    if *center {
                        let dx = (*width as i32 - doc.width as i32) / 2;
                        let dy = (*height as i32 - doc.height as i32) / 2;
                        for l in &mut doc.layers {
                            l.x += dx;
                            l.y += dy;
                        }
                    }
                    doc.width = *width;
                    doc.height = *height;
                    doc.selection = None;
                }
                if let Some(t) = app.tab_mut() {
                    t.view.needs_fit = true;
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::ConfirmClose(i) => {
            let i = *i;
            let name = app.tabs.get(i).map(|t| t.doc.name.clone()).unwrap_or_default();
            let mut choice = None;
            let closed = center_modal(ctx, "confirm-close", tr!("Save changes?", "Salvar alterações?"), icon::FLOPPY_DISK, |ui| {
                ui.label(tr!("\"{name}\" has unsaved changes.", "\"{name}\" tem alterações que não foram salvas.";));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(tr!("Save", "Salvar")).color(Color32::WHITE)).fill(theme::ACCENT)).clicked() {
                        choice = Some(0);
                    }
                    if ui.button(RichText::new(tr!("Don't save", "Não salvar")).color(theme::DANGER)).clicked() {
                        choice = Some(1);
                    }
                    if ui.button(tr!("Cancel", "Cancelar")).clicked() {
                        choice = Some(2);
                    }
                });
            });
            match choice {
                Some(0) => {
                    app.active = i;
                    if app.save(false) {
                        app.close_tab(i, true);
                    }
                    false
                }
                Some(1) => {
                    app.close_tab(i, true);
                    false
                }
                Some(_) => false,
                None => !closed,
            }
        }

        Dialog::Rasterize { layer, dont_ask } => {
            let mut out = Outcome::Open;
            let what = app.tab().and_then(|t| t.doc.layers.iter().find(|l| l.id == *layer)).map(|l| (l.name.clone(), l.text.is_some()));
            let Some((name, is_text)) = what else { return };
            let title = if is_text { tr!("Turn the text into pixels?", "Transformar o texto em pixels?") } else { tr!("Turn the shape into pixels?", "Transformar a forma em pixels?") };
            let closed = center_modal(ctx, "rasterize", title, icon::WARNING, |ui| {
                ui.set_max_width(380.0);
                if is_text {
                    ui.label(tr!("\"{name}\" is a text layer. Painting on it turns it into an ordinary image: you can no longer change its words, font or size.", "\"{name}\" é uma camada de texto. Pintar nela a transforma numa imagem comum: não dá mais para mudar as palavras, a fonte ou o tamanho.";));
                } else {
                    ui.label(tr!("\"{name}\" is a shape layer. Painting on it turns it into an ordinary image: you can no longer change its colors, gradient, stroke or corners, and resizing will no longer redraw it sharp.", "\"{name}\" é uma camada de forma. Pintar nela a transforma numa imagem comum: não dá mais para mudar as cores, o degradê, a borda ou os cantos, e redimensionar não vai mais redesenhá-la nítida.";));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(tr!("Tip: to keep it editable, paint on a new layer above it.", "Dica: para mantê-la editável, pinte numa camada nova por cima.")).small().color(theme::TEXT_DIM));
                ui.add_space(8.0);
                ui.checkbox(dont_ask, tr!("Don't show this again", "Não mostrar novamente"));
                out = buttons(ui, tr!("Turn into pixels", "Transformar em pixels"));
            });
            if out == Outcome::Ok {
                if *dont_ask {
                    app.ed.settings.warn_rasterize = false;
                }
                if let Some(doc) = app.doc_mut()
                    && let Some(i) = doc.layers.iter().position(|l| l.id == *layer)
                {
                    doc.checkpoint(tr!("Turn into pixels", "Transformar em pixels"));
                    let l = &mut doc.layers[i];
                    l.image_mut();
                    l.touch();
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::Update(d) => update_dialog(app, ctx, d),

        Dialog::Recover(o) => {
            let mut choice = None;
            let n = o.items.len();
            let closed = center_modal(ctx, "recover", tr!("Recover unsaved work?", "Recuperar o trabalho não salvo?"), icon::CLOCK_COUNTER_CLOCKWISE, |ui| {
                ui.set_max_width(440.0);
                ui.label(tr!(
                    "TexFlow closed before these documents were saved. Their last autosaved copies can be opened again:",
                    "O TexFlow fechou antes de estes documentos serem salvos. As últimas cópias salvas automaticamente podem ser abertas de novo:"
                ));
                ui.add_space(6.0);
                for it in &o.items {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::FILE).color(theme::ACCENT));
                        ui.label(&it.meta.name);
                        ui.label(RichText::new(crate::recovery::ago(it.meta.time)).small().color(theme::TEXT_DIM));
                    });
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(tr!("{} Discard", "{} Descartar", icon::TRASH)).color(theme::DANGER)).min_size(vec2(96.0, 30.0)))
                        .on_hover_text(tr!("Deletes the copies for good", "Apaga as cópias de vez"))
                        .clicked()
                    {
                        choice = Some(Recover::Discard);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if n == 1 { tr!("Recover", "Recuperar").to_owned() } else { tr!("Recover {}", "Recuperar {}", n) };
                        if wide_button(ui, &label, true) {
                            choice = Some(Recover::Open);
                        }
                        if wide_button(ui, tr!("Later", "Depois"), false) {
                            choice = Some(Recover::Later);
                        }
                    });
                });
            });
            match choice {
                Some(Recover::Open) => {
                    let mut ok = true;
                    for it in &o.items {
                        match crate::io::load_texf(&it.file) {
                            Ok(mut doc) => {
                                doc.name = it.meta.name.clone();
                                doc.path = it.meta.path.clone();
                                doc.dirty = true;
                                app.add_tab(doc);
                            }
                            Err(e) => {
                                ok = false;
                                app.error(tr!("Could not recover \"{}\": {e:#}", "Não deu para recuperar \"{}\": {e:#}", it.meta.name));
                            }
                        }
                    }
                    if ok {
                        crate::recovery::discard(&o.dirs);
                        app.toast(tr!("Recovered — save them to keep them", "Recuperado — salve para manter"));
                    }
                    false
                }
                Some(Recover::Discard) => {
                    crate::recovery::discard(&o.dirs);
                    false
                }
                // "Later" (or closed): the copies stay for the next start.
                Some(Recover::Later) => false,
                None => !closed,
            }
        }

        Dialog::ConfirmQuit => {
            let names: Vec<String> = app.tabs.iter().filter(|t| t.doc.dirty).map(|t| t.doc.name.clone()).collect();
            let mut choice = None;
            let closed = center_modal(ctx, "confirm-quit", tr!("Quit TexFlow?", "Sair do TexFlow?"), icon::WARNING_CIRCLE, |ui| {
                ui.label(tr!("These documents have unsaved changes:", "Estes documentos têm alterações não salvas:"));
                for n in &names {
                    ui.label(RichText::new(format!("• {n}")).color(theme::TEXT_DIM));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(tr!("Quit without saving", "Sair sem salvar")).color(theme::DANGER)).clicked() {
                        choice = Some(true);
                    }
                    if ui.button(tr!("Cancel", "Cancelar")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            match choice {
                Some(true) => {
                    app.confirm_quit(ctx);
                    false
                }
                Some(false) => false,
                None => !closed,
            }
        }
    };
    if keep && app.dialog.is_none() {
        app.dialog = Some(dialog);
    }
}

/// The update window: what is new, download with progress, restart.
fn update_dialog(app: &mut TexFlowApp, ctx: &egui::Context, d: &mut UpdateDialog) -> bool {
    use crate::update::{self, InstallError};
    use std::sync::atomic::Ordering::Relaxed;
    enum Act {
        Close,
        Download,
        Restart,
        Page,
        Cancel,
    }
    let cur = update::current();
    let ver = d.release.version.clone();
    // A download that has ended.
    if let UpdateStage::Downloading(dl) = &d.stage {
        match dl.result() {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Some(Ok(())) => {
                app.update_installed = Some(d.release.clone());
                app.update = None;
                d.stage = UpdateStage::Ready;
            }
            Some(Err(InstallError::Cancelled)) => return false,
            Some(Err(InstallError::NoPermission(e))) => {
                d.stage = UpdateStage::Failed(tr!(
                    "TexFlow cannot replace its own file in this folder ({e}). Download the new version from the page and extract it over this one.",
                    "O TexFlow não tem permissão para trocar o próprio arquivo nesta pasta ({e}). Baixe a versão nova pela página e extraia por cima desta.";
                ))
            }
            Some(Err(InstallError::Other(e))) => d.stage = UpdateStage::Failed(tr!("The download did not work: {e}", "O download não deu certo: {e}";)),
        }
    }
    let unsaved = |app: &TexFlowApp| -> Vec<String> { app.tabs.iter().filter(|t| t.doc.dirty).map(|t| t.doc.name.clone()).collect() };
    let title = match &d.stage {
        UpdateStage::Ready => tr!("Update installed", "Atualização instalada"),
        UpdateStage::Failed(_) => tr!("Could not update", "Não deu para atualizar"),
        _ => tr!("New version available", "Nova versão disponível"),
    };
    let rtl = egui::Layout::right_to_left(egui::Align::Center);
    let mut act = None;
    let closed = center_modal(ctx, "update", title, icon::ARROW_CIRCLE_UP, |ui| {
        ui.set_width(460.0);
        match &d.stage {
            UpdateStage::Info => {
                ui.label(RichText::new(tr!("TexFlow {ver} is out — you have {cur}.", "Saiu o TexFlow {ver} — você está com o {cur}.";)).strong());
                if !d.release.notes.trim().is_empty() {
                    ui.add_space(8.0);
                    egui::Frame::new().fill(theme::BG).corner_radius(8).inner_margin(10).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            release_notes(ui, &d.release.notes);
                        });
                    });
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.link(tr!("{} See on GitHub", "{} Ver no GitHub", icon::GITHUB_LOGO)).clicked() {
                        act = Some(Act::Page);
                    }
                    ui.with_layout(rtl, |ui| {
                        if d.release.asset.is_some() {
                            if wide_button(ui, &tr!("{} Download and install", "{} Baixar e instalar", icon::DOWNLOAD_SIMPLE), true) {
                                act = Some(Act::Download);
                            }
                        } else if wide_button(ui, &tr!("{} Open the download page", "{} Abrir a página de download", icon::DOWNLOAD_SIMPLE), true) {
                            act = Some(Act::Page);
                        }
                        if wide_button(ui, tr!("Not now", "Agora não"), false) {
                            act = Some(Act::Close);
                        }
                    });
                });
            }
            UpdateStage::Unsaved(names) => {
                ui.label(tr!("Save the open documents before updating. These have unsaved changes:", "Salve os documentos abertos antes de atualizar. Estes têm alterações não salvas:"));
                ui.add_space(4.0);
                for n in names {
                    ui.label(RichText::new(format!("• {n}")).color(theme::TEXT_DIM));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(tr!("Then click \"New version\" at the top again.", "Depois, clique de novo em \"Nova versão\" lá em cima.")).small().color(theme::TEXT_DIM));
                ui.add_space(12.0);
                ui.with_layout(rtl, |ui| {
                    if wide_button(ui, "OK", true) {
                        act = Some(Act::Close);
                    }
                });
            }
            UpdateStage::Downloading(dl) => {
                let (done, total) = (dl.done.load(Relaxed), dl.total.load(Relaxed));
                ui.label(tr!("Downloading TexFlow {ver}…", "Baixando o TexFlow {ver}…";));
                ui.add_space(8.0);
                let frac = if total > 0 { (done as f32 / total as f32).min(1.0) } else { 0.0 };
                let mb = |b: u64| b as f64 / 1_048_576.0;
                ui.add(egui::ProgressBar::new(frac).desired_height(20.0).fill(theme::ACCENT).text(format!("{:.1} / {:.1} MB", mb(done), mb(total))));
                ui.add_space(12.0);
                ui.with_layout(rtl, |ui| {
                    if wide_button(ui, tr!("Cancel", "Cancelar"), false) {
                        act = Some(Act::Cancel);
                    }
                });
            }
            UpdateStage::Ready => {
                ui.label(tr!(
                    "TexFlow {ver} is ready. Restart to start using it — the files you have open will open again.",
                    "O TexFlow {ver} está pronto. Reinicie para começar a usar — os arquivos que estão abertos vão abrir de novo.";
                ));
                ui.add_space(12.0);
                ui.with_layout(rtl, |ui| {
                    if wide_button(ui, &tr!("{} Restart now", "{} Reiniciar agora", icon::ARROWS_CLOCKWISE), true) {
                        act = Some(Act::Restart);
                    }
                    if wide_button(ui, tr!("Later", "Depois"), false) {
                        act = Some(Act::Close);
                    }
                });
            }
            UpdateStage::Failed(msg) => {
                ui.label(msg);
                ui.add_space(12.0);
                ui.with_layout(rtl, |ui| {
                    if wide_button(ui, &tr!("{} Open the download page", "{} Abrir a página de download", icon::DOWNLOAD_SIMPLE), true) {
                        act = Some(Act::Page);
                    }
                    if wide_button(ui, tr!("Close", "Fechar"), false) {
                        act = Some(Act::Close);
                    }
                });
            }
        }
    });
    match act {
        Some(Act::Close) => false,
        Some(Act::Page) => {
            ctx.open_url(egui::OpenUrl::new_tab(d.release.page.clone()));
            false
        }
        Some(Act::Cancel) => {
            if let UpdateStage::Downloading(dl) = &d.stage {
                dl.cancel.store(true, Relaxed);
            }
            false
        }
        Some(Act::Download) => {
            let names = unsaved(app);
            if !names.is_empty() {
                d.stage = UpdateStage::Unsaved(names);
            } else if let Some(a) = d.release.asset.clone() {
                d.stage = UpdateStage::Downloading(update::start_install(a));
            }
            true
        }
        Some(Act::Restart) => {
            let names = unsaved(app);
            if !names.is_empty() {
                d.stage = UpdateStage::Unsaved(names);
                return true;
            }
            let files: Vec<std::path::PathBuf> = app.tabs.iter().filter_map(|t| t.doc.path.clone()).collect();
            match update::restart(&files) {
                Ok(()) => {
                    app.confirm_quit(ctx);
                    false
                }
                Err(e) => {
                    d.stage = UpdateStage::Failed(tr!("Could not open the new version: {e}. Close TexFlow and open it again.", "Não deu para abrir a versão nova: {e}. Feche o TexFlow e abra de novo.";));
                    true
                }
            }
        }
        // Esc or a click outside closes it, but not during the download.
        None => !closed || matches!(d.stage, UpdateStage::Downloading(_)),
    }
}

/// Ends a live-preview dialog: keeps the result on OK, restores the originals on cancel.
fn finish_live(app: &mut TexFlowApp, tab: usize, orig: &Originals, out: Outcome, closed: bool) -> bool {
    match out {
        Outcome::Ok => false,
        Outcome::Cancel => {
            let doc = &mut app.tabs[tab].doc;
            orig.restore(doc);
            doc.discard_checkpoint();
            false
        }
        Outcome::Open if closed => finish_live(app, tab, orig, Outcome::Cancel, false),
        Outcome::Open => true,
    }
}

fn seamless_dialog(app: &mut TexFlowApp, ctx: &egui::Context, s: &mut SeamlessState) -> bool {
    let Some(src) = app.tabs.get(s.tab).and_then(|t| t.doc.layers.get(s.layer)) else { return false };
    if s.computed != Some(s.params) {
        let region = image::imageops::crop_imm(&*src.image, s.region.x as u32, s.region.y as u32, s.region.w as u32, s.region.h as u32).to_image();
        let mut p = s.params;
        if s.from_selection {
            // A region inside a layer must keep its size to fit back in place.
            p.keep_size = true;
        }
        let out = seamless::make_seamless(&region, p);
        let ci = egui::ColorImage::from_rgba_unmultiplied([out.width() as usize, out.height() as usize], out.as_raw());
        let opts = TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::LINEAR };
        match &mut s.tex {
            Some(t) => t.set(ci, opts),
            None => s.tex = Some(ctx.load_texture("seamless-preview", ci, opts)),
        }
        s.result = Some(out);
        s.computed = Some(s.params);
    }

    let mut out = Outcome::Open;
    let closed = center_modal(ctx, "seamless", tr!("Make seamless texture", "Criar textura seamless"), icon::INFINITY, |ui| {
        ui.label(
            RichText::new(if s.from_selection {
                tr!("Using the selected area of the layer (useful for trim sheets: do one strip at a time).", "Usando a área selecionada da camada (útil para trim sheets: faça uma faixa de cada vez).")
            } else {
                tr!("Using the whole layer. To do only one strip, select it first with the selection tool (M).", "Usando a camada inteira. Para fazer só uma faixa, selecione-a antes com a ferramenta de seleção (M).")
            })
            .small()
            .color(theme::TEXT_DIM),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(tr!("Repeat along", "Repetir na"));
            for a in [Axis::Horizontal, Axis::Vertical, Axis::Both] {
                ui.selectable_value(&mut s.params.axis, a, a.label());
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("Edge blend", "Mistura das bordas"));
            let mut pct = s.params.overlap * 100.0;
            if widgets::slider(ui, &mut pct, 2.0..=50.0, "%").changed() {
                s.params.overlap = pct / 100.0;
            }
        });
        ui.add_enabled(!s.from_selection, egui::Checkbox::new(&mut s.params.keep_size, tr!("Keep original size", "Manter o tamanho original")));
        ui.checkbox(&mut s.new_layer, tr!("Create as new layer", "Criar como nova camada"));

        ui.add_space(10.0);
        theme::section(ui, tr!("Tiled preview", "Prévia repetida"));
        if let Some(tex) = &s.tex {
            let (rx, ry) = match s.params.axis {
                Axis::Horizontal => (3.0, 1.0),
                Axis::Vertical => (1.0, 3.0),
                Axis::Both => (3.0, 3.0),
            };
            let size = tex.resolution_vec2() * vec2(rx, ry);
            let scale = (560.0 / size.x).min(320.0 / size.y);
            let (r, _) = ui.allocate_exact_size(size * scale, egui::Sense::hover());
            ui.painter().rect_filled(r, 6.0, Color32::from_gray(0x30));
            ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(rx, ry)), Color32::WHITE);
        }
        out = buttons(ui, tr!("Apply", "Aplicar"));
    });

    if out == Outcome::Ok {
        if let (Some(result), Some(tab)) = (s.result.take(), app.tabs.get_mut(s.tab)) {
            let doc = &mut tab.doc;
            doc.checkpoint("Seamless");
            let l = &mut doc.layers[s.layer];
            let full = s.region == IRect::new(0, 0, l.width() as i32, l.height() as i32);
            if s.new_layer {
                let mut nl = Layer::new(format!("{} (seamless)", l.name), result);
                nl.x = l.x + s.region.x;
                nl.y = l.y + s.region.y;
                doc.add_layer(nl);
            } else if full {
                l.image = Arc::new(result);
                l.mask = None;
                l.touch();
            } else {
                image::imageops::replace(l.image_mut(), &result, s.region.x as i64, s.region.y as i64);
                l.touch();
            }
        }
        return false;
    }
    out == Outcome::Open && !closed
}

/// Scales the document and every layer (with masks and positions).
pub fn resize_document(doc: &mut Document, w: u32, h: u32, nearest: bool) {
    if (w, h) == (doc.width, doc.height) {
        return;
    }
    doc.checkpoint(tr!("Image size", "Redimensionar imagem"));
    let (sx, sy) = (w as f32 / doc.width as f32, h as f32 / doc.height as f32);
    let filter = if nearest { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::CatmullRom };
    for l in &mut doc.layers {
        let x0 = (l.x as f32 * sx).round() as i32;
        let y0 = (l.y as f32 * sy).round() as i32;
        let x1 = ((l.x + l.width() as i32) as f32 * sx).round() as i32;
        let y1 = ((l.y + l.height() as i32) as f32 * sy).round() as i32;
        let (nw, nh) = ((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32);
        l.map_all(|i| image::imageops::resize(i, nw, nh, filter), |m| image::imageops::resize(m, nw, nh, filter));
        l.x = x0;
        l.y = y0;
    }
    doc.width = w;
    doc.height = h;
    doc.selection = None;
}

fn next_pot(v: u32) -> u32 {
    v.max(1).next_power_of_two()
}

/// Lays out the layers following the atlas options.
fn arrange_atlas(doc: &mut Document, st: &AtlasState, pad: u32, pot: bool) {
    let mut idx: Vec<usize> = if st.only_selected { doc.selected_indices() } else { (0..doc.layers.len()).collect() };
    idx.retain(|&i| doc.layers[i].visible && !doc.layers[i].fixed_position());
    if idx.is_empty() {
        return;
    }
    // Layers with a locked position stay where they are; the others are arranged around them.
    let fixed: Vec<IRect> = doc.layers.iter().filter(|l| l.visible && l.fixed_position()).map(|l| l.rect()).collect();
    let fixed_w = fixed.iter().map(|r| r.right()).max().unwrap_or(0).max(0) as u32;
    let fixed_h = fixed.iter().map(|r| r.bottom()).max().unwrap_or(0).max(0) as u32;
    // The first free strip / cell position at or after `at` (strips: along y or x).
    let clear = |r: IRect| fixed.iter().all(|f| !f.intersects(&r));
    doc.checkpoint(tr!("Arrange atlas", "Organizar atlas"));
    // Keep the order the user sees (top to bottom, left to right).
    idx.sort_by_key(|&i| match st.mode {
        AtlasMode::Columns => (doc.layers[i].x, doc.layers[i].y),
        _ => (doc.layers[i].y, doc.layers[i].x),
    });

    let resize_layer = |l: &mut Layer, w: u32, h: u32| {
        if (w, h) != (l.width(), l.height()) && !l.fixed_size() {
            let f = image::imageops::FilterType::CatmullRom;
            l.map_all(|i| image::imageops::resize(i, w, h, f), |m| image::imageops::resize(m, w, h, f));
        }
    };
    // Makes a layer exactly (w, h) by repeating or stretching it.
    let fill_slot = |l: &mut Layer, w: u32, h: u32, horizontal: bool, vertical: bool| {
        match st.fill {
            Fill::None => {}
            Fill::Stretch => {
                let (lw, lh) = (l.width() as f32, l.height() as f32);
                let s = match (horizontal, vertical) {
                    (true, true) => (w as f32 / lw).min(h as f32 / lh),
                    (true, false) => w as f32 / lw,
                    _ => h as f32 / lh,
                };
                resize_layer(l, ((lw * s).round() as u32).max(1), ((lh * s).round() as u32).max(1));
            }
            Fill::Repeat => {
                if st.repeats > 0 {
                    // Scale so N copies fit exactly (keeps a seamless texture seamless).
                    let (lw, lh) = (l.width() as f32, l.height() as f32);
                    let n = st.repeats as f32;
                    let s = match (horizontal, vertical) {
                        (true, true) => (w as f32 / n / lw).min(h as f32 / n / lh),
                        (true, false) => w as f32 / n / lw,
                        _ => h as f32 / n / lh,
                    };
                    resize_layer(l, ((lw * s).round() as u32).max(1), ((lh * s).round() as u32).max(1));
                }
                let tw = if horizontal { w } else { l.width() };
                let th = if vertical { h } else { l.height() };
                l.map_all(|i| transform::tile(i, tw, th), |m| transform::tile(m, tw, th));
            }
        }
    };

    let sizes: Vec<(u32, u32)> = idx.iter().map(|&i| (doc.layers[i].width(), doc.layers[i].height())).collect();
    let (w, h) = match st.mode {
        AtlasMode::Compact => {
            let fitted = if st.keep_size { atlas::pack(&sizes, doc.width, doc.height, pad, &fixed).map(|p| (doc.width, doc.height, p)) } else { None };
            let (w, h, pos) = fitted.unwrap_or_else(|| atlas::pack_auto(&sizes, pad, fixed_w, fixed_h, pot, &fixed));
            for (k, &i) in idx.iter().enumerate() {
                doc.layers[i].x = pos[k].0;
                doc.layers[i].y = pos[k].1;
            }
            (w, h)
        }
        AtlasMode::Rows | AtlasMode::Columns => {
            let rows = st.mode == AtlasMode::Rows;
            // The strip length: the canvas side, or the longest texture.
            let longest = sizes.iter().map(|s| if rows { s.0 } else { s.1 }).max().unwrap_or(1);
            let side = if st.keep_size { if rows { doc.width } else { doc.height } } else if pot { next_pot(longest) } else { longest };
            let side = if st.fill == Fill::None { side.max(longest) } else { side };
            let mut at = 0u32;
            for &i in &idx {
                let l = &mut doc.layers[i];
                if rows {
                    fill_slot(l, side, l.height(), true, false);
                } else {
                    fill_slot(l, l.width(), side, false, true);
                }
                // Skip past locked layers in the way.
                for _ in 0..fixed.len() + 1 {
                    let r = if rows { IRect::new(0, at as i32, l.width() as i32, (l.height() + pad) as i32) } else { IRect::new(at as i32, 0, (l.width() + pad) as i32, l.height() as i32) };
                    match fixed.iter().filter(|f| f.intersects(&r)).map(|f| if rows { f.bottom() } else { f.right() }).max() {
                        Some(end) => at = end.max(0) as u32 + pad,
                        None => break,
                    }
                }
                if rows {
                    l.x = 0;
                    l.y = at as i32;
                    at += l.height() + pad;
                } else {
                    l.x = at as i32;
                    l.y = 0;
                    at += l.width() + pad;
                }
            }
            let at = at.max(if rows { fixed_h + pad } else { fixed_w + pad });
            let used = at.saturating_sub(pad);
            let other = if rows { doc.height } else { doc.width };
            let other = if st.keep_size && used <= other { other } else if pot { next_pot(used) } else { used };
            if rows { (side.max(1), other.max(1)) } else { (other.max(1), side.max(1)) }
        }
        AtlasMode::Grid => {
            let n = idx.len() as u32;
            let cols = if st.cols == 0 { (n as f32).sqrt().ceil() as u32 } else { st.cols }.clamp(1, n);
            let rows = n.div_ceil(cols);
            let (mut cw, mut ch) = (sizes.iter().map(|s| s.0).max().unwrap_or(1), sizes.iter().map(|s| s.1).max().unwrap_or(1));
            if st.keep_size && st.fill != Fill::None {
                cw = (doc.width.saturating_sub(pad * (cols - 1)) / cols).max(1);
                ch = (doc.height.saturating_sub(pad * (rows - 1)) / rows).max(1);
            }
            // Cells covered by a locked layer are skipped.
            let mut cell = 0u32;
            let mut rows = rows;
            for &i in &idx {
                let l = &mut doc.layers[i];
                fill_slot(l, cw, ch, true, true);
                let (x, y) = loop {
                    let (c, r) = (cell % cols, cell / cols);
                    cell += 1;
                    let (x, y) = ((c * (cw + pad)) as i32, (r * (ch + pad)) as i32);
                    if clear(IRect::new(x, y, cw as i32, ch as i32)) || cell > n * 64 {
                        rows = rows.max(r + 1);
                        break (x, y);
                    }
                };
                l.x = x;
                l.y = y;
            }
            let (uw, uh) = ((cols * cw + pad * (cols - 1)).max(fixed_w), (rows * ch + pad * (rows - 1)).max(fixed_h));
            if st.keep_size && uw <= doc.width && uh <= doc.height {
                (doc.width, doc.height)
            } else if pot {
                (next_pot(uw), next_pot(uh))
            } else {
                (uw, uh)
            }
        }
    };
    if (w, h) != (doc.width, doc.height) {
        doc.width = w;
        doc.height = h;
        doc.selection = None;
    }
}

/// Enlarges the canvas (never shrinks it) so every visible layer fits.
pub fn grow_canvas(doc: &mut Document) {
    let r = doc.layers.iter().filter(|l| l.visible).fold(doc.bounds(), |acc, l| acc.union(&l.rect()));
    if r == doc.bounds() {
        return;
    }
    for l in &mut doc.layers {
        l.x -= r.x;
        l.y -= r.y;
    }
    doc.width = r.w as u32;
    doc.height = r.h as u32;
    doc.selection = None;
}

/// Source images of a pack: the layers (as displayed) and the opened files.
fn pack_image(doc: Option<&Document>, files: &[(String, Arc<RgbaImage>)], src: PackSrc) -> Option<Arc<RgbaImage>> {
    match src {
        PackSrc::Constant => None,
        PackSrc::File(i) => files.get(i).map(|f| f.1.clone()),
        PackSrc::Layer(id) => {
            let l = doc?.layers.iter().find(|l| l.id == id)?;
            if l.is_plain() {
                Some(l.image.clone())
            } else {
                let all = IRect::new(0, 0, l.width() as i32, l.height() as i32);
                RgbaImage::from_raw(l.width(), l.height(), l.effective_rgba(all)).map(Arc::new)
            }
        }
    }
}

fn pack_sources(st: &PackState, doc: Option<&Document>) -> (Vec<Arc<RgbaImage>>, [PackSource; 4]) {
    let mut imgs = Vec::new();
    let sources = std::array::from_fn(|i| {
        let r = &st.rows[i];
        match pack_image(doc, &st.files, r.src) {
            Some(img) => {
                imgs.push(img);
                PackSource::Image { image: imgs.len() - 1, channel: r.channel, invert: r.invert }
            }
            None => PackSource::Constant(r.constant),
        }
    });
    (imgs, sources)
}

fn pack_dialog(app: &mut TexFlowApp, ctx: &egui::Context, s: &mut PackState) -> bool {
    let doc = app.tabs.get(app.active).map(|t| &t.doc);
    let layers: Vec<(u64, String, u64)> = doc.map(|d| d.layers.iter().map(|l| (l.id, l.name.clone(), l.rev)).collect()).unwrap_or_default();

    // Small previews of each channel and of the result, remade when something changes.
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for r in &s.rows {
            (r.src, r.channel as u8, r.invert, r.constant).hash(&mut h);
        }
        layers.iter().for_each(|l| (l.0, l.2).hash(&mut h));
        (s.files.len(), s.width, s.height).hash(&mut h);
        h.finish()
    };
    if key != s.preview_key || s.previews.is_empty() {
        let (imgs, sources) = pack_sources(s, doc);
        let small: Vec<RgbaImage> = imgs.iter().map(|i| image::imageops::thumbnail(&**i, 160.min(i.width()).max(1), 160.min(i.height()).max(1))).collect();
        let refs: Vec<&RgbaImage> = small.iter().collect();
        let k = 150.0 / s.width.max(s.height) as f32;
        let (pw, ph) = (((s.width as f32 * k) as u32).max(1), ((s.height as f32 * k) as u32).max(1));
        let out = channels::pack(pw, ph, &refs, sources);
        let mut imgs: Vec<RgbaImage> = Channel::ALL[..4].iter().map(|&c| channels::extract(&out, c)).collect();
        let mut rgb = out.clone();
        rgb.pixels_mut().for_each(|p| p.0[3] = 255);
        imgs.push(rgb);
        let opts = TextureOptions::LINEAR;
        for (i, img) in imgs.iter().enumerate() {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            match s.previews.get_mut(i) {
                Some(t) => t.set(ci, opts),
                None => s.previews.push(ctx.load_texture(format!("pack-prev-{i}"), ci, opts)),
            }
        }
        s.preview_key = key;
    }

    let mut out = Outcome::Open;
    let mut open_file: Option<usize> = None;
    let closed = center_modal(ctx, "pack", tr!("Pack channels", "Empacotar canais"), icon::STACK_SIMPLE, |ui| {
        ui.set_width(640.0);
        ui.label(RichText::new(tr!("Each channel of the final texture gets a grayscale map (AO, roughness, metallic…): from a layer, from a file or a constant value.", "Cada canal da textura final recebe um mapa em tons de cinza (AO, roughness, metallic…): de uma camada, de um arquivo ou um valor fixo.")).color(theme::TEXT_DIM));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Template:", "Modelo:"));
            for l in &pack_layouts() {
                if ui.button(l.0).on_hover_text(tr!("{}\nPicks the layers automatically by name (e.g. \"rough\", \"metal\", \"ao\").", "{}\nEscolhe sozinho as camadas pelo nome (ex.: \"rough\", \"metal\", \"ao\").", l.1)).clicked() {
                    let names: Vec<(u64, String)> = layers.iter().map(|l| (l.0, l.1.clone())).collect();
                    apply_layout(s, l, &names);
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // ---- one card per output channel
            ui.vertical(|ui| {
                ui.set_width(452.0);
                for (i, row) in s.rows.iter_mut().enumerate() {
                    let (label, col) = [("R", Color32::from_rgb(240, 90, 90)), ("G", Color32::from_rgb(90, 220, 120)), ("B", Color32::from_rgb(90, 150, 255)), ("A", Color32::from_gray(210))][i];
                    theme::card().inner_margin(8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // Channel badge and what it is for.
                            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 6.0, col.gamma_multiply(0.25));
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, egui::FontId::proportional(14.0), col);
                            ui.vertical(|ui| {
                                ui.set_width(330.0);
                                ui.horizontal(|ui| {
                                    if !row.hint.is_empty() {
                                        ui.label(RichText::new(row.hint).strong());
                                    }
                                    let current = match row.src {
                                        PackSrc::Layer(id) => layers.iter().find(|l| l.0 == id).map_or(tr!("(layer removed)", "(camada removida)").to_owned(), |l| format!("{} {}", icon::STACK, l.1)),
                                        PackSrc::File(f) => s.files.get(f).map_or("?".to_owned(), |f| format!("{} {}", icon::FILE_IMAGE, f.0)),
                                        PackSrc::Constant => tr!("{} Constant value", "{} Valor fixo", icon::HASH),
                                    };
                                    egui::ComboBox::from_id_salt(("pack-src", i)).selected_text(current).width(200.0).truncate().show_ui(ui, |ui| {
                                        ui.selectable_value(&mut row.src, PackSrc::Constant, tr!("{} Constant value", "{} Valor fixo", icon::HASH));
                                        if !layers.is_empty() {
                                            ui.label(RichText::new(tr!("Layers", "Camadas")).small().color(theme::TEXT_DIM));
                                        }
                                        for l in layers.iter().rev() {
                                            ui.selectable_value(&mut row.src, PackSrc::Layer(l.0), format!("{} {}", icon::STACK, l.1));
                                        }
                                        if !s.files.is_empty() {
                                            ui.label(RichText::new(tr!("Files", "Arquivos")).small().color(theme::TEXT_DIM));
                                        }
                                        for (fi, f) in s.files.iter().enumerate() {
                                            ui.selectable_value(&mut row.src, PackSrc::File(fi), format!("{} {}", icon::FILE_IMAGE, f.0));
                                        }
                                    });
                                    if ui.button(icon::FOLDER_OPEN).on_hover_text(tr!("Open a map from your computer for this channel", "Abrir um mapa do computador para este canal")).clicked() {
                                        open_file = Some(i);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if row.src == PackSrc::Constant {
                                        let mut v = row.constant as f32;
                                        ui.label(RichText::new(tr!("value", "valor")).small().color(theme::TEXT_DIM));
                                        if widgets::slider(ui, &mut v, 0.0..=255.0, "").changed() {
                                            row.constant = v.round() as u8;
                                        }
                                    } else {
                                        ui.label(RichText::new(tr!("use", "usar")).small().color(theme::TEXT_DIM));
                                        for c in Channel::ALL {
                                            let name = if c == Channel::Luma { tr!("Gray", "Cinza") } else { c.short() };
                                            ui.selectable_value(&mut row.channel, c, name).on_hover_text(match c {
                                                Channel::Luma => tr!("Image brightness (the usual choice for grayscale maps)", "Brilho da imagem (o normal para mapas em tons de cinza)"),
                                                _ => tr!("Only this channel of the source image", "Só este canal da imagem de origem"),
                                            });
                                        }
                                        ui.toggle_value(&mut row.invert, tr!("{} Invert", "{} Inverter", icon::SWAP)).on_hover_text(tr!("White becomes black (e.g. roughness → smoothness)", "Branco vira preto (ex.: roughness → smoothness)"));
                                    }
                                });
                            });
                            if let Some(t) = s.previews.get(i) {
                                let size = t.resolution_vec2() * (52.0 / t.resolution_vec2().max_elem());
                                ui.add(egui::Image::new((t.id(), size)).corner_radius(4));
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            });
            // ---- result
            ui.vertical(|ui| {
                theme::section(ui, tr!("Result (RGB)", "Resultado (RGB)"));
                if let Some(t) = s.previews.get(4) {
                    let size = t.resolution_vec2() * (160.0 / t.resolution_vec2().max_elem());
                    ui.add(egui::Image::new((t.id(), size)).corner_radius(6));
                }
                ui.add_space(6.0);
                theme::section(ui, "Alpha");
                if let Some(t) = s.previews.get(3) {
                    let size = t.resolution_vec2() * (80.0 / t.resolution_vec2().max_elem());
                    ui.add(egui::Image::new((t.id(), size)).corner_radius(6));
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(tr!("Size", "Tamanho"));
            widgets::num(ui, egui::DragValue::new(&mut s.width).range(1..=16384).suffix(" px"), "16384 px");
            ui.label("×");
            widgets::num(ui, egui::DragValue::new(&mut s.height).range(1..=16384).suffix(" px"), "16384 px");
            if ui.small_button(tr!("from largest map", "do maior mapa")).on_hover_text(tr!("Uses the size of the largest chosen map", "Usa o tamanho do maior mapa escolhido")).clicked() {
                let (imgs, _) = pack_sources(s, doc);
                if let Some(m) = imgs.iter().max_by_key(|i| i.width() * i.height()) {
                    (s.width, s.height) = m.dimensions();
                }
            }
            ui.separator();
            ui.add_enabled_ui(s.has_doc, |ui| {
                ui.selectable_value(&mut s.new_doc, false, tr!("New layer", "Nova camada"));
            });
            ui.selectable_value(&mut s.new_doc, true, tr!("New texture (tab)", "Nova textura (aba)"));
        });
        out = buttons(ui, tr!("Create", "Criar"));
    });

    if let Some(i) = open_file
        && let Some(path) = rfd::FileDialog::new().set_title(tr!("Open map", "Abrir mapa")).add_filter(tr!("Images", "Imagens"), crate::io::IMAGE_EXTENSIONS).pick_file() {
            match crate::io::load_image(&path) {
                Ok(img) => {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(tr!("file", "arquivo")).to_owned();
                    if s.files.is_empty() && !s.has_doc {
                        (s.width, s.height) = img.dimensions();
                    }
                    s.files.push((name, Arc::new(img)));
                    s.rows[i].src = PackSrc::File(s.files.len() - 1);
                }
                Err(e) => app.error(format!("{e:#}")),
            }
        }

    if out == Outcome::Ok {
        let doc = app.tabs.get(app.active).map(|t| &t.doc);
        let (imgs, sources) = pack_sources(s, doc);
        let refs: Vec<&RgbaImage> = imgs.iter().map(|i| &**i).collect();
        let img = channels::pack(s.width, s.height, &refs, sources);
        if s.new_doc || !s.has_doc {
            app.add_tab(Document::with_layer(tr!("Packed channels", "Canais empacotados"), Layer::new(tr!("Packed channels", "Canais empacotados"), img)));
        } else if let Some(doc) = app.doc_mut() {
            doc.checkpoint(tr!("Pack channels", "Empacotar canais"));
            doc.add_layer(Layer::new(tr!("Packed channels", "Canais empacotados"), img));
        }
        return false;
    }
    out == Outcome::Open && !closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_leaves_locked_layers_in_place() {
        let mut doc = Document::new("t", 256, 256);
        let mut fixed = Layer::new("fixed", RgbaImage::new(100, 100));
        fixed.lock_move = true;
        fixed.x = 0;
        fixed.y = 0;
        doc.add_layer(fixed);
        for k in 0..4 {
            doc.add_layer(Layer::new(format!("l{k}"), RgbaImage::new(64, 64)));
        }
        for mode in [AtlasMode::Compact, AtlasMode::Rows, AtlasMode::Grid] {
            for l in doc.layers.iter_mut().filter(|l| !l.lock_move) {
                l.x = 10;
                l.y = 10;
            }
            let st = AtlasState { keep_size: true, mode, fill: Fill::None, repeats: 0, cols: 0, only_selected: false };
            arrange_atlas(&mut doc, &st, 2, false);
            let f = doc.layers.iter().find(|l| l.lock_move).unwrap().rect();
            assert_eq!((f.x, f.y), (0, 0));
            for l in doc.layers.iter().filter(|l| !l.lock_move && l.width() == 64) {
                assert!(!l.rect().intersects(&f), "{mode:?}: {:?} overlaps {:?}", l.rect(), f);
            }
        }
    }
}
