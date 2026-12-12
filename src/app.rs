//! Application state, menus, shortcuts and file handling.

use std::path::{Path, PathBuf};

use egui::{Color32, Key, KeyboardShortcut, Modifiers, RichText};
use egui_phosphor::regular as icon;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::canvas::{self, Textures};
use crate::dialogs::{self, Dialog};
use crate::doc::{Document, IRect, Layer, Selection, Target};
use crate::io;
use crate::ops::paint::Brush;
use crate::{panels, theme};

/// Where the layers panel lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dock {
    Right,
    Left,
    Floating,
}

impl Dock {
    pub const ALL: [Dock; 3] = [Dock::Right, Dock::Left, Dock::Floating];
    pub fn label(self) -> &'static str {
        match self {
            Dock::Right => tr!("Docked right", "Fixo à direita"),
            Dock::Left => tr!("Docked left", "Fixo à esquerda"),
            Dock::Floating => tr!("Floating window", "Janela flutuante"),
        }
    }
}

/// How the reference grid is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridMode {
    /// N columns × M rows over the whole canvas.
    Divisions,
    /// Square cells of a fixed size in pixels.
    Cells,
}

/// What is shown behind transparent pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasBg {
    CheckerDark,
    CheckerLight,
    Black,
    White,
}

impl CanvasBg {
    pub const ALL: [CanvasBg; 4] = [CanvasBg::CheckerDark, CanvasBg::CheckerLight, CanvasBg::Black, CanvasBg::White];
    pub fn label(self) -> &'static str {
        match self {
            CanvasBg::CheckerDark => tr!("Dark checkerboard", "Quadriculado escuro"),
            CanvasBg::CheckerLight => tr!("Light checkerboard", "Quadriculado claro"),
            CanvasBg::Black => tr!("Black", "Preto"),
            CanvasBg::White => tr!("White", "Branco"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    Move,
    Transform,
    Select,
    Brush,
    Eraser,
    Fill,
    Gradient,
    Shape,
    Text,
    Eyedropper,
    Hand,
}

impl Tool {
    pub const ALL: [Tool; 11] = [Tool::Move, Tool::Transform, Tool::Select, Tool::Brush, Tool::Eraser, Tool::Fill, Tool::Gradient, Tool::Shape, Tool::Text, Tool::Eyedropper, Tool::Hand];

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Move => icon::ARROWS_OUT_CARDINAL,
            Tool::Transform => icon::BOUNDING_BOX,
            Tool::Select => icon::SELECTION,
            Tool::Brush => icon::PAINT_BRUSH,
            Tool::Eraser => icon::ERASER,
            Tool::Fill => icon::PAINT_BUCKET,
            Tool::Gradient => icon::GRADIENT,
            Tool::Shape => icon::SHAPES,
            Tool::Text => icon::TEXT_T,
            Tool::Eyedropper => icon::EYEDROPPER,
            Tool::Hand => icon::HAND,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Move => tr!("Move (Shift+click or drag on empty space to select several; inside a selection it moves only those pixels)", "Mover (Shift+clique ou arraste no vazio para selecionar várias; dentro de uma seleção move só aqueles pixels)"),
            Tool::Transform => tr!("Transform: scale and rotate (Shift = keep proportions, Ctrl/Alt = from the center)", "Transformar: escala e rotação (Shift = proporção, Ctrl/Alt = do centro)"),
            Tool::Select => tr!("Selection: rectangle, ellipse, lasso or polygonal (Shift adds, Alt subtracts)", "Seleção: retângulo, elipse, laço ou poligonal (Shift soma, Alt subtrai)"),
            Tool::Brush => tr!("Brush", "Pincel"),
            Tool::Eraser => tr!("Eraser", "Borracha"),
            Tool::Fill => tr!("Paint bucket", "Balde de tinta"),
            Tool::Gradient => tr!("Gradient: drag to draw (Shift = 45° angles)", "Degradê: arraste para desenhar (Shift = ângulos de 45°)"),
            Tool::Shape => tr!("Shapes: rectangle and ellipse with fill and stroke (Shift = keep proportions)", "Formas: retângulo e elipse com preenchimento e borda (Shift = proporção)"),
            Tool::Text => tr!("Text: click to write, click a text to edit it", "Texto: clique para escrever, clique num texto para editá-lo"),
            Tool::Eyedropper => tr!("Eyedropper", "Conta-gotas"),
            Tool::Hand => tr!("Hand (pan)", "Mão (navegar)"),
        }
    }

    /// Short name for the options bar.
    pub fn title(self) -> &'static str {
        match self {
            Tool::Move => tr!("Move", "Mover"),
            Tool::Transform => tr!("Transform", "Transformar"),
            Tool::Select => tr!("Selection", "Seleção"),
            Tool::Brush => tr!("Brush", "Pincel"),
            Tool::Eraser => tr!("Eraser", "Borracha"),
            Tool::Fill => tr!("Paint bucket", "Balde"),
            Tool::Gradient => tr!("Gradient", "Degradê"),
            Tool::Shape => tr!("Shapes", "Formas"),
            Tool::Text => tr!("Text", "Texto"),
            Tool::Eyedropper => tr!("Eyedropper", "Conta-gotas"),
            Tool::Hand => tr!("Hand", "Mão"),
        }
    }

    pub fn key(self) -> Key {
        match self {
            Tool::Move => Key::V,
            Tool::Transform => Key::T,
            Tool::Select => Key::M,
            Tool::Brush => Key::B,
            Tool::Eraser => Key::E,
            Tool::Fill => Key::G,
            Tool::Gradient => Key::D,
            Tool::Shape => Key::U,
            Tool::Text => Key::Y,
            Tool::Eyedropper => Key::I,
            Tool::Hand => Key::H,
        }
    }
}

/// Shape of the selection tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelShape {
    Rect,
    Ellipse,
    /// Freehand: drag around the area.
    Lasso,
    /// Click the corners.
    Polygon,
}

impl SelShape {
    pub const ALL: [SelShape; 4] = [SelShape::Rect, SelShape::Ellipse, SelShape::Lasso, SelShape::Polygon];
    pub fn icon(self) -> &'static str {
        match self {
            SelShape::Rect => icon::SELECTION,
            SelShape::Ellipse => icon::CIRCLE_DASHED,
            SelShape::Lasso => icon::LASSO,
            SelShape::Polygon => icon::POLYGON,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SelShape::Rect => tr!("Rectangle", "Retângulo"),
            SelShape::Ellipse => tr!("Ellipse", "Elipse"),
            SelShape::Lasso => tr!("Lasso", "Laço"),
            SelShape::Polygon => tr!("Polygonal", "Poligonal"),
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            SelShape::Rect => tr!("Drag a rectangle", "Arraste um retângulo"),
            SelShape::Ellipse => tr!("Drag an ellipse", "Arraste uma elipse"),
            SelShape::Lasso => tr!("Drag freehand around the area", "Arraste à mão livre em volta da área"),
            SelShape::Polygon => tr!("Click the corners; close on the first point, with a double click or Enter", "Clique os cantos; feche no 1º ponto, com duplo clique ou Enter"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GradientKind {
    Linear,
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Rect,
    Ellipse,
}

/// How a shape is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeFill {
    None,
    Solid,
    /// From the fill colour (top) to the second fill colour (bottom).
    Gradient,
}

/// Saved adjustments, reusable in any document.
#[derive(Clone, Serialize, Deserialize)]
pub struct AdjPreset {
    pub name: String,
    pub items: Vec<(String, crate::ops::adjust::Adjustments)>,
}

/// Settings remembered between sessions.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub snap: bool,
    pub no_overlap: bool,
    pub atlas_padding: u32,
    pub atlas_power_of_two: bool,
    pub tile_preview: bool,
    pub layers_dock: Dock,
    pub canvas_bg: CanvasBg,
    /// Smooth (bilinear) display when zoomed in, instead of crisp pixels. Display only.
    pub smooth_zoom: bool,
    /// Snap guide lines and "blocked" markers while moving.
    pub show_guides: bool,
    /// Red overlay over the parts hidden by the mask being painted.
    pub mask_overlay: bool,
    /// Height of the layer list in the layers panel.
    pub layer_list_height: f32,
    pub transform_keep_ratio: bool,
    /// Resizing the transform box crops / extends the layer instead of stretching it.
    pub transform_crop: bool,
    pub grid_show: bool,
    pub grid_mode: GridMode,
    pub grid_cols: u32,
    pub grid_rows: u32,
    pub grid_cell: u32,
    /// Moving and resizing also stick to the grid lines.
    pub grid_snap: bool,
    /// While a mask is the target, a finished selection is written into that mask.
    pub sel_to_mask: bool,
    pub jpeg_quality: u8,
    pub fill_tolerance: u8,
    pub brush_size: f32,
    pub brush_hardness: f32,
    pub brush_flow: f32,
    pub primary: [u8; 4],
    pub secondary: [u8; 4],
    pub sel_shape: SelShape,
    pub gradient_kind: GradientKind,
    /// The gradient goes from the primary colour to transparent instead of the secondary colour.
    pub gradient_to_clear: bool,
    pub shape_kind: ShapeKind,
    pub shape_fill: ShapeFill,
    pub shape_color: [u8; 4],
    pub shape_color2: [u8; 4],
    pub shape_stroke: bool,
    pub shape_stroke_color: [u8; 4],
    pub shape_stroke_width: f32,
    pub shape_radius: f32,
    /// Direction of the shape's gradient fill (degrees) and radial instead of linear.
    pub shape_grad_angle: f32,
    pub shape_grad_radial: bool,
    /// Style of new text (the content is not used).
    pub text: crate::text::TextData,
    /// Ask before painting turns a shape or text layer into plain pixels.
    pub warn_rasterize: bool,
    /// Ask GitHub for a newer version when TexFlow opens.
    pub check_updates: bool,
    /// Keep copies of unsaved documents, offered back if TexFlow closes without saving them.
    pub autosave: bool,
    pub autosave_minutes: u32,
    /// Hide what lies outside the canvas (layers sticking out).
    pub clip_outside: bool,
    /// Small preview of the final texture in a corner of the canvas.
    pub show_preview: bool,
    pub preview_tiled: bool,
    pub presets: Vec<AdjPreset>,
    /// Interface language; None until the user picks one (then the system language is used).
    pub language: Option<crate::i18n::Lang>,
}

impl Default for Settings {
    fn default() -> Self {
        let b = Brush::default();
        Self {
            snap: true,
            no_overlap: false,
            atlas_padding: 0,
            atlas_power_of_two: true,
            tile_preview: false,
            layers_dock: Dock::Right,
            canvas_bg: CanvasBg::CheckerDark,
            smooth_zoom: false,
            show_guides: true,
            mask_overlay: true,
            layer_list_height: 260.0,
            transform_keep_ratio: false,
            transform_crop: false,
            grid_show: false,
            grid_mode: GridMode::Divisions,
            grid_cols: 4,
            grid_rows: 4,
            grid_cell: 64,
            grid_snap: true,
            sel_to_mask: true,
            jpeg_quality: 92,
            fill_tolerance: 16,
            brush_size: b.size,
            brush_hardness: b.hardness,
            brush_flow: b.flow,
            primary: [255, 255, 255, 255],
            secondary: [0, 0, 0, 255],
            sel_shape: SelShape::Rect,
            gradient_kind: GradientKind::Linear,
            gradient_to_clear: false,
            shape_kind: ShapeKind::Rect,
            shape_fill: ShapeFill::Solid,
            shape_color: [139, 108, 255, 255],
            shape_color2: [58, 134, 255, 255],
            shape_stroke: false,
            shape_stroke_color: [255, 255, 255, 255],
            shape_stroke_width: 4.0,
            shape_radius: 0.0,
            shape_grad_angle: 0.0,
            shape_grad_radial: false,
            text: Default::default(),
            warn_rasterize: true,
            check_updates: true,
            autosave: true,
            autosave_minutes: 3,
            clip_outside: false,
            show_preview: false,
            preview_tiled: true,
            presets: Vec::new(),
            language: None,
        }
    }
}

impl Settings {
    /// Snap distance in screen pixels.
    pub const SNAP_DISTANCE: f32 = 8.0;

