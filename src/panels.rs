//! Side panels and bars: tabs, toolbar, tool options, layers and status.

use egui::{Color32, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;

use crate::app::{CanvasBg, Dock, TexFlowApp, Tool, color32};
use crate::dialogs::Dialog;
use crate::doc::{Layer, Target};
use crate::{theme, widgets};

pub fn tab_strip(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let mut close = None;
    let mut select = None;
    egui::ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, tab) in app.tabs.iter().enumerate() {
                let active = i == app.active;
                let fill = if active { theme::PANEL } else { theme::BG };
                let frame = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
                    .inner_margin(egui::Margin { left: 12, right: 6, top: 6, bottom: 6 })
                    .stroke(if active { Stroke::new(1.0, theme::BORDER) } else { Stroke::NONE });
                let r = ui
                    .scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let col = if active { theme::TEXT } else { theme::TEXT_DIM };
                            ui.label(RichText::new(icon::IMAGE_SQUARE).color(if active { theme::ACCENT } else { col }));
                            let name = if tab.doc.dirty { format!("{} •", tab.doc.name) } else { tab.doc.name.clone() };
                            ui.label(RichText::new(name).color(col));
                            ui.label(RichText::new(format!("{}×{}", tab.doc.width, tab.doc.height)).small().color(theme::TEXT_DIM));
                            if ui.add(egui::Button::new(RichText::new(icon::X).small()).frame(false)).on_hover_text("Fechar (Ctrl+W)").clicked() {
                                close = Some(i);
                            }
                        });
                    }))
                    .response;
                if r.clicked() {
                    select = Some(i);
                }
                if r.middle_clicked() {
                    close = Some(i);
                }
            }
            if ui.add(egui::Button::new(icon::PLUS).frame(false)).on_hover_text("Novo documento (Ctrl+N)").clicked() {
                app.dialog = Some(Dialog::new_document());
            }
        });
    });
    if let Some(i) = select {
        app.active = i;
    }
    if let Some(i) = close {
        app.close_tab(i, false);
    }
}

pub fn toolbar(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(4.0);
        for t in Tool::ALL {
            let selected = app.ed.tool == t;
            let btn = egui::Button::new(RichText::new(t.icon()).size(19.0))
                .min_size(vec2(36.0, 36.0))
                .selected(selected)
                .frame(selected);
            if ui.add(btn).on_hover_text(format!("{}  ({:?})", t.name(), t.key())).clicked() {
                app.ed.tool = t;
            }
        }
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);

        // Primary / secondary colors, Photoshop-style overlapping swatches.
        let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        let back = egui::Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(24.0, 24.0));
        let front = egui::Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(24.0, 24.0));
        let s = &mut app.ed.settings;
        let rb = ui.interact(back, ui.scope_id().with("secondary"), Sense::click());
        let rf = ui.interact(front, ui.scope_id().with("primary"), Sense::click());
        ui.painter().rect(back, 5.0, color32(s.secondary), Stroke::new(1.5, theme::BORDER), egui::StrokeKind::Inside);
        ui.painter().rect(front, 5.0, color32(s.primary), Stroke::new(1.5, Color32::from_gray(200)), egui::StrokeKind::Inside);
        if rf.clicked() || rb.clicked() {
            std::mem::swap(&mut s.primary, &mut s.secondary);
        }
        rf.on_hover_text("Cor primária / secundária — clique ou X para trocar");
        ui.add_space(4.0);
        ui.color_edit_button_srgba_unmultiplied(&mut s.primary).on_hover_text("Editar cor primária");
    });
}

