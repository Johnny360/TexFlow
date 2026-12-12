//! Small reusable widgets.

use egui::{Color32, Rect, Response, Sense, Slider, Stroke, Ui};

/// Decimals shown for a range: small ranges get more.
fn decimals(lo: f32, hi: f32) -> usize {
    match hi - lo {
        s if s <= 2.5 => 3,
        s if s <= 10.0 => 2,
        _ => 0,
    }
}

/// Slider bar plus a number box of fixed width, so the layout never moves while dragging
/// (the old slider grew and shrank with the length of the number). Shift while dragging = 10x finer,
/// like in Blender. With `fill` the bar takes the width left in the row.
fn slider_impl(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, log: bool, fill: bool) -> Response {
    let old = *value;
    let (lo, hi) = (*range.start(), *range.end());
    let dec = if log { 0 } else { decimals(lo, hi) };
    let num_w = if suffix.is_empty() { 54.0 } else { 62.0 };
    ui.scope(|ui| {
        let gap = ui.spacing().item_spacing.x;
        if fill {
            ui.spacing_mut().slider_width = (ui.available_width() - num_w - gap).max(40.0);
        }
        let bar = ui.add(Slider::new(value, range.clone()).logarithmic(log).smart_aim(false).show_value(false));
        if ui.input(|i| i.modifiers.shift) && bar.dragged() {
            let dx = ui.input(|i| i.pointer.delta().x);
            let width = ui.spacing().slider_width.max(1.0);
            *value = if log {
                (old * (dx / width * (hi / lo.max(1e-3)).ln() * 0.1).exp()).clamp(lo, hi)
            } else {
                (old + dx / width * (hi - lo) * 0.1).clamp(lo, hi)
            };
        }
        let speed = if log { (*value * 0.01).max(0.1) } else { (hi - lo) / 300.0 } as f64;
        ui.spacing_mut().interact_size.x = num_w;
        let num = ui.add_sized(
            [num_w, ui.spacing().interact_size.y],
            egui::DragValue::new(value).range(lo..=hi).speed(speed).fixed_decimals(dec).suffix(suffix),
        );
        bar.on_hover_text(tr!("Hold Shift for fine adjustment", "Segure Shift para ajuste fino")) | num
    })
    .inner
}

/// A number field whose width does not depend on its value. `widest` is the longest text it can
/// show (like "16384 px"): dragging the value never moves or resizes what is around it.
pub fn num(ui: &mut Ui, dv: egui::DragValue, widest: &str) -> Response {
    let style = ui.style().override_text_style.clone().unwrap_or(egui::TextStyle::Button);
    let font = style.resolve(ui.style());
    let w = ui.painter().layout_no_wrap(widest.to_owned(), font, Color32::WHITE).size().x + ui.spacing().button_padding.x * 2.0 + 6.0;
    let h = ui.spacing().interact_size.y;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.x = w;
        ui.add_sized([w, h], dv)
    })
    .inner
}

/// The gradient tool icon: bars that get thinner from top to bottom (a fade drawn as lines).
/// `size` is the height of the icon, like the font size of the other icons.
pub fn gradient_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    // Six lines, each a little thinner than the one above (fractional heights are drawn
    // anti-aliased, so the bottom ones read as hairlines).
    let k = size / 18.0;
    let heights = [2.4f32, 1.9, 1.45, 1.05, 0.75, 0.5].map(|h| h * k);
    let gap = 1.55 * k;
    let total = heights.iter().sum::<f32>() + gap * (heights.len() - 1) as f32;
    let w = size * 0.78;
    let mut y = center.y - total / 2.0;
    for h in heights {
        let c = if h < 1.0 { color.gamma_multiply(0.55 + 0.45 * h) } else { color };
        painter.rect_filled(Rect::from_min_size(egui::pos2(center.x - w / 2.0, y), egui::vec2(w, h.max(0.6))), 0.0, c);
        y += h + gap;
    }
}