    /// The shape the shape tool draws with the current options (None: no fill and no border).
    pub fn shape_style(&self) -> Option<crate::ops::paint::ShapeStyle> {
        let fill = match self.shape_fill {
            ShapeFill::None => None,
            ShapeFill::Solid => Some((self.shape_color, self.shape_color)),
            ShapeFill::Gradient => Some((self.shape_color, self.shape_color2)),
        };
        let stroke = self.shape_stroke.then_some((self.shape_stroke_color, self.shape_stroke_width));
        (fill.is_some() || stroke.is_some()).then_some(crate::ops::paint::ShapeStyle { ellipse: self.shape_kind == ShapeKind::Ellipse, radius: self.shape_radius, fill, stroke, angle: self.shape_grad_angle, radial: self.shape_grad_radial })
    }

    /// Puts the options of an existing shape in the shape tool (to edit it).
    pub fn load_shape(&mut self, st: &crate::ops::paint::ShapeStyle) {
        self.shape_kind = if st.ellipse { ShapeKind::Ellipse } else { ShapeKind::Rect };
        self.shape_radius = st.radius;
        self.shape_grad_angle = st.angle;
        self.shape_grad_radial = st.radial;
        match st.fill {
            None => self.shape_fill = ShapeFill::None,
            Some((a, b)) => {
                self.shape_fill = if a == b { ShapeFill::Solid } else { ShapeFill::Gradient };
                self.shape_color = a;
                if a != b {
                    self.shape_color2 = b;
                }
            }
        }
        self.shape_stroke = st.stroke.is_some();
        if let Some((c, w)) = st.stroke {
            self.shape_stroke_color = c;
            self.shape_stroke_width = w;
        }
    }

    pub fn brush(&self) -> Brush {
        Brush { size: self.brush_size, hardness: self.brush_hardness, flow: self.brush_flow }
    }
}

pub struct View {
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub needs_fit: bool,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1.0, pan: egui::Vec2::ZERO, needs_fit: true }
    }
}

pub struct Tab {
    pub doc: Document,
    pub view: View,
    /// Name of its autosaved copy.
    pub recovery_id: u64,
    /// `doc.edits` when it was last autosaved (None: no copy).
    pub autosaved: Option<u64>,
}

impl Tab {
    pub fn new(doc: Document) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self { doc, view: View::default(), recovery_id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), autosaved: None }
    }
}

/// Everything the canvas and panels need besides the documents.
pub struct Editor {
    pub tool: Tool,
    pub settings: Settings,
    pub textures: Textures,
    pub drag: Option<canvas::Drag>,
    /// What the brush and bucket paint into: pixels, the layer mask or an adjustment mask.
    pub target: Target,
    /// Pending free transform (transform tool).
    pub transform: Option<canvas::TransformState>,
    /// Points of the polygon lasso being drawn (document pixels).
    pub lasso: Vec<egui::Pos2>,
    pub lasso_mode: canvas::SelMode,
    /// Floating layers window is being dragged (shows the dock zones).
    pub dock_drag: bool,
    /// Adjustment entry open for editing in the layers panel.
    pub adj_open: Option<u64>,
    /// Where to put the floating layers window on its next frame (after being dragged out).
    pub float_pos: Option<egui::Pos2>,
    pub cursor_doc: Option<(i32, i32)>,
    pub renaming: Option<(u64, String)>,
    /// Image copied inside TexFlow, with its original position (pasted back in place).
    pub clip: Option<(RgbaImage, i32, i32)>,
    /// Counts mouse presses: edits within one press (a slider drag) merge into one undo step.
    pub gesture: u64,
    /// Layers whose adjustments are folded away in the layers panel.
    pub collapsed: std::collections::HashSet<u64>,
    /// Selected pixels being dragged by the move tool.
    pub floating: Option<canvas::Floating>,
    /// Outline of the current selection (cached per selection mask).
    pub sel_edges: Option<(usize, Vec<canvas::Polyline>)>,
    /// An adjustment whose "save as preset" button was clicked this frame.
    pub pending_preset: Option<u64>,
    /// The presets popup of the layers panel is open.
    pub presets_open: bool,
    /// Shape layer whose style was last loaded into the shape tool options.
    pub shape_synced: Option<u64>,
    /// Text layer whose style the text options show.
    pub text_synced: Option<u64>,
    /// Put the keyboard in the text editor (a text was just made or clicked).
    pub focus_text: bool,
    /// Text being typed on the canvas (Text tool).
    pub text_caret: Option<canvas::TextCaret>,
    /// A paint tool was used on this shape / text layer: ask before turning it into pixels.
    pub rasterize_prompt: Option<u64>,
}

impl Editor {
    pub fn new(settings: Settings) -> Self {
        Editor {
            tool: Tool::Move,
            settings,
            textures: Textures::default(),
            drag: None,
            target: Target::Pixels,
            transform: None,
            lasso: Vec::new(),
            lasso_mode: canvas::SelMode::Replace,
            dock_drag: false,
            adj_open: None,
            float_pos: None,
            cursor_doc: None,
            renaming: None,
            clip: None,
            gesture: 0,
            collapsed: Default::default(),
            floating: None,
            sel_edges: None,
            pending_preset: None,
            presets_open: false,
            shape_synced: None,
            text_synced: None,
            focus_text: false,
            rasterize_prompt: None,
            text_caret: None,
        }
    }
}

pub struct Toast {
    text: String,
    error: bool,
    until: f64,
}

pub struct TexFlowApp {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub ed: Editor,
    pub dialog: Option<Dialog>,
    toasts: Vec<Toast>,
    quit_confirmed: bool,
    /// Autosave folder of this TexFlow.
    recovery: Option<crate::recovery::Session>,
    autosave_job: Option<std::thread::JoinHandle<()>>,
    last_autosave: f64,
    checker: Option<crate::update::Checker>,
    /// A newer version on GitHub.
    pub update: Option<crate::update::Release>,
    /// Downloaded and in place: used after a restart.
    pub update_installed: Option<crate::update::Release>,
    /// The window about the new version opened by itself once already.
    update_shown: bool,
}

const SETTINGS_KEY: &str = "texflow-settings";

