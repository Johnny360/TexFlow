//! TexFlow look: a dark, low-contrast UI with a violet accent, so the texture is what stands out.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x0F, 0x10, 0x13);
pub const PANEL: Color32 = Color32::from_rgb(0x17, 0x18, 0x1C);
pub const SURFACE: Color32 = Color32::from_rgb(0x1F, 0x21, 0x26);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x28, 0x2A, 0x31);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x2D, 0x34);
pub const TEXT: Color32 = Color32::from_rgb(0xE4, 0xE6, 0xEB);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8A, 0x8F, 0x9C);
pub const ACCENT: Color32 = Color32::from_rgb(0x8B, 0x6C, 0xFF);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x3A, 0x31, 0x6B);
pub const DANGER: Color32 = Color32::from_rgb(0xF0, 0x5D, 0x6C);
pub const SUCCESS: Color32 = Color32::from_rgb(0x4C, 0xC9, 0x8F);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0x9F, 0x1C);

pub fn apply(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);

    ctx.global_style_mut(|style| {
        // Labels are not selectable text: a click on a tab's or a row's name reaches the tab/row.
        style.interaction.selectable_labels = false;
        style.text_styles = [
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(17.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();

        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(8.0, 6.0);
        s.button_padding = egui::vec2(10.0, 5.0);
        s.interact_size.y = 26.0;
        s.slider_width = 150.0;
        s.window_margin = Margin::same(14);
        s.menu_margin = Margin::same(6);
        s.combo_width = 140.0;

        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.faint_bg_color = SURFACE;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT_DIM;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(140) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(120) };
        v.slider_trailing_fill = true;

        let r = CornerRadius::same(7);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = SURFACE;
        w.inactive.weak_bg_fill = SURFACE;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;

        w.hovered.bg_fill = SURFACE_HI;
        w.hovered.weak_bg_fill = SURFACE_HI;
        w.hovered.bg_stroke = Stroke::new(1.0, BORDER);
        w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = ACCENT_DIM;
        w.active.weak_bg_fill = ACCENT_DIM;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open.bg_fill = SURFACE_HI;
        w.open.weak_bg_fill = SURFACE_HI;
        w.open.corner_radius = r;
    });
}

/// Frame for side panels and bars.
pub fn panel_frame(margin: i8) -> egui::Frame {
    egui::Frame::new().fill(PANEL).inner_margin(Margin::same(margin)).stroke(Stroke::new(1.0, BORDER))
}

/// Rounded card used to group controls inside panels.
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10))
}

/// Small uppercase section title.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).small().color(TEXT_DIM).strong());
}