/// Slider with a fixed-width number box (see [`slider_impl`]).
pub fn slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> Response {
    slider_impl(ui, value, range, suffix, false, false)
}

/// Like [`slider`], the bar filling the rest of the row.
pub fn slider_fill(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> Response {
    slider_impl(ui, value, range, suffix, false, true)
}

/// Log-scale version (brush size and similar).
pub fn slider_log(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> Response {
    slider_impl(ui, value, range, suffix, true, false)
}

/// Icon-only button with a tooltip.
pub fn icon_button(ui: &mut Ui, ic: &str, tip: &str) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(ic).size(15.0)).min_size(egui::vec2(28.0, 26.0))).on_hover_text(tip)
}

/// Icon-only toggle with a tooltip.
pub fn icon_toggle(ui: &mut Ui, on: &mut bool, ic: &str, tip: &str) -> Response {
    let r = ui.add(egui::Button::new(egui::RichText::new(ic).size(15.0)).min_size(egui::vec2(28.0, 26.0)).selected(*on)).on_hover_text(tip);
    if r.clicked() {
        *on = !*on;
    }
    r
}

// ---------------------------------------------------------------- colour picker

const CHECK_A: Color32 = Color32::from_gray(0x9A);
const CHECK_B: Color32 = Color32::from_gray(0x6A);

fn checker(painter: &egui::Painter, r: Rect, sq: f32) {
    painter.rect_filled(r, 0.0, CHECK_A);
    let (nx, ny) = ((r.width() / sq).ceil() as i32, (r.height() / sq).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 1 {
                let c = Rect::from_min_size(r.min + egui::vec2(x as f32 * sq, y as f32 * sq), egui::vec2(sq, sq)).intersect(r);
                painter.rect_filled(c, 0.0, CHECK_B);
            }
        }
    }
}

fn to_rgba(h: f32, s: f32, v: f32, a: u8) -> [u8; 4] {
    let [r, g, b] = egui::ecolor::rgb_from_hsv((h, s, v));
    [(r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8, a]
}

/// Swatch that opens the colour picker. Returns true when the colour changed.
pub fn color_button(ui: &mut Ui, c: &mut [u8; 4], size: egui::Vec2, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    swatch(ui.painter(), r, *c);
    let resp = resp.on_hover_text(tip);
    let mut changed = false;
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| changed = color_picker(ui, c));
    changed
}

/// A colour sample (checker behind transparent colours).
pub fn swatch(painter: &egui::Painter, r: Rect, c: [u8; 4]) {
    if c[3] < 255 {
        checker(&painter.with_clip_rect(r), r, 5.0);
    }
    painter.rect(r, 4.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]), Stroke::new(1.0, crate::theme::BORDER), egui::StrokeKind::Inside);
}