impl TexFlowApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let settings = cc
            .storage
            .and_then(|s| eframe::get_value::<Settings>(s, SETTINGS_KEY))
            .unwrap_or_default();
        crate::i18n::set(settings.language.unwrap_or_else(crate::i18n::Lang::system));
        crate::text::warm_up();
        let mut app = Self {
            tabs: Vec::new(),
            active: 0,
            ed: Editor::new(settings),
            dialog: None,
            toasts: Vec::new(),
            quit_confirmed: false,
            recovery: crate::recovery::Session::start(),
            autosave_job: None,
            last_autosave: 0.0,
            checker: None,
            update: None,
            update_installed: None,
            update_shown: false,
        };
        crate::update::clean_leftovers();
        if app.ed.settings.check_updates {
            app.checker = Some(crate::update::Checker::start(false));
        }
        // Work left by a TexFlow that closed without saving it.
        let orphans = crate::recovery::orphans();
        if !orphans.items.is_empty() {
            app.dialog = Some(Dialog::Recover(Box::new(orphans)));
        } else {
            crate::recovery::discard(&orphans.dirs);
        }
        for f in files {
            app.open_path(&f, true);
        }
        app
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }
    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }
    pub fn doc_mut(&mut self) -> Option<&mut Document> {
        self.tabs.get_mut(self.active).map(|t| &mut t.doc)
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), error: false, until: f64::NAN });
    }
    pub fn error(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), error: true, until: f64::NAN });
    }

    pub fn add_tab(&mut self, doc: Document) {
        self.tabs.push(Tab::new(doc));
        self.active = self.tabs.len() - 1;
    }

    // ---------------------------------------------------------------- files

    /// Opens a file. Images go to a new tab when `new_tab`, otherwise they become layers.
    pub fn open_path(&mut self, path: &Path, new_tab: bool) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let is_project = ext == "texf" || ext == "psd";
        if new_tab || is_project || self.tabs.is_empty() {
            match io::open(path) {
                Ok(doc) => self.add_tab(doc),
                Err(e) => self.error(format!("{e:#}")),
            }
        } else {
            match io::load_layers(path) {
                Ok(layers) => {
                    let doc = &mut self.tabs[self.active].doc;
                    doc.checkpoint(tr!("Import layer", "Importar camada"));
                    for l in layers {
                        doc.add_layer(l);
                    }
                }
                Err(e) => self.error(format!("{e:#}")),
            }
        }
    }

    fn image_filter(d: rfd::FileDialog) -> rfd::FileDialog {
        let mut all: Vec<&str> = vec!["texf", "psd"];
        all.extend_from_slice(io::IMAGE_EXTENSIONS);
        d.add_filter(tr!("Images and projects", "Imagens e projetos"), &all)
            .add_filter(tr!("TexFlow project", "Projeto TexFlow"), &["texf"])
            .add_filter("Photoshop", &["psd"])
            .add_filter(tr!("Images", "Imagens"), io::IMAGE_EXTENSIONS)
    }

    pub fn open_dialog(&mut self) {
        if let Some(files) = Self::image_filter(rfd::FileDialog::new().set_title(tr!("Open", "Abrir"))).pick_files() {
            for f in files {
                self.open_path(&f, true);
            }
        }
    }

    pub fn import_dialog(&mut self) {
        if let Some(files) = Self::image_filter(rfd::FileDialog::new().set_title(tr!("Import as layers", "Importar como camadas"))).pick_files() {
            for f in files {
                self.open_path(&f, false);
            }
        }
    }

    pub fn save(&mut self, save_as: bool) -> bool {
        let Some(tab) = self.tabs.get_mut(self.active) else { return false };
        let path = match (&tab.doc.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => match rfd::FileDialog::new()
                .set_title(tr!("Save project", "Salvar projeto"))
                .add_filter(tr!("TexFlow project", "Projeto TexFlow"), &["texf"])
                .set_file_name(format!("{}.texf", tab.doc.name))
                .save_file()
            {
                Some(p) => p.with_extension("texf"),
                None => return false,
            },
        };
        match io::save_texf(&tab.doc, &path) {
            Ok(()) => {
                tab.doc.path = Some(path.clone());
                tab.doc.name = path.file_stem().and_then(|s| s.to_str()).unwrap_or(tr!("Untitled", "Sem título")).to_owned();
                tab.doc.dirty = false;
                self.toast(tr!("Project saved: {}", "Projeto salvo: {}", path.display()));
                true
            }
            Err(e) => {
                self.error(tr!("Could not save: {e:#}", "Erro ao salvar: {e:#}";));
                false
            }
        }
    }

    /// Exports the flattened document, or only the active layer.
    pub fn export(&mut self, only_layer: bool) {
        self.settle();
        let Some(tab) = self.tabs.get(self.active) else { return };
        let doc = &tab.doc;
        let (img, name) = if only_layer {
            match doc.active_layer() {
                Some(l) => {
                    // Layer at its own size, with its mask and opacity applied.
                    let mut local = l.clone();
                    local.x = 0;
                    local.y = 0;
                    local.blend = crate::doc::BlendMode::Normal;
                    (crate::doc::composite_layers(l.width(), l.height(), &[&local]), l.name.clone())
                }
                None => return,
            }
        } else {
            (doc.composite(), doc.name.clone())
        };
        self.export_image(&img, &name);
    }

    /// What is selected, as an image: the selected area of the visible image, or else the selected
    /// layers (cropped to their bounds), or else the active layer.
    pub fn selection_image(&self) -> Option<(RgbaImage, String)> {
        let doc = &self.tab()?.doc;
        if let Some(sel) = &doc.selection {
            let r = sel.bounds;
            let full = doc.composite();
            let mut out = image::imageops::crop_imm(&full, r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
            for (x, y, p) in out.enumerate_pixels_mut() {
                p.0[3] = (p.0[3] as f32 * sel.weight(r.x + x as i32, r.y + y as i32)).round() as u8;
            }
            return Some((out, tr!("{} (selection)", "{} (seleção)", doc.name)));
        }
        let idx = doc.selected_indices();
        let r = idx.iter().fold(IRect::new(0, 0, 0, 0), |acc, &i| acc.union(&doc.layers[i].rect()));
        if r.is_empty() {
            return None;
        }
        let layers: Vec<Layer> = idx
            .iter()
            .map(|&i| {
                let mut l = doc.layers[i].clone();
                l.x -= r.x;
                l.y -= r.y;
                l
            })
            .collect();
        let refs: Vec<&Layer> = layers.iter().collect();
        let name = if idx.len() == 1 { doc.layers[idx[0]].name.clone() } else { tr!("{} ({} layers)", "{} ({} camadas)", doc.name, idx.len()) };
        Some((crate::doc::composite_layers(r.w as u32, r.h as u32, &refs), name))
    }

    pub fn export_selection(&mut self) {
        self.settle();
        if let Some((img, name)) = self.selection_image() {
            self.export_image(&img, &name);
        }
    }

    fn export_image(&mut self, img: &RgbaImage, name: &str) {
        let mut d = rfd::FileDialog::new().set_title(tr!("Export image", "Exportar imagem")).set_file_name(format!("{name}.png"));
        for e in io::EXPORT_EXTENSIONS {
            d = d.add_filter(e.to_uppercase(), &[*e]);
        }
        if let Some(mut path) = d.save_file() {
            if path.extension().is_none() {
                path.set_extension("png");
            }
            match io::export(img, &path, self.ed.settings.jpeg_quality) {
                Ok(()) => self.toast(tr!("Exported: {}", "Exportado: {}", path.display())),
                Err(e) => self.error(tr!("Could not export: {e:#}", "Erro ao exportar: {e:#}";)),
            }
        }
    }

    pub fn close_tab(&mut self, i: usize, force: bool) {
        if i >= self.tabs.len() {
            return;
        }
        if !force && self.tabs[i].doc.dirty {
            self.dialog = Some(Dialog::ConfirmClose(i));
            return;
        }
        let t = self.tabs.remove(i);
        if let Some(r) = &self.recovery {
            r.remove(t.recovery_id);
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len().saturating_sub(1);
        } else if i < self.active {
            self.active -= 1;
        }
    }

    // ---------------------------------------------------------------- edit

    pub fn undo(&mut self) {
        // Work not applied yet is undone first, on its own: a lasso point, then a moved transform box.
        if self.ed.lasso.pop().is_some() {
            return;
        }
        if let Some(t) = self.ed.transform.as_mut().filter(|t| t.changed()) {
            t.place = t.start;
            t.crop = canvas::FULL;
            return;
        }
        self.ed.transform = None;
        if let Some(d) = self.doc_mut() {
            d.undo();
        }
    }
    pub fn redo(&mut self) {
        self.ed.transform = None;
        if let Some(d) = self.doc_mut() {
            d.redo();
        }
    }

    /// Applies work that is still pending (a moved transform box, a polygon being drawn) so an
    /// operation sees the layer as it looks on screen.
    pub fn settle(&mut self) {
        self.ed.lasso.clear();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            canvas::commit_transform(&mut tab.doc, &mut self.ed);
        }
    }

    pub fn new_layer(&mut self) {
        self.settle();
        if let Some(d) = self.doc_mut() {
            d.checkpoint(tr!("New layer", "Nova camada"));
            let name = d.next_layer_name(tr!("Layer", "Camada"));
            d.add_layer(Layer::filled(name, d.width, d.height, [0, 0, 0, 0]));
            d.selected.clear();
        }
    }

    pub fn delete_layers(&mut self) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        if d.layers.is_empty() {
            return;
        }
        d.checkpoint(tr!("Delete layer", "Excluir camada"));
        let idx = d.selected_indices();
        for &i in idx.iter().rev() {
            d.layers.remove(i);
        }
        d.selected.clear();
        d.active = idx[0].min(d.layers.len().saturating_sub(1));
    }

    pub fn move_layer(&mut self, up: bool) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        let a = d.active;
        if up && a + 1 < d.layers.len() {
            d.checkpoint(tr!("Reorder layers", "Reordenar"));
            d.layers.swap(a, a + 1);
            d.active += 1;
        } else if !up && a > 0 {
            d.checkpoint(tr!("Reorder layers", "Reordenar"));
            d.layers.swap(a, a - 1);
            d.active -= 1;
        }
    }

    /// Merges the active layer into the one below it.
    pub fn merge_down(&mut self) {
        self.settle();
        let Some(doc) = self.doc_mut() else { return };
        let i = doc.active;
        if i == 0 || i >= doc.layers.len() {
            return;
        }
        let (top, bottom) = (doc.layers[i].clone(), doc.layers[i - 1].clone());
        let r = top.rect().union(&bottom.rect());
        let mut t = top;
        let mut b = bottom.clone();
        t.x -= r.x;
        t.y -= r.y;
        b.x -= r.x;
        b.y -= r.y;
        b.visible = true;
        let img = crate::doc::composite_layers(r.w as u32, r.h as u32, &[&b, &t]);
        doc.checkpoint(tr!("Merge layers", "Mesclar camadas"));
        let mut merged = Layer::new(bottom.name.clone(), img);
        merged.x = r.x;
        merged.y = r.y;
        merged.blend = bottom.blend;
        doc.layers.remove(i);
        doc.layers[i - 1] = merged;
        doc.active = i - 1;
        doc.selected.clear();
    }

    pub fn flip(&mut self, horizontal: bool) {
        if horizontal {
            self.layer_geometry(tr!("Flip", "Espelhar"), image::imageops::flip_horizontal, image::imageops::flip_horizontal, false);
        } else {
            self.layer_geometry(tr!("Flip", "Espelhar"), image::imageops::flip_vertical, image::imageops::flip_vertical, false);
        }
    }

    pub fn rotate90(&mut self, clockwise: bool) {
        if clockwise {
            self.layer_geometry(tr!("Rotate 90°", "Girar 90°"), image::imageops::rotate90, image::imageops::rotate90, true);
        } else {
            self.layer_geometry(tr!("Rotate 90°", "Girar 90°"), image::imageops::rotate270, image::imageops::rotate270, true);
        }
    }

    /// New layer with the selected pixels of the active layer (Ctrl+J), or cut out of it (Ctrl+Shift+J).
    pub fn layer_from_selection(&mut self, cut: bool) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        let Some(sel) = d.selection.clone() else { return };
        let Some(l) = d.active_layer() else { return };
        let r = sel.bounds.intersect(&l.rect());
        if r.is_empty() {
            return;
        }
        let mut img = RgbaImage::new(r.w as u32, r.h as u32);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (dx, dy) = (r.x + x as i32, r.y + y as i32);
            let mut px = l.pixel((dx - l.x) as u32, (dy - l.y) as u32);
            px[3] = (px[3] as f32 * sel.weight(dx, dy)).round() as u8;
            *p = image::Rgba(px);
        }
        let name = if cut { tr!("{} (cut)", "{} (recortada)", l.name) } else { tr!("{} (copy)", "{} (cópia)", l.name) };
        let locked = l.locked;
        d.checkpoint(if cut { tr!("Layer via cut", "Recortar para nova camada") } else { tr!("Layer via copy", "Nova camada da seleção") });
        if cut && !locked {
            clear_selection_pixels(d);
        }
        let mut nl = Layer::new(name, img);
        nl.x = r.x;
        nl.y = r.y;
        d.add_layer(nl);
        d.selected.clear();
    }

    /// The canvas becomes the selected area (its bounding box).
    pub fn crop_to_selection(&mut self) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        let Some(sel) = d.selection.clone() else { return };
        let r = sel.bounds;
        d.checkpoint(tr!("Crop to selection", "Cortar na seleção"));
        for l in &mut d.layers {
            l.x -= r.x;
            l.y -= r.y;
        }
        d.width = r.w as u32;
        d.height = r.h as u32;
        let m = image::imageops::crop_imm(&*sel.mask, r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
        d.selection = Selection::from_mask(m);
        if let Some(t) = self.tab_mut() {
            t.view.needs_fit = true;
        }
    }

    /// Erases everything of the active layer outside the selection.
    pub fn clear_outside_selection(&mut self) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        let Some(inv) = d.selection.as_ref().map(|s| s.inverted()) else { return };
        let Some(inv) = inv else { return };
        d.checkpoint(tr!("Clear outside selection", "Apagar fora da seleção"));
        let keep = d.selection.replace(inv);
        clear_selection_pixels(d);
        d.selection = keep;
    }

    /// Rotates / flips the selected layers around their centre.
    fn layer_geometry(&mut self, label: &str, f: impl Fn(&RgbaImage) -> RgbaImage, g: impl Fn(&image::GrayImage) -> image::GrayImage, swaps: bool) {
        self.settle();
        let Some(d) = self.doc_mut() else { return };
        let idx: Vec<usize> = d.selected_indices().into_iter().filter(|&i| !d.layers[i].locked).collect();
        if idx.is_empty() {
            return;
        }
        d.checkpoint(label);
        for i in idx {
            let l = &mut d.layers[i];
            let (cx, cy) = (l.x + l.width() as i32 / 2, l.y + l.height() as i32 / 2);
            l.map_all(&f, &g);
            if swaps {
                l.x = cx - l.width() as i32 / 2;
                l.y = cy - l.height() as i32 / 2;
            }
        }
    }

    /// Copies the active layer (limited to the selection) to the system clipboard.
    pub fn copy(&mut self, ctx: &egui::Context, cut: bool) {
        let Some(doc) = self.doc_mut() else { return };
        let Some(layer) = doc.active_layer() else { return };
        let lr = layer.rect();
        let region = match &doc.selection {
            Some(s) => s.bounds.intersect(&lr),
            None => lr,
        };
        if region.is_empty() {
            return;
        }
        let mut out = RgbaImage::new(region.w as u32, region.h as u32);
        for (x, y, p) in out.enumerate_pixels_mut() {
            let dx = region.x + x as i32;
            let dy = region.y + y as i32;
            let mut px = layer.pixel((dx - lr.x) as u32, (dy - lr.y) as u32);
            let k = doc.selection.as_ref().map_or(1.0, |s| s.weight(dx, dy));
            px[3] = (px[3] as f32 * k).round() as u8;
            *p = image::Rgba(px);
        }
        ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied([out.width() as usize, out.height() as usize], out.as_raw()));
        if cut {
            doc.checkpoint(tr!("Cut", "Recortar"));
            clear_selection_pixels(doc);
        }
        self.ed.clip = Some((out, region.x, region.y));
    }

    /// Pastes an image as a new layer (or a new document when none is open).
    pub fn paste_image(&mut self, img: RgbaImage) {
        // Pasting what was just copied here keeps it in its original position.
        let pos = match &self.ed.clip {
            Some((c, x, y)) if c.dimensions() == img.dimensions() && c.as_raw() == img.as_raw() => (*x, *y),
            _ => (0, 0),
        };
        match self.doc_mut() {
            Some(doc) => {
                doc.checkpoint(tr!("Paste", "Colar"));
                let mut l = Layer::new(doc.next_layer_name(tr!("Pasted", "Colado")), img);
                l.x = pos.0;
                l.y = pos.1;
                doc.add_layer(l);
            }
            None => self.add_tab(Document::with_layer(tr!("Pasted", "Colado"), Layer::new(tr!("Pasted", "Colado"), img))),
        }
    }

    // ---------------------------------------------------------------- frame

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Files dropped on the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            let had_tab = !self.tabs.is_empty();
            for p in &dropped {
                self.open_path(p, false);
            }
            if had_tab && dropped.len() > 1 {
                self.toast(tr!("{} images added as layers — use \"Arrange as atlas\" to lay them out", "{} imagens adicionadas como camadas — use \"Organizar atlas\" para distribuí-las", dropped.len()));
            }
        }

        // Typing into a text on the canvas takes the keys (single-letter tool keys included);
        // Ctrl shortcuts still go through below.
        self.type_text(ctx);

        // Clipboard events (egui turns Ctrl+C / Ctrl+X / Ctrl+V into these).
        if !ctx.egui_wants_keyboard_input() {
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                match e {
                    egui::Event::Copy => self.copy(ctx, false),
                    egui::Event::Cut => self.copy(ctx, true),
                    egui::Event::PasteImage(img) => {
                        let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                        if let Some(i) = RgbaImage::from_raw(img.width() as u32, img.height() as u32, rgba) {
                            self.paste_image(i);
                        }
                    }
                    egui::Event::Paste(_) => {
                        if let Some((img, _, _)) = self.ed.clip.clone() {
                            self.paste_image(img);
                        }
                    }
                    _ => {}
                }
            }
        }

        if ctx.egui_wants_keyboard_input() || self.dialog.is_some() {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let sc = |m, k| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));

        if sc(cmd_shift, Key::Z) || sc(cmd, Key::Y) {
            self.redo();
        }
        if sc(cmd, Key::Z) {
            self.undo();
        }
        if sc(cmd, Key::N) {
            self.dialog = Some(Dialog::new_document());
        }
        if sc(cmd_shift, Key::I) {
            self.import_dialog();
        }
        if sc(cmd, Key::O) {
            self.open_dialog();
        }
        if sc(cmd_shift, Key::S) {
            self.save(true);
        }
        if sc(cmd, Key::S) {
            self.save(false);
        }
        if sc(Modifiers::COMMAND | Modifiers::ALT, Key::E) {
            self.export_selection();
        }
        if sc(cmd_shift, Key::E) {
            self.export(true);
        }
        if sc(cmd, Key::E) {
            self.export(false);
        }
        if sc(cmd, Key::W) {
            self.close_tab(self.active, false);
        }
        if sc(Modifiers::CTRL, Key::Tab) && !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
        if sc(cmd, Key::A)
            && let Some(d) = self.doc_mut() {
                d.checkpoint(tr!("Select all", "Selecionar tudo"));
                d.selection = Selection::rect(d.width, d.height, d.bounds());
            }
        if sc(cmd, Key::D)
            && let Some(d) = self.doc_mut()
                && d.selection.is_some() {
                    d.checkpoint(tr!("Deselect", "Desmarcar"));
                    d.selection = None;
                }
        if sc(cmd, Key::I) {
            self.invert_selection();
        }
        if sc(cmd_shift, Key::X) {
            self.crop_to_selection();
        }
        if sc(cmd_shift, Key::J) {
            self.layer_from_selection(true);
        }
        if sc(cmd, Key::J) {
            if self.tab().is_some_and(|t| t.doc.selection.is_some()) {
                self.layer_from_selection(false);
            } else {
                self.duplicate_layer();
            }
        }
        if sc(Modifiers::NONE, Key::L) {
            // The lasso lives inside the selection tool now.
            self.ed.tool = Tool::Select;
            self.ed.settings.sel_shape = if self.ed.settings.sel_shape == SelShape::Lasso { SelShape::Polygon } else { SelShape::Lasso };
        }
        if sc(cmd, Key::Num0)
            && let Some(t) = self.tab_mut() {
                t.view.needs_fit = true;
            }
        if sc(cmd, Key::Num1)
            && let Some(t) = self.tab_mut() {
                t.view.zoom = 1.0;
                t.view.pan = egui::Vec2::ZERO;
            }
        if self.ed.lasso.is_empty() && (sc(Modifiers::NONE, Key::Delete) || sc(Modifiers::NONE, Key::Backspace))
            && let Some(d) = self.doc_mut() {
                d.checkpoint(tr!("Delete", "Apagar"));
                clear_selection_pixels(d);
            }
        if sc(Modifiers::NONE, Key::X) {
            std::mem::swap(&mut self.ed.settings.primary, &mut self.ed.settings.secondary);
        }
        if sc(Modifiers::NONE, Key::OpenBracket) {
            self.ed.settings.brush_size = (self.ed.settings.brush_size / 1.2).max(1.0);
        }
        if sc(Modifiers::NONE, Key::CloseBracket) {
            self.ed.settings.brush_size = (self.ed.settings.brush_size * 1.2).min(1000.0);
        }
        if sc(Modifiers::SHIFT, Key::T) {
            self.ed.settings.tile_preview = !self.ed.settings.tile_preview;
        }
        if sc(cmd, Key::T) {
            self.ed.tool = Tool::Transform;
        }
        if sc(cmd, Key::Quote) {
            self.ed.settings.grid_show = !self.ed.settings.grid_show;
        }
        for t in Tool::ALL {
            if sc(Modifiers::NONE, t.key()) {
                self.ed.tool = t;
            }
        }
    }

    /// Keys for the text being typed on the canvas. Returns true when they were taken.
    fn type_text(&mut self, ctx: &egui::Context) -> bool {
        use egui::Event;
        let Some(mut caret) = self.ed.text_caret else { return false };
        if self.ed.tool != Tool::Text || ctx.egui_wants_keyboard_input() || self.dialog.is_some() {
            return false;
        }
        let gesture = self.ed.gesture;
        let Some(d) = self.doc_mut() else { return false };
        let Some(i) = d.layers.iter().position(|l| l.id == caret.layer && l.text.is_some()) else { return false };
        let t = d.layers[i].text.clone().unwrap();
        let mut chars: Vec<char> = t.content.chars().collect();
        caret.pos = caret.pos.min(chars.len());
        let (mut changed, mut done) = (false, false);
        // Start / end of the line around the cursor.
        let line_start = |c: &[char], p: usize| c[..p].iter().rposition(|&ch| ch == '\n').map_or(0, |k| k + 1);
        let line_end = |c: &[char], p: usize| c[p..].iter().position(|&ch| ch == '\n').map_or(c.len(), |k| p + k);
        let events = ctx.input(|i| i.events.clone());
        for e in &events {
            let mut insert = |s: &str, caret: &mut crate::canvas::TextCaret, chars: &mut Vec<char>| {
                if caret.all {
                    chars.clear();
                    caret.pos = 0;
                    caret.all = false;
                }
                for ch in s.chars().filter(|ch| *ch == '\n' || !ch.is_control()) {
                    chars.insert(caret.pos, ch);
                    caret.pos += 1;
                }
                changed = true;
            };
            match e {
                Event::Text(s) | Event::Paste(s) => insert(s, &mut caret, &mut chars),
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let all = std::mem::take(&mut caret.all);
                    match key {
                        Key::Backspace | Key::Delete if all => {
                            chars.clear();
                            caret.pos = 0;
                            changed = true;
                        }
                        Key::Backspace if caret.pos > 0 => {
                            caret.pos -= 1;
                            chars.remove(caret.pos);
                            changed = true;
                        }
                        Key::Delete if caret.pos < chars.len() => {
                            chars.remove(caret.pos);
                            changed = true;
                        }
                        Key::Enter if modifiers.command => done = true,
                        Key::Enter => {
                            caret.all = all;
                            insert("\n", &mut caret, &mut chars);
                        }
                        Key::Escape => done = true,
                        Key::ArrowLeft => caret.pos = if all { 0 } else { caret.pos.saturating_sub(1) },
                        Key::ArrowRight => caret.pos = if all { chars.len() } else { (caret.pos + 1).min(chars.len()) },
                        Key::Home => caret.pos = line_start(&chars, caret.pos),
                        Key::End => caret.pos = line_end(&chars, caret.pos),
                        Key::ArrowUp | Key::ArrowDown => {
                            // Same column on the line above / below.
                            let s0 = line_start(&chars, caret.pos);
                            let col = caret.pos - s0;
                            if *key == Key::ArrowUp && s0 > 0 {
                                let prev = line_start(&chars, s0 - 1);
                                caret.pos = (prev + col).min(s0 - 1);
                            } else if *key == Key::ArrowDown {
                                let e0 = line_end(&chars, caret.pos);
                                if e0 < chars.len() {
                                    caret.pos = (e0 + 1 + col).min(line_end(&chars, e0 + 1));
                                }
                            }
                        }
                        Key::A if modifiers.command => caret.all = true,
                        _ => caret.all = all,
                    }
                }
                _ => {}
            }
        }
        // The keys were for the text: no tool shortcuts, no image paste. Ctrl shortcuts
        // (undo, save…) still work.
        ctx.input_mut(|inp| {
            inp.events.retain(|e| match e {
                Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => false,
                Event::Key { key, modifiers, .. } => modifiers.command && !matches!(key, Key::A | Key::Enter | Key::Backspace | Key::Delete),
                _ => true,
            })
        });
        if changed {
            d.checkpoint_merge(tr!("Type text", "Digitar texto"), gesture);
            let l = &mut d.layers[i];
            if let Some(t) = &mut l.text {
                t.content = chars.iter().collect();
            }
            l.refresh();
        }
        self.ed.text_caret = (!done).then_some(caret);
        true
    }

    pub fn invert_selection(&mut self) {
        if let Some(d) = self.doc_mut() {
            d.checkpoint(tr!("Invert selection", "Inverter seleção"));
            d.selection = match &d.selection {
                Some(s) => s.inverted(),
                None => Selection::rect(d.width, d.height, d.bounds()),
            };
        }
    }

    pub fn duplicate_layer(&mut self) {
        self.settle();
        if let Some(d) = self.doc_mut()
            && let Some(l) = d.active_layer().cloned() {
                d.checkpoint(tr!("Duplicate layer", "Duplicar camada"));
                let mut c = l;
                c.id = crate::doc::next_id();
                c.name = tr!("{} copy", "{} cópia", c.name);
                c.touch();
                d.add_layer(c);
                d.selected.clear();
            }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let has_doc = !self.tabs.is_empty();
        // Empty space of the bar moves the window (it has no system title bar); double click maximizes.
        let bar = ui.interact(ui.max_rect(), ui.scope_id().with("title-drag"), egui::Sense::click_and_drag());
        if bar.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if bar.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(RichText::new(format!("{} TexFlow", icon::STACK)).strong().color(theme::ACCENT));
            ui.add_space(8.0);
            ui.menu_button(tr!("File", "Arquivo"), |ui| {
                if ui.add(egui::Button::new(tr!("{} New…", "{} Novo…", icon::FILE_PLUS)).shortcut_text("Ctrl+N")).clicked() {
                    self.dialog = Some(Dialog::new_document());
                }
                if ui.add(egui::Button::new(tr!("{} Open…", "{} Abrir…", icon::FOLDER_OPEN)).shortcut_text("Ctrl+O")).clicked() {
                    self.open_dialog();
                }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Import as layers…", "{} Importar como camadas…", icon::IMAGE)).shortcut_text("Ctrl+Shift+I")).clicked() {
                    self.import_dialog();
                }
                if ui.button(tr!("{} Pack channels (ORM, masks)…", "{} Empacotar canais (ORM, máscaras)…", icon::STACK_SIMPLE)).on_hover_text(tr!("Combines grayscale maps (AO, roughness, metallic…) into one file, one per channel", "Junta mapas P&B (AO, roughness, metallic…) num só arquivo, um em cada canal")).clicked() {
                    self.dialog = Some(Dialog::pack(self.tab().map(|t| &t.doc)));
                }
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Save", "{} Salvar", icon::FLOPPY_DISK)).shortcut_text("Ctrl+S")).clicked() {
                    self.save(false);
                }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("Save as…", "Salvar como…")).shortcut_text("Ctrl+Shift+S")).clicked() {
                    self.save(true);
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.ed.settings.autosave, tr!("Autosave every", "Salvar automaticamente a cada")).on_hover_text(tr!(
                        "Keeps a copy of the documents with unsaved changes. If TexFlow closes without saving them (crash, power cut), it offers them back the next time it opens. Your files are not changed.",
                        "Guarda uma cópia dos documentos com alterações não salvas. Se o TexFlow fechar sem salvar (travou, acabou a luz), ele oferece recuperar na próxima vez que abrir. Seus arquivos não são alterados."
                    ));
                    ui.add_enabled_ui(self.ed.settings.autosave, |ui| {
                        egui::ComboBox::from_id_salt("autosave-min")
                            .selected_text(tr!("{} min", "{} min", self.ed.settings.autosave_minutes))
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                for m in [1, 3, 5, 10] {
                                    ui.selectable_value(&mut self.ed.settings.autosave_minutes, m, tr!("{} min", "{} min", m));
                                }
                            });
                    });
                });
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Export image…", "{} Exportar imagem…", icon::EXPORT)).shortcut_text("Ctrl+E")).clicked() {
                    self.export(false);
                }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("Export active layer…", "Exportar camada ativa…")).shortcut_text("Ctrl+Shift+E")).clicked() {
                    self.export(true);
                }
                if ui
                    .add_enabled(has_doc, egui::Button::new(tr!("{} Export selection…", "{} Exportar seleção…", icon::SELECTION)).shortcut_text("Ctrl+Alt+E"))
                    .on_hover_text(tr!("The selected area of the image; with no selection, the selected layers", "A área selecionada da imagem; sem seleção, as camadas selecionadas"))
                    .clicked()
                {
                    self.export_selection();
                }
                ui.horizontal(|ui| {
                    ui.label(tr!("JPG quality", "Qualidade JPG"));
                    ui.add(egui::Slider::new(&mut self.ed.settings.jpeg_quality, 50..=100));
                });
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("Close tab", "Fechar aba")).shortcut_text("Ctrl+W")).clicked() {
                    self.close_tab(self.active, false);
                }
            });

            ui.menu_button(tr!("Edit", "Editar"), |ui| {
                let (undo, redo) = self
                    .tab()
                    .map(|t| (t.doc.undo_label().map(str::to_owned), t.doc.redo_label().map(str::to_owned)))
                    .unwrap_or_default();
                let u = undo.as_deref().map_or(tr!("Undo", "Desfazer").to_owned(), |l| tr!("Undo: {l}", "Desfazer: {l}";));
                if ui.add_enabled(undo.is_some(), egui::Button::new(format!("{} {u}", icon::ARROW_COUNTER_CLOCKWISE)).shortcut_text("Ctrl+Z")).clicked() {
                    self.undo();
                }
                let r = redo.as_deref().map_or(tr!("Redo", "Refazer").to_owned(), |l| tr!("Redo: {l}", "Refazer: {l}";));
                if ui.add_enabled(redo.is_some(), egui::Button::new(format!("{} {r}", icon::ARROW_CLOCKWISE)).shortcut_text("Ctrl+Y")).clicked() {
                    self.redo();
                }
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Cut", "{} Recortar", icon::SCISSORS)).shortcut_text("Ctrl+X")).clicked() {
                    self.copy(ui.ctx(), true);
                }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Copy", "{} Copiar", icon::COPY)).shortcut_text("Ctrl+C")).clicked() {
                    self.copy(ui.ctx(), false);
                }
                ui.label(RichText::new(tr!("Paste: Ctrl+V (images from any program)", "Colar: Ctrl+V (imagens de qualquer programa)")).small().color(theme::TEXT_DIM));
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Fill with primary color", "{} Preencher com a cor primária", icon::PAINT_BUCKET))).clicked() {
                    let c = self.ed.settings.primary;
                    if let Some(d) = self.doc_mut() {
                        d.checkpoint(tr!("Fill", "Preencher"));
                        fill_selection(d, c);
                    }
                }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("{} Delete contents", "{} Apagar conteúdo", icon::TRASH)).shortcut_text("Del")).clicked()
                    && let Some(d) = self.doc_mut() {
                        d.checkpoint(tr!("Delete", "Apagar"));
                        clear_selection_pixels(d);
                    }
            });

            ui.menu_button(tr!("Select", "Seleção"), |ui| {
                ui.add_enabled_ui(has_doc, |ui| {
                    if ui.add(egui::Button::new(tr!("{} Select all", "{} Selecionar tudo", icon::SELECTION_ALL)).shortcut_text("Ctrl+A")).clicked()
                        && let Some(d) = self.doc_mut() {
                            d.checkpoint(tr!("Select all", "Selecionar tudo"));
                            d.selection = Selection::rect(d.width, d.height, d.bounds());
                        }
                    if ui.add(egui::Button::new(tr!("Deselect", "Desmarcar")).shortcut_text("Ctrl+D")).clicked()
                        && let Some(d) = self.doc_mut() {
                            d.checkpoint(tr!("Deselect", "Desmarcar"));
                            d.selection = None;
                        }
                    if ui.add(egui::Button::new(tr!("Invert selection", "Inverter seleção")).shortcut_text("Ctrl+I")).clicked() {
                        self.invert_selection();
                    }
                    if ui.button(tr!("Select from layer alpha", "Selecionar pelo alpha da camada")).clicked()
                        && let Some(d) = self.doc_mut() {
                            select_from_alpha(d);
                        }
                    ui.separator();
                    let has_sel = self.tab().is_some_and(|t| t.doc.selection.is_some());
                    ui.add_enabled_ui(has_sel, |ui| {
                        if ui.add(egui::Button::new(tr!("{} Layer via copy", "{} Nova camada com a seleção", icon::COPY_SIMPLE)).shortcut_text("Ctrl+J")).clicked() {
                            self.layer_from_selection(false);
                        }
                        if ui.add(egui::Button::new(tr!("{} Layer via cut", "{} Recortar para nova camada", icon::SCISSORS)).shortcut_text("Ctrl+Shift+J")).clicked() {
                            self.layer_from_selection(true);
                        }
                        if ui.add(egui::Button::new(tr!("{} Crop canvas to selection", "{} Cortar a tela na seleção", icon::CROP)).shortcut_text("Ctrl+Shift+X")).on_hover_text(tr!("The image keeps only the selected area", "A imagem passa a ter só a área selecionada")).clicked() {
                            self.crop_to_selection();
                        }
                        if ui.button(tr!("Clear outside selection", "Apagar fora da seleção")).clicked() {
                            self.clear_outside_selection();
                        }
                    })
                    .response
                    .on_disabled_hover_text(tr!("Make a selection first (M)", "Faça uma seleção primeiro (M)"));
                });
            });

            ui.menu_button(tr!("Image", "Imagem"), |ui| {
                ui.add_enabled_ui(has_doc, |ui| {
                    if ui.button(tr!("{} Image adjustments…", "{} Ajustes de imagem…", icon::SLIDERS_HORIZONTAL)).clicked() {
                        self.dialog = dialogs::open_adjust(self);
                    }
                    ui.menu_button(tr!("{} Adjustment presets", "{} Presets de ajuste", icon::BOOKMARK_SIMPLE), |ui| panels::preset_menu(self, ui));
                    if ui.button(tr!("{} Remove background by color…", "{} Remover fundo por cor…", icon::MAGIC_WAND)).clicked() {
                        self.dialog = dialogs::open_color_to_alpha(self);
                    }
                    if ui.button(tr!("{} Make seamless texture…", "{} Criar textura seamless…", icon::INFINITY)).clicked() {
                        self.dialog = dialogs::open_seamless(self);
                    }
                    ui.separator();
                    if ui.button(tr!("{} Arrange as atlas…", "{} Organizar como atlas…", icon::SQUARES_FOUR)).clicked() {
                        self.dialog = self.tab().map(|t| Dialog::atlas(&t.doc));
                    }
                    if ui.button(tr!("{} Repeat / clone (tile)…", "{} Repetir / clonar (tile)…", icon::REPEAT)).clicked() {
                        self.dialog = self.tab().map(|t| Dialog::repeat(&t.doc, self.active));
                    }
                    ui.separator();
                    if ui.button(tr!("{} Image size…", "{} Redimensionar imagem…", icon::CORNERS_OUT)).clicked() {
                        self.dialog = self.tab().map(|t| Dialog::resize_image(&t.doc));
                    }
                    if ui.button(tr!("Canvas size…", "Tamanho da tela…")).clicked() {
                        self.dialog = self.tab().map(|t| Dialog::canvas_size(&t.doc));
                    }
                    if ui.button(tr!("Fit canvas to layers", "Ajustar tela às camadas")).clicked()
                        && let Some(d) = self.doc_mut() {
                            fit_canvas_to_layers(d);
                        }
                    let has_sel = self.tab().is_some_and(|t| t.doc.selection.is_some());
                    if ui.add_enabled(has_sel, egui::Button::new(tr!("{} Crop canvas to selection", "{} Cortar a tela na seleção", icon::CROP)).shortcut_text("Ctrl+Shift+X")).on_disabled_hover_text(tr!("Make a selection first (M)", "Faça uma seleção primeiro (M)")).clicked() {
                        self.crop_to_selection();
                    }
                    ui.separator();
                    ui.label(RichText::new(tr!("Active layer", "Camada ativa")).small().color(theme::TEXT_DIM));
                    if ui.button(tr!("{} Transform (scale / rotate)", "{} Transformar (escala / rotação)", icon::BOUNDING_BOX)).clicked() {
                        self.ed.tool = Tool::Transform;
                    }
                    if ui.button(tr!("{} Rotate 90° clockwise", "{} Girar 90° horário", icon::ARROW_CLOCKWISE)).clicked() {
                        self.rotate90(true);
                    }
                    if ui.button(tr!("{} Rotate 90° counterclockwise", "{} Girar 90° anti-horário", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                        self.rotate90(false);
                    }
                    if ui.button(tr!("{} Flip horizontal", "{} Espelhar na horizontal", icon::FLIP_HORIZONTAL)).clicked() {
                        self.flip(true);
                    }
                    if ui.button(tr!("{} Flip vertical", "{} Espelhar na vertical", icon::FLIP_VERTICAL)).clicked() {
                        self.flip(false);
                    }
                    if ui.button(tr!("Offset by half (check seams)", "Deslocar metade (checar emendas)")).clicked()
                        && let Some(d) = self.doc_mut()
                            && let Some(l) = d.active_layer() {
                                let img = crate::ops::seamless::offset_wrap(&l.image, l.width() as i32 / 2, l.height() as i32 / 2);
                                d.checkpoint(tr!("Offset by half", "Deslocar metade"));
                                let l = d.active_layer_mut().unwrap();
                                *l.image_mut() = img;
                                l.touch();
                            }
                });
            });

            ui.menu_button(tr!("Channels", "Canais"), |ui| {
                ui.add_enabled_ui(has_doc, |ui| {
                    ui.label(RichText::new(tr!("Extract channel from active layer", "Extrair canal da camada ativa")).small().color(theme::TEXT_DIM));
                    for ch in crate::ops::channels::Channel::ALL {
                        if ui.button(format!("{} {}", icon::DROP, ch.label())).clicked()
                            && let Some(d) = self.doc_mut() {
                                extract_channel(d, ch);
                            }
                    }
                    ui.separator();
                    if ui.button(tr!("{} Pack channels (ORM, masks)…", "{} Empacotar canais (ORM, máscaras)…", icon::STACK_SIMPLE)).clicked() {
                        self.dialog = Some(Dialog::pack(self.tab().map(|t| &t.doc)));
                    }
                });
            });

            ui.menu_button(tr!("View", "Exibir"), |ui| {
                ui.label(RichText::new(tr!("Only changes the display, not the texture", "Só muda a tela, não a textura")).small().color(theme::TEXT_DIM));
                ui.checkbox(&mut self.ed.settings.tile_preview, tr!("Tiled preview  [Shift+T]", "Prévia repetida (tile)  [Shift+T]"));
                ui.checkbox(&mut self.ed.settings.show_guides, tr!("Snap and blocking guides while moving", "Guias de encaixe e bloqueio ao mover"));
                ui.checkbox(&mut self.ed.settings.clip_outside, tr!("Hide what lies outside the canvas", "Esconder o que fica fora da tela"));
                ui.checkbox(&mut self.ed.settings.show_preview, tr!("Texture preview in the corner", "Prévia da textura no canto"));
                // Number fields inside: only a click outside closes it.
                egui::containers::menu::SubMenuButton::new(tr!("{} Grid", "{} Grade", icon::GRID_NINE))
                    .config(crate::panels::sticky_menu())
                    .ui(ui, |ui| crate::panels::grid_settings(ui, &mut self.ed.settings));
                ui.checkbox(&mut self.ed.settings.mask_overlay, tr!("Show the mask in red while painting it", "Mostrar máscara em vermelho ao pintá-la"));
                ui.checkbox(&mut self.ed.settings.smooth_zoom, tr!("Smooth display (anti-aliasing)", "Anti-aliasing da visualização"))
                    .on_hover_text(tr!("Only changes how the image looks on screen at high zoom. The texture and the export are not affected.", "Só muda como a imagem aparece na tela com zoom alto. Não altera a textura nem a exportação."));
                ui.menu_button(tr!("{} Transparency background", "{} Fundo da transparência", icon::CHECKERBOARD), |ui| {
                    for b in CanvasBg::ALL {
                        ui.radio_value(&mut self.ed.settings.canvas_bg, b, b.label());
                    }
                });
                ui.menu_button(tr!("{} Layers panel", "{} Painel de camadas", icon::SIDEBAR_SIMPLE), |ui| {
                    for d in Dock::ALL {
                        ui.radio_value(&mut self.ed.settings.layers_dock, d, d.label());
                    }
                });
                ui.menu_button(format!("{} {}", icon::GLOBE, tr!("Language", "Idioma")), |ui| {
                    language_picker(ui, &mut self.ed.settings);
                });
                ui.checkbox(&mut self.ed.settings.warn_rasterize, tr!("Warn before painting turns a shape or text into pixels", "Avisar antes de pintar transformar forma ou texto em pixels"));
                ui.separator();
                if ui.add_enabled(has_doc, egui::Button::new(tr!("Fit to screen", "Enquadrar")).shortcut_text("Ctrl+0")).clicked()
                    && let Some(t) = self.tab_mut() {
                        t.view.needs_fit = true;
                    }
                if ui.add_enabled(has_doc, egui::Button::new(tr!("Actual size (100%)", "Tamanho real (100%)")).shortcut_text("Ctrl+1")).clicked()
                    && let Some(t) = self.tab_mut() {
                        t.view.zoom = 1.0;
                        t.view.pan = egui::Vec2::ZERO;
                    }
            });

            ui.menu_button(tr!("Help", "Ajuda"), |ui| {
                if ui.button(tr!("{} TexFlow on GitHub", "{} TexFlow no GitHub", icon::GITHUB_LOGO)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(crate::update::REPO_URL));
                }
                let checking = self.checker.is_some();
                let label = if checking { tr!("{} Checking…", "{} Procurando…", icon::ARROWS_CLOCKWISE) } else { tr!("{} Check for updates", "{} Procurar atualizações", icon::ARROWS_CLOCKWISE) };
                if ui.add_enabled(!checking, egui::Button::new(label)).clicked() {
                    self.check_for_updates();
                }
                ui.checkbox(&mut self.ed.settings.check_updates, tr!("Look for updates when TexFlow opens", "Procurar atualizações ao abrir o TexFlow"));
                ui.separator();
                ui.label(RichText::new(format!("TexFlow {}", crate::update::current())).small().color(theme::TEXT_DIM));
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                window_buttons(ui);
                ui.add_space(10.0);
                // A new version: highlighted until it is installed.
                let pill = |ui: &mut egui::Ui, text: String, tip: &str| {
                    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(theme::ACCENT).corner_radius(12).min_size(egui::vec2(0.0, 24.0)))
                        .on_hover_text(tip)
                        .clicked()
                };
                if let Some(rel) = self.update_installed.clone() {
                    if pill(ui, tr!("{} Restart to update", "{} Reiniciar para atualizar", icon::ARROWS_CLOCKWISE), &tr!("TexFlow {} is installed", "O TexFlow {} já está instalado", rel.version)) {
                        self.dialog = Some(Dialog::update(rel, dialogs::UpdateStage::Ready));
                    }
                } else if let Some(rel) = self.update.clone()
                    && pill(ui, tr!("{} New version {}", "{} Nova versão {}", icon::ARROW_CIRCLE_UP, rel.version), tr!("Click to see what is new and update", "Clique para ver as novidades e atualizar"))
                {
                    self.dialog = Some(Dialog::update(rel, dialogs::UpdateStage::Info));
                }
            });
        });
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for t in &mut self.toasts {
            if t.until.is_nan() {
                t.until = now + if t.error { 6.0 } else { 3.0 };
            }
        }
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-300.0, -40.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                for t in &self.toasts {
                    egui::Frame::new()
                        .fill(theme::SURFACE_HI)
                        .stroke(egui::Stroke::new(1.0, if t.error { theme::DANGER } else { theme::BORDER }))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            let (ic, col) = if t.error { (icon::WARNING_CIRCLE, theme::DANGER) } else { (icon::CHECK_CIRCLE, theme::SUCCESS) };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(ic).color(col));
                                ui.label(&t.text);
                            });
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

