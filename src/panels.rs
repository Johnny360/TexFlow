//! Side panels and bars: tabs, toolbar, tool options, layers and status.

use egui::{Color32, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;

use crate::app::{CanvasBg, Dock, GradientKind, SelShape, ShapeFill, ShapeKind, TexFlowApp, Tool};
use crate::dialogs::Dialog;
use crate::doc::{BlendMode, Layer, Target};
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
                            if ui.add(egui::Button::new(RichText::new(icon::X).small()).frame(false)).on_hover_text(tr!("Close (Ctrl+W)", "Fechar (Ctrl+W)")).clicked() {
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
            if ui.add(egui::Button::new(icon::PLUS).frame(false)).on_hover_text(tr!("New document (Ctrl+N)", "Novo documento (Ctrl+N)")).clicked() {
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
            // The gradient icon is drawn (no font icon reads clearly as a gradient).
            let drawn = t == Tool::Gradient;
            let btn = egui::Button::new(RichText::new(if drawn { "" } else { t.icon() }).size(19.0))
                .min_size(vec2(36.0, 36.0))
                .selected(selected)
                .frame(selected);
            let r = ui.add(btn);
            if drawn {
                let col = if selected { ui.visuals().selection.stroke.color } else { ui.style().interact(&r).fg_stroke.color };
                widgets::gradient_icon(ui.painter(), r.rect.center(), 18.0, col);
            }
            if r.on_hover_text(format!("{}  ({:?})", t.name(), t.key())).clicked() {
                app.ed.tool = t;
            }
        }
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(6.0);

        // Primary / secondary colours, Photoshop-style overlapping swatches: a click opens the picker.
    let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
    let back = egui::Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(24.0, 24.0));
    let front = egui::Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(24.0, 24.0));
    let s = &mut app.ed.settings;
    let rb = ui.interact(back, ui.scope_id().with("secondary"), Sense::click()).on_hover_text(tr!("Secondary color — click to pick", "Cor secundária — clique para escolher"));
    let rf = ui.interact(front, ui.scope_id().with("primary"), Sense::click()).on_hover_text(tr!("Primary color — click to pick (X swaps them)", "Cor primária — clique para escolher (X troca as duas)"));
    widgets::swatch(ui.painter(), back, s.secondary);
    widgets::swatch(ui.painter(), front, s.primary);
    ui.painter().rect_stroke(front, 5.0, Stroke::new(1.5, Color32::from_gray(200)), egui::StrokeKind::Inside);
    for (resp, c) in [(&rf, &mut s.primary), (&rb, &mut s.secondary)] {
        egui::Popup::from_toggle_button_response(resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| widgets::color_picker(ui, c));
    }
    ui.add_space(2.0);
    if ui.add(egui::Button::new(RichText::new(icon::ARROWS_LEFT_RIGHT).size(13.0)).frame(false)).on_hover_text(tr!("Swap primary and secondary (X)", "Trocar primária e secundária (X)")).clicked() {
        std::mem::swap(&mut s.primary, &mut s.secondary);
    }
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
            ui.toggle_value(&mut s.tile_preview, tr!("{} Tiled preview", "{} Prévia repetida", icon::GRID_FOUR))
                .on_hover_text(tr!("Shows the texture repeating to check the seams (Shift+T)", "Mostra a textura se repetindo para conferir emendas (Shift+T)"));
            widgets::icon_toggle(ui, &mut s.show_preview, icon::PICTURE_IN_PICTURE, tr!("Preview of the final texture in the corner of the canvas (tiled 2×2; change it in View)", "Prévia da textura final no canto da tela (repetida 2×2; mude em Exibir)"));
            let mut show_out = !s.clip_outside;
            if widgets::icon_toggle(ui, &mut show_out, icon::FRAME_CORNERS, tr!("Show what lies outside the canvas (layers that go past the edge)", "Mostrar o que fica fora da tela (camadas que passam da borda)")).clicked() {
                s.clip_outside = !show_out;
            }
            egui::containers::menu::MenuButton::new(icon::CARET_DOWN)
                .config(sticky_menu())
                .ui(ui, |ui| grid_settings(ui, s))
                .0
                .on_hover_text(tr!("Grid settings", "Configurar a grade"));
            ui.toggle_value(&mut s.grid_show, tr!("{} Grid", "{} Grade", icon::GRID_NINE)).on_hover_text(tr!("Reference grid (Ctrl+')", "Grade de referência (Ctrl+')"));
            if context_actions(app, ui) {
                app.crop_to_selection();
            }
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
        // When the window is too narrow the options scroll sideways with the mouse wheel. No
        // scroll bar: it would grow over the options when the mouse passes over it.
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .id_salt("options-scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = 110.0;
        // Number fields keep a minimum width, so typing does not shift everything to their right.
        ui.spacing_mut().interact_size.x = 64.0;
        if app.ed.tool == Tool::Gradient {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            widgets::gradient_icon(ui.painter(), r.center(), 15.0, theme::ACCENT);
        } else {
            ui.label(RichText::new(app.ed.tool.icon()).size(16.0).color(theme::ACCENT));
        }
        ui.label(RichText::new(app.ed.tool.title()).strong());
        ui.separator();
        let tool = app.ed.tool;
        match tool {
            Tool::Move => {
                let s = &mut app.ed.settings;
                ui.toggle_value(&mut s.snap, format!("{} Snap", icon::MAGNET)).on_hover_text(tr!("Snap to the edges of other images and of the canvas", "Grudar nas bordas de outras imagens e da tela"));
                ui.toggle_value(&mut s.no_overlap, tr!("{} No overlap", "{} Sem sobreposição", icon::INTERSECT)).on_hover_text(tr!("Keeps an image from passing through another while dragging (drag much further to jump over it)", "Impede que uma imagem atravesse outra ao arrastar (arraste bem mais longe para pular por cima)"));
                ui.toggle_value(&mut s.show_guides, tr!("{} Guides", "{} Guias", icon::RULER))
                    .on_hover_text(tr!("Shows an orange line where images fit together and a red padlock where movement is blocked", "Mostra uma linha laranja onde as imagens se encaixam e um cadeado vermelho onde o movimento é bloqueado"));
                ui.separator();
                let n = app.tab().map_or(0, |t| t.doc.selected_indices().len());
                if ui.button(tr!("{} Arrange atlas…", "{} Organizar atlas…", icon::SQUARES_FOUR)).clicked() {
                    app.dialog = app.tab().map(|t| Dialog::atlas(&t.doc));
                }
                if ui.button(tr!("{} Repeat…", "{} Repetir…", icon::REPEAT)).on_hover_text(tr!("Clone the layer to the side, below, or both ways", "Clonar a camada ao lado, embaixo ou nos dois sentidos")).clicked() {
                    app.dialog = app.tab().map(|t| Dialog::repeat(&t.doc, app.active));
                }
                if n > 1 {
                    ui.label(RichText::new(tr!("{n} selected", "{n} selecionadas";)).color(theme::ACCENT));
                }
                widgets::help(ui, tr!("Click an image to grab it and drag.\nWith a selection: drag from inside it to move only those pixels.\nShift+click: selects several (from different layers).\nDrag on empty space (or Ctrl+drag): selects with a rectangle.\nShift while dragging: locks the axis.\n\nSnap: sticks to edges (orange line).\nNo overlap: keeps images from passing through each other (red padlock); drag much further to jump over.", "Clique numa imagem para pegá-la e arraste.\nCom uma seleção: arraste de dentro dela para mover só aqueles pixels.\nShift+clique: seleciona várias (de camadas diferentes).\nArraste no vazio (ou Ctrl+arraste): seleciona com um retângulo.\nShift enquanto arrasta: trava o eixo.\n\nSnap: gruda nas bordas (linha laranja).\nSem sobreposição: impede atravessar outra imagem (cadeado vermelho); arraste bem mais longe para pular por cima."));
            }
            Tool::Transform => transform_options(app, ui),
            Tool::Brush | Tool::Eraser => {
                let s = &mut app.ed.settings;
                ui.label(tr!("size", "tamanho"));
                widgets::slider_log(ui, &mut s.brush_size, 1.0..=500.0, " px");
                ui.label(tr!("hardness", "dureza"));
                widgets::slider(ui, &mut s.brush_hardness, 0.0..=1.0, "");
                ui.label(tr!("flow", "fluxo"));
                widgets::slider(ui, &mut s.brush_flow, 0.01..=1.0, "");
                ui.separator();
                target_picker(app, ui);
            }
            Tool::Fill => {
                ui.label(tr!("tolerance", "tolerância"));
                let mut t = app.ed.settings.fill_tolerance as f32;
                if widgets::slider(ui, &mut t, 0.0..=255.0, "").changed() {
                    app.ed.settings.fill_tolerance = t.round() as u8;
                }
                ui.separator();
                target_picker(app, ui);
            }
            Tool::Select => {
                let s = &mut app.ed.settings;
                for shape in SelShape::ALL {
                    if ui.selectable_label(s.sel_shape == shape, format!("{} {}", shape.icon(), shape.label())).on_hover_text(shape.tip()).clicked() {
                        s.sel_shape = shape;
                        app.ed.lasso.clear();
                    }
                }
                ui.separator();
                selection_target(app, ui);
                widgets::help(ui, tr!("Rectangle / Ellipse: drag.\nLasso: drag freehand around the area.\nPolygonal: click the corners; close on the 1st point, with a double click or Enter (Backspace removes a point, Esc cancels).\nShift: add to selection · Alt: subtract · click outside: deselect (Ctrl+D).\n\nWith a selection made, the bar on the right offers: new adjustment, mask, layer via copy (Ctrl+J), crop canvas.\nMove (V): dragging from inside the selection moves only those pixels.", "Retângulo / Elipse: arraste.\nLaço: arraste à mão livre em volta da área.\nPoligonal: clique os cantos; feche no 1º ponto, com duplo clique ou Enter (Backspace desfaz um ponto, Esc cancela).\nShift: soma à seleção · Alt: subtrai · clique fora: desmarca (Ctrl+D).\n\nCom a seleção pronta, a barra à direita oferece: novo ajuste, máscara, nova camada (Ctrl+J), cortar a tela.\nMover (V) arrastando de dentro da seleção move só aqueles pixels."));
            }
            Tool::Gradient => {
                let s = &mut app.ed.settings;
                ui.selectable_value(&mut s.gradient_kind, GradientKind::Linear, format!("{} Linear", icon::GRADIENT));
                ui.selectable_value(&mut s.gradient_kind, GradientKind::Radial, format!("{} Radial", icon::CIRCLE_HALF));
                ui.separator();
                widgets::color_button(ui, &mut s.primary, vec2(26.0, 20.0), tr!("Start color (primary)", "Cor inicial (primária)"));
                ui.label(RichText::new(icon::ARROW_RIGHT).color(theme::TEXT_DIM));
                if s.gradient_to_clear {
                    ui.label(RichText::new(tr!("transparent", "transparente")).color(theme::TEXT_DIM));
                } else {
                    widgets::color_button(ui, &mut s.secondary, vec2(26.0, 20.0), tr!("End color (secondary)", "Cor final (secundária)"));
                }
                ui.toggle_value(&mut s.gradient_to_clear, tr!("To transparent", "Até transparente")).on_hover_text(tr!("From the primary color fading out", "Da cor primária até sumir"));
                if ui.add(egui::Button::new(icon::ARROWS_LEFT_RIGHT).frame(false)).on_hover_text(tr!("Swap the colors", "Inverter as cores")).clicked() {
                    std::mem::swap(&mut s.primary, &mut s.secondary);
                }
                ui.separator();
                target_picker(app, ui);
                widgets::help(ui, tr!("Drag on the image: the gradient goes from where you pressed to where you released.\nShift: 45° angles.\nRespects the selection and the layer's transparency lock (to recolor an icon without changing its shape).", "Arraste na imagem: o degradê vai do ponto onde você apertou até onde soltou.\nShift: ângulos de 45°.\nRespeita a seleção e a trava de transparência da camada (para colorir um ícone sem mudar a forma)."));
            }
            Tool::Shape => {
                // With a shape layer active, the options edit that shape; dragging still makes a new one.
                let editing = app.tab().and_then(|t| t.doc.active_layer()).and_then(|l| l.shape.map(|st| (l.id, l.name.clone(), st)));
                if let Some((id, name, st)) = &editing {
                    if app.ed.shape_synced != Some(*id) {
                        app.ed.settings.load_shape(st);
                        app.ed.shape_synced = Some(*id);
                    }
                    ui.label(RichText::new(tr!("{} Editing \"{name}\"", "{} Editando \"{name}\"", icon::PENCIL_SIMPLE)).color(theme::ACCENT))
                        .on_hover_text(tr!("The options below change this shape. Drag on the canvas to create another one.\nSelect another layer (or no shape) to go back to only creating shapes.", "As opções abaixo mudam esta forma. Arraste na tela para criar outra.\nSelecione outra camada (ou nenhuma forma) para voltar a só criar."));
                    ui.separator();
                } else {
                    app.ed.shape_synced = None;
                }
                let before = app.ed.settings.shape_style();
                shape_options(app, ui);
                let after = app.ed.settings.shape_style();
                let gesture = app.ed.gesture;
                if let (Some((id, _, _)), Some(st)) = (editing, after)
                    && before != after
                    && let Some(d) = app.doc_mut()
                    && let Some(i) = d.layers.iter().position(|l| l.id == id)
                {
                    d.checkpoint_merge(tr!("Edit shape", "Editar forma"), gesture);
                    let l = &mut d.layers[i];
                    l.shape = Some(st);
                    l.refresh();
                }
            }
            Tool::Text => {
                // With a text layer active, the options change that text; a click elsewhere makes a new one.
                let editing = app.tab().and_then(|t| t.doc.active_layer()).and_then(|l| l.text.clone().map(|t| (l.id, l.name.clone(), t)));
                if let Some((id, name, t)) = &editing {
                    if app.ed.text_synced != Some(*id) {
                        app.ed.settings.text = crate::text::TextData { content: String::new(), offset: (0, 0), ..t.clone() };
                        app.ed.text_synced = Some(*id);
                    }
                    ui.label(RichText::new(tr!("{} Editing \"{name}\"", "{} Editando \"{name}\"", icon::PENCIL_SIMPLE)).color(theme::ACCENT))
                        .on_hover_text(tr!("The options below change this text; its words are in Properties.\nClick an empty spot on the canvas to write another one.", "As opções abaixo mudam este texto; as palavras ficam em Propriedades.\nClique num lugar vazio da tela para escrever outro."));
                    ui.separator();
                } else {
                    app.ed.text_synced = None;
                }
                let before = app.ed.settings.text.clone();
                text_options(ui, &mut app.ed.settings.text);
                let after = app.ed.settings.text.clone();
                let gesture = app.ed.gesture;
                if let Some((id, _, t)) = editing
                    && before != after
                    && let Some(d) = app.doc_mut()
                    && let Some(i) = d.layers.iter().position(|l| l.id == id)
                {
                    d.checkpoint_merge(tr!("Edit text", "Editar texto"), gesture);
                    let l = &mut d.layers[i];
                    l.text = Some(crate::text::TextData { content: t.content, offset: t.offset, ..after });
                    l.refresh();
                }
                // Rotation of the text being edited (also possible with Transform).
                if let Some(id) = app.ed.text_synced
                    && let Some(d) = app.doc_mut()
                    && let Some(i) = d.layers.iter().position(|l| l.id == id && l.text.is_some())
                {
                    ui.separator();
                    let mut deg = d.layers[i].angle().to_degrees();
                    let r = widgets::num(ui, egui::DragValue::new(&mut deg).range(-360.0..=360.0).speed(0.5).max_decimals(1).prefix(format!("{} ", icon::ARROW_CLOCKWISE)).suffix("°"), "⟳ -360.0°")
                        .on_hover_text(tr!("Rotation of the text", "Rotação do texto"));
                    if r.changed() {
                        d.checkpoint_merge(tr!("Rotate text", "Girar texto"), gesture);
                        d.layers[i].set_angle(deg.to_radians());
                    }
                }
            }
            Tool::Eyedropper => {
                widgets::help(ui, tr!("Click (or drag) on the image to pick the primary color.", "Clique (ou arraste) na imagem para pegar a cor primária."));
            }
            Tool::Hand => {
                widgets::help(ui, tr!("Drag to pan.\nWith any tool: hold Space or the middle mouse button.\nMouse wheel: zoom · Ctrl+0: fit to screen · Ctrl+1: 100%.", "Arraste para navegar.\nCom qualquer ferramenta: segure Espaço ou o botão do meio do mouse.\nRoda do mouse: zoom · Ctrl+0: enquadrar · Ctrl+1: 100%."));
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
    ui.checkbox(&mut s.grid_show, tr!("Show grid  [Ctrl+']", "Mostrar grade  [Ctrl+']"));
    ui.add_enabled_ui(s.grid_show, |ui| {
        ui.radio_value(&mut s.grid_mode, GridMode::Divisions, tr!("Columns × rows", "Colunas × linhas"));
        ui.add_enabled_ui(s.grid_mode == GridMode::Divisions, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                widgets::num(ui, egui::DragValue::new(&mut s.grid_cols).range(1..=256).prefix(tr!("columns ", "colunas ")), tr!("columns 256", "colunas 256"));
                widgets::num(ui, egui::DragValue::new(&mut s.grid_rows).range(1..=256).prefix(tr!("rows ", "linhas ")), tr!("rows 256", "linhas 256"));
            });
        });
        ui.radio_value(&mut s.grid_mode, GridMode::Cells, tr!("Squares", "Quadrados"));
        ui.add_enabled_ui(s.grid_mode == GridMode::Cells, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                widgets::num(ui, egui::DragValue::new(&mut s.grid_cell).range(2..=4096).suffix(" px"), "4096 px");
                for c in [16u32, 32, 64, 128, 256] {
                    if ui.small_button(c.to_string()).clicked() {
                        s.grid_cell = c;
                    }
                }
            });
        });
        ui.separator();
        ui.checkbox(&mut s.grid_snap, tr!("Snap to grid when moving and resizing", "Encaixar na grade ao mover e redimensionar"));
    });
}

