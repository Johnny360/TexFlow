//! Side panels and bars: tabs, toolbar, tool options, layers and status.

use egui::{Color32, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;

use crate::app::{CanvasBg, Dock, TexFlowApp, Tool, color32};
use crate::dialogs::Dialog;
use crate::doc::Layer;
use crate::theme;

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
                let r = frame
                    .show(ui, |ui| {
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
                    })
                    .response
                    .interact(Sense::click());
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
    ui.horizontal(|ui| {
        ui.label(RichText::new(app.ed.tool.icon()).size(16.0).color(theme::ACCENT));
        ui.label(RichText::new(app.ed.tool.name()).strong());
        ui.separator();
        let s = &mut app.ed.settings;
        match app.ed.tool {
            Tool::Move => {
                ui.toggle_value(&mut s.snap, format!("{} Snap", icon::MAGNET)).on_hover_text("Grudar nas bordas de outras imagens e da tela");
                ui.toggle_value(&mut s.no_overlap, format!("{} Sem sobreposição", icon::INTERSECT)).on_hover_text("Impede que uma imagem atravesse outra ao arrastar");
                ui.add_enabled(s.snap, egui::Slider::new(&mut s.snap_distance, 2.0..=40.0).text("distância").suffix(" px"));
                ui.separator();
                if ui.button(format!("{} Organizar atlas…", icon::SQUARES_FOUR)).clicked() {
                    app.dialog = Some(Dialog::atlas());
                }
                ui.label(RichText::new("Shift = travar eixo").small().color(theme::TEXT_DIM));
            }
            Tool::Brush | Tool::Eraser => {
                ui.add(egui::Slider::new(&mut s.brush_size, 1.0..=500.0).logarithmic(true).text("tamanho").suffix(" px"));
                ui.add(egui::Slider::new(&mut s.brush_hardness, 0.0..=1.0).text("dureza"));
                ui.add(egui::Slider::new(&mut s.brush_flow, 0.01..=1.0).text("fluxo"));
                let has_mask = app.tabs.get(app.active).and_then(|t| t.doc.active_layer()).is_some_and(|l| l.mask.is_some());
                ui.add_enabled(has_mask, egui::Checkbox::new(&mut app.ed.edit_mask, "Pintar na máscara"))
                    .on_hover_text("Branco revela, preto esconde. Adicione uma máscara no painel de camadas.");
            }
            Tool::Fill => {
                ui.add(egui::Slider::new(&mut s.fill_tolerance, 0..=255).text("tolerância"));
                ui.label(RichText::new("Para preencher tudo: Editar → Preencher com a cor primária").small().color(theme::TEXT_DIM));
            }
            Tool::Select => {
                ui.label(RichText::new("Arraste para selecionar. Ajustes, preenchimento, cópia e seamless respeitam a seleção.").small().color(theme::TEXT_DIM));
            }
            Tool::Eyedropper => {
                ui.label(RichText::new("Clique para pegar a cor da imagem").small().color(theme::TEXT_DIM));
            }
            Tool::Hand => {
                ui.label(RichText::new("Dica: segure Espaço ou o botão do meio com qualquer ferramenta").small().color(theme::TEXT_DIM));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let s = &mut app.ed.settings;
            ui.toggle_value(&mut s.tile_preview, format!("{} Prévia repetida", icon::GRID_FOUR))
                .on_hover_text("Mostra a textura se repetindo para conferir emendas (T)");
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
            ui.toggle_value(&mut s.smooth_zoom, format!("{} Suave", icon::FRAME_CORNERS))
                .on_hover_text("Zoom suave em vez de pixels aparentes");
        });
    });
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
    Select(usize),
    ToggleVisible(usize),
    ToggleLock(usize),
    StartRename(usize),
    FinishRename(usize, String),
}