// ---------------------------------------------------------------- document helpers

/// Weight of the selection at a layer pixel (1 when nothing is selected).
pub fn layer_weight<'a>(sel: &'a Option<Selection>, lx: i32, ly: i32) -> impl Fn(u32, u32) -> f32 + Sync + 'a {
    move |x, y| match sel {
        Some(s) => s.weight(x as i32 + lx, y as i32 + ly),
        None => 1.0,
    }
}

pub fn clear_selection_pixels(d: &mut Document) {
    let sel = d.selection.clone();
    let Some(l) = d.active_layer_mut() else { return };
    let (lx, ly) = (l.x, l.y);
    let w = layer_weight(&sel, lx, ly);
    for (x, y, p) in l.image_mut().enumerate_pixels_mut() {
        let k = w(x, y);
        p.0[3] = (p.0[3] as f32 * (1.0 - k)).round() as u8;
    }
    l.touch();
}

pub fn fill_selection(d: &mut Document, color: [u8; 4]) {
    let sel = d.selection.clone();
    let Some(l) = d.active_layer_mut() else { return };
    let w = layer_weight(&sel, l.x, l.y);
    let keep = l.alpha_locked;
    with_alpha_lock(l.image_mut(), keep, |img| crate::ops::paint::fill(img, color, &w));
    l.touch();
}