pub fn options_bar(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    // The view controls on the right keep their place; the tool options get what is left and
    // are clipped instead of running under them when the window is narrow.
    let bar = ui.available_rect_before_wrap();
    let h = ui.spacing().interact_size.y + 4.0;
    let bar = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width(), h));
    let right_id = ui.scope_id().with("options-right-w");
    let right_w = ui.data(|d| d.get_temp::<f32>(right_id)).unwrap_or(320.0);
    let right_rect = egui::Rect::from_min_max(egui::pos2(bar.right() - right_w, bar.top()), bar.max);
    let used = ui
        .scope_builder(egui::UiBuilder::new().max_rect(right_rect).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            let s = &mut app.ed.settings;
            ui.toggle_value(&mut s.tile_preview, format!("{} Prévia repetida", icon::GRID_FOUR))
                .on_hover_text("Mostra a textura se repetindo para conferir emendas (Shift+T)");
            egui::ComboBox::from_id_salt("canvas-bg")
                .selected_text(format!("{} {}", icon::CHECKERBOARD, s.canvas_bg.label()))
                .width(190.0)
                .show_ui(ui, |ui| {
                    for b in CanvasBg::ALL {
                        ui.selectable_value(&mut s.canvas_bg, b, b.label());
                    }
                })
                .response
                .on_hover_text("Fundo mostrado atrás das partes transparentes");
            egui::containers::menu::MenuButton::new(icon::CARET_DOWN)
                .config(sticky_menu())
                .ui(ui, |ui| grid_settings(ui, s))
                .0
                .on_hover_text("Configurar a grade");
            ui.toggle_value(&mut s.grid_show, format!("{} Grade", icon::GRID_NINE)).on_hover_text("Grade de referência (Ctrl+')");
            context_actions(app, ui);
        })
        .response
        .rect;
    if (used.width() - right_w).abs() > 0.5 {
        // The context buttons changed: lay the bar out again with the new width right away.
        ui.ctx().request_discard("options bar width");
    }
    ui.data_mut(|d| d.insert_temp(right_id, used.width()));
    let left_rect = egui::Rect::from_min_max(bar.min, egui::pos2((bar.right() - right_w - 12.0).max(bar.left()), bar.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
        // When the window is too narrow the options scroll sideways (mouse wheel or drag).
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .id_salt("options-scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = 110.0;
        ui.label(RichText::new(app.ed.tool.icon()).size(16.0).color(theme::ACCENT));
        ui.label(RichText::new(app.ed.tool.title()).strong());
        ui.separator();
        let tool = app.ed.tool;
        match tool {
            Tool::Move => {
                let s = &mut app.ed.settings;
                ui.toggle_value(&mut s.snap, format!("{} Snap", icon::MAGNET)).on_hover_text("Grudar nas bordas de outras imagens e da tela");
                ui.toggle_value(&mut s.no_overlap, format!("{} Sem sobreposição", icon::INTERSECT)).on_hover_text("Impede que uma imagem atravesse outra ao arrastar (arraste bem mais longe para pular por cima)");
                ui.toggle_value(&mut s.show_guides, format!("{} Guias", icon::RULER))
                    .on_hover_text("Mostra uma linha laranja onde as imagens se encaixam e um cadeado vermelho onde o movimento é bloqueado");
                ui.add_enabled_ui(s.snap, |ui| {
                    widgets::slider(ui, &mut s.snap_distance, 2.0..=40.0, |sl| sl.text("distância").suffix(" px"));
                });
                ui.separator();
                let n = app.tab().map_or(0, |t| t.doc.selected_indices().len());
                if ui.button(format!("{} Organizar atlas…", icon::SQUARES_FOUR)).clicked() {
                    app.dialog = app.tab().map(|t| Dialog::atlas(&t.doc));
                }
                if ui.button(format!("{} Repetir…", icon::REPEAT)).on_hover_text("Clonar a camada ao lado, embaixo ou nos dois sentidos").clicked() {
                    app.dialog = app.tab().map(|t| Dialog::repeat(&t.doc));
                }
                if n > 1 {
                    ui.label(RichText::new(format!("{n} selecionadas")).color(theme::ACCENT));
                }
                widgets::help(ui, "Clique numa imagem para pegá-la e arraste.\nShift+clique: seleciona várias (de camadas diferentes).\nArraste no vazio (ou Ctrl+arraste): seleciona com um retângulo.\nShift enquanto arrasta: trava o eixo.\n\nSnap: gruda nas bordas (linha laranja).\nSem sobreposição: impede atravessar outra imagem (cadeado vermelho); arraste bem mais longe para pular por cima.");
            }
            Tool::Transform => transform_options(app, ui),
            Tool::Brush | Tool::Eraser => {
                let s = &mut app.ed.settings;
                widgets::slider_log(ui, &mut s.brush_size, 1.0..=500.0, |sl| sl.text("tamanho").suffix(" px"));
                widgets::slider(ui, &mut s.brush_hardness, 0.0..=1.0, |sl| sl.text("dureza"));
                widgets::slider(ui, &mut s.brush_flow, 0.01..=1.0, |sl| sl.text("fluxo"));
                ui.separator();
                target_picker(app, ui);
            }
            Tool::Fill => {
                ui.add(egui::Slider::new(&mut app.ed.settings.fill_tolerance, 0..=255).text("tolerância"));
                ui.separator();
                target_picker(app, ui);
            }
            Tool::Select => {
                selection_target(app, ui);
                widgets::help(ui, "Arraste para selecionar.\nShift: soma à seleção · Alt: subtrai.\nClique fora: desmarca (ou Ctrl+D).\n\nAjustes, preenchimento, cópia, seamless e máscaras respeitam a seleção.");
            }
            Tool::Lasso => {
                selection_target(app, ui);
                widgets::help(ui, "Clique os pontos em volta da área (ou arraste à mão livre).\nFeche clicando no 1º ponto, com duplo clique ou Enter.\nBackspace: desfaz o último ponto · Esc: cancela.\nShift: soma à seleção · Alt: subtrai.\n\nDepois use \"Novo ajuste na seleção\" para ajustar só aquela área.");
            }
            Tool::Eyedropper => {
                widgets::help(ui, "Clique (ou arraste) na imagem para pegar a cor primária.");
            }
            Tool::Hand => {
                widgets::help(ui, "Arraste para navegar.\nCom qualquer ferramenta: segure Espaço ou o botão do meio do mouse.\nRoda do mouse: zoom · Ctrl+0: enquadrar · Ctrl+1: 100%.");
            }
        }
            }));
    });
    ui.allocate_rect(bar, egui::Sense::hover());
}

/// A menu that stays open while its fields are edited (closes on a click outside).
pub fn sticky_menu() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// Grid options (options bar and View menu).
pub fn grid_settings(ui: &mut egui::Ui, s: &mut crate::app::Settings) {
    use crate::app::GridMode;
    ui.checkbox(&mut s.grid_show, "Mostrar grade  [Ctrl+']");
    ui.add_enabled_ui(s.grid_show, |ui| {
        ui.radio_value(&mut s.grid_mode, GridMode::Divisions, "Colunas × linhas");
        ui.add_enabled_ui(s.grid_mode == GridMode::Divisions, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.add(egui::DragValue::new(&mut s.grid_cols).range(1..=256).prefix("colunas "));
                ui.add(egui::DragValue::new(&mut s.grid_rows).range(1..=256).prefix("linhas "));
            });
        });
        ui.radio_value(&mut s.grid_mode, GridMode::Cells, "Quadrados");
        ui.add_enabled_ui(s.grid_mode == GridMode::Cells, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.add(egui::DragValue::new(&mut s.grid_cell).range(2..=4096).suffix(" px"));
                for c in [16u32, 32, 64, 128, 256] {
                    if ui.small_button(c.to_string()).clicked() {
                        s.grid_cell = c;
                    }
                }
            });
        });
        ui.separator();
        ui.checkbox(&mut s.grid_snap, "Encaixar na grade ao mover e redimensionar");
    });
}

/// With a mask as target, says that the selection goes into it (and lets the user turn it off).
fn selection_target(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(l) = app.tabs.get(app.active).and_then(|t| t.doc.active_layer()) else { return };
    let name = match app.ed.target {
        Target::Pixels => return,
        Target::LayerMask => "máscara da camada".to_owned(),
        Target::AdjustmentMask(id) => match l.adjustment(id) {
            Some(a) => format!("máscara de \"{}\"", a.name),
            None => return,
        },
    };
    let s = &mut app.ed.settings;
    ui.toggle_value(&mut s.sel_to_mask, format!("{} Seleção vira {name}", icon::CIRCLE_HALF))
        .on_hover_text("Ligado: cada área selecionada é somada à máscara (Alt subtrai).\nDesligado: seleção normal.");
    if ui.button(format!("{} Voltar aos pixels", icon::IMAGE)).clicked() {
        app.ed.target = Target::Pixels;
    }
}