/// Saturation/value square, hue and alpha bars, hex code, RGBA numbers and swatches.
pub fn color_picker(ui: &mut Ui, c: &mut [u8; 4]) -> bool {
    let id = ui.scope_id().with("tf-color-picker");
    let before = *c;
    // Keep the hue while the colour is grey or black (it cannot be read back from the RGB).
    let (mut h, mut s, mut v) = match ui.data(|d| d.get_temp::<([u8; 4], [f32; 3])>(id)) {
        Some((rgba, hsv)) if rgba[..3] == c[..3] => (hsv[0], hsv[1], hsv[2]),
        _ => egui::ecolor::hsv_from_rgb([c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]),
    };
    let w = 236.0;
    ui.set_width(w);

    // ---- saturation (x) / value (y)
    let (sq, resp) = ui.allocate_exact_size(egui::vec2(w, 150.0), Sense::click_and_drag());
    let n = 24;
    let mut mesh = egui::Mesh::default();
    for j in 0..=n {
        for i in 0..=n {
            let (fs, fv) = (i as f32 / n as f32, 1.0 - j as f32 / n as f32);
            let rgb = to_rgba(h, fs, fv, 255);
            mesh.colored_vertex(sq.min + egui::vec2(fs * sq.width(), j as f32 / n as f32 * sq.height()), Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            if i < n && j < n {
                let k = (j * (n + 1) + i) as u32;
                mesh.add_triangle(k, k + 1, k + n as u32 + 2);
                mesh.add_triangle(k, k + n as u32 + 2, k + n as u32 + 1);
            }
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on()) {
        s = ((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
        v = 1.0 - ((p.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
    }
    // Small ring, drawn inside the square so nothing covers it.
    let knob = egui::pos2(sq.left() + s * sq.width(), sq.top() + (1.0 - v) * sq.height());
    let painter = ui.painter().with_clip_rect(sq.expand(1.0));
    painter.circle_stroke(knob, 6.0, Stroke::new(3.0, Color32::from_black_alpha(140)));
    painter.circle_stroke(knob, 6.0, Stroke::new(1.5, Color32::WHITE));

    // ---- hue
    ui.add_space(4.0);
    let (hr, hresp) = ui.allocate_exact_size(egui::vec2(w, 14.0), Sense::click_and_drag());
    let mut mesh = egui::Mesh::default();
    let steps = 36;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let rgb = to_rgba(t, 1.0, 1.0, 255);
        let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        mesh.colored_vertex(egui::pos2(hr.left() + t * hr.width(), hr.top()), col);
        mesh.colored_vertex(egui::pos2(hr.left() + t * hr.width(), hr.bottom()), col);
        if i < steps {
            let k = (i * 2) as u32;
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 3, k + 2);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(p) = hresp.interact_pointer_pos().filter(|_| hresp.dragged() || hresp.clicked() || hresp.is_pointer_button_down_on()) {
        h = ((p.x - hr.left()) / hr.width()).clamp(0.0, 0.9999);
    }
    bar_knob(ui, hr, h);

    // ---- alpha
    ui.add_space(4.0);
    let (ar, aresp) = ui.allocate_exact_size(egui::vec2(w, 14.0), Sense::click_and_drag());
    checker(&ui.painter().with_clip_rect(ar), ar, 7.0);
    let opaque = to_rgba(h, s, v, 255);
    let mut mesh = egui::Mesh::default();
    let col = |a: u8| Color32::from_rgba_unmultiplied(opaque[0], opaque[1], opaque[2], a);
    mesh.colored_vertex(ar.left_top(), col(0));
    mesh.colored_vertex(ar.left_bottom(), col(0));
    mesh.colored_vertex(ar.right_top(), col(255));
    mesh.colored_vertex(ar.right_bottom(), col(255));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().add(egui::Shape::mesh(mesh));
    let mut a = c[3];
    if let Some(p) = aresp.interact_pointer_pos().filter(|_| aresp.dragged() || aresp.clicked() || aresp.is_pointer_button_down_on()) {
        a = (((p.x - ar.left()) / ar.width()).clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    bar_knob(ui, ar, a as f32 / 255.0);

    *c = to_rgba(h, s, v, a);

    // ---- hex and numbers
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (pr, _) = ui.allocate_exact_size(egui::vec2(34.0, 24.0), Sense::hover());
        swatch(ui.painter(), pr, *c);
        let hex_id = id.with("hex");
        let mut hex = ui.data(|d| d.get_temp::<String>(hex_id)).unwrap_or_default();
        let current = hex_of(*c);
        let r = ui.add(egui::TextEdit::singleline(&mut hex).desired_width(92.0).font(egui::TextStyle::Monospace).hint_text("#RRGGBB"));
        if !r.has_focus() {
            hex = current;
        } else if let Some(p) = parse_hex(&hex)
            && p != *c {
                *c = p;
                let hsv = egui::ecolor::hsv_from_rgb([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
                (h, s, v) = hsv;
            }
        ui.data_mut(|d| d.insert_temp(hex_id, hex));
        if ui.add(egui::Button::new(egui::RichText::new(egui_phosphor::regular::COPY).size(13.0)).frame(false)).on_hover_text(tr!("Copy hex code", "Copiar o código hex")).clicked() {
            ui.ctx().copy_text(hex_of(*c));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().interact_size.x = 52.0;
        let mut rgba = *c;
        let mut edited = false;
        for (i, l) in ["R ", "G ", "B ", "A "].iter().enumerate() {
            edited |= ui.add_sized([55.0, 22.0], egui::DragValue::new(&mut rgba[i]).prefix(*l)).changed();
        }
        if edited {
            *c = rgba;
            (h, s, v) = egui::ecolor::hsv_from_rgb([rgba[0] as f32 / 255.0, rgba[1] as f32 / 255.0, rgba[2] as f32 / 255.0]);
        }
    });

    // ---- swatches: recent colours, then a basic palette
    let recent_id = egui::Id::unique("tf-recent-colors");
    let mut recent: Vec<[u8; 4]> = ui.data_mut(|d| d.get_persisted(recent_id)).unwrap_or_default();
    ui.add_space(4.0);
    let basic: [[u8; 4]; 12] = [
        [0, 0, 0, 255],
        [64, 64, 64, 255],
        [128, 128, 128, 255],
        [192, 192, 192, 255],
        [255, 255, 255, 255],
        [0, 0, 0, 0],
        [230, 57, 70, 255],
        [255, 159, 28, 255],
        [255, 214, 10, 255],
        [76, 201, 143, 255],
        [58, 134, 255, 255],
        [139, 108, 255, 255],
    ];
    for row in [recent.clone(), basic.to_vec()] {
        if row.is_empty() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            for col in row.iter().take(12) {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::click());
                swatch(ui.painter(), r, *col);
                if resp.on_hover_text(hex_of(*col)).clicked() {
                    *c = *col;
                    (h, s, v) = egui::ecolor::hsv_from_rgb([col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0]);
                }
            }
        });
    }

    ui.data_mut(|d| d.insert_temp(id, (*c, [h, s, v])));
    let changed = *c != before;
    if ui.input(|i| i.pointer.any_released()) && recent.first() != Some(c) {
        // Remember the colour once the user lets go.
        recent.retain(|x| x != c);
        recent.insert(0, *c);
        recent.truncate(12);
        ui.data_mut(|d| d.insert_persisted(recent_id, recent));
    }
    changed
}

fn bar_knob(ui: &Ui, r: Rect, t: f32) {
    let x = r.left() + t * r.width();
    let k = Rect::from_center_size(egui::pos2(x, r.center().y), egui::vec2(6.0, r.height() + 4.0));
    ui.painter().rect(k, 2.0, Color32::WHITE, Stroke::new(1.0, Color32::from_black_alpha(160)), egui::StrokeKind::Outside);
}

pub fn hex_of(c: [u8; 4]) -> String {
    if c[3] == 255 { format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) } else { format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3]) }
}

/// "#RGB", "#RRGGBB" or "#RRGGBBAA" (the # is optional).
pub fn parse_hex(s: &str) -> Option<[u8; 4]> {
    let t = s.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(t.get(i..i + 2)?, 16).ok();
    match t.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(t.get(i..i + 1)?, 16).ok().map(|v| v * 17);
            Some([d(0)?, d(1)?, d(2)?, 255])
        }
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_codes() {
        assert_eq!(parse_hex("#ff8000"), Some([255, 128, 0, 255]));
        assert_eq!(parse_hex("0f0"), Some([0, 255, 0, 255]));
        assert_eq!(parse_hex("#11223344"), Some([0x11, 0x22, 0x33, 0x44]));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(hex_of([255, 128, 0, 255]), "#FF8000");
    }
}
