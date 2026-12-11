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
use crate::theme;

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

pub struct PackRow {
    layer: Option<usize>,
    channel: Channel,
    invert: bool,
    constant: u8,
}

pub struct PackState {
    rows: [PackRow; 4],
    width: u32,
    height: u32,
}

pub enum Dialog {
    NewDoc { name: String, width: u32, height: u32, bg: Background },
    Adjust(Box<AdjustState>),
    ColorToAlpha(Box<ColorToAlphaState>),
    Seamless(Box<SeamlessState>),
    Pack(Box<PackState>),
    Atlas { keep_size: bool },
    CanvasSize { width: u32, height: u32, center: bool },
    ConfirmClose(usize),
    ConfirmQuit,
}

impl Dialog {
    pub fn new_document() -> Self {
        Dialog::NewDoc { name: "Sem título".into(), width: 1024, height: 1024, bg: Background::Transparent }
    }
    pub fn atlas() -> Self {
        Dialog::Atlas { keep_size: true }
    }
    pub fn canvas_size(doc: &Document) -> Self {
        Dialog::CanvasSize { width: doc.width, height: doc.height, center: true }
    }
    pub fn pack(doc: &Document) -> Self {
        let n = doc.layers.len();
        let row = |i: usize, layer: Option<usize>, constant| PackRow {
            layer: layer.filter(|&l| l < n).or_else(|| (i < 3 && n > 0).then_some(n - 1)),
            channel: Channel::Luma,
            invert: false,
            constant,
        };
        Dialog::Pack(Box::new(PackState {
            rows: [row(0, n.checked_sub(1), 255), row(1, n.checked_sub(2), 255), row(2, n.checked_sub(3), 255), PackRow { layer: None, channel: Channel::Luma, invert: false, constant: 255 }],
            width: doc.width,
            height: doc.height,
        }))
    }
}

pub fn open_adjust(app: &mut TexFlowApp) -> Option<Dialog> {
    let orig = Originals::capture(app, "Ajustes de imagem")?;
    let use_selection = app.tabs[orig.tab].doc.selection.is_some();
    Some(Dialog::Adjust(Box::new(AdjustState { orig, params: Adjustments::default(), all_layers: false, use_selection, applied: None })))
}

pub fn open_color_to_alpha(app: &mut TexFlowApp) -> Option<Dialog> {
    let orig = Originals::capture(app, "Remover fundo")?;
    let doc = &app.tabs[orig.tab].doc;
    let use_selection = doc.selection.is_some();
    let color_u8 = doc.active_layer().map(detect_background).unwrap_or([0, 0, 0]);
    let params = ColorToAlpha { color: color_u8.map(|c| c as f32 / 255.0), ..Default::default() };
    Some(Dialog::ColorToAlpha(Box::new(ColorToAlphaState { orig, params, color_u8, as_mask: false, use_selection, applied: None })))
}

pub fn open_seamless(app: &mut TexFlowApp) -> Option<Dialog> {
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

fn side_modal(ctx: &egui::Context, id: &str, title: &str, ic: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let id = Id::unique(id);
    let frame = egui::Frame::popup(&ctx.global_style()).fill(theme::PANEL).inner_margin(16).corner_radius(14);
    let r = egui::Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(30))
        .frame(frame)
        .area(egui::Modal::default_area(id).anchor(Align2::RIGHT_TOP, vec2(-300.0, 96.0)))
        .show(ctx, |ui| {
            ui.set_width(340.0);
            title_row(ui, ic, title);
            add(ui);
        });
    r.should_close()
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
        if ui.add(egui::Button::new("Cancelar").min_size(vec2(86.0, 30.0))).clicked() {
            out = Outcome::Cancel;
        }
    });
    out
}

fn slider(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, reset: f32) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.add(egui::Slider::new(v, range).max_decimals(2));
        if *v != reset && ui.add(egui::Button::new(RichText::new(icon::ARROW_COUNTER_CLOCKWISE).small()).frame(false)).on_hover_text("Restaurar").clicked() {
            *v = reset;
        }
    });
    ui.end_row();
}

