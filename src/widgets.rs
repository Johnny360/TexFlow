//! Small reusable widgets.

use egui::{Response, Slider, Ui};

/// A slider with fine control: no "smart" rounding (which made values jump in steps of 0.1),
/// and holding Shift while dragging moves it 10x slower, like in Blender.
pub fn slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, f: impl FnOnce(Slider) -> Slider) -> Response {
    let old = *value;
    let (lo, hi) = (*range.start(), *range.end());
    let resp = ui.add(f(Slider::new(value, range).smart_aim(false).max_decimals(3)));
    let shift = ui.input(|i| i.modifiers.shift);
    if shift && resp.dragged() {
        let dx = ui.input(|i| i.pointer.delta().x);
        let width = ui.spacing().slider_width.max(1.0);
        *value = (old + dx / width * (hi - lo) * 0.1).clamp(lo, hi);
    }
    resp.on_hover_text("Segure Shift para ajuste fino")
}

/// Log-scale version (brush size and similar).
pub fn slider_log(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, f: impl FnOnce(Slider) -> Slider) -> Response {
    let old = *value;
    let (lo, hi) = (*range.start(), *range.end());
    let resp = ui.add(f(Slider::new(value, range).logarithmic(true).smart_aim(false).max_decimals(1)));
    if ui.input(|i| i.modifiers.shift) && resp.dragged() {
        let dx = ui.input(|i| i.pointer.delta().x);
        let width = ui.spacing().slider_width.max(1.0);
        *value = (old * (dx / width * (hi / lo.max(1e-3)).ln() * 0.1).exp()).clamp(lo, hi);
    }
    resp
}

/// Small round "?" button: the tips only show up when it is clicked, keeping the layout clean.
pub fn help(ui: &mut Ui, text: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    let hot = resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let col = if hot { crate::theme::ACCENT } else { crate::theme::TEXT_DIM };
    ui.painter().circle_stroke(r.center(), 7.5, egui::Stroke::new(1.2, col));
    ui.painter().text(r.center() + egui::vec2(0.0, 0.5), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(11.0), col);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    egui::Popup::from_toggle_button_response(&resp).width(300.0).show(|ui| {
        ui.set_max_width(300.0);
        for line in text.lines() {
            if line.is_empty() {
                ui.add_space(4.0);
            } else {
                ui.label(egui::RichText::new(line).size(12.5));
            }
        }
    });
    resp
}

/// Section title with an optional "?" next to it.
pub fn section(ui: &mut Ui, title: &str, tips: &str) {
    ui.horizontal(|ui| {
        crate::theme::section(ui, title);
        if !tips.is_empty() {
            help(ui, tips);
        }
    });
}