/// With a mask as target, says that the selection goes into it (and lets the user turn it off).
/// Options of the shape tool (kind, fill, border).
/// Font, size, colour and layout of text (options bar).
fn text_options(ui: &mut egui::Ui, t: &mut crate::text::TextData) {
    use crate::text::TextAlign;
    if !crate::text::ready() {
        ui.spinner();
        ui.label(RichText::new(tr!("Loading fonts…", "Carregando fontes…")).color(theme::TEXT_DIM));
        return;
    }
    // A menu that stays open while typing in its search field (a combo box closed on that click).
    let filter_id = egui::Id::unique("text-font-filter");
    let label = RichText::new(format!("{}  {}", t.font, icon::CARET_DOWN));
    egui::containers::menu::MenuButton::from_button(egui::Button::new(label).min_size(vec2(150.0, 0.0)).truncate())
        .config(sticky_menu())
        .ui(ui, |ui| {
            let mut filter: String = ui.data(|d| d.get_temp(filter_id)).unwrap_or_default();
            let r = ui.add(egui::TextEdit::singleline(&mut filter).hint_text(tr!("Search fonts", "Buscar fonte")).desired_width(220.0));
            if r.changed() {
                ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));
            }
            if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            ui.separator();
            let f = filter.to_lowercase();
            let mut picked = None;
            egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_min_width(220.0);
                for fam in crate::text::families().into_iter().filter(|n| f.is_empty() || n.to_lowercase().contains(&f)) {
                    let sel = fam.eq_ignore_ascii_case(&t.font);
                    let r = ui.selectable_label(sel, RichText::new(&fam));
                    if sel && r.gained_focus() {
                        r.scroll_to_me(Some(egui::Align::Center));
                    }
                    if r.clicked() {
                        picked = Some(fam);
                    }
                }
            });
            if let Some(fam) = picked {
                t.font = fam;
                ui.data_mut(|d| d.remove::<String>(filter_id));
                ui.close();
            }
        })
        .0
        .on_hover_text(tr!("Font", "Fonte"));
    if let Some((used, false)) = crate::text::used_family(t) {
        ui.label(RichText::new(icon::WARNING).color(egui::Color32::from_rgb(0xF5, 0xC2, 0x4C))).on_hover_text(tr!(
            "\"{}\" is not installed on this computer: the text is drawn with \"{used}\".\nInstall the font (or pick another one) to see it as it was made.",
            "\"{}\" não está instalada neste computador: o texto é desenhado com \"{used}\".\nInstale a fonte (ou escolha outra) para vê-lo como foi feito.",
            t.font
        ));
    }
    widgets::num(ui, egui::DragValue::new(&mut t.size).range(1.0..=2000.0).suffix(" px").speed(0.5).max_decimals(1), "2000.0 px").on_hover_text(tr!("Font size", "Tamanho da fonte"));
    let mut bold = t.weight >= 600;
    if ui.toggle_value(&mut bold, RichText::new(icon::TEXT_B).strong()).on_hover_text(tr!("Bold", "Negrito")).changed() {
        t.weight = if bold { 700 } else { 400 };
    }
    ui.toggle_value(&mut t.italic, icon::TEXT_ITALIC).on_hover_text(tr!("Italic", "Itálico"));
    widgets::color_button(ui, &mut t.color, vec2(26.0, 20.0), tr!("Text color", "Cor do texto"));
    ui.separator();
    for (a, ic, tip) in [
        (TextAlign::Left, icon::TEXT_ALIGN_LEFT, tr!("Align left", "Alinhar à esquerda")),
        (TextAlign::Center, icon::TEXT_ALIGN_CENTER, tr!("Center", "Centralizar")),
        (TextAlign::Right, icon::TEXT_ALIGN_RIGHT, tr!("Align right", "Alinhar à direita")),
    ] {
        ui.selectable_value(&mut t.align, a, ic).on_hover_text(tip);
    }
    ui.separator();
    widgets::num(ui, egui::DragValue::new(&mut t.line_height).range(0.5..=4.0).speed(0.01).max_decimals(2).prefix("↕ "), "↕ 4.00").on_hover_text(tr!("Line spacing (× font size)", "Espaço entre linhas (× tamanho da fonte)"));
    widgets::num(ui, egui::DragValue::new(&mut t.tracking).range(-200.0..=500.0).speed(0.1).max_decimals(1).prefix("↔ "), "↔ -200.0").on_hover_text(tr!("Letter spacing (px)", "Espaço entre letras (px)"));
    ui.separator();
    widgets::num(ui, egui::DragValue::new(&mut t.arc).range(-360.0..=360.0).speed(1.0).max_decimals(0).prefix("◠ ").suffix("°"), "◠ -360°").on_hover_text(tr!(
        "Arc: bends the text along a circle, like the name on a round badge.\nPositive bulges up (top of the badge), negative curves down (bottom). 0 = straight; 360 = a full circle.",
        "Arco: curva o texto num círculo, como o nome num escudo redondo.\nPositivo curva para cima (parte de cima do escudo), negativo para baixo (parte de baixo). 0 = reto; 360 = um círculo inteiro."
    ));
}