/// "Pintando em: pixels / máscara…" for the brush, eraser and bucket.
fn target_picker(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(l) = app.tabs.get(app.active).and_then(|t| t.doc.active_layer()) else { return };
    let mut options = vec![(Target::Pixels, format!("{} Pixels da camada", icon::IMAGE))];
    if l.mask.is_some() {
        options.push((Target::LayerMask, format!("{} Máscara da camada", icon::CIRCLE_HALF)));
    }
    for a in &l.adjustments {
        options.push((Target::AdjustmentMask(a.id), format!("{} Máscara de \"{}\"", icon::SLIDERS_HORIZONTAL, a.name)));
    }
    if !options.iter().any(|(t, _)| *t == app.ed.target) {
        app.ed.target = Target::Pixels;
    }
    let current = options.iter().find(|(t, _)| *t == app.ed.target).map(|(_, n)| n.clone()).unwrap_or_default();
    ui.label("Pintar em");
    egui::ComboBox::from_id_salt("paint-target").selected_text(current).width(230.0).show_ui(ui, |ui| {
        for (t, name) in options {
            ui.selectable_value(&mut app.ed.target, t, name);
        }
    });
    widgets::help(ui, "Pixels: pinta a imagem.\nMáscara: o pincel branco mostra/aplica, a borracha (ou preto) esconde/remove.\nO balde numa máscara preenche a seleção inteira.\n\nA máscara pintada aparece em vermelho no canvas.");
}

fn transform_options(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(t) = &mut app.ed.transform else {
        ui.label(RichText::new("Escolha uma camada destravada").color(theme::TEXT_DIM));
        return;
    };
    let crop_mode = app.ed.settings.transform_crop;
    let before = t.place;
    let p = &mut t.place;
    let (w0, h0) = (t.start.w, t.start.h);
    let mut w = p.w;
    let mut h = p.h;
    let mut pct = p.w / w0.max(1.0) * 100.0;
    let mut deg = p.angle.to_degrees();
    let rw = ui.add(egui::DragValue::new(&mut w).range(1.0..=16384.0).prefix("L ").suffix(" px").speed(1.0));
    let lock = &mut app.ed.settings.transform_keep_ratio;
    let rl = ui.add(egui::Button::new(if *lock { icon::LINK } else { icon::LINK_BREAK }).selected(*lock).frame(false)).on_hover_text("Manter proporção (também ao arrastar os cantos)");
    if rl.clicked() {
        *lock = !*lock;
    }
    let rh = ui.add(egui::DragValue::new(&mut h).range(1.0..=16384.0).prefix("A ").suffix(" px").speed(1.0));
    let rp = ui.add(egui::DragValue::new(&mut pct).range(1.0..=10000.0).suffix(" %").speed(0.5));
    let ra = ui.add(egui::DragValue::new(&mut deg).range(-360.0..=360.0).suffix("°").speed(0.5).max_decimals(1));
    if rw.changed() {
        if *lock {
            h = (w * h0 / w0).round();
        }
        p.w = w.round().max(1.0);
        p.h = h.round().max(1.0);
    }
    if rh.changed() {
        if *lock {
            w = (h * w0 / h0).round();
        }
        p.w = w.round().max(1.0);
        p.h = h.round().max(1.0);
    }
    if rp.changed() {
        p.w = (w0 * pct / 100.0).round().max(1.0);
        p.h = (h0 * pct / 100.0).round().max(1.0);
    }
    if ra.changed() {
        p.angle = deg.to_radians();
    }
    if crop_mode && (rw.changed() || rh.changed() || rp.changed()) {
        t.crop = crate::canvas::recrop(t.crop, &before, &t.place);
    }
    let changed = t.changed();
    ui.separator();
    let s = &mut app.ed.settings;
    ui.selectable_value(&mut s.transform_crop, false, format!("{} Esticar", icon::ARROWS_OUT)).on_hover_text("Mudar o tamanho estica / encolhe a imagem");
    ui.selectable_value(&mut s.transform_crop, true, format!("{} Recortar", icon::CROP)).on_hover_text("Mudar o tamanho corta ou aumenta a área da camada, sem deformar a imagem");
    ui.separator();
    if ui.add_enabled(changed, egui::Button::new(format!("{} Aplicar", icon::CHECK_CIRCLE))).on_hover_text("Enter").clicked() {
        if let Some(tab) = app.tabs.get_mut(app.active) {
            crate::canvas::commit_transform(&mut tab.doc, &mut app.ed);
        }
    }
    if ui.add_enabled(changed, egui::Button::new("Cancelar")).on_hover_text("Esc").clicked() {
        crate::canvas::cancel_transform(&mut app.ed);
    }
    widgets::help(ui, "Arraste os cantos ou lados para mudar o tamanho.\nShift: mantém a proporção · Ctrl ou Alt: a partir do centro.\nArraste perto da caixa, por fora, para girar (Shift = passos de 15°).\nArraste por dentro para mover.\nClique numa imagem de outra camada para trocar para ela.\n\nEsticar: a imagem acompanha o tamanho. Recortar: a imagem fica igual e a caixa corta ou aumenta a área.\nCom Snap ou a grade ligados, a caixa gruda nas bordas da tela, de outras camadas e da grade.\n\nEnter aplica · Esc cancela · trocar de ferramenta também aplica.");
}

pub fn status_bar(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let dim = |t: String| RichText::new(t).small().color(theme::TEXT_DIM);
        match app.tabs.get(app.active) {
            Some(tab) => {
                ui.label(dim(format!("{:.0}%", tab.view.zoom * 100.0)));
                ui.separator();
                ui.label(dim(format!("Tela {}×{}", tab.doc.width, tab.doc.height)));
                if let Some(l) = tab.doc.active_layer() {
                    ui.separator();
                    ui.label(dim(format!("Camada {}×{} em ({}, {})", l.width(), l.height(), l.x, l.y)));
                }
                if let Some(s) = &tab.doc.selection {
                    ui.separator();
                    ui.label(dim(format!("Seleção {}×{}", s.bounds.w, s.bounds.h)));
                }
                if let Some((x, y)) = app.ed.cursor_doc {
                    ui.separator();
                    ui.label(dim(format!("x {x}  y {y}")));
                }
            }
            None => {
                ui.label(dim("Pronto".into()));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(dim(format!("TexFlow {}", env!("CARGO_PKG_VERSION"))));
        });
    });
}

pub enum WelcomeAction {
    New,
    Open,
}

pub fn welcome(ui: &mut egui::Ui) -> Option<WelcomeAction> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 160.0).max(20.0));
        ui.label(RichText::new(icon::STACK).size(64.0).color(theme::ACCENT));
        ui.label(RichText::new("TexFlow").size(34.0).strong());
        ui.label(RichText::new("Editor de texturas rápido e leve").color(theme::TEXT_DIM));
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            let w = 320.0;
            ui.add_space((ui.available_width() - w) / 2.0);
            let big = |t: String| egui::Button::new(RichText::new(t).size(15.0)).min_size(vec2(150.0, 42.0));
            if ui.add(big(format!("{} Novo", icon::FILE_PLUS))).clicked() {
                action = Some(WelcomeAction::New);
            }
            if ui.add(big(format!("{} Abrir", icon::FOLDER_OPEN))).clicked() {
                action = Some(WelcomeAction::Open);
            }
        });
        ui.add_space(18.0);
        ui.label(RichText::new("ou arraste imagens, .psd ou .texf para esta janela").small().color(theme::TEXT_DIM));
        ui.label(RichText::new("Ctrl+V cola uma imagem copiada de qualquer programa").small().color(theme::TEXT_DIM));
    });
    action
}