pub fn show(app: &mut TexFlowApp, ctx: &egui::Context) {
    let Some(mut dialog) = app.dialog.take() else { return };
    let keep = match &mut dialog {
        Dialog::NewDoc { name, width, height, bg } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "new-doc", "Novo documento", icon::FILE_PLUS, |ui| {
                egui::Grid::new("nd").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                    ui.label("Nome");
                    ui.text_edit_singleline(name);
                    ui.end_row();
                    ui.label("Tamanho");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(width).range(1..=16384).suffix(" px"));
                        ui.label("×");
                        ui.add(egui::DragValue::new(height).range(1..=16384).suffix(" px"));
                    });
                    ui.end_row();
                    ui.label("Predefinições");
                    ui.horizontal_wrapped(|ui| {
                        for s in [256, 512, 1024, 2048, 4096] {
                            if ui.selectable_label(*width == s && *height == s, format!("{s}")).clicked() {
                                *width = s;
                                *height = s;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Fundo");
                    ui.horizontal(|ui| {
                        ui.selectable_value(bg, Background::Transparent, "Transparente");
                        ui.selectable_value(bg, Background::White, "Branco");
                        ui.selectable_value(bg, Background::Black, "Preto");
                        ui.selectable_value(bg, Background::Primary, "Cor primária");
                    });
                    ui.end_row();
                });
                out = buttons(ui, "Criar");
            });
            if out == Outcome::Ok {
                let color = match bg {
                    Background::Transparent => [0, 0, 0, 0],
                    Background::White => [255, 255, 255, 255],
                    Background::Black => [0, 0, 0, 255],
                    Background::Primary => app.ed.settings.primary,
                };
                let doc = Document::with_layer(name.clone(), Layer::filled("Fundo", *width, *height, color));
                app.add_tab(doc);
            }
            out == Outcome::Open && !closed
        }

        Dialog::Adjust(s) => {
            let mut out = Outcome::Open;
            let has_sel = app.tabs.get(s.orig.tab).is_some_and(|t| t.doc.selection.is_some());
            let closed = side_modal(ctx, "adjust", "Ajustes de imagem", icon::SLIDERS_HORIZONTAL, |ui| {
                egui::Grid::new("adj").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    let p = &mut s.params;
                    slider(ui, "Brilho", &mut p.brightness, -1.0..=1.0, 0.0);
                    slider(ui, "Contraste", &mut p.contrast, -1.0..=1.0, 0.0);
                    slider(ui, "Exposição", &mut p.exposure, -4.0..=4.0, 0.0);
                    slider(ui, "Matiz", &mut p.hue, -180.0..=180.0, 0.0);
                    slider(ui, "Saturação", &mut p.saturation, -1.0..=1.0, 0.0);
                    slider(ui, "Gama", &mut p.gamma, 0.1..=4.0, 1.0);
                    slider(ui, "Níveis: preto", &mut p.levels_in.0, 0.0..=1.0, 0.0);
                    slider(ui, "Níveis: branco", &mut p.levels_in.1, 0.0..=1.0, 1.0);
                    ui.label("Inverter");
                    ui.checkbox(&mut p.invert, "");
                    ui.end_row();
                });
                ui.add_space(8.0);
                theme::card().show(ui, |ui| {
                    theme::section(ui, "Aplicar em");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.all_layers, false, "Camada ativa");
                        ui.selectable_value(&mut s.all_layers, true, "Todas as camadas");
                    });
                    ui.add_enabled(has_sel, egui::Checkbox::new(&mut s.use_selection, "Somente dentro da seleção"))
                        .on_disabled_hover_text("Crie uma seleção (M) para ajustar só uma parte");
                });
                out = buttons(ui, "Aplicar");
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
            finish_live(app, s.orig.tab, &s.orig, out, closed)
        }

        Dialog::ColorToAlpha(s) => {
            let mut out = Outcome::Open;
            let has_sel = app.tabs.get(s.orig.tab).is_some_and(|t| t.doc.selection.is_some());
            let closed = side_modal(ctx, "c2a", "Remover fundo por cor", icon::MAGIC_WAND, |ui| {
                ui.label(RichText::new("Ideal para ícones e logos: um ícone branco em fundo preto vira branco com transparência, mantendo as bordas suaves.").small().color(theme::TEXT_DIM));
                ui.add_space(6.0);
                egui::Grid::new("c2a").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    ui.label("Cor do fundo");
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut s.color_u8);
                        for (c, name) in [([0, 0, 0], "Preto"), ([255, 255, 255], "Branco")] {
                            if ui.small_button(name).clicked() {
                                s.color_u8 = c;
                            }
                        }
                    });
                    ui.end_row();
                    let p = &mut s.params;
                    ui.label("Transparência").on_hover_text("Pixels mais próximos do fundo que isso somem por completo");
                    ui.add(egui::Slider::new(&mut p.transparency_threshold, 0.0..=1.0));
                    ui.end_row();
                    ui.label("Opacidade").on_hover_text("Pixels mais distantes do fundo que isso ficam 100% opacos. Abaixe para deixar o ícone mais sólido");
                    ui.add(egui::Slider::new(&mut p.opacity_threshold, 0.0..=1.0));
                    ui.end_row();
                    ui.label("Suavizar bordas").on_hover_text("Arredonda bordas serrilhadas/pixeladas");
                    ui.add(egui::Slider::new(&mut p.smooth, 0.0..=4.0).suffix(" px"));
                    ui.end_row();
                    ui.label("Rigidez da borda").on_hover_text("Use junto com Suavizar: borda lisa, mas firme (sem ficar borrada)");
                    ui.add(egui::Slider::new(&mut p.hardness, 0.0..=1.0));
                    ui.end_row();
                    ui.label("Limpar bordas");
                    ui.checkbox(&mut p.unmix, "remover a cor do fundo das bordas");
                    ui.end_row();
                });
                ui.add_space(8.0);
                theme::card().show(ui, |ui| {
                    theme::section(ui, "Modo");
                    ui.radio_value(&mut s.as_mask, false, "Alterar os pixels");
                    ui.radio_value(&mut s.as_mask, true, "Criar máscara (não destrutivo — dá para ajustar depois)");
                    ui.add_enabled(has_sel && !s.as_mask, egui::Checkbox::new(&mut s.use_selection, "Somente dentro da seleção"));
                });
                out = buttons(ui, "Aplicar");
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

        Dialog::Pack(s) => {
            let mut out = Outcome::Open;
            let names: Vec<String> = app.tab().map(|t| t.doc.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
            let closed = center_modal(ctx, "pack", "Empacotar canais", icon::STACK, |ui| {
                ui.label(RichText::new("Junte mapas em tons de cinza num só arquivo — ex.: ORM (AO no R, Roughness no G, Metallic no B).").small().color(theme::TEXT_DIM));
                ui.add_space(8.0);
                egui::Grid::new("pack").num_columns(4).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    for (i, row) in s.rows.iter_mut().enumerate() {
                        let (label, col) = [("R", Color32::from_rgb(240, 90, 90)), ("G", Color32::from_rgb(90, 220, 120)), ("B", Color32::from_rgb(90, 150, 255)), ("A", Color32::from_gray(200))][i];
                        ui.label(RichText::new(label).strong().color(col));
                        let current = row.layer.and_then(|l| names.get(l)).cloned().unwrap_or_else(|| "Valor fixo".into());
                        egui::ComboBox::from_id_salt(("pack-src", i)).selected_text(current).width(170.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut row.layer, None, "Valor fixo");
                            for (li, n) in names.iter().enumerate().rev() {
                                ui.selectable_value(&mut row.layer, Some(li), n);
                            }
                        });
                        if row.layer.is_some() {
                            egui::ComboBox::from_id_salt(("pack-ch", i)).selected_text(row.channel.short()).width(70.0).show_ui(ui, |ui| {
                                for c in Channel::ALL {
                                    ui.selectable_value(&mut row.channel, c, c.label());
                                }
                            });
                            ui.checkbox(&mut row.invert, "inverter");
                        } else {
                            ui.add(egui::Slider::new(&mut row.constant, 0..=255));
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Tamanho");
                    ui.add(egui::DragValue::new(&mut s.width).range(1..=16384));
                    ui.label("×");
                    ui.add(egui::DragValue::new(&mut s.height).range(1..=16384));
                });
                out = buttons(ui, "Criar camada");
            });
            if out == Outcome::Ok {
                if let Some(doc) = app.doc_mut() {
                    let imgs: Vec<&RgbaImage> = doc.layers.iter().map(|l| &*l.image).collect();
                    let sources = std::array::from_fn(|i| {
                        let r = &s.rows[i];
                        match r.layer {
                            Some(l) => PackSource::Image { image: l, channel: r.channel, invert: r.invert },
                            None => PackSource::Constant(r.constant),
                        }
                    });
                    let img = channels::pack(s.width, s.height, &imgs, sources);
                    doc.checkpoint("Empacotar canais");
                    doc.add_layer(Layer::new("Canais empacotados", img));
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::Atlas { keep_size } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "atlas", "Organizar como atlas", icon::SQUARES_FOUR, |ui| {
                ui.label(RichText::new("Distribui todas as camadas visíveis e destravadas sem sobreposição, aproveitando o espaço.").small().color(theme::TEXT_DIM));
                ui.add_space(8.0);
                let st = &mut app.ed.settings;
                egui::Grid::new("atlas").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    ui.label("Espaçamento");
                    ui.add(egui::DragValue::new(&mut st.atlas_padding).range(0..=256).suffix(" px"));
                    ui.end_row();
                    ui.label("Tamanho");
                    ui.checkbox(&mut st.atlas_power_of_two, "potência de 2 (512, 1024, 2048…)");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(keep_size, "manter o tamanho atual da tela se couber");
                    ui.end_row();
                });
                out = buttons(ui, "Organizar");
            });
            if out == Outcome::Ok {
                let (pad, pot) = (app.ed.settings.atlas_padding, app.ed.settings.atlas_power_of_two);
                if let Some(doc) = app.doc_mut() {
                    let idx: Vec<usize> = (0..doc.layers.len()).filter(|&i| doc.layers[i].visible && !doc.layers[i].locked).collect();
                    let sizes: Vec<(u32, u32)> = idx.iter().map(|&i| (doc.layers[i].width(), doc.layers[i].height())).collect();
                    let fitted = if *keep_size { atlas::pack(&sizes, doc.width, doc.height, pad).map(|p| (doc.width, doc.height, p)) } else { None };
                    let (w, h, pos) = fitted.unwrap_or_else(|| atlas::pack_auto(&sizes, pad, 0, 0, pot));
                    doc.checkpoint("Organizar atlas");
                    for (k, &i) in idx.iter().enumerate() {
                        doc.layers[i].x = pos[k].0;
                        doc.layers[i].y = pos[k].1;
                    }
                    let resized = (w, h) != (doc.width, doc.height);
                    doc.width = w;
                    doc.height = h;
                    if resized {
                        doc.selection = None;
                    }
                }
                if let Some(t) = app.tab_mut() {
                    t.view.needs_fit = true;
                }
            }
            out == Outcome::Open && !closed
        }

        Dialog::CanvasSize { width, height, center } => {
            let mut out = Outcome::Open;
            let closed = center_modal(ctx, "canvas-size", "Tamanho da tela", icon::CROP, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(width).range(1..=16384).suffix(" px"));
                    ui.label("×");
                    ui.add(egui::DragValue::new(height).range(1..=16384).suffix(" px"));
                });
                ui.checkbox(center, "Centralizar conteúdo");
                out = buttons(ui, "Aplicar");
            });
            if out == Outcome::Ok {
                if let Some(doc) = app.doc_mut() {
                    doc.checkpoint("Tamanho da tela");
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
            let closed = center_modal(ctx, "confirm-close", "Salvar alterações?", icon::FLOPPY_DISK, |ui| {
                ui.label(format!("\"{name}\" tem alterações que não foram salvas."));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Salvar").color(Color32::WHITE)).fill(theme::ACCENT)).clicked() {
                        choice = Some(0);
                    }
                    if ui.button(RichText::new("Não salvar").color(theme::DANGER)).clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancelar").clicked() {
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

        Dialog::ConfirmQuit => {
            let names: Vec<String> = app.tabs.iter().filter(|t| t.doc.dirty).map(|t| t.doc.name.clone()).collect();
            let mut choice = None;
            let closed = center_modal(ctx, "confirm-quit", "Sair do TexFlow?", icon::WARNING_CIRCLE, |ui| {
                ui.label("Estes documentos têm alterações não salvas:");
                for n in &names {
                    ui.label(RichText::new(format!("• {n}")).color(theme::TEXT_DIM));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Sair sem salvar").color(theme::DANGER)).clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Cancelar").clicked() {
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
    let closed = center_modal(ctx, "seamless", "Criar textura seamless", icon::INFINITY, |ui| {
        ui.label(
            RichText::new(if s.from_selection {
                "Usando a área selecionada da camada (útil para trim sheets: faça uma faixa de cada vez)."
            } else {
                "Usando a camada inteira. Para fazer só uma faixa, selecione-a antes com a ferramenta de seleção (M)."
            })
            .small()
            .color(theme::TEXT_DIM),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Repetir na");
            for a in [Axis::Horizontal, Axis::Vertical, Axis::Both] {
                ui.selectable_value(&mut s.params.axis, a, a.label());
            }
        });
        ui.horizontal(|ui| {
            ui.label("Mistura das bordas");
            let mut pct = s.params.overlap * 100.0;
            if ui.add(egui::Slider::new(&mut pct, 2.0..=50.0).suffix("%")).changed() {
                s.params.overlap = pct / 100.0;
            }
        });
        ui.add_enabled(!s.from_selection, egui::Checkbox::new(&mut s.params.keep_size, "Manter o tamanho original"));
        ui.checkbox(&mut s.new_layer, "Criar como nova camada");

        ui.add_space(10.0);
        theme::section(ui, "Prévia repetida");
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
        out = buttons(ui, "Aplicar");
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