fn shape_options(app: &mut TexFlowApp, ui: &mut egui::Ui) {
                let s = &mut app.ed.settings;
                ui.selectable_value(&mut s.shape_kind, ShapeKind::Rect, tr!("{} Rectangle", "{} Retângulo", icon::RECTANGLE));
                ui.selectable_value(&mut s.shape_kind, ShapeKind::Ellipse, tr!("{} Ellipse", "{} Elipse", icon::CIRCLE));
                if s.shape_kind == ShapeKind::Rect {
                    widgets::num(ui, egui::DragValue::new(&mut s.shape_radius).range(0.0..=512.0).prefix(tr!("corners ", "cantos ")).suffix(" px").speed(0.5), tr!("corners 512 px", "cantos 512 px"));
                }
                ui.separator();
                ui.label(tr!("Fill", "Preench."));
                egui::ComboBox::from_id_salt("shape-fill")
                    .width(96.0)
                    .selected_text(match s.shape_fill {
                        ShapeFill::None => tr!("None", "Nenhum"),
                        ShapeFill::Solid => tr!("Color", "Cor"),
                        ShapeFill::Gradient => tr!("Gradient", "Degradê"),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.shape_fill, ShapeFill::None, tr!("None", "Nenhum"));
                        ui.selectable_value(&mut s.shape_fill, ShapeFill::Solid, tr!("Color", "Cor"));
                        ui.selectable_value(&mut s.shape_fill, ShapeFill::Gradient, tr!("Gradient", "Degradê"));
                    });
                if s.shape_fill != ShapeFill::None {
                    widgets::color_button(ui, &mut s.shape_color, vec2(26.0, 20.0), tr!("Fill color", "Cor do preenchimento"));
                }
                if s.shape_fill == ShapeFill::Gradient {
                    widgets::color_button(ui, &mut s.shape_color2, vec2(26.0, 20.0), tr!("Second gradient color", "Segunda cor do degradê"));
                    if ui.add(egui::Button::new(icon::ARROWS_LEFT_RIGHT).frame(false)).on_hover_text(tr!("Swap the gradient colors", "Trocar as cores do degradê")).clicked() {
                        std::mem::swap(&mut s.shape_color, &mut s.shape_color2);
                    }
                    ui.toggle_value(&mut s.shape_grad_radial, tr!("{} Radial", "{} Radial", icon::CIRCLE_HALF))
                        .on_hover_text(tr!("From the centre out", "Do centro para fora"));
                    if !s.shape_grad_radial {
                        widgets::num(ui, egui::DragValue::new(&mut s.shape_grad_angle).range(-360.0..=360.0).suffix("°").speed(1.0).max_decimals(0), "-360°")
                            .on_hover_text(tr!("Gradient angle: 0° = top to bottom, 90° = left to right", "Ângulo do degradê: 0° = de cima para baixo, 90° = da esquerda para a direita"));
                    }
                }
                ui.separator();
                ui.toggle_value(&mut s.shape_stroke, tr!("{} Stroke", "{} Borda", icon::SQUARE));
                if s.shape_stroke {
                    widgets::color_button(ui, &mut s.shape_stroke_color, vec2(26.0, 20.0), tr!("Stroke color", "Cor da borda"));
                    widgets::num(ui, egui::DragValue::new(&mut s.shape_stroke_width).range(0.5..=256.0).suffix(" px").speed(0.25), "256.00 px");
                }
                widgets::help(ui, tr!("Drag to draw. Shift: square / circle.\nEach shape becomes a new layer.\nFill and stroke have separate colors; keep only the stroke (fill: None) or only the fill.", "Arraste para desenhar. Shift: quadrado / círculo.\nCada forma vira uma camada nova.\nPreenchimento e borda têm cores separadas; deixe só a borda (preenchimento: Nenhum) ou só o preenchimento."));
            }

fn selection_target(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(l) = app.tabs.get(app.active).and_then(|t| t.doc.active_layer()) else { return };
    let name = match app.ed.target {
        Target::Pixels => return,
        Target::LayerMask => tr!("layer mask", "máscara da camada").to_owned(),
        Target::AdjustmentMask(id) => match l.adjustment(id) {
            Some(a) => tr!("\"{}\" mask", "máscara de \"{}\"", a.name),
            None => return,
        },
    };
    let s = &mut app.ed.settings;
    ui.toggle_value(&mut s.sel_to_mask, tr!("{} Selection to {name}", "{} Seleção vira {name}", icon::CIRCLE_HALF))
        .on_hover_text(tr!("On: each selected area is added to the mask (Alt subtracts).\nOff: normal selection.", "Ligado: cada área selecionada é somada à máscara (Alt subtrai).\nDesligado: seleção normal."));
    if ui.button(tr!("{} Back to pixels", "{} Voltar aos pixels", icon::IMAGE)).clicked() {
        app.ed.target = Target::Pixels;
    }
}

/// "Pintando em: pixels / máscara…" for the brush, eraser and bucket.
fn target_picker(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(l) = app.tabs.get(app.active).and_then(|t| t.doc.active_layer()) else { return };
    let mut options = vec![(Target::Pixels, tr!("{} Layer pixels", "{} Pixels da camada", icon::IMAGE))];
    if l.mask.is_some() {
        options.push((Target::LayerMask, tr!("{} Layer mask", "{} Máscara da camada", icon::CIRCLE_HALF)));
    }
    for a in &l.adjustments {
        options.push((Target::AdjustmentMask(a.id), tr!("{} \"{}\" mask", "{} Máscara de \"{}\"", icon::SLIDERS_HORIZONTAL, a.name)));
    }
    if !options.iter().any(|(t, _)| *t == app.ed.target) {
        app.ed.target = Target::Pixels;
    }
    let current = options.iter().find(|(t, _)| *t == app.ed.target).map(|(_, n)| n.clone()).unwrap_or_default();
    ui.label(tr!("Paint on", "Pintar em"));
    egui::ComboBox::from_id_salt("paint-target").selected_text(current).width(230.0).show_ui(ui, |ui| {
        for (t, name) in options {
            ui.selectable_value(&mut app.ed.target, t, name);
        }
    });
    widgets::help(ui, tr!("Pixels: paints the image.\nMask: the white brush reveals/applies, the eraser (or black) hides/removes.\nThe paint bucket on a mask fills the whole selection.\n\nThe painted mask shows in red on the canvas.", "Pixels: pinta a imagem.\nMáscara: o pincel branco mostra/aplica, a borracha (ou preto) esconde/remove.\nO balde numa máscara preenche a seleção inteira.\n\nA máscara pintada aparece em vermelho no canvas."));
}

fn transform_options(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(t) = &mut app.ed.transform else {
        ui.label(RichText::new(tr!("Pick an unlocked layer", "Escolha uma camada destravada")).color(theme::TEXT_DIM));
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
    let rw = widgets::num(ui, egui::DragValue::new(&mut w).range(1.0..=16384.0).prefix(tr!("W ", "L ")).suffix(" px").speed(1.0), tr!("W 16384 px", "L 16384 px"));
    let lock = &mut app.ed.settings.transform_keep_ratio;
    let rl = ui.add(egui::Button::new(if *lock { icon::LINK } else { icon::LINK_BREAK }).selected(*lock).frame(false)).on_hover_text(tr!("Keep proportions (also when dragging the corners)", "Manter proporção (também ao arrastar os cantos)"));
    if rl.clicked() {
        *lock = !*lock;
    }
    let rh = widgets::num(ui, egui::DragValue::new(&mut h).range(1.0..=16384.0).prefix(tr!("H ", "A ")).suffix(" px").speed(1.0), tr!("H 16384 px", "A 16384 px"));
    let rp = widgets::num(ui, egui::DragValue::new(&mut pct).range(1.0..=10000.0).suffix(" %").speed(0.5), "10000 %");
    let ra = widgets::num(ui, egui::DragValue::new(&mut deg).range(-360.0..=360.0).suffix("°").speed(0.5).max_decimals(1), "-360.0°");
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
    ui.selectable_value(&mut s.transform_crop, false, tr!("{} Stretch", "{} Esticar", icon::ARROWS_OUT)).on_hover_text(tr!("Changing the size stretches / shrinks the image", "Mudar o tamanho estica / encolhe a imagem"));
    ui.selectable_value(&mut s.transform_crop, true, tr!("{} Crop", "{} Recortar", icon::CROP)).on_hover_text(tr!("Changing the size crops or extends the layer's area without distorting the image", "Mudar o tamanho corta ou aumenta a área da camada, sem deformar a imagem"));
    ui.separator();
    if ui.add_enabled(changed, egui::Button::new(tr!("{} Apply", "{} Aplicar", icon::CHECK_CIRCLE))).on_hover_text("Enter").clicked()
        && let Some(tab) = app.tabs.get_mut(app.active) {
            crate::canvas::commit_transform(&mut tab.doc, &mut app.ed);
        }
    if ui.add_enabled(changed, egui::Button::new(tr!("Cancel", "Cancelar"))).on_hover_text("Esc").clicked() {
        crate::canvas::cancel_transform(&mut app.ed);
    }
    widgets::help(ui, tr!("Drag the corners or sides to change the size.\nShift: keeps proportions · Ctrl or Alt: from the center.\nDrag just outside the box to rotate (Shift = 15° steps).\nDrag inside to move.\nClick an image on another layer to switch to it.\n\nStretch: the image follows the size. Crop: the image stays the same and the box crops or extends the area.\nWith Snap or the grid on, the box snaps to the edges of the canvas, of other layers and of the grid.\n\nEnter applies · Esc cancels · switching tools also applies.", "Arraste os cantos ou lados para mudar o tamanho.\nShift: mantém a proporção · Ctrl ou Alt: a partir do centro.\nArraste perto da caixa, por fora, para girar (Shift = passos de 15°).\nArraste por dentro para mover.\nClique numa imagem de outra camada para trocar para ela.\n\nEsticar: a imagem acompanha o tamanho. Recortar: a imagem fica igual e a caixa corta ou aumenta a área.\nCom Snap ou a grade ligados, a caixa gruda nas bordas da tela, de outras camadas e da grade.\n\nEnter aplica · Esc cancela · trocar de ferramenta também aplica."));
}

pub fn status_bar(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let dim = |t: String| RichText::new(t).small().color(theme::TEXT_DIM);
        // Each reading keeps the width of its longest value, so the others do not jump around
        // while the cursor moves or the zoom changes.
        let fixed = |ui: &mut egui::Ui, text: String, widest: &str| {
            let font = egui::TextStyle::Small.resolve(ui.style());
            let w = ui.painter().layout_no_wrap(widest.to_owned(), font, Color32::WHITE).size().x + 2.0;
            ui.allocate_ui_with_layout(vec2(w, 16.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(w);
                ui.add(egui::Label::new(dim(text)).truncate());
            });
        };
        match app.tabs.get(app.active) {
            Some(tab) => {
                fixed(ui, format!("{:.0}%", tab.view.zoom * 100.0), "6400%");
                ui.separator();
                fixed(ui, tr!("Canvas {}×{}", "Tela {}×{}", tab.doc.width, tab.doc.height), &tr!("Canvas {}×{}", "Tela {}×{}", 16384, 16384));
                ui.separator();
                let layer = tab.doc.active_layer().map(|l| tr!("Layer {}×{} at ({}, {})", "Camada {}×{} em ({}, {})", l.width(), l.height(), l.x, l.y)).unwrap_or_default();
                fixed(ui, layer, &tr!("Layer {}×{} at ({}, {})", "Camada {}×{} em ({}, {})", 4096, 4096, -4096, -4096));
                ui.separator();
                let sel = tab.doc.selection.as_ref().map(|s| tr!("Selection {}×{}", "Seleção {}×{}", s.bounds.w, s.bounds.h)).unwrap_or_default();
                fixed(ui, sel, &tr!("Selection {}×{}", "Seleção {}×{}", 4096, 4096));
                ui.separator();
                let cur = app.ed.cursor_doc.map(|(x, y)| format!("x {x}  y {y}")).unwrap_or_default();
                fixed(ui, cur, "x -4096  y -4096");
            }
            None => {
                ui.label(dim(tr!("Ready", "Pronto").into()));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let gh = ui.add(egui::Button::new(RichText::new(icon::GITHUB_LOGO).color(theme::TEXT_DIM)).frame(false)).on_hover_text(tr!("TexFlow on GitHub", "TexFlow no GitHub"));
            if gh.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(crate::update::REPO_URL));
            }
            ui.label(dim(format!("TexFlow {}", env!("CARGO_PKG_VERSION"))));
            ui.separator();
            // Canvas background (behind transparent areas).
            ui.spacing_mut().button_padding = vec2(6.0, 1.0);
            ui.spacing_mut().interact_size.y = 18.0;
            let s = &mut app.ed.settings;
            egui::ComboBox::from_id_salt("canvas-bg")
                .selected_text(dim(format!("{} {}", icon::CHECKERBOARD, s.canvas_bg.label())))
                .width(170.0)
                .show_ui(ui, |ui| {
                    for b in CanvasBg::ALL {
                        ui.selectable_value(&mut s.canvas_bg, b, b.label());
                    }
                })
                .response
                .on_hover_text(tr!("Background shown behind transparent areas", "Fundo mostrado atrás das partes transparentes"));
        });
    });
}