enum LayerAction {
    Select(usize, bool),
    ToggleVisible(usize),
    ToggleLock(usize),
    StartRename(usize),
    FinishRename(usize, String),
    Target(usize, Target),
    ToggleAdjVisible(usize, u64),
    OpenAdj(usize, u64),
    DeleteAdj(usize, u64),
}

/// Thumbnail of a layer or mask, `selected` draws the "being edited" ring.
fn thumb(ui: &mut egui::Ui, tex: Option<egui::TextureId>, aspect: f32, mask: bool, selected: bool, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if mask { Color32::WHITE } else { Color32::from_gray(0x33) });
    let size = if aspect >= 1.0 { vec2(32.0, 32.0 / aspect) } else { vec2(32.0 * aspect, 32.0) };
    let img_r = egui::Rect::from_center_size(r.center(), size);
    if let Some(t) = tex {
        p.image(t, img_r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), if mask { Color32::BLACK } else { Color32::WHITE });
    }
    if selected {
        p.rect_stroke(r.expand(1.5), 5.0, Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
    } else if resp.hovered() {
        p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::TEXT_DIM), egui::StrokeKind::Outside);
    }
    resp.on_hover_text(tip)
}

fn small_icon(ui: &mut egui::Ui, ic: &str, col: Color32, tip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(ic).color(col)).frame(false).min_size(vec2(20.0, 20.0))).on_hover_text(tip).clicked()
}