/// Runs `f` on the pixels; with `keep_alpha` the alpha of every pixel is put back afterwards
/// (only the colour changes: recolouring an icon keeps its shape).
pub fn with_alpha_lock<R>(img: &mut RgbaImage, keep_alpha: bool, f: impl FnOnce(&mut RgbaImage) -> R) -> R {
    if !keep_alpha {
        return f(img);
    }
    let alpha: Vec<u8> = img.pixels().map(|p| p.0[3]).collect();
    let r = f(img);
    for (p, a) in img.pixels_mut().zip(alpha) {
        p.0[3] = a;
    }
    r
}

pub fn select_from_alpha(d: &mut Document) {
    let Some(l) = d.active_layer() else { return };
    let mut m = image::GrayImage::new(d.width, d.height);
    for (x, y, p) in l.image.enumerate_pixels() {
        let dx = x as i32 + l.x;
        let dy = y as i32 + l.y;
        if dx >= 0 && dy >= 0 && dx < d.width as i32 && dy < d.height as i32 {
            m.put_pixel(dx as u32, dy as u32, image::Luma([p.0[3]]));
        }
    }
    d.checkpoint(tr!("Select from alpha", "Selecionar pelo alpha"));
    d.selection = Selection::from_mask(m);
}

pub fn extract_channel(d: &mut Document, ch: crate::ops::channels::Channel) {
    let Some(l) = d.active_layer() else { return };
    let img = crate::ops::channels::extract(&l.image, ch);
    let mut nl = Layer::new(format!("{} ({})", l.name, ch.short()), img);
    nl.x = l.x;
    nl.y = l.y;
    d.checkpoint(tr!("Extract channel", "Extrair canal"));
    d.add_layer(nl);
}