pub enum WelcomeAction {
    New,
    Open,
}

pub fn welcome(ui: &mut egui::Ui, settings: &mut crate::app::Settings) -> Option<WelcomeAction> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 160.0).max(20.0));
        ui.label(RichText::new(icon::STACK).size(64.0).color(theme::ACCENT));
        ui.label(RichText::new("TexFlow").size(34.0).strong());
        ui.label(RichText::new(tr!("Fast, lightweight texture editor", "Editor de texturas rápido e leve")).color(theme::TEXT_DIM));
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            let w = 320.0;
            ui.add_space((ui.available_width() - w) / 2.0);
            let big = |t: String| egui::Button::new(RichText::new(t).size(15.0)).min_size(vec2(150.0, 42.0));
            if ui.add(big(tr!("{} New", "{} Novo", icon::FILE_PLUS))).clicked() {
                action = Some(WelcomeAction::New);
            }
            if ui.add(big(tr!("{} Open", "{} Abrir", icon::FOLDER_OPEN))).clicked() {
                action = Some(WelcomeAction::Open);
            }
        });
        ui.add_space(18.0);
        ui.label(RichText::new(tr!("or drag images, .psd or .texf files into this window", "ou arraste imagens, .psd ou .texf para esta janela")).small().color(theme::TEXT_DIM));
        ui.label(RichText::new(tr!("Ctrl+V pastes an image copied from any program", "Ctrl+V cola uma imagem copiada de qualquer programa")).small().color(theme::TEXT_DIM));
        // Language, one click away for the first run.
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            let current = crate::i18n::current();
            let w = 250.0;
            ui.add_space((ui.available_width() - w) / 2.0);
            ui.label(RichText::new(icon::GLOBE).color(theme::TEXT_DIM));
            for lang in crate::i18n::Lang::ALL {
                if ui.selectable_label(current == lang, lang.name()).clicked() {
                    settings.language = Some(lang);
                    crate::i18n::set(lang);
                }
            }
        });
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
    Fold(u64),
    Blend(usize, BlendMode),
    Opacity(usize, f32),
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

/// New, duplicate, up, down, merge, delete.
fn layer_buttons(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let n = app.tab().map_or(0, |t| t.doc.selected_indices().len());
    if widgets::icon_button(ui, icon::PLUS, tr!("New layer", "Nova camada")).clicked() {
        app.new_layer();
    }
    if widgets::icon_button(ui, icon::COPY_SIMPLE, tr!("Duplicate (Ctrl+J)", "Duplicar (Ctrl+J)")).clicked() {
        app.duplicate_layer();
    }
    if widgets::icon_button(ui, icon::ARROW_UP, tr!("Move up", "Subir")).clicked() {
        app.move_layer(true);
    }
    if widgets::icon_button(ui, icon::ARROW_DOWN, tr!("Move down", "Descer")).clicked() {
        app.move_layer(false);
    }
    if widgets::icon_button(ui, icon::STACK, tr!("Merge down", "Mesclar com a de baixo")).clicked() {
        app.merge_down();
    }
    let tip = if n > 1 { tr!("Delete the {n} selected layers", "Excluir as {n} camadas selecionadas";) } else { tr!("Delete layer", "Excluir camada").to_owned() };
    if widgets::icon_button(ui, icon::TRASH, &tip).clicked() {
        app.delete_layers();
    }
}

/// The layers panel. Its content is laid out in a child that does not report its size to the
/// panel, so nothing inside can make the panel wider (or stop it from being made narrower).
pub fn layers_panel(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    layers_panel_content(app, &mut child);
    ui.allocate_rect(r, Sense::hover());
}