pub fn layers_panel(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let ctx = ui.ctx().clone();
    let doc = &mut tab.doc;

    ui.horizontal(|ui| {
        // Grip: drag it out to make the panel float.
        let dock = app.ed.settings.layers_dock;
        if dock != Dock::Floating {
            let g = ui.add(egui::Label::new(RichText::new(icon::DOTS_SIX_VERTICAL).color(theme::TEXT_DIM)).sense(Sense::drag()));
            if g.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            let g = g.on_hover_text("Arraste para destacar o painel");
            if g.dragged() && g.drag_delta().length() > 0.0 && ctx.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) > 30.0)) {
                app.ed.settings.layers_dock = Dock::Floating;
                app.ed.float_pos = ctx.pointer_latest_pos().map(|p| p - vec2(40.0, 14.0));
                app.ed.dock_drag = true;
            }
        }
        theme::section(ui, "Camadas");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let dock = &mut app.ed.settings.layers_dock;
            ui.menu_button(RichText::new(icon::DOTS_THREE).color(theme::TEXT_DIM), |ui| {
                ui.label(RichText::new("Posição do painel").small().color(theme::TEXT_DIM));
                for d in Dock::ALL {
                    ui.radio_value(dock, d, d.label());
                }
            })
            .response
            .on_hover_text("Mover ou destacar o painel");
            if *dock != Dock::Floating
                && ui.add(egui::Button::new(RichText::new(icon::ARROW_SQUARE_OUT).color(theme::TEXT_DIM)).frame(false)).on_hover_text("Destacar como janela flutuante").clicked()
            {
                *dock = Dock::Floating;
            }
        });
    });
    ui.add_space(2.0);

    // Toolbar of layer actions.
    ui.horizontal(|ui| {
        let b = |ui: &mut egui::Ui, ic: &str, tip: &str| ui.add(egui::Button::new(RichText::new(ic).size(15.0)).min_size(vec2(28.0, 26.0))).on_hover_text(tip).clicked();
        if b(ui, icon::PLUS, "Nova camada") {
            doc.checkpoint("Nova camada");
            let name = doc.next_layer_name("Camada");
            doc.add_layer(Layer::filled(name, doc.width, doc.height, [0, 0, 0, 0]));
            doc.selected.clear();
        }
        if b(ui, icon::COPY_SIMPLE, "Duplicar (Ctrl+J)") {
            if let Some(l) = doc.active_layer().cloned() {
                doc.checkpoint("Duplicar camada");
                let mut c = l;
                c.id = crate::doc::next_id();
                c.name = format!("{} cópia", c.name);
                c.touch();
                doc.add_layer(c);
                doc.selected.clear();
            }
        }
        if b(ui, icon::ARROW_UP, "Subir") && doc.active + 1 < doc.layers.len() {
            doc.checkpoint("Reordenar");
            doc.layers.swap(doc.active, doc.active + 1);
            doc.active += 1;
        }
        if b(ui, icon::ARROW_DOWN, "Descer") && doc.active > 0 {
            doc.checkpoint("Reordenar");
            doc.layers.swap(doc.active, doc.active - 1);
            doc.active -= 1;
        }
        if b(ui, icon::STACK, "Mesclar com a de baixo") && doc.active > 0 {
            merge_down(doc);
        }
        let n = doc.selected_indices().len();
        let tip = if n > 1 { format!("Excluir as {n} camadas selecionadas") } else { "Excluir camada".to_owned() };
        if b(ui, icon::TRASH, &tip) && !doc.layers.is_empty() {
            doc.checkpoint("Excluir camada");
            let idx = doc.selected_indices();
            for &i in idx.iter().rev() {
                doc.layers.remove(i);
            }
            doc.selected.clear();
            doc.active = idx[0].min(doc.layers.len().saturating_sub(1));
        }
    });
    ui.add_space(4.0);

    // ---- the list (fixed height, adjustable with the splitter below it)
    let mut action = None;
    let list_h = app.ed.settings.layer_list_height.clamp(80.0, (ui.available_height() - 120.0).max(80.0));
    let target = app.ed.target;
    egui::ScrollArea::vertical().id_salt("layer-list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
        // Top layer first, like every image editor.
        for i in (0..doc.layers.len()).rev() {
            let active = i == doc.active;
            let selected = doc.is_selected(i);
            let tex = app.ed.textures.layer(&ctx, &doc.layers[i]);
            let mask_tex = app.ed.textures.mask(&ctx, &doc.layers[i], Target::LayerMask);
            let l = &doc.layers[i];
            let aspect = l.width() as f32 / l.height().max(1) as f32;
            let fill = if active { theme::ACCENT_DIM } else if selected { Color32::from_rgb(0x2B, 0x27, 0x45) } else { theme::SURFACE };
            // The row senses clicks *below* its buttons, so the eye and the lock keep working.
            let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .stroke(if active { Stroke::new(1.0, theme::ACCENT) } else { Stroke::NONE })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (eye, col) = if l.visible { (icon::EYE, theme::TEXT) } else { (icon::EYE_SLASH, theme::TEXT_DIM) };
                            if small_icon(ui, eye, col, "Mostrar/ocultar") {
                                action = Some(LayerAction::ToggleVisible(i));
                            }
                            let editing_pixels = active && target == Target::Pixels && l.mask.is_some();
                            if thumb(ui, Some(tex), aspect, false, editing_pixels, "Pintar nos pixels").clicked() {
                                action = Some(LayerAction::Target(i, Target::Pixels));
                            }
                            if l.mask.is_some() {
                                let editing = active && target == Target::LayerMask;
                                if thumb(ui, mask_tex, aspect, true, editing, "Máscara da camada — clique para pintá-la").clicked() {
                                    action = Some(LayerAction::Target(i, Target::LayerMask));
                                }
                            }
                            let renaming = matches!(&app.ed.renaming, Some((id, _)) if *id == l.id);
                            if renaming {
                                if let Some((_, name)) = &mut app.ed.renaming {
                                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(100.0));
                                    r.request_focus();
                                    if r.lost_focus() {
                                        action = Some(LayerAction::FinishRename(i, name.trim().to_owned()));
                                    }
                                }
                            } else {
                                let col = if l.visible { theme::TEXT } else { theme::TEXT_DIM };
                                let r = ui.add(egui::Label::new(RichText::new(&l.name).color(col)).truncate().selectable(false).sense(Sense::click()));
                                if r.double_clicked() {
                                    action = Some(LayerAction::StartRename(i));
                                } else if r.clicked() {
                                    let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                                    action = Some(LayerAction::Select(i, add));
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (lock, col) = if l.locked { (icon::LOCK, theme::WARN) } else { (icon::LOCK_OPEN, theme::TEXT_DIM) };
                                if small_icon(ui, lock, col, if l.locked { "Destravar camada" } else { "Travar camada (impede mover e pintar)" }) {
                                    action = Some(LayerAction::ToggleLock(i));
                                }
                            });
                        });
                    });
            });
            if row.response.clicked() && action.is_none() {
                let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                action = Some(LayerAction::Select(i, add));
            }
            // Adjustment entries, indented under their layer.
            for a in &l.adjustments {
                let open = app.ed.adj_open == Some(a.id);
                let editing = active && target == Target::AdjustmentMask(a.id);
                let r = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                    egui::Frame::new()
                        .fill(if open { theme::SURFACE_HI } else { theme::PANEL })
                        .corner_radius(6)
                        .inner_margin(egui::Margin { left: 22, right: 6, top: 2, bottom: 2 })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (eye, col) = if a.visible { (icon::EYE, theme::TEXT) } else { (icon::EYE_SLASH, theme::TEXT_DIM) };
                                if small_icon(ui, eye, col, "Ligar/desligar o ajuste") {
                                    action = Some(LayerAction::ToggleAdjVisible(i, a.id));
                                }
                                ui.label(RichText::new(icon::SLIDERS_HORIZONTAL).color(theme::ACCENT));
                                let mtex = app.ed.textures.mask(&ctx, l, Target::AdjustmentMask(a.id));
                                let tip = if a.mask.is_some() { "Máscara do ajuste — clique para pintar onde ele age" } else { "Age na camada toda — clique para pintar uma máscara" };
                                let tr = thumb(ui, mtex.or(None), aspect, true, editing, tip);
                                if tr.clicked() {
                                    action = Some(LayerAction::Target(i, Target::AdjustmentMask(a.id)));
                                }
                                ui.add(egui::Label::new(RichText::new(&a.name).small()).truncate().selectable(false));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if small_icon(ui, icon::X, theme::TEXT_DIM, "Excluir ajuste") {
                                        action = Some(LayerAction::DeleteAdj(i, a.id));
                                    }
                                });
                            });
                        });
                });
                if r.response.clicked() && action.is_none() {
                    action = Some(LayerAction::OpenAdj(i, a.id));
                }
            }
            ui.add_space(3.0);
        }
    });

    match action {
        Some(LayerAction::Select(i, add)) => {
            if add && doc.is_selected(i) && doc.selected_indices().len() > 1 {
                doc.deselect_layer(i);
            } else {
                doc.select_layer(i, add);
            }
        }
        Some(LayerAction::ToggleVisible(i)) => {
            doc.checkpoint("Visibilidade");
            doc.layers[i].visible = !doc.layers[i].visible;
        }
        Some(LayerAction::ToggleLock(i)) => {
            doc.checkpoint("Travar camada");
            doc.layers[i].locked = !doc.layers[i].locked;
        }
        Some(LayerAction::FinishRename(i, new)) => {
            app.ed.renaming = None;
            if !new.is_empty() && new != doc.layers[i].name {
                doc.checkpoint("Renomear camada");
                doc.layers[i].name = new;
            }
        }
        Some(LayerAction::StartRename(i)) => {
            doc.select_layer(i, false);
            app.ed.renaming = Some((doc.layers[i].id, doc.layers[i].name.clone()));
        }
        Some(LayerAction::Target(i, t)) => {
            doc.select_layer(i, false);
            app.ed.target = t;
            if let Target::AdjustmentMask(id) = t {
                app.ed.adj_open = Some(id);
            }
            if t != Target::Pixels && !matches!(app.ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Select | Tool::Lasso) {
                app.ed.tool = Tool::Brush;
            }
        }
        Some(LayerAction::ToggleAdjVisible(i, id)) => {
            doc.checkpoint("Ligar/desligar ajuste");
            if let Some(a) = doc.layers[i].adjustment_mut(id) {
                a.visible = !a.visible;
            }
            doc.layers[i].touch();
        }
        Some(LayerAction::OpenAdj(i, id)) => {
            doc.select_layer(i, false);
            app.ed.adj_open = if app.ed.adj_open == Some(id) { None } else { Some(id) };
            // An open adjustment is the one being edited: brushes and selections go to its mask.
            app.ed.target = if app.ed.adj_open == Some(id) { Target::AdjustmentMask(id) } else { Target::Pixels };
        }
        Some(LayerAction::DeleteAdj(i, id)) => {
            doc.checkpoint("Excluir ajuste");
            doc.layers[i].adjustments.retain(|a| a.id != id);
            doc.layers[i].touch();
            if app.ed.target == Target::AdjustmentMask(id) {
                app.ed.target = Target::Pixels;
            }
        }
        None => {}
    }

    // ---- splitter between the list and the properties
    let (sr, sresp) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::drag());
    let hot = sresp.hovered() || sresp.dragged();
    if hot {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    ui.painter().line_segment(
        [sr.left_center() + vec2(0.0, 0.0), sr.right_center()],
        Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { theme::ACCENT } else { theme::BORDER }),
    );
    ui.painter().text(sr.center(), egui::Align2::CENTER_CENTER, icon::DOTS_THREE, egui::FontId::proportional(12.0), theme::TEXT_DIM);
    if sresp.dragged() {
        app.ed.settings.layer_list_height = (list_h + sresp.drag_delta().y).max(80.0);
    }
    let sresp = sresp.on_hover_text("Arraste para mudar a altura da lista");
    if sresp.double_clicked() {
        app.ed.settings.layer_list_height = 260.0;
    }

    egui::ScrollArea::vertical().id_salt("layer-props").auto_shrink([false, false]).show(ui, |ui| properties(app, ui));
}