pub fn fit_canvas_to_layers(d: &mut Document) {
    let r = d.layers.iter().filter(|l| l.visible).fold(IRect::new(0, 0, 0, 0), |acc, l| acc.union(&l.rect()));
    if r.is_empty() {
        return;
    }
    d.checkpoint(tr!("Fit canvas", "Ajustar tela"));
    for l in &mut d.layers {
        l.x -= r.x;
        l.y -= r.y;
    }
    d.width = r.w as u32;
    d.height = r.h as u32;
    d.selection = None;
}

impl eframe::App for TexFlowApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_confirmed && self.tabs.iter().any(|t| t.doc.dirty) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ConfirmQuit);
        }

        if ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) {
            self.ed.gesture += 1;
        }
        self.handle_input(&ctx);
        self.poll_update(&ctx);
        self.autosave(&ctx);

        egui::Panel::top("menu")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("tabs")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 0 }))
            .show(ui, |ui| panels::tab_strip(self, ui));
        if !self.tabs.is_empty() {
            egui::Panel::top("options").frame(theme::panel_frame(6)).show(ui, |ui| panels::options_bar(self, ui));
        }
        egui::Panel::bottom("status").frame(theme::panel_frame(4)).show(ui, |ui| panels::status_bar(self, ui));
        egui::Panel::left("tools").resizable(false).exact_size(52.0).frame(theme::panel_frame(6)).show(ui, |ui| panels::toolbar(self, ui));
        if !self.tabs.is_empty() {
            match self.ed.settings.layers_dock {
                Dock::Right => {
                    egui::Panel::right("layers-panel-v2").resizable(true).default_size(410.0).min_size(240.0).max_size(640.0).frame(theme::panel_frame(10)).show(ui, |ui| panels::layers_panel(self, ui));
                }
                Dock::Left => {
                    egui::Panel::left("layers-panel-left-v2").resizable(true).default_size(410.0).min_size(240.0).max_size(640.0).frame(theme::panel_frame(10)).show(ui, |ui| panels::layers_panel(self, ui));
                }
                Dock::Floating => {}
            }
        }
        let canvas_resp = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                // Windows like "Ajustes de imagem" float above the canvas: zoom and pan still work,
                // but the tools wait until they are closed.
                let blocked = self.dialog.as_ref().map(|d| if d.is_modal() { canvas::Blocked::All } else { canvas::Blocked::Tools });
                match self.tabs.get_mut(self.active) {
                    Some(tab) => Some(canvas::show(ui, tab, &mut self.ed, blocked.unwrap_or(canvas::Blocked::No))),
                    None => {
                        if let Some(a) = panels::welcome(ui, &mut self.ed.settings) {
                            match a {
                                panels::WelcomeAction::New => self.dialog = Some(Dialog::new_document()),
                                panels::WelcomeAction::Open => self.open_dialog(),
                            }
                        }
                        None
                    }
                }
            })
            .inner;
        if let Some(r) = canvas_resp.filter(|_| self.dialog.is_none()) {
            r.context_menu(|ui| panels::layer_menu(self, ui));
        }

        if !self.tabs.is_empty() && self.ed.settings.layers_dock == Dock::Floating {
            let mut open = true;
            let mut win = egui::Window::new(tr!("{} Layers", "{} Camadas", icon::STACK))
                .id(egui::Id::unique("layers-window"))
                .open(&mut open)
                .default_pos(ctx.content_rect().right_top() + egui::vec2(-320.0, 130.0))
                .default_size([410.0, 680.0])
                .min_width(240.0)
                .resizable(true);
            if let Some(p) = self.ed.float_pos.take() {
                win = win.current_pos(p);
            }
            let resp = win.show(&ctx, |ui| panels::layers_panel(self, ui));
            if !open {
                self.ed.settings.layers_dock = Dock::Right;
            }
            // Drag the window to the left or right edge to dock it again.
            let dragging = resp.as_ref().is_some_and(|r| r.response.dragged()) || (self.ed.dock_drag && ctx.input(|i| i.pointer.primary_down()));
            let zone = dock_zone(&ctx);
            if dragging {
                self.ed.dock_drag = true;
                draw_dock_zones(&ctx, zone);
            } else if self.ed.dock_drag {
                self.ed.dock_drag = false;
                if let Some(d) = zone {
                    self.ed.settings.layers_dock = d;
                }
            }
        }

        if let Some(id) = self.ed.rasterize_prompt.take()
            && self.dialog.is_none()
        {
            self.dialog = Some(Dialog::Rasterize { layer: id, dont_ask: false });
        }
        dialogs::show(self, &ctx);
        if self.ed.presets_open {
            let mut open = true;
            egui::Window::new(tr!("{} Adjustment presets", "{} Presets de ajuste", icon::BOOKMARK_SIMPLE))
                .id(egui::Id::unique("presets-window"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_pos(ctx.content_rect().right_top() + egui::vec2(-640.0, 140.0))
                .show(&ctx, |ui| panels::preset_menu(self, ui));
            self.ed.presets_open &= open;
        }
        self.toasts(&ctx);
        resize_edges(&ctx);

        // Partial texture uploads of this frame are done.
        if let Some(t) = self.tabs.get_mut(self.active) {
            for l in &mut t.doc.layers {
                l.dirty = None;
            }
        }

        // Forget textures of layers that no longer exist.
        self.ed.textures.set_smooth(self.ed.settings.smooth_zoom);
        let alive: std::collections::HashSet<u64> = self.tabs.iter().flat_map(|t| t.doc.layers.iter().map(|l| l.id)).collect();
        self.ed.textures.retain(&alive);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SETTINGS_KEY, &self.ed.settings);
    }

    /// Closed normally (everything saved, or the user chose not to): no copies to offer back.
    fn on_exit(&mut self) {
        if let Some(j) = self.autosave_job.take() {
            let _ = j.join();
        }
        if let Some(r) = self.recovery.take() {
            r.end();
        }
    }
}