fn layers_panel_content(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    if app.tabs.get(app.active).is_none() {
        return;
    }
    let ctx = ui.ctx().clone();
    // The action buttons sit next to the title when the panel is wide enough, else on a row below.
    let inline = ui.available_width() >= 380.0;

    ui.horizontal(|ui| {
        // Grip: drag it out to make the panel float.
        let dock = app.ed.settings.layers_dock;
        if dock != Dock::Floating {
            let g = ui.add(egui::Label::new(RichText::new(icon::DOTS_SIX_VERTICAL).color(theme::TEXT_DIM)).sense(Sense::drag()));
            if g.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            let g = g.on_hover_text(tr!("Drag to undock the panel", "Arraste para destacar o painel"));
            if g.dragged() && g.drag_delta().length() > 0.0 && ctx.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) > 30.0)) {
                app.ed.settings.layers_dock = Dock::Floating;
                app.ed.float_pos = ctx.pointer_latest_pos().map(|p| p - vec2(40.0, 14.0));
                app.ed.dock_drag = true;
            }
        }
        theme::section(ui, tr!("Layers", "Camadas"));
        if inline {
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            layer_buttons(app, ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let dock = &mut app.ed.settings.layers_dock;
            ui.menu_button(RichText::new(icon::DOTS_THREE).color(theme::TEXT_DIM), |ui| {
                ui.label(RichText::new(tr!("Panel position", "Posição do painel")).small().color(theme::TEXT_DIM));
                for d in Dock::ALL {
                    ui.radio_value(dock, d, d.label());
                }
            })
            .response
            .on_hover_text(tr!("Move or undock the panel", "Mover ou destacar o painel"));
            if *dock != Dock::Floating
                && ui.add(egui::Button::new(RichText::new(icon::ARROW_SQUARE_OUT).color(theme::TEXT_DIM)).frame(false)).on_hover_text(tr!("Undock as a floating window", "Destacar como janela flutuante")).clicked()
            {
                *dock = Dock::Floating;
            }
        });
    });
    if !inline {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            layer_buttons(app, ui);
        });
    }
    ui.add_space(4.0);

    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let doc = &mut tab.doc;

    // ---- the list (fixed height, adjustable with the splitter below it)
    let mut action = None;
    let mut rows: Vec<(usize, egui::Response)> = Vec::new();
    let list_h = app.ed.settings.layer_list_height.clamp(80.0, (ui.available_height() - 160.0).max(80.0));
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
            let folded = app.ed.collapsed.contains(&l.id);
            let fill = if active { theme::ACCENT_DIM } else if selected { Color32::from_rgb(0x2B, 0x27, 0x45) } else { theme::SURFACE };
            // The row senses clicks *below* its buttons, so the eye and the lock keep working.
            let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(8)
                    .inner_margin(egui::Margin { left: 2, right: 6, top: 4, bottom: 4 })
                    .stroke(if active { Stroke::new(1.0, theme::ACCENT) } else { Stroke::NONE })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            // Fold / unfold the adjustments of this layer.
                            if l.adjustments.is_empty() {
                                ui.add_space(14.0);
                            } else {
                                let ic = if folded { icon::CARET_RIGHT } else { icon::CARET_DOWN };
                                let tip = if folded { tr!("Show adjustments", "Mostrar os ajustes") } else { tr!("Hide adjustments", "Esconder os ajustes") };
                                if ui.add(egui::Button::new(RichText::new(ic).size(11.0).color(theme::TEXT_DIM)).frame(false).min_size(vec2(14.0, 20.0))).on_hover_text(tip).clicked() {
                                    action = Some(LayerAction::Fold(l.id));
                                }
                            }
                            let (eye, col) = if l.visible { (icon::EYE, theme::TEXT) } else { (icon::EYE_SLASH, theme::TEXT_DIM) };
                            if small_icon(ui, eye, col, tr!("Show/hide", "Mostrar/ocultar")) {
                                action = Some(LayerAction::ToggleVisible(i));
                            }
                            let editing_pixels = active && target == Target::Pixels && l.mask.is_some();
                            if thumb(ui, Some(tex), aspect, false, editing_pixels, tr!("Paint on the pixels", "Pintar nos pixels")).clicked() {
                                action = Some(LayerAction::Target(i, Target::Pixels));
                            }
                            if l.mask.is_some() {
                                let editing = active && target == Target::LayerMask;
                                if thumb(ui, mask_tex, aspect, true, editing, tr!("Layer mask — click to paint it", "Máscara da camada — clique para pintá-la")).clicked() {
                                    action = Some(LayerAction::Target(i, Target::LayerMask));
                                }
                            }
                            // Right part has a fixed width, so a long name is cut instead of pushing it out.
                            let right_w = 74.0;
                            let name_w = (ui.available_width() - right_w).max(30.0);
                            ui.allocate_ui_with_layout(vec2(name_w, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_width(name_w);
                                let renaming = matches!(&app.ed.renaming, Some((id, _)) if *id == l.id);
                                if renaming {
                                    if let Some((_, name)) = &mut app.ed.renaming {
                                        let r = ui.add(egui::TextEdit::singleline(name).desired_width(name_w - 8.0));
                                        r.request_focus();
                                        if r.lost_focus() {
                                            action = Some(LayerAction::FinishRename(i, name.trim().to_owned()));
                                        }
                                    }
                                } else {
                                    let col = if l.visible { theme::TEXT } else { theme::TEXT_DIM };
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        let r = ui.add(egui::Label::new(RichText::new(&l.name).color(col)).truncate().sense(Sense::click()));
                                        if r.double_clicked() {
                                            action = Some(LayerAction::StartRename(i));
                                        } else if r.clicked() {
                                            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                                            action = Some(LayerAction::Select(i, add));
                                        }
                                        // Badges: adjustments and transparency lock.
                                        let mut badges = Vec::new();
                                        let mut tips = Vec::new();
                                        if !l.adjustments.is_empty() {
                                            badges.push(format!("{} {}", icon::SLIDERS_HORIZONTAL, l.adjustments.len()));
                                            tips.push(tr!("{} adjustment(s) on this layer", "{} ajuste(s) nesta camada", l.adjustments.len()));
                                        }
                                        if l.alpha_locked {
                                            badges.push(icon::CHECKERBOARD.to_owned());
                                            tips.push(tr!("Transparency locked", "Transparência travada").to_owned());
                                        }
                                        if !badges.is_empty() {
                                            ui.label(RichText::new(badges.join("  ")).small().color(theme::ACCENT)).on_hover_text(tips.join("\n"));
                                        }
                                    });
                                }
                            });
                            // Blend mode and lock on top, opacity under them.
                            ui.vertical(|ui| {
                                ui.set_width(right_w - 6.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.spacing_mut().interact_size.y = 16.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let col = if l.blend == BlendMode::Normal { theme::TEXT_DIM } else { theme::ACCENT };
                                    let txt = RichText::new(l.blend.short()).small().color(col);
                                    egui::containers::menu::MenuButton::from_button(egui::Button::new(txt).frame(false).min_size(vec2(46.0, 16.0)))
                                        .ui(ui, |ui| {
                                            for m in BlendMode::ALL {
                                                if ui.selectable_label(l.blend == m, m.label()).clicked() {
                                                    action = Some(LayerAction::Blend(i, m));
                                                }
                                            }
                                        })
                                        .0
                                        .on_hover_text(tr!("Blend mode", "Modo de mistura"));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let partial = !l.locked && (l.lock_move || l.lock_size);
                                        let (lock, col) = if l.locked { (icon::LOCK, theme::WARN) } else if partial { (icon::LOCK, theme::ACCENT) } else { (icon::LOCK_OPEN, theme::TEXT_DIM) };
                                        let tip = if l.locked { tr!("Unlock layer", "Destravar camada") } else if partial { tr!("Position or size locked (see Properties). Click to lock everything", "Posição ou tamanho travados (veja Propriedades). Clique para travar tudo") } else { tr!("Lock layer (prevents moving and painting)", "Travar camada (impede mover e pintar)") };
                                        if ui.add(egui::Button::new(RichText::new(lock).color(col).size(13.0)).frame(false)).on_hover_text(tip).clicked() {
                                            action = Some(LayerAction::ToggleLock(i));
                                        }
                                    });
                                });
                                // Small and always the same width, whatever the value (0% … 100%).
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().button_padding = vec2(3.0, 0.0);
                                    ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                                    let mut op = l.opacity * 100.0;
                                    let r = widgets::num(ui, egui::DragValue::new(&mut op).range(0.0..=100.0).suffix("%").speed(0.5).max_decimals(0), "100%")
                                        .on_hover_text(tr!("Opacity — drag or click to type", "Opacidade — arraste ou clique para digitar"));
                                    if r.changed() {
                                        action = Some(LayerAction::Opacity(i, op / 100.0));
                                    }
                                });
                            });
                        });
                    });
            });
            if row.response.clicked() && action.is_none() {
                let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                action = Some(LayerAction::Select(i, add));
            }
            rows.push((i, row.response));
            // Adjustment entries, indented under their layer.
            if folded {
                ui.add_space(3.0);
                continue;
            }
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
                                if small_icon(ui, eye, col, tr!("Turn the adjustment on/off", "Ligar/desligar o ajuste")) {
                                    action = Some(LayerAction::ToggleAdjVisible(i, a.id));
                                }
                                ui.label(RichText::new(icon::SLIDERS_HORIZONTAL).color(theme::ACCENT));
                                let mtex = app.ed.textures.mask(&ctx, l, Target::AdjustmentMask(a.id));
                                let tip = if a.mask.is_some() { tr!("Adjustment mask — click to paint where it applies", "Máscara do ajuste — clique para pintar onde ele age") } else { tr!("Applies to the whole layer — click to paint a mask", "Age na camada toda — clique para pintar uma máscara") };
                                if thumb(ui, mtex, aspect, true, editing, tip).clicked() {
                                    action = Some(LayerAction::Target(i, Target::AdjustmentMask(a.id)));
                                }
                                let w = (ui.available_width() - 26.0).max(20.0);
                                ui.allocate_ui_with_layout(vec2(w, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_min_width(w);
                                    ui.add(egui::Label::new(RichText::new(&a.name).small()).truncate());
                                });
                                if small_icon(ui, icon::X, theme::TEXT_DIM, tr!("Delete adjustment", "Excluir ajuste")) {
                                    action = Some(LayerAction::DeleteAdj(i, a.id));
                                }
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
            doc.checkpoint(tr!("Visibility", "Visibilidade"));
            doc.layers[i].visible = !doc.layers[i].visible;
        }
        Some(LayerAction::ToggleLock(i)) => {
            doc.checkpoint(tr!("Lock layer", "Travar camada"));
            doc.layers[i].locked = !doc.layers[i].locked;
        }
        Some(LayerAction::FinishRename(i, new)) => {
            app.ed.renaming = None;
            if !new.is_empty() && new != doc.layers[i].name {
                doc.checkpoint(tr!("Rename layer", "Renomear camada"));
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
            if t != Target::Pixels && !matches!(app.ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Gradient | Tool::Select) {
                app.ed.tool = Tool::Brush;
            }
        }
        Some(LayerAction::ToggleAdjVisible(i, id)) => {
            doc.checkpoint(tr!("Toggle adjustment", "Ligar/desligar ajuste"));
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
            doc.checkpoint(tr!("Delete adjustment", "Excluir ajuste"));
            doc.layers[i].adjustments.retain(|a| a.id != id);
            doc.layers[i].touch();
            if app.ed.target == Target::AdjustmentMask(id) {
                app.ed.target = Target::Pixels;
            }
        }
        Some(LayerAction::Fold(id)) => {
            if !app.ed.collapsed.remove(&id) {
                app.ed.collapsed.insert(id);
            }
        }
        Some(LayerAction::Blend(i, m)) => {
            doc.checkpoint(tr!("Blend mode", "Modo de mistura"));
            doc.layers[i].blend = m;
        }
        Some(LayerAction::Opacity(i, v)) => {
            doc.checkpoint_merge(tr!("Opacity", "Opacidade"), app.ed.gesture);
            doc.layers[i].opacity = v;
        }
        None => {}
    }

    // Right click on a row: the layer menu (that layer is selected first).
    for (i, r) in &rows {
        if r.secondary_clicked()
            && let Some(t) = app.tabs.get_mut(app.active)
                && !t.doc.is_selected(*i) {
                    t.doc.select_layer(*i, false);
                }
        r.context_menu(|ui| layer_menu(app, ui));
    }

    // ---- splitter between the list and the properties
    let (sr, sresp) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::drag());
    let hot = sresp.hovered() || sresp.dragged();
    if hot {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    ui.painter().line_segment([sr.left_center(), sr.right_center()], Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { theme::ACCENT } else { theme::BORDER }));
    ui.painter().text(sr.center(), egui::Align2::CENTER_CENTER, icon::DOTS_THREE, egui::FontId::proportional(12.0), theme::TEXT_DIM);
    if sresp.dragged() {
        app.ed.settings.layer_list_height = (list_h + sresp.drag_delta().y).max(80.0);
    }
    let sresp = sresp.on_hover_text(tr!("Drag to change the list height", "Arraste para mudar a altura da lista"));
    if sresp.double_clicked() {
        app.ed.settings.layer_list_height = 260.0;
    }

    // Properties scroll; the quick actions stay fixed at the bottom of the panel.
    let qa_h = quick_actions_height(ui.available_width());
    egui::ScrollArea::vertical()
        .id_salt("layer-props")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - qa_h).max(60.0))
        .show(ui, |ui| properties(app, ui));
    quick_actions(app, ui);
}

/// The buttons of the quick actions bar.
fn quick() -> [(&'static str, &'static str); 8] {
    [
        (icon::SLIDERS_HORIZONTAL, tr!("Image adjustments (brightness, color, saturation…)", "Ajustes de imagem (brilho, cor, saturação…)")),
        (icon::MAGIC_WAND, tr!("Remove background by color", "Remover fundo por cor")),
        (icon::INFINITY, tr!("Make seamless texture", "Criar textura seamless")),
        (icon::REPEAT, tr!("Repeat / clone the layer", "Repetir / clonar a camada")),
        (icon::PALETTE, tr!("Colorize with the primary color (keeps transparency)", "Colorir com a cor primária (mantém a transparência)")),
        (icon::DROP, tr!("Alpha → new layer (alpha channel as grayscale)", "Alpha → nova camada (canal alpha em tons de cinza)")),
        (icon::STACK_SIMPLE, tr!("Pack channels (ORM, mask map…)", "Empacotar canais (ORM, mask map…)")),
        (icon::EXPORT, tr!("Export selection (area or selected layers)", "Exportar seleção (área ou camadas selecionadas)")),
    ]
}
const QUICK_MIN_W: f32 = 34.0;

fn quick_per_row(width: f32) -> usize {
    (((width + 4.0) / (QUICK_MIN_W + 4.0)).floor() as usize).clamp(1, quick().len())
}

fn quick_actions_height(width: f32) -> f32 {
    quick().len().div_ceil(quick_per_row(width)) as f32 * 34.0 + 18.0
}

/// Icon buttons spread over the whole width (wrapping into more rows when narrow).
fn quick_actions(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.separator();
    let width = ui.available_width();
    let per_row = quick_per_row(width);
    let bw = (width - 4.0 * (per_row as f32 - 1.0)) / per_row as f32;
    let mut clicked = None;
    let quick = quick();
    for (r, chunk) in quick.chunks(per_row).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (k, (ic, tip)) in chunk.iter().enumerate() {
                if ui.add_sized([bw, 30.0], egui::Button::new(RichText::new(*ic).size(16.0))).on_hover_text(*tip).clicked() {
                    clicked = Some(r * per_row + k);
                }
            }
        });
    }
    match clicked {
        Some(0) => app.dialog = crate::dialogs::open_adjust(app),
        Some(1) => app.dialog = crate::dialogs::open_color_to_alpha(app),
        Some(2) => app.dialog = crate::dialogs::open_seamless(app),
        Some(3) => app.dialog = app.tab().map(|t| Dialog::repeat(&t.doc, app.active)),
        Some(4) => {
            app.settle();
            let c = app.ed.settings.primary;
            if let Some(d) = app.doc_mut()
                && d.active_layer().is_some_and(|l| !l.locked) {
                    d.checkpoint(tr!("Colorize", "Colorir"));
                    let sel = d.selection.clone();
                    let l = d.active_layer_mut().unwrap();
                    let w = crate::app::layer_weight(&sel, l.x, l.y);
                    crate::app::with_alpha_lock(l.image_mut(), true, |img| crate::ops::paint::fill(img, [c[0], c[1], c[2], 255], &w));
                    l.touch();
                }
        }
        Some(5) => {
            app.settle();
            if let Some(d) = app.doc_mut() {
                crate::app::extract_channel(d, crate::ops::channels::Channel::A);
            }
        }
        Some(6) => app.dialog = Some(Dialog::pack(app.tab().map(|t| &t.doc))),
        Some(7) => app.export_selection(),
        _ => {}
    }
}