pub fn layers_panel(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let ctx = ui.ctx().clone();
    let doc = &mut tab.doc;

    ui.horizontal(|ui| {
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
        }
        if b(ui, icon::COPY_SIMPLE, "Duplicar (Ctrl+J)") {
            if let Some(l) = doc.active_layer().cloned() {
                doc.checkpoint("Duplicar camada");
                let mut c = l;
                c.id = crate::doc::next_id();
                c.name = format!("{} cópia", c.name);
                c.touch();
                doc.add_layer(c);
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
        if b(ui, icon::TRASH, "Excluir camada") && !doc.layers.is_empty() {
            doc.checkpoint("Excluir camada");
            doc.layers.remove(doc.active);
            doc.active = doc.active.min(doc.layers.len().saturating_sub(1));
        }
    });
    ui.add_space(4.0);

    let mut action = None;
    let list_h = (ui.available_height() * 0.55).max(160.0);
    egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        // Top layer first, like every image editor.
        for i in (0..doc.layers.len()).rev() {
            let active = i == doc.active;
            let tex = app.ed.textures.layer(&ctx, &mut doc.layers[i]);
            let l = &doc.layers[i];
            let fill = if active { theme::ACCENT_DIM } else { theme::SURFACE };
            let resp = egui::Frame::new()
                .fill(fill)
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(6, 4))
                .stroke(if active { Stroke::new(1.0, theme::ACCENT) } else { Stroke::NONE })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let eye = if l.visible { icon::EYE } else { icon::EYE_SLASH };
                        if ui.add(egui::Button::new(eye).frame(false)).on_hover_text("Mostrar/ocultar").clicked() {
                            action = Some(LayerAction::ToggleVisible(i));
                        }
                        // Thumbnail on a checkerboard.
                        let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                        ui.painter().rect_filled(r, 4.0, Color32::from_gray(0x33));
                        let aspect = l.width() as f32 / l.height().max(1) as f32;
                        let size = if aspect >= 1.0 { vec2(34.0, 34.0 / aspect) } else { vec2(34.0 * aspect, 34.0) };
                        let img_r = egui::Rect::from_center_size(r.center(), size);
                        ui.painter().image(tex, img_r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                        if l.mask.is_some() {
                            ui.label(RichText::new(icon::CIRCLE_HALF).color(theme::TEXT_DIM)).on_hover_text("Tem máscara");
                        }

                        let renaming = matches!(&app.ed.renaming, Some((id, _)) if *id == l.id);
                        if renaming {
                            if let Some((_, name)) = &mut app.ed.renaming {
                                let r = ui.add(egui::TextEdit::singleline(name).desired_width(110.0));
                                r.request_focus();
                                if r.lost_focus() {
                                    action = Some(LayerAction::FinishRename(i, name.trim().to_owned()));
                                }
                            }
                        } else {
                            let col = if l.visible { theme::TEXT } else { theme::TEXT_DIM };
                            let r = ui.add(egui::Label::new(RichText::new(&l.name).color(col)).truncate().sense(Sense::click()));
                            if r.double_clicked() {
                                action = Some(LayerAction::StartRename(i));
                            } else if r.clicked() {
                                action = Some(LayerAction::Select(i));
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lock = if l.locked { icon::LOCK } else { icon::LOCK_OPEN };
                            let col = if l.locked { theme::ACCENT } else { theme::TEXT_DIM };
                            if ui.add(egui::Button::new(RichText::new(lock).color(col)).frame(false)).on_hover_text("Travar camada").clicked() {
                                action = Some(LayerAction::ToggleLock(i));
                            }
                        });
                    });
                })
                .response
                .interact(Sense::click());
            if resp.clicked() && action.is_none() {
                action = Some(LayerAction::Select(i));
            }
            ui.add_space(3.0);
        }
    });

    match action {
        Some(LayerAction::Select(i)) => doc.active = i,
        Some(LayerAction::ToggleVisible(i)) => {
            doc.checkpoint("Visibilidade");
            doc.layers[i].visible = !doc.layers[i].visible;
        }
        Some(LayerAction::ToggleLock(i)) => doc.layers[i].locked = !doc.layers[i].locked,
        Some(LayerAction::FinishRename(i, new)) => {
            app.ed.renaming = None;
            if !new.is_empty() && new != doc.layers[i].name {
                doc.checkpoint("Renomear camada");
                doc.layers[i].name = new;
            }
        }
        Some(LayerAction::StartRename(i)) => {
            doc.active = i;
            app.ed.renaming = Some((doc.layers[i].id, doc.layers[i].name.clone()));
        }
        None => {}
    }

    ui.add_space(8.0);
    ui.separator();
    theme::section(ui, "Propriedades");
    let Some(l) = doc.layers.get(doc.active) else { return };
    let mut opacity = l.opacity * 100.0;
    let (mut x, mut y) = (l.x, l.y);
    let has_mask = l.mask.is_some();
    egui::Grid::new("layer-props").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label("Opacidade");
        let r = ui.add(egui::Slider::new(&mut opacity, 0.0..=100.0).suffix("%"));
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
    });

    ui.add_space(6.0);
    theme::section(ui, "Máscara da camada");
    ui.horizontal_wrapped(|ui| {
        if !has_mask {
            if ui.button(format!("{} Adicionar máscara", icon::CIRCLE_HALF)).on_hover_text("Esconde partes da camada sem apagar pixels").clicked() {
                doc.checkpoint("Adicionar máscara");
                let l = &mut doc.layers[doc.active];
                l.mask = Some(std::sync::Arc::new(image::GrayImage::from_pixel(l.width(), l.height(), image::Luma([255]))));
                l.touch();
                app.ed.edit_mask = true;
            }
        } else {
            ui.checkbox(&mut app.ed.edit_mask, "Pintar na máscara");
            if ui.button("Aplicar").on_hover_text("Grava a máscara no alpha e remove a máscara").clicked() {
                doc.checkpoint("Aplicar máscara");
                let l = &mut doc.layers[doc.active];
                if let Some(m) = l.mask.take() {
                    for (x, y, p) in l.image_mut().enumerate_pixels_mut() {
                        p.0[3] = (p.0[3] as u32 * m.get_pixel(x, y).0[0] as u32 / 255) as u8;
                    }
                }
                l.touch();
                app.ed.edit_mask = false;
            }
            if ui.button("Inverter").clicked() {
                doc.checkpoint("Inverter máscara");
                let l = &mut doc.layers[doc.active];
                if let Some(m) = l.mask_mut() {
                    for p in m.pixels_mut() {
                        p.0[0] = 255 - p.0[0];
                    }
                }
                l.touch();
            }
            if ui.button(RichText::new("Remover").color(theme::DANGER)).clicked() {
                doc.checkpoint("Remover máscara");
                let l = &mut doc.layers[doc.active];
                l.mask = None;
                l.touch();
                app.ed.edit_mask = false;
            }
        }
    });

    ui.add_space(10.0);
    theme::section(ui, "Ações rápidas");
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{} Ajustes", icon::SLIDERS_HORIZONTAL)).clicked() {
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