impl TexFlowApp {
    /// Answer of the update check.
    fn poll_update(&mut self, ctx: &egui::Context) {
        if let Some(c) = &mut self.checker {
            match c.poll() {
                None => ctx.request_repaint_after(std::time::Duration::from_millis(300)),
                Some(r) => {
                    let manual = c.manual;
                    self.checker = None;
                    match r {
                        Ok(rel) if crate::update::is_newer(&rel.version, crate::update::current()) => {
                            if self.update_installed.as_ref().is_none_or(|i| i.version != rel.version) {
                                self.update = Some(rel);
                                if manual && self.dialog.is_none() {
                                    self.update_shown = true;
                                    self.dialog = Some(Dialog::update(self.update.clone().unwrap(), dialogs::UpdateStage::Info));
                                }
                            }
                        }
                        Ok(_) if manual => self.toast(tr!("You have the latest version ({})", "Você está com a versão mais recente ({})", crate::update::current())),
                        Err(e) if manual => self.error(tr!("Could not check for updates: {e:#}", "Não deu para procurar atualizações: {e:#}";)),
                        _ => {}
                    }
                }
            }
        }
        // On the welcome screen the news opens by itself, once.
        if !self.update_shown
            && self.tabs.is_empty()
            && self.dialog.is_none()
            && let Some(rel) = &self.update
        {
            self.update_shown = true;
            self.dialog = Some(Dialog::update(rel.clone(), dialogs::UpdateStage::Info));
        }
    }