/// Right-click menu of the canvas and of the layer rows: acts on the selected layers.
pub fn layer_menu(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(doc) = app.tab().map(|t| &t.doc) else { return };
    let n = doc.selected_indices().len();
    let has_sel = doc.selection.is_some();
    let Some(l) = doc.active_layer() else {
        if ui.button(tr!("{} New layer", "{} Nova camada", icon::PLUS)).clicked() {
            app.new_layer();
        }
        return;
    };
    let (locked, alpha_locked, blend, can_merge) = (l.locked, l.alpha_locked, l.blend, doc.active > 0);
    let title = if n > 1 { tr!("{n} selected layers", "{n} camadas selecionadas";) } else { l.name.clone() };
    ui.set_min_width(230.0);
    ui.label(RichText::new(title).small().color(theme::TEXT_DIM));
    if ui.add(egui::Button::new(tr!("{} Transform", "{} Transformar", icon::BOUNDING_BOX)).shortcut_text("T")).clicked() {
        app.ed.tool = Tool::Transform;
    }
    if ui.add(egui::Button::new(tr!("{} Duplicate", "{} Duplicar", icon::COPY_SIMPLE)).shortcut_text("Ctrl+J")).clicked() {
        app.duplicate_layer();
    }
    if ui.button(RichText::new(if n > 1 { tr!("{} Delete layers", "{} Excluir camadas", icon::TRASH) } else { tr!("{} Delete layer", "{} Excluir camada", icon::TRASH) }).color(theme::DANGER)).clicked() {
        app.delete_layers();
    }
    ui.separator();
    if ui.button(tr!("{} Flip horizontal", "{} Espelhar na horizontal", icon::FLIP_HORIZONTAL)).clicked() {
        app.flip(true);
    }
    if ui.button(tr!("{} Flip vertical", "{} Espelhar na vertical", icon::FLIP_VERTICAL)).clicked() {
        app.flip(false);
    }
    if ui.button(tr!("{} Rotate 90° clockwise", "{} Girar 90° horário", icon::ARROW_CLOCKWISE)).clicked() {
        app.rotate90(true);
    }
    if ui.button(tr!("{} Rotate 90° counterclockwise", "{} Girar 90° anti-horário", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
        app.rotate90(false);
    }
    ui.separator();
    ui.menu_button(tr!("{} Blend: {}", "{} Mistura: {}", icon::SQUARE_HALF, blend.label()), |ui| {
        for m in BlendMode::ALL {
            if ui.selectable_label(blend == m, m.label()).clicked() {
                if let Some(d) = app.doc_mut() {
                    d.checkpoint(tr!("Blend mode", "Modo de mistura"));
                    for i in d.selected_indices() {
                        d.layers[i].blend = m;
                    }
                }
                ui.close();
            }
        }
    });
    let mut al = alpha_locked;
    if ui.checkbox(&mut al, tr!("Lock transparency", "Travar transparência")).on_hover_text(tr!("Brush, paint bucket and gradient change only the color: the shape (alpha) stays the same", "Pincel, balde e degradê mudam só a cor: a forma (alpha) fica igual")).clicked()
        && let Some(d) = app.doc_mut() {
            d.checkpoint(tr!("Lock transparency", "Travar transparência"));
            for i in d.selected_indices() {
                d.layers[i].alpha_locked = al;
            }
        }
    let mut lk = locked;
    if ui.checkbox(&mut lk, tr!("Lock layer", "Travar camada")).clicked()
        && let Some(d) = app.doc_mut() {
            d.checkpoint(tr!("Lock layer", "Travar camada"));
            for i in d.selected_indices() {
                d.layers[i].locked = lk;
            }
        }
    ui.separator();
    if ui.add_enabled(can_merge, egui::Button::new(tr!("{} Merge down", "{} Mesclar com a de baixo", icon::STACK))).clicked() {
        app.merge_down();
    }
    if ui.button(tr!("{} Move up", "{} Subir", icon::ARROW_UP)).clicked() {
        app.move_layer(true);
    }
    if ui.button(tr!("{} Move down", "{} Descer", icon::ARROW_DOWN)).clicked() {
        app.move_layer(false);
    }
    ui.separator();
    if has_sel {
        if ui.add(egui::Button::new(tr!("{} Layer via copy", "{} Nova camada com a seleção", icon::SELECTION_PLUS)).shortcut_text("Ctrl+J")).clicked() {
            app.layer_from_selection(false);
        }
        if ui.button(tr!("{} Crop canvas to selection", "{} Cortar a tela na seleção", icon::CROP)).clicked() {
            app.crop_to_selection();
        }
    }
    if ui.button(tr!("{} Select from alpha", "{} Selecionar pelo alpha", icon::SELECTION_FOREGROUND)).clicked()
        && let Some(d) = app.doc_mut() {
            crate::app::select_from_alpha(d);
        }
    ui.separator();
    if ui.button(tr!("{} Export layer…", "{} Exportar camada…", icon::EXPORT)).clicked() {
        app.export(true);
    }
    if ui.button(tr!("{} Export selection…", "{} Exportar seleção…", icon::SELECTION)).on_hover_text(tr!("The selected area; with no selection, the selected layers", "A área selecionada; sem seleção, as camadas selecionadas")).clicked() {
        app.export_selection();
    }
}

/// Image → Presets de ajuste: save, apply, import and export reusable adjustments.
pub fn preset_menu(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let has_adj = app.tab().and_then(|t| t.doc.active_layer()).is_some_and(|l| !l.adjustments.is_empty());
    if ui
        .add_enabled(has_adj, egui::Button::new(tr!("{} Save layer adjustments as preset…", "{} Salvar ajustes da camada como preset…", icon::FLOPPY_DISK)))
        .on_disabled_hover_text(tr!("The active layer has no adjustments (create one under Layer adjustments)", "A camada ativa não tem ajustes (crie um em Ajustes da camada)"))
        .clicked()
    {
        app.dialog = Some(Dialog::SavePreset { name: String::new(), only: None });
    }
    ui.separator();
    ui.label(RichText::new(tr!("Apply to the active layer", "Aplicar na camada ativa")).small().color(theme::TEXT_DIM));
    if app.ed.settings.presets.is_empty() {
        ui.label(RichText::new(tr!("No presets saved yet", "Nenhum preset salvo ainda")).small().color(theme::TEXT_DIM));
    }
    let mut apply = None;
    let mut remove = None;
    for (k, p) in app.ed.settings.presets.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.button(format!("{} {}", icon::BOOKMARK_SIMPLE, p.name)).on_hover_text(tr!("{} adjustment(s)", "{} ajuste(s)", p.items.len())).clicked() {
                apply = Some(k);
            }
            if ui.add(egui::Button::new(RichText::new(icon::X).small().color(theme::TEXT_DIM)).frame(false)).on_hover_text(tr!("Delete this preset", "Apagar este preset")).clicked() {
                remove = Some(k);
            }
        });
    }
    if let Some(k) = apply {
        apply_preset(app, k);
        ui.close();
    }
    if let Some(k) = remove {
        app.ed.settings.presets.remove(k);
    }
    ui.separator();
    if ui.add_enabled(!app.ed.settings.presets.is_empty(), egui::Button::new(tr!("{} Export presets…", "{} Exportar presets…", icon::EXPORT))).clicked() {
        if let Some(path) = rfd::FileDialog::new().set_title(tr!("Export presets", "Exportar presets")).add_filter(tr!("TexFlow presets", "Presets TexFlow"), &["tfpreset"]).set_file_name(tr!("adjustments.tfpreset", "ajustes.tfpreset")).save_file() {
            let r = serde_json::to_string_pretty(&app.ed.settings.presets).map_err(anyhow::Error::from).and_then(|j| std::fs::write(&path, j).map_err(Into::into));
            match r {
                Ok(()) => app.toast(tr!("Presets exported: {}", "Presets exportados: {}", path.display())),
                Err(e) => app.error(tr!("Export failed: {e:#}", "Erro ao exportar: {e:#}";)),
            }
        }
        ui.close();
    }
    if ui.button(tr!("{} Import presets…", "{} Importar presets…", icon::FOLDER_OPEN)).clicked() {
        if let Some(path) = rfd::FileDialog::new().set_title(tr!("Import presets", "Importar presets")).add_filter(tr!("TexFlow presets", "Presets TexFlow"), &["tfpreset", "json"]).pick_file() {
            let r: anyhow::Result<Vec<crate::app::AdjPreset>> = std::fs::read(&path).map_err(Into::into).and_then(|b| serde_json::from_slice(&b).map_err(Into::into));
            match r {
                Ok(list) => {
                    let n = list.len();
                    for p in list {
                        app.ed.settings.presets.retain(|q| q.name != p.name);
                        app.ed.settings.presets.push(p);
                    }
                    app.toast(tr!("{n} preset(s) imported", "{n} preset(s) importado(s)";));
                }
                Err(e) => app.error(tr!("Invalid presets file: {e:#}", "Arquivo de presets inválido: {e:#}";)),
            }
        }
        ui.close();
    }
}

/// Adds the adjustments of a preset to the active layer (only inside the selection, if any).
pub fn apply_preset(app: &mut TexFlowApp, k: usize) {
    app.settle();
    let Some(p) = app.ed.settings.presets.get(k).cloned() else { return };
    let Some(doc) = app.tabs.get_mut(app.active).map(|t| &mut t.doc) else { return };
    if doc.layers.is_empty() {
        return;
    }
    let sel = doc.selection.clone();
    doc.checkpoint(tr!("Apply preset", "Aplicar preset"));
    let l = &mut doc.layers[doc.active];
    let mut last = None;
    for (name, params) in &p.items {
        let mut a = crate::doc::Adjustment::new(name.clone(), selection_mask(&sel, l));
        a.params = *params;
        last = Some(a.id);
        l.adjustments.push(a);
    }
    l.touch();
    let layer_id = l.id;
    doc.selection = None;
    if let Some(id) = last {
        app.ed.adj_open = Some(id);
        app.ed.target = Target::AdjustmentMask(id);
        app.ed.collapsed.remove(&layer_id);
    }
    app.toast(tr!("Preset \"{}\" applied", "Preset \"{}\" aplicado", p.name));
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
            if on && !matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Gradient) {
                ed.tool = Tool::Brush;
            }
        }
        MaskAction::FromSelection(t) => {
            doc.checkpoint(if t == Target::LayerMask { tr!("Mask from selection", "Máscara pela seleção") } else { tr!("Adjustment mask", "Máscara do ajuste") });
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
            doc.checkpoint(tr!("Invert mask", "Inverter máscara"));
            let l = &mut doc.layers[i];
            if let Some(m) = l.target_mask_mut(t) {
                for p in m.pixels_mut() {
                    p.0[0] = 255 - p.0[0];
                }
            }
            l.touch();
        }
        MaskAction::Everywhere(id) => {
            doc.checkpoint(tr!("Adjustment mask", "Máscara do ajuste"));
            let l = &mut doc.layers[i];
            if let Some(a) = l.adjustment_mut(id) {
                a.mask = None;
            }
            l.touch();
        }
        MaskAction::MergeAdjustment(id) => {
            doc.checkpoint(tr!("Apply adjustment", "Mesclar ajuste"));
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
            doc.checkpoint(tr!("Add mask", "Adicionar máscara"));
            let l = &mut doc.layers[i];
            let m = selection_mask(&sel, l).unwrap_or_else(|| image::GrayImage::from_pixel(l.width(), l.height(), image::Luma([255])));
            l.mask = Some(std::sync::Arc::new(m));
            l.touch();
            doc.selection = None;
            ed.target = Target::LayerMask;
            if !matches!(ed.tool, Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Gradient | Tool::Select) {
                ed.tool = Tool::Brush;
            }
        }
        MaskAction::ApplyLayerMask => {
            doc.checkpoint(tr!("Apply mask", "Aplicar máscara"));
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
            doc.checkpoint(tr!("Delete mask", "Remover máscara"));
            let l = &mut doc.layers[i];
            l.mask = None;
            l.touch();
            ed.target = Target::Pixels;
        }
        MaskAction::NewAdjustment => {
            doc.checkpoint(tr!("New adjustment", "Novo ajuste"));
            let l = &mut doc.layers[i];
            let a = crate::doc::Adjustment::new(tr!("Adjustment {}", "Ajuste {}", l.adjustments.len() + 1), selection_mask(&sel, l));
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
            r.on_disabled_hover_text(tr!("Make a selection first", "Faça uma seleção primeiro"));
        }
    }
    out
}