/// Something done to a layer mask or an adjustment mask, from the side panel or the options bar.
#[derive(Clone, Copy)]
pub enum MaskAction {
    /// Start (true) or stop painting into this mask.
    Paint(Target, bool),
    /// The mask becomes the current selection.
    FromSelection(Target),
    Invert(Target),
    /// Drops an adjustment's mask: it acts on the whole layer.
    Everywhere(u64),
    /// Bakes an adjustment into the pixels.
    MergeAdjustment(u64),
    AddLayerMask,
    ApplyLayerMask,
    RemoveLayerMask,
    /// New adjustment, masked by the selection when there is one.
    NewAdjustment,
}

pub fn mask_action(doc: &mut crate::doc::Document, ed: &mut crate::app::Editor, a: MaskAction) {
    if doc.layers.is_empty() {
        return;
    }
    let i = doc.active;
    let sel = doc.selection.clone();
    match a {
        MaskAction::Paint(t, on) => {
            ed.target = if on { t } else { Target::Pixels };
            if on && !matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill) {
                ed.tool = Tool::Brush;
            }
        }
        MaskAction::FromSelection(t) => {
            doc.checkpoint(if t == Target::LayerMask { "Máscara pela seleção" } else { "Máscara do ajuste" });
            let l = &mut doc.layers[i];
            let m = selection_mask(&sel, l).map(std::sync::Arc::new);
            match t {
                Target::LayerMask => l.mask = m.or(l.mask.take()),
                Target::AdjustmentMask(id) => {
                    if let Some(a) = l.adjustment_mut(id) {
                        a.mask = m;
                    }
                }
                Target::Pixels => {}
            }
            l.touch();
            doc.selection = None;
            ed.target = t;
        }
        MaskAction::Invert(t) => {
            doc.checkpoint("Inverter máscara");
            let l = &mut doc.layers[i];
            if let Some(m) = l.target_mask_mut(t) {
                for p in m.pixels_mut() {
                    p.0[0] = 255 - p.0[0];
                }
            }
            l.touch();
        }
        MaskAction::Everywhere(id) => {
            doc.checkpoint("Máscara do ajuste");
            let l = &mut doc.layers[i];
            if let Some(a) = l.adjustment_mut(id) {
                a.mask = None;
            }
            l.touch();
        }
        MaskAction::MergeAdjustment(id) => {
            doc.checkpoint("Mesclar ajuste");
            let l = &mut doc.layers[i];
            if let Some(pos) = l.adjustments.iter().position(|a| a.id == id) {
                let a = l.adjustments.remove(pos);
                if a.visible {
                    let w = |x: u32, y: u32| a.mask.as_ref().map_or(1.0, |m| m.get_pixel(x, y).0[0] as f32 / 255.0);
                    a.params.apply(l.image_mut(), &w);
                }
            }
            l.touch();
            ed.adj_open = None;
            if ed.target == Target::AdjustmentMask(id) {
                ed.target = Target::Pixels;
            }
        }
        MaskAction::AddLayerMask => {
            doc.checkpoint("Adicionar máscara");
            let l = &mut doc.layers[i];
            let m = selection_mask(&sel, l).unwrap_or_else(|| image::GrayImage::from_pixel(l.width(), l.height(), image::Luma([255])));
            l.mask = Some(std::sync::Arc::new(m));
            l.touch();
            doc.selection = None;
            ed.target = Target::LayerMask;
            if !matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Select | Tool::Lasso) {
                ed.tool = Tool::Brush;
            }
        }
        MaskAction::ApplyLayerMask => {
            doc.checkpoint("Aplicar máscara");
            let l = &mut doc.layers[i];
            if let Some(m) = l.mask.take() {
                for (x, y, p) in l.image_mut().enumerate_pixels_mut() {
                    p.0[3] = (p.0[3] as u32 * m.get_pixel(x, y).0[0] as u32 / 255) as u8;
                }
            }
            l.touch();
            ed.target = Target::Pixels;
        }
        MaskAction::RemoveLayerMask => {
            doc.checkpoint("Remover máscara");
            let l = &mut doc.layers[i];
            l.mask = None;
            l.touch();
            ed.target = Target::Pixels;
        }
        MaskAction::NewAdjustment => {
            doc.checkpoint("Novo ajuste");
            let l = &mut doc.layers[i];
            let a = crate::doc::Adjustment::new(format!("Ajuste {}", l.adjustments.len() + 1), selection_mask(&sel, l));
            ed.adj_open = Some(a.id);
            // Like Photoshop: the selection became the mask. More areas picked now are added to it.
            ed.target = Target::AdjustmentMask(a.id);
            l.adjustments.push(a);
            l.touch();
            doc.selection = None;
        }
    }
}

/// One button of a mask action group (a toggle when `on` is set).
struct ActBtn {
    text: String,
    on: Option<bool>,
    enabled: bool,
    tip: &'static str,
    act: MaskAction,
}