    pub fn check_for_updates(&mut self) {
        if self.checker.is_none() {
            self.checker = Some(crate::update::Checker::start(true));
        }
    }

    /// Writes copies of the documents with unsaved changes every few minutes (in the background).
    fn autosave(&mut self, ctx: &egui::Context) {
        let Some(session) = &self.recovery else { return };
        let busy = self.autosave_job.as_ref().is_some_and(|j| !j.is_finished());
        // Saved or closed: their copies go (not while a copy is being written).
        if !busy {
            for t in &mut self.tabs {
                if (!t.doc.dirty || !self.ed.settings.autosave) && t.autosaved.take().is_some() {
                    session.remove(t.recovery_id);
                }
            }
        }
        if !self.ed.settings.autosave || !self.tabs.iter().any(|t| t.doc.dirty && t.autosaved != Some(t.doc.edits)) {
            return;
        }
        let now = ctx.input(|i| i.time);
        let due = self.last_autosave + self.ed.settings.autosave_minutes.max(1) as f64 * 60.0;
        if now < due {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
            return;
        }
        // Not in the middle of a stroke or of a dialog.
        if busy || self.dialog.is_some() || ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            return;
        }
        self.last_autosave = now;
        let dir = session.dir().to_owned();
        let jobs: Vec<(u64, Document)> = self
            .tabs
            .iter_mut()
            .filter(|t| t.doc.dirty && t.autosaved != Some(t.doc.edits))
            .map(|t| {
                t.autosaved = Some(t.doc.edits);
                (t.recovery_id, t.doc.copy_for_save())
            })
            .collect();
        self.autosave_job = Some(std::thread::spawn(move || {
            for (id, d) in jobs {
                let _ = crate::recovery::Session::write(&dir, id, &d);
            }
        }));
    }

    pub fn confirm_quit(&mut self, ctx: &egui::Context) {
        self.quit_confirmed = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Minimize / maximize / close, drawn by TexFlow (the window has no system title bar).
fn window_buttons(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing.x = 0.0;
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let btn = |ui: &mut egui::Ui, ic: &str, danger: bool| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(44.0, 28.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, if danger { theme::DANGER } else { theme::SURFACE_HI });
        }
        let col = if resp.hovered() && danger { Color32::WHITE } else { theme::TEXT };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic, egui::FontId::proportional(15.0), col);
        resp
    };
    if btn(ui, icon::X, true).on_hover_text(tr!("Close", "Fechar")).clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    let (ic, tip) = if maximized { (icon::CORNERS_IN, tr!("Restore", "Restaurar")) } else { (icon::SQUARE, tr!("Maximize", "Maximizar")) };
    if btn(ui, ic, false).on_hover_text(tip).clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    }
    if btn(ui, icon::MINUS, false).on_hover_text(tr!("Minimize", "Minimizar")).clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
}

/// Without a system frame the window edges must start the resize themselves.
fn resize_edges(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let m = 5.0;
    let (l, rt, t, b) = (p.x - r.left() < m, r.right() - p.x < m, p.y - r.top() < m, r.bottom() - p.y < m);
    use egui::ResizeDirection as D;
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => Some(D::NorthWest),
        (_, true, true, _) => Some(D::NorthEast),
        (true, _, _, true) => Some(D::SouthWest),
        (_, true, _, true) => Some(D::SouthEast),
        (true, ..) => Some(D::West),
        (_, true, ..) => Some(D::East),
        (_, _, true, _) => Some(D::North),
        (.., true) => Some(D::South),
        _ => None,
    };
    let Some(dir) = dir else { return };
    ctx.set_cursor_icon(match dir {
        D::North | D::South => egui::CursorIcon::ResizeVertical,
        D::East | D::West => egui::CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

/// Which dock zone the pointer is over while dragging the floating layers window.
fn dock_zone(ctx: &egui::Context) -> Option<Dock> {
    let r = ctx.content_rect();
    let p = ctx.input(|i| i.pointer.latest_pos())?;
    if p.x > r.right() - 90.0 {
        Some(Dock::Right)
    } else if p.x < r.left() + 90.0 {
        Some(Dock::Left)
    } else {
        None
    }
}

fn draw_dock_zones(ctx: &egui::Context, hot: Option<Dock>) {
    let r = ctx.content_rect().shrink2(egui::vec2(0.0, 40.0));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("dock-zones")));
    for (d, zone) in [
        (Dock::Left, egui::Rect::from_min_max(r.left_top(), egui::pos2(r.left() + 280.0, r.bottom()))),
        (Dock::Right, egui::Rect::from_min_max(egui::pos2(r.right() - 280.0, r.top()), r.right_bottom())),
    ] {
        let on = hot == Some(d);
        let zone = zone.shrink(8.0);
        painter.rect(
            zone,
            12.0,
            theme::ACCENT.gamma_multiply(if on { 0.28 } else { 0.08 }),
            egui::Stroke::new(if on { 2.0 } else { 1.0 }, theme::ACCENT.gamma_multiply(if on { 1.0 } else { 0.5 })),
            egui::StrokeKind::Inside,
        );
        painter.text(
            zone.center(),
            egui::Align2::CENTER_CENTER,
            if d == Dock::Left { tr!("{}\nDrop to dock on the left", "{}\nSoltar para encaixar à esquerda", icon::SIDEBAR_SIMPLE) } else { tr!("{}\nDrop to dock on the right", "{}\nSoltar para encaixar à direita", icon::SIDEBAR_SIMPLE) },
            egui::FontId::proportional(14.0),
            if on { theme::TEXT } else { theme::TEXT_DIM },
        );
    }
}

pub fn color32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// One option per language; picking one changes the whole interface right away.
pub fn language_picker(ui: &mut egui::Ui, settings: &mut Settings) {
    let system = crate::i18n::Lang::system();
    if ui
        .radio(settings.language.is_none(), tr!("Automatic ({})", "Automático ({})", system.name()))
        .on_hover_text(tr!("Follows the language of the computer", "Segue o idioma do computador"))
        .clicked()
    {
        settings.language = None;
        crate::i18n::set(system);
    }
    for lang in crate::i18n::Lang::ALL {
        if ui.radio(settings.language == Some(lang), lang.name()).clicked() {
            settings.language = Some(lang);
            crate::i18n::set(lang);
        }
    }
}