/// The buttons of an open adjustment (its card in the panel, or the options bar when `compact`).
fn adjustment_btns(doc: &crate::doc::Document, ed: &crate::app::Editor, id: u64, has_mask: bool, compact: bool) -> Vec<ActBtn> {
    let t = Target::AdjustmentMask(id);
    let sel = if compact { tr!("{} In selection", "{} Na seleção", icon::SELECTION) } else { tr!("Mask = selection", "Máscara = seleção").to_owned() };
    vec![
        ActBtn::new(tr!("{} Paint mask", "{} Pintar máscara", icon::PAINT_BRUSH), tr!("Brush and eraser paint where the adjustment applies", "Pincel e borracha passam a pintar onde o ajuste age"), MaskAction::Paint(t, true)).toggle(ed.target == t),
        ActBtn::new(sel, tr!("The adjustment applies only to the selected area", "O ajuste passa a agir só na área selecionada"), MaskAction::FromSelection(t)).enabled(doc.selection.is_some()),
        ActBtn::new(tr!("{} Invert", "{} Inverter", icon::SWAP), tr!("Swaps the area where the adjustment applies", "Troca a área onde o ajuste age"), MaskAction::Invert(t)).enabled(has_mask),
        ActBtn::new(tr!("{} Whole layer", "{} Camada toda", icon::SQUARE), tr!("Removes the mask: the adjustment applies to the whole layer", "Remove a máscara: o ajuste vale para a camada inteira"), MaskAction::Everywhere(id)).enabled(has_mask),
        ActBtn::new(tr!("{} Apply to pixels", "{} Mesclar nos pixels", icon::STACK), tr!("Bakes the adjustment into the image and removes it from the list", "Grava o ajuste na imagem e remove-o da lista"), MaskAction::MergeAdjustment(id)),
    ]
}

/// Context buttons in the options bar: the open adjustment, the layer mask being painted, or
/// what to do with a selection. The bar's right side is laid out right to left, so everything
/// here is added in reverse to read left to right.
/// Buttons for what is being worked on (open adjustment, mask, selection). Returns true when
/// "crop to selection" was clicked.
fn context_actions(app: &mut TexFlowApp, ui: &mut egui::Ui) -> bool {
    let Some(tab) = app.tabs.get_mut(app.active) else { return false };
    let doc = &mut tab.doc;
    let ed = &mut app.ed;
    let Some(l) = doc.active_layer() else { return false };
    let adj = ed.adj_open.and_then(|id| l.adjustment(id).map(|a| (id, a.name.clone(), a.mask.is_some())));
    let mask_target = ed.target == Target::LayerMask && l.mask.is_some();
    let has_sel = doc.selection.is_some();
    let has_layer_mask = l.mask.is_some();
    if adj.is_none() && !mask_target && !has_sel {
        return false;
    }
    let selection_only = adj.is_none() && !mask_target;
    ui.separator();
    ui.spacing_mut().item_spacing.x = 4.0;
    let (title, btns) = if let Some((id, name, has_mask)) = adj {
        if ui.button(icon::X).on_hover_text(tr!("Close the adjustment (back to painting pixels)", "Fechar o ajuste (volta a pintar os pixels)")).clicked() {
            ed.adj_open = None;
            ed.target = Target::Pixels;
        }
        (RichText::new(format!("{} {name}", icon::SLIDERS_HORIZONTAL)).color(theme::ACCENT), adjustment_btns(doc, ed, id, has_mask, true))
    } else if mask_target {
        let t = Target::LayerMask;
        (
            RichText::new(tr!("{} Layer mask", "{} Máscara da camada", icon::CIRCLE_HALF)).color(theme::ACCENT),
            vec![
                ActBtn::new(tr!("{} = Selection", "{} = Seleção", icon::SELECTION), tr!("The mask becomes the selection", "A máscara passa a ser a seleção"), MaskAction::FromSelection(t)).enabled(has_sel),
                ActBtn::new(tr!("{} Invert", "{} Inverter", icon::SWAP), tr!("Swaps what is shown and what is hidden", "Troca o que aparece e o que fica escondido"), MaskAction::Invert(t)),
                ActBtn::new(tr!("{} Apply", "{} Aplicar", icon::CHECK), tr!("Bakes the mask into the alpha and removes the mask", "Grava a máscara no alpha e remove a máscara"), MaskAction::ApplyLayerMask),
                ActBtn::new(tr!("{} Back to pixels", "{} Voltar aos pixels", icon::IMAGE), tr!("Brush and eraser go back to painting the image", "Pincel e borracha voltam a pintar a imagem"), MaskAction::Paint(t, false)),
            ],
        )
    } else {
        let mut v = vec![ActBtn::new(tr!("{} New adjustment", "{} Novo ajuste", icon::SLIDERS_HORIZONTAL), tr!("Creates an adjustment (brightness, color…) that applies only to the selection", "Cria um ajuste (brilho, cor…) que age só na seleção"), MaskAction::NewAdjustment)];
        if !has_layer_mask {
            v.push(ActBtn::new(tr!("{} Mask", "{} Máscara", icon::CIRCLE_HALF), tr!("Hides what is outside the selection, without erasing", "Esconde o que está fora da seleção, sem apagar"), MaskAction::AddLayerMask));
        }
        (RichText::new(tr!("{} Selection:", "{} Seleção:", icon::SELECTION)).color(theme::TEXT_DIM), v)
    };
    if let Some(a) = act_buttons(ui, btns, true) {
        mask_action(doc, ed, a);
    }
    let crop = selection_only
        && ui
            .button(tr!("{} Crop", "{} Cortar", icon::CROP))
            .on_hover_text(tr!("Crops the image to the selected area: everything outside it is cut off (Ctrl+Shift+X)", "Recorta a imagem na área selecionada: tudo fora dela é cortado (Ctrl+Shift+X)"))
            .clicked();
    ui.label(title);
    crop
}

/// Selection as a mask over a layer (layer pixels).
fn selection_mask(sel: &Option<crate::doc::Selection>, l: &Layer) -> Option<image::GrayImage> {
    sel.as_ref()?;
    let w = crate::app::layer_weight(sel, l.x, l.y);
    Some(image::GrayImage::from_fn(l.width(), l.height(), |x, y| image::Luma([(w(x, y) * 255.0).round() as u8])))
}

/// Icon buttons in the header of an open adjustment: mask tools on the left of the merge button,
/// which sits at the far right.
fn adjustment_header(ui: &mut egui::Ui, doc: &mut crate::doc::Document, ed: &mut crate::app::Editor, id: u64, has_mask: bool, name: &mut String) -> Option<MaskAction> {
    let t = Target::AdjustmentMask(id);
    let has_sel = doc.selection.is_some();
    let mut out = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding = vec2(4.0, 3.0);
        let merge = egui::Button::new(RichText::new(icon::STACK).color(theme::ACCENT)).min_size(vec2(26.0, 24.0));
        if ui.add(merge).on_hover_text(tr!("Apply to pixels: bakes the adjustment into the image and removes it from the list", "Mesclar nos pixels: grava o ajuste na imagem e remove-o da lista")).clicked() {
            out = Some(MaskAction::MergeAdjustment(id));
        }
        ui.add_space(4.0);
        let sz = vec2(24.0, 24.0);
        if ui.add_enabled(has_mask, egui::Button::new(icon::SQUARE).min_size(sz)).on_hover_text(tr!("Whole layer: removes the mask, the adjustment applies to the whole layer", "Camada toda: remove a máscara, o ajuste vale para a camada inteira")).clicked() {
            out = Some(MaskAction::Everywhere(id));
        }
        if ui.add_enabled(has_mask, egui::Button::new(icon::SWAP).min_size(sz)).on_hover_text(tr!("Invert mask: swaps the area where the adjustment applies", "Inverter a máscara: troca a área onde o ajuste age")).clicked() {
            out = Some(MaskAction::Invert(t));
        }
        if ui
            .add_enabled(has_sel, egui::Button::new(icon::SELECTION).min_size(sz))
            .on_hover_text(tr!("Mask from selection: the adjustment applies only to the selected area", "Máscara = seleção: o ajuste passa a agir só na área selecionada"))
            .on_disabled_hover_text(tr!("Mask from selection (make a selection first)", "Máscara = seleção (faça uma seleção primeiro)"))
            .clicked()
        {
            out = Some(MaskAction::FromSelection(t));
        }
        let painting = ed.target == t;
        if ui.add(egui::Button::new(icon::PAINT_BRUSH).selected(painting).min_size(sz)).on_hover_text(tr!("Paint mask: brush and eraser paint where the adjustment applies", "Pintar a máscara: pincel e borracha pintam onde o ajuste age")).clicked() {
            out = Some(MaskAction::Paint(t, !painting));
        }
        if ui.add(egui::Button::new(icon::BOOKMARK_SIMPLE).min_size(sz)).on_hover_text(tr!("Save this adjustment as a preset (to use on other textures)", "Salvar este ajuste como preset (para usar em outras texturas)")).clicked() {
            ed.pending_preset = Some(id);
        }
        // The name takes the width the buttons leave.
        ui.add_space(4.0);
        if ui.add(egui::TextEdit::singleline(name).desired_width(ui.available_width().max(30.0))).changed()
            && let Some(a) = doc.layers[doc.active].adjustment_mut(id)
        {
            a.name = name.clone();
        }
    });
    out
}