impl ActBtn {
    fn new(text: impl Into<String>, tip: &'static str, act: MaskAction) -> Self {
        ActBtn { text: text.into(), on: None, enabled: true, tip, act }
    }
    fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    fn toggle(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
}

/// Draws the buttons (reversed for a right-to-left layout) and returns the clicked action.
fn act_buttons(ui: &mut egui::Ui, mut btns: Vec<ActBtn>, reversed: bool) -> Option<MaskAction> {
    if reversed {
        btns.reverse();
    }
    let mut out = None;
    for b in btns {
        let r = match b.on {
            Some(mut on) => {
                let r = ui.toggle_value(&mut on, b.text);
                if r.clicked() {
                    out = Some(match b.act {
                        MaskAction::Paint(t, _) => MaskAction::Paint(t, on),
                        a => a,
                    });
                }
                r
            }
            None => {
                let r = ui.add_enabled(b.enabled, egui::Button::new(b.text));
                if r.clicked() {
                    out = Some(b.act);
                }
                r
            }
        };
        let r = r.on_hover_text(b.tip);
        if !b.enabled {
            r.on_disabled_hover_text("Faça uma seleção primeiro");
        }
    }
    out
}

/// The buttons of an open adjustment (its card in the panel, or the options bar when `compact`).
fn adjustment_btns(doc: &crate::doc::Document, ed: &crate::app::Editor, id: u64, has_mask: bool, compact: bool) -> Vec<ActBtn> {
    let t = Target::AdjustmentMask(id);
    let sel = if compact { format!("{} Na seleção", icon::SELECTION) } else { "Máscara = seleção".to_owned() };
    vec![
        ActBtn::new(format!("{} Pintar máscara", icon::PAINT_BRUSH), "Pincel e borracha passam a pintar onde o ajuste age", MaskAction::Paint(t, true)).toggle(ed.target == t),
        ActBtn::new(sel, "O ajuste passa a agir só na área selecionada", MaskAction::FromSelection(t)).enabled(doc.selection.is_some()),
        ActBtn::new(format!("{} Inverter", icon::SWAP), "Troca a área onde o ajuste age", MaskAction::Invert(t)).enabled(has_mask),
        ActBtn::new(format!("{} Camada toda", icon::SQUARE), "Remove a máscara: o ajuste vale para a camada inteira", MaskAction::Everywhere(id)).enabled(has_mask),
        ActBtn::new(format!("{} Mesclar nos pixels", icon::STACK), "Grava o ajuste na imagem e remove-o da lista", MaskAction::MergeAdjustment(id)),
    ]
}

fn adjustment_buttons(ui: &mut egui::Ui, doc: &mut crate::doc::Document, ed: &mut crate::app::Editor, id: u64, has_mask: bool, compact: bool) {
    let btns = adjustment_btns(doc, ed, id, has_mask, compact);
    if let Some(a) = act_buttons(ui, btns, false) {
        mask_action(doc, ed, a);
    }
}

/// Context buttons in the options bar: the open adjustment, the layer mask being painted, or
/// what to do with a selection. The bar's right side is laid out right to left, so everything
/// here is added in reverse to read left to right.
fn context_actions(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let doc = &mut tab.doc;
    let ed = &mut app.ed;
    let Some(l) = doc.active_layer() else { return };
    let adj = ed.adj_open.and_then(|id| l.adjustment(id).map(|a| (id, a.name.clone(), a.mask.is_some())));
    let mask_target = ed.target == Target::LayerMask && l.mask.is_some();
    let has_sel = doc.selection.is_some();
    let has_layer_mask = l.mask.is_some();
    if adj.is_none() && !mask_target && !has_sel {
        return;
    }
    ui.separator();
    ui.spacing_mut().item_spacing.x = 4.0;
    let (title, btns) = if let Some((id, name, has_mask)) = adj {
        if ui.button(icon::X).on_hover_text("Fechar o ajuste (volta a pintar os pixels)").clicked() {
            ed.adj_open = None;
            ed.target = Target::Pixels;
        }
        (RichText::new(format!("{} {name}", icon::SLIDERS_HORIZONTAL)).color(theme::ACCENT), adjustment_btns(doc, ed, id, has_mask, true))
    } else if mask_target {
        let t = Target::LayerMask;
        (
            RichText::new(format!("{} Máscara da camada", icon::CIRCLE_HALF)).color(theme::ACCENT),
            vec![
                ActBtn::new(format!("{} = Seleção", icon::SELECTION), "A máscara passa a ser a seleção", MaskAction::FromSelection(t)).enabled(has_sel),
                ActBtn::new(format!("{} Inverter", icon::SWAP), "Troca o que aparece e o que fica escondido", MaskAction::Invert(t)),
                ActBtn::new(format!("{} Aplicar", icon::CHECK), "Grava a máscara no alpha e remove a máscara", MaskAction::ApplyLayerMask),
                ActBtn::new(format!("{} Voltar aos pixels", icon::IMAGE), "Pincel e borracha voltam a pintar a imagem", MaskAction::Paint(t, false)),
            ],
        )
    } else {
        let mut v = vec![ActBtn::new(format!("{} Novo ajuste", icon::SLIDERS_HORIZONTAL), "Cria um ajuste (brilho, cor…) que age só na seleção", MaskAction::NewAdjustment)];
        if !has_layer_mask {
            v.push(ActBtn::new(format!("{} Máscara", icon::CIRCLE_HALF), "Esconde o que está fora da seleção, sem apagar", MaskAction::AddLayerMask));
        }
        (RichText::new(format!("{} Seleção:", icon::SELECTION)).color(theme::TEXT_DIM), v)
    };
    if let Some(a) = act_buttons(ui, btns, true) {
        mask_action(doc, ed, a);
    }
    ui.label(title);
}

/// Selection as a mask over a layer (layer pixels).
fn selection_mask(sel: &Option<crate::doc::Selection>, l: &Layer) -> Option<image::GrayImage> {
    sel.as_ref()?;
    let w = crate::app::layer_weight(sel, l.x, l.y);
    Some(image::GrayImage::from_fn(l.width(), l.height(), |x, y| image::Luma([(w(x, y) * 255.0).round() as u8])))
}

fn properties(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let doc = &mut tab.doc;
    let Some(l) = doc.layers.get(doc.active) else { return };
    theme::section(ui, "Propriedades");
    let n_sel = doc.selected_indices().len();
    if n_sel > 1 {
        ui.label(RichText::new(format!("{n_sel} camadas selecionadas")).small().color(theme::ACCENT));
    }
    let mut opacity = l.opacity * 100.0;
    let (mut x, mut y) = (l.x, l.y);
    let has_mask = l.mask.is_some();
    egui::Grid::new("layer-props").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label("Opacidade");
        let r = widgets::slider(ui, &mut opacity, 0.0..=100.0, |s| s.suffix("%"));
        if r.drag_started() || (r.changed() && !r.dragged()) {
            doc.checkpoint("Opacidade");
        }
        if r.changed() {
            doc.layers[doc.active].opacity = opacity / 100.0;
        }
        ui.end_row();
        ui.label("Posição");
        ui.horizontal(|ui| {
            let rx = ui.add(egui::DragValue::new(&mut x).prefix("x "));
            let ry = ui.add(egui::DragValue::new(&mut y).prefix("y "));
            if rx.changed() || ry.changed() {
                if rx.drag_started() || ry.drag_started() || !(rx.dragged() || ry.dragged()) {
                    doc.checkpoint("Mover camada");
                }
                doc.layers[doc.active].x = x;
                doc.layers[doc.active].y = y;
            }
        });
        ui.end_row();
        ui.label("Tamanho");
        ui.horizontal(|ui| {
            let l = &doc.layers[doc.active];
            ui.label(RichText::new(format!("{} × {} px", l.width(), l.height())).color(theme::TEXT_DIM));
            if ui.small_button(format!("{} Transformar", icon::BOUNDING_BOX)).on_hover_text("Escala e rotação (T)").clicked() {
                app.ed.tool = Tool::Transform;
            }
        });
        ui.end_row();
    });

    // ---- layer mask
    ui.add_space(8.0);
    widgets::section(ui, "Máscara da camada", "Esconde partes da camada sem apagar os pixels.\nBranco = visível, preto = escondido.\n\nCom uma seleção ativa, a máscara já nasce com a forma da seleção.\nClique na miniatura da máscara (na lista de camadas) para pintá-la.");
    ui.horizontal_wrapped(|ui| {
        if !has_mask {
            let from_sel = doc.selection.is_some();
            let label = if from_sel { "Adicionar (da seleção)" } else { "Adicionar máscara" };
            if ui.button(format!("{} {label}", icon::CIRCLE_HALF)).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::AddLayerMask);
            }
        } else {
            let mut painting = app.ed.target == Target::LayerMask;
            if ui.toggle_value(&mut painting, format!("{} Pintar", icon::PAINT_BRUSH)).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::Paint(Target::LayerMask, painting));
            }
            if ui.add_enabled(doc.selection.is_some(), egui::Button::new("= Seleção")).on_hover_text("A máscara passa a ser a seleção").on_disabled_hover_text("Faça uma seleção primeiro").clicked() {
                mask_action(doc, &mut app.ed, MaskAction::FromSelection(Target::LayerMask));
            }
            if ui.button("Inverter").clicked() {
                mask_action(doc, &mut app.ed, MaskAction::Invert(Target::LayerMask));
            }
            if ui.button("Aplicar").on_hover_text("Grava a máscara no alpha e remove a máscara").clicked() {
                mask_action(doc, &mut app.ed, MaskAction::ApplyLayerMask);
            }
            if ui.button(RichText::new("Remover").color(theme::DANGER)).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::RemoveLayerMask);
            }
        }
    });

    // ---- non-destructive adjustments
    ui.add_space(8.0);
    widgets::section(ui, "Ajustes da camada", "Brilho, cor, saturação… sem estragar os pixels: dá para mudar ou apagar depois.\n\nCada ajuste tem a sua própria máscara. Exemplo num atlas de vegetação:\n1. Selecione uma árvore com o laço (L).\n2. \"Novo ajuste na seleção\" e mexa nos valores.\n3. Com o ajuste aberto, cada área que você selecionar (retângulo ou laço) é somada à máscara dele; Alt subtrai.\n4. Para outra árvore com outro tom, crie outro ajuste.\n\nClique na miniatura branca do ajuste para pintar onde ele age.");
    ui.horizontal_wrapped(|ui| {
        let from_sel = doc.selection.is_some();
        let label = if from_sel { "Novo ajuste na seleção" } else { "Novo ajuste" };
        if ui.button(format!("{} {label}", icon::PLUS)).clicked() {
            mask_action(doc, &mut app.ed, MaskAction::NewAdjustment);
        }
    });
    let open = app.ed.adj_open.and_then(|id| doc.layers[doc.active].adjustment(id).map(|a| (id, a.name.clone(), a.params, a.mask.is_some())));
    if let Some((id, mut name, mut params, has_mask)) = open {
        theme::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::SLIDERS_HORIZONTAL).color(theme::ACCENT));
                if ui.add(egui::TextEdit::singleline(&mut name).desired_width(150.0)).changed() {
                    if let Some(a) = doc.layers[doc.active].adjustment_mut(id) {
                        a.name = name.clone();
                    }
                }
            });
            if crate::dialogs::adjustment_sliders(ui, id, &mut params) {
                doc.checkpoint_merge("Editar ajuste", app.ed.gesture);
                let l = &mut doc.layers[doc.active];
                if let Some(a) = l.adjustment_mut(id) {
                    a.params = params;
                }
                l.touch();
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                adjustment_buttons(ui, doc, &mut app.ed, id, has_mask, false);
            });
        });
    }

    ui.add_space(10.0);
    theme::section(ui, "Ações rápidas");
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{} Ajustes…", icon::SLIDERS_HORIZONTAL)).clicked() {
            app.dialog = crate::dialogs::open_adjust(app);
            return;
        }
        if ui.button(format!("{} Remover fundo", icon::MAGIC_WAND)).clicked() {
            app.dialog = crate::dialogs::open_color_to_alpha(app);
            return;
        }
        if ui.button(format!("{} Seamless", icon::INFINITY)).clicked() {
            app.dialog = crate::dialogs::open_seamless(app);
            return;
        }
        if ui.button(format!("{} Repetir", icon::REPEAT)).clicked() {
            app.dialog = app.tab().map(|t| Dialog::repeat(&t.doc));
            return;
        }
        if ui.button(format!("{} Alpha → camada", icon::DROP)).on_hover_text("Cria uma camada em tons de cinza com o canal alpha").clicked() {
            crate::app::extract_channel(&mut app.tabs[app.active].doc, crate::ops::channels::Channel::A);
        }
    });
}

fn merge_down(doc: &mut crate::doc::Document) {
    let i = doc.active;
    let (top, bottom) = (doc.layers[i].clone(), doc.layers[i - 1].clone());
    let r = top.rect().union(&bottom.rect());
    let mut t = top;
    let mut b = bottom.clone();
    t.x -= r.x;
    t.y -= r.y;
    b.x -= r.x;
    b.y -= r.y;
    let mut b_vis = b.clone();
    b_vis.visible = true;
    b_vis.opacity = bottom.opacity;
    let img = crate::doc::composite_layers(r.w as u32, r.h as u32, &[&b_vis, &t]);
    doc.checkpoint("Mesclar camadas");
    let mut merged = Layer::new(bottom.name.clone(), img);
    merged.x = r.x;
    merged.y = r.y;
    doc.layers.remove(i);
    doc.layers[i - 1] = merged;
    doc.active = i - 1;
}
