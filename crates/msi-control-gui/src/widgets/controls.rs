use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

/// Toggle switch animato in stile Windows 11 / iOS.
pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, accent: Color32, p: &Palette) -> egui::Response {
    let desired_size = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let how_on = ui.ctx().animate_bool(response.id, *on);
    let visuals = ui.style().interact(&response);
    let bg = lerp_color(p.bg_card_elevated, accent, how_on);
    let border_col = if response.hovered() {
        accent
    } else if *on {
        accent.linear_multiply(0.85)
    } else {
        p.border_subtle
    };

    let painter = ui.painter_at(rect);
    let radius = rect.height() * 0.5;
    painter.rect_filled(rect, CornerRadius::same(radius as u8), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    let knob_r = radius - 3.0;
    let cx = egui::lerp((rect.min.x + radius)..=(rect.max.x - radius), how_on);
    let knob_center = Pos2::new(cx, rect.center().y);
    painter.circle_filled(
        knob_center + Vec2::new(0.0, 0.8),
        knob_r + 0.5,
        Color32::from_rgba_unmultiplied(0, 0, 0, 45),
    );
    painter.circle_filled(
        knob_center,
        knob_r,
        if *on { Color32::WHITE } else { visuals.fg_stroke.color },
    );

    response
}

/// Barra metrica moderna con label a sinistra, valore tabulare a destra e barra arrotondata sottile.
pub fn metric_bar(
    ui: &mut egui::Ui,
    label: &str,
    value_text: &str,
    fraction: f32,
    color: Color32,
    p: &Palette,
) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.5).color(p.text_secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value_text)
                    .size(11.5)
                    .monospace()
                    .strong()
                    .color(p.text_primary),
            );
        });
    });
    let w = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(3), p.bg_sidebar);
    let fill_w = (w * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { 4.0 } else { 0.0 });
    if fill_w > 0.0 {
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, 6.0));
        painter.rect_filled(fill_rect, CornerRadius::same(3), color);
    }
}

/// Pulsante segmentato moderno in stile G-Helper / Legion Toolkit.
pub fn segmented_button(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    accent: Color32,
    p: &Palette,
) -> egui::Response {
    let alpha = if p.is_dark { 46 } else { 36 };
    let fill = if selected {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha)
    } else {
        p.bg_sidebar
    };
    let stroke = if selected { accent } else { p.border_subtle };
    let text_col = if selected {
        if p.is_dark { p.text_primary } else { accent }
    } else {
        p.text_secondary
    };
    let btn = egui::Button::new(egui::RichText::new(label).size(12.5).strong().color(text_col))
        .fill(fill)
        .stroke(Stroke::new(if selected { 1.3_f32 } else { 1.0_f32 }, stroke))
        .corner_radius(CornerRadius::same(8));
    ui.add(btn)
}

/// Dialogo modale di conferma per azioni distruttive o rischiose.
/// Restituisce `Some(true)` se confermato, `Some(false)` se annullato (pulsante, Esc o clic fuori),
/// `None` finché l'utente non ha deciso. Va chiamato a ogni frame finché l'azione è in sospeso.
pub fn confirm_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    body: &str,
    confirm_label: &str,
    p: &Palette,
) -> Option<bool> {
    let frame = egui::Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18));
    let resp = egui::Modal::new(egui::Id::new(("confirm_dialog", id)))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(egui::RichText::new(title).size(15.5).strong().color(p.text_primary));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(body).size(12.5).color(p.text_secondary));
            ui.add_space(14.0);
            let mut decision = None;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirm = egui::Button::new(
                    egui::RichText::new(confirm_label).strong().color(Color32::WHITE),
                )
                .fill(p.crimson);
                if ui.add(confirm).clicked() {
                    decision = Some(true);
                }
                if ui.button("Annulla").clicked() {
                    decision = Some(false);
                }
            });
            decision
        });
    if resp.inner.is_some() {
        resp.inner
    } else if resp.should_close() {
        Some(false)
    } else {
        None
    }
}

pub fn section_header(ui: &mut egui::Ui, title: &str, subtitle: &str, p: &Palette) {
    ui.label(egui::RichText::new(title).size(15.5).strong().color(p.text_primary));
    if !subtitle.is_empty() {
        ui.label(egui::RichText::new(subtitle).size(11.5).color(p.text_secondary));
    }
}