fn properties(app: &mut TexFlowApp, ui: &mut egui::Ui) {
    let Some(tab) = app.tabs.get_mut(app.active) else { return };
    let doc = &mut tab.doc;
    let Some(l) = doc.layers.get(doc.active) else { return };
    // Nothing in here may ask for more width than the panel has: it would stop the panel from shrinking.
    ui.set_max_width(ui.available_width());
    theme::section(ui, tr!("Properties", "Propriedades"));
    let n_sel = doc.selected_indices().len();
    if n_sel > 1 {
        ui.label(RichText::new(tr!("{n_sel} selected layers", "{n_sel} camadas selecionadas";)).small().color(theme::ACCENT));
    }
    let mut opacity = l.opacity * 100.0;
    let (mut x, mut y) = (l.x, l.y);
    let (lw, lh) = (l.width(), l.height());
    let has_mask = l.mask.is_some();
    let (lock_all, lock_move, lock_size) = (l.locked, l.lock_move, l.lock_size);
    let is_shape = l.shape.is_some();
    let text_content = l.text.as_ref().map(|t| t.content.clone());
    let label_w = 74.0;
    let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(label_w, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(label_w);
                ui.label(label);
            });
            add(ui);
        });
    };
    row(ui, tr!("Opacity", "Opacidade"), &mut |ui| {
        let r = widgets::slider_fill(ui, &mut opacity, 0.0..=100.0, "%");
        if r.drag_started() || (r.changed() && !r.dragged()) {
            doc.checkpoint(tr!("Opacity", "Opacidade"));
        }
        if r.changed() {
            doc.layers[doc.active].opacity = opacity / 100.0;
        }
    });
    row(ui, tr!("Position", "Posição"), &mut |ui| {
        let w = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(40.0);
        let free = !(lock_all || lock_move);
        let rx = ui.add_enabled(free, |ui: &mut egui::Ui| ui.add_sized([w, 20.0], egui::DragValue::new(&mut x).prefix("x ")));
        let ry = ui.add_enabled(free, |ui: &mut egui::Ui| ui.add_sized([w, 20.0], egui::DragValue::new(&mut y).prefix("y ")));
        if rx.changed() || ry.changed() {
            if rx.drag_started() || ry.drag_started() || !(rx.dragged() || ry.dragged()) {
                doc.checkpoint(tr!("Move layer", "Mover camada"));
            }
            doc.layers[doc.active].x = x;
            doc.layers[doc.active].y = y;
        }
    });
    let mut transform = false;
    row(ui, tr!("Size", "Tamanho"), &mut |ui| {
        let w = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(40.0);
        ui.add_sized([w, 20.0], egui::Label::new(RichText::new(format!("{lw} × {lh} px")).color(theme::TEXT_DIM)).truncate());
        if ui.add_sized([w, 20.0], egui::Button::new(tr!("{} Transform", "{} Transformar", icon::BOUNDING_BOX))).on_hover_text(tr!("Scale and rotation (T)", "Escala e rotação (T)")).clicked() {
            transform = true;
        }
    });
    if transform {
        app.ed.tool = Tool::Transform;
    }
    // Locks: everything, or only the position / only the size, each on its own.
    let mut locks = (lock_all, lock_move, lock_size);
    row(ui, tr!("Lock", "Travar"), &mut |ui| {
        let w = ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).max(30.0);
        let b = |ui: &mut egui::Ui, on: bool, enabled: bool, ic: &str, text: &str, tip: &str| {
            ui.add_enabled(enabled, egui::Button::new(format!("{ic} {text}")).selected(on).truncate().min_size(vec2(w, 20.0)))
                .on_hover_text(tip)
                .on_disabled_hover_text(tr!("Included in \"All\"", "Incluído em \"Tudo\""))
                .clicked()
        };
        if b(ui, locks.0, true, if locks.0 { icon::LOCK } else { icon::LOCK_OPEN }, tr!("All", "Tudo"), tr!("No moving, resizing or painting", "Sem mover, redimensionar nem pintar")) {
            locks.0 = !locks.0;
        }
        if b(ui, locks.1 || locks.0, !locks.0, icon::ARROWS_OUT_CARDINAL, tr!("Position", "Posição"), tr!("The layer keeps its place: it can't be moved, and \"Arrange atlas\" arranges the other layers around it", "A camada fica no lugar: não dá para movê-la, e o \"Organizar atlas\" organiza as outras camadas em volta dela")) {
            locks.1 = !locks.1;
        }
        if b(ui, locks.2 || locks.0, !locks.0, icon::CORNERS_OUT, tr!("Size", "Tamanho"), tr!("The layer keeps its size and angle: Transform only moves it, and the atlas does not resize it", "A camada mantém tamanho e ângulo: o Transformar só move, e o atlas não a redimensiona")) {
            locks.2 = !locks.2;
        }
    });
    if locks != (lock_all, lock_move, lock_size) {
        doc.checkpoint(tr!("Lock layer", "Travar camada"));
        let l = &mut doc.layers[doc.active];
        (l.locked, l.lock_move, l.lock_size) = locks;
    }
    if let Some(mut content) = text_content {
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("{} Text", "{} Texto", icon::TEXT_T)).strong());
        let r = ui.add(
            egui::TextEdit::multiline(&mut content)
                .id_salt("text-content")
                .desired_rows(3)
                .desired_width(ui.available_width())
                .hint_text(tr!("Type the text…", "Digite o texto…")),
        );
        if std::mem::take(&mut app.ed.focus_text) {
            r.request_focus();
            // Select everything, so typing replaces the placeholder text.
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(content.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), r.id);
            }
        }
        if r.changed() {
            let gesture = app.ed.gesture;
            doc.checkpoint_merge(tr!("Edit text", "Editar texto"), gesture);
            let l = &mut doc.layers[doc.active];
            if let Some(t) = &mut l.text {
                t.content = content;
            }
            l.refresh();
        }
        if ui.button(format!("{} {}", icon::SLIDERS_HORIZONTAL, tr!("Font and style (Y)", "Fonte e estilo (Y)"))).clicked() {
            app.ed.tool = Tool::Text;
        }
    }
    if is_shape {
        let mut edit = false;
        row(ui, tr!("Shape", "Forma"), &mut |ui| {
            edit = ui
                .add_sized([ui.available_width(), 22.0], egui::Button::new(tr!("{} Edit shape (U)", "{} Editar forma (U)", icon::PENCIL_SIMPLE)))
                .on_hover_text(tr!("Changes the fill, stroke and corners of this shape in the bar above.\nResizing with Transform (T) redraws the shape without losing sharpness.", "Muda preenchimento, borda e cantos desta forma na barra de cima.\nRedimensionar com Transformar (T) redesenha a forma sem perder nitidez."))
                .clicked();
        });
        if edit {
            app.ed.tool = Tool::Shape;
        }
    }

    // ---- layer mask
    ui.add_space(8.0);
    widgets::section(ui, tr!("Layer mask", "Máscara da camada"), tr!("Hides parts of the layer without erasing the pixels.\nWhite = visible, black = hidden.\n\nWith an active selection, the mask starts with the shape of the selection.\nClick the mask thumbnail (in the layer list) to paint it.", "Esconde partes da camada sem apagar os pixels.\nBranco = visível, preto = escondido.\n\nCom uma seleção ativa, a máscara já nasce com a forma da seleção.\nClique na miniatura da máscara (na lista de camadas) para pintá-la."));
    ui.horizontal_wrapped(|ui| {
        if !has_mask {
            let from_sel = doc.selection.is_some();
            let label = if from_sel { tr!("Add (from selection)", "Adicionar (da seleção)") } else { tr!("Add mask", "Adicionar máscara") };
            if ui.button(format!("{} {label}", icon::CIRCLE_HALF)).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::AddLayerMask);
            }
        } else {
            let painting = app.ed.target == Target::LayerMask;
            let sz = vec2(26.0, 24.0);
            if ui.add(egui::Button::new(icon::PAINT_BRUSH).selected(painting).min_size(sz)).on_hover_text(tr!("Paint mask", "Pintar a máscara")).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::Paint(Target::LayerMask, !painting));
            }
            if ui
                .add_enabled(doc.selection.is_some(), egui::Button::new(icon::SELECTION).min_size(sz))
                .on_hover_text(tr!("Mask from selection", "Máscara = seleção"))
                .on_disabled_hover_text(tr!("Mask from selection (make a selection first)", "Máscara = seleção (faça uma seleção primeiro)"))
                .clicked()
            {
                mask_action(doc, &mut app.ed, MaskAction::FromSelection(Target::LayerMask));
            }
            if ui.add(egui::Button::new(icon::SWAP).min_size(sz)).on_hover_text(tr!("Invert mask", "Inverter a máscara")).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::Invert(Target::LayerMask));
            }
            if ui.add(egui::Button::new(icon::CHECK).min_size(sz)).on_hover_text(tr!("Apply: bakes the mask into the alpha and removes the mask", "Aplicar: grava a máscara no alpha e remove a máscara")).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::ApplyLayerMask);
            }
            if ui.add(egui::Button::new(RichText::new(icon::TRASH).color(theme::DANGER)).min_size(sz)).on_hover_text(tr!("Delete mask", "Remover a máscara")).clicked() {
                mask_action(doc, &mut app.ed, MaskAction::RemoveLayerMask);
            }
        }
    });

    // ---- non-destructive adjustments
    ui.add_space(8.0);
    widgets::section(ui, tr!("Layer adjustments", "Ajustes da camada"), tr!("Brightness, color, saturation… without ruining the pixels: you can change or delete them later.\n\nEach adjustment has its own mask. Example on a foliage atlas:\n1. Select a tree with the lasso (L).\n2. \"New adjustment in selection\" and tweak the values.\n3. With the adjustment open, every area you select is added to its mask; Alt subtracts.\n4. For another tree with a different tone, create another adjustment.\n\nClick the white thumbnail of the adjustment to paint where it applies.\nThe bookmark saves the adjustment as a preset (Image → Adjustment presets) to use on other textures.", "Brilho, cor, saturação… sem estragar os pixels: dá para mudar ou apagar depois.\n\nCada ajuste tem a sua própria máscara. Exemplo num atlas de vegetação:\n1. Selecione uma árvore com o laço (L).\n2. \"Novo ajuste na seleção\" e mexa nos valores.\n3. Com o ajuste aberto, cada área que você selecionar é somada à máscara dele; Alt subtrai.\n4. Para outra árvore com outro tom, crie outro ajuste.\n\nClique na miniatura branca do ajuste para pintar onde ele age.\nO marcador salva o ajuste como preset (Imagem → Presets de ajuste) para usar em outras texturas."));
    let mut open_presets = false;
    ui.horizontal_wrapped(|ui| {
        let from_sel = doc.selection.is_some();
        let label = if from_sel { tr!("New adjustment in selection", "Novo ajuste na seleção") } else { tr!("New adjustment", "Novo ajuste") };
        if ui.button(format!("{} {label}", icon::PLUS)).clicked() {
            mask_action(doc, &mut app.ed, MaskAction::NewAdjustment);
        }
        open_presets = ui.button(format!("{} Presets", icon::BOOKMARK_SIMPLE)).on_hover_text(tr!("Apply or save adjustment presets", "Aplicar ou salvar presets de ajuste")).clicked();
    });
    if open_presets {
        app.ed.presets_open = true;
    }
    let open = app.ed.adj_open.and_then(|id| doc.layers[doc.active].adjustment(id).map(|a| (id, a.name.clone(), a.params, a.mask.is_some())));
    if let Some((id, mut name, mut params, has_mask)) = open {
        theme::card().inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut act = None;
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::SLIDERS_HORIZONTAL).color(theme::ACCENT));
                act = adjustment_header(ui, doc, &mut app.ed, id, has_mask, &mut name);
            });
            ui.add_space(4.0);
            if crate::dialogs::adjustment_sliders(ui, id, &mut params) {
                doc.checkpoint_merge(tr!("Edit adjustment", "Editar ajuste"), app.ed.gesture);
                let l = &mut doc.layers[doc.active];
                if let Some(a) = l.adjustment_mut(id) {
                    a.params = params;
                }
                l.touch();
            }
            if let Some(a) = act {
                mask_action(doc, &mut app.ed, a);
            }
        });
    }
    if let Some(only) = app.ed.pending_preset.take() {
        let name = app.tab().and_then(|t| t.doc.active_layer()).and_then(|l| l.adjustment(only)).map(|a| a.name.clone()).unwrap_or_default();
        app.dialog = Some(Dialog::SavePreset { name, only: Some(only) });
    }
}
