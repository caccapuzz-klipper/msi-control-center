use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Mesh, Pos2, Rect, Sense, Stroke, Vec2};
use std::f32::consts::TAU;

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;

    let h = if d < 1e-5 {
        0.0
    } else if (max - r).abs() < 1e-5 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-5 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max < 1e-5 { 0.0 } else { d / max };
    (h.clamp(0.0, 1.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}

fn hsv_to_color32(h: f32, s: f32, v: f32) -> Color32 {
    let [r, g, b] = hsv_to_rgb(h, s, v);
    Color32::from_rgb(r, g, b)
}

/// Color Picker circolare stile Fnatic OP:
/// Anello Hue 360° + Swatch centrale + Barra verticale Bianco→Tinta→Nero + Input R / G / B.
pub fn draw_fnatic_color_picker(ui: &mut egui::Ui, rgb: &mut [u8; 3], p: &Palette) -> bool {
    let mut changed = false;
    let (mut h, s, v) = rgb_to_hsv(*rgb);

    // Mappa (s, v) su una singola barra verticale 0..1:
    // 0.0 (alto) = bianco (s=0, v=1) -> 0.5 (centro) = tinta pura (s=1, v=1) -> 1.0 (basso) = nero (s=1, v=0)
    let mut bar_t = if v < 0.999 {
        0.5 + (1.0 - v) * 0.5
    } else {
        s * 0.5
    }
    .clamp(0.0, 1.0);

    ui.horizontal_top(|ui| {
        // 1. Anello Hue circolare + Swatch centrale
        let wheel_size = 122.0_f32;
        let (wheel_rect, wheel_resp) =
            ui.allocate_exact_size(Vec2::splat(wheel_size), Sense::click_and_drag());
        let center = wheel_rect.center();
        let outer_r = wheel_size * 0.48;
        let inner_r = wheel_size * 0.31;
        let painter = ui.painter_at(wheel_rect);

        let segs = 72usize;
        let mut mesh = Mesh::default();
        for i in 0..=segs {
            let frac = i as f32 / segs as f32;
            let ang = frac * TAU;
            let col = hsv_to_color32(frac, 1.0, 1.0);
            let dir = Vec2::new(ang.cos(), ang.sin());
            mesh.colored_vertex(center + dir * inner_r, col);
            mesh.colored_vertex(center + dir * outer_r, col);
            if i > 0 {
                let base = (i * 2) as u32;
                mesh.add_triangle(base - 2, base - 1, base);
                mesh.add_triangle(base - 1, base, base + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));

        if wheel_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if (wheel_resp.clicked() || wheel_resp.dragged())
            && let Some(pos) = wheel_resp.interact_pointer_pos()
        {
            let d = pos - center;
            if d.length() >= inner_r * 0.55 {
                h = (d.y.atan2(d.x)).rem_euclid(TAU) / TAU;
                let (ns, nv) = if bar_t <= 0.5 {
                    (bar_t * 2.0, 1.0)
                } else {
                    (1.0, (1.0 - bar_t) * 2.0)
                };
                *rgb = hsv_to_rgb(h, ns.max(0.08), nv);
                changed = true;
            }
        }

        // Handle circolare sull'anello
        let h_ang = h * TAU;
        let mid_r = (inner_r + outer_r) * 0.5;
        let handle_pos = center + Vec2::new(h_ang.cos(), h_ang.sin()) * mid_r;
        painter.circle_filled(handle_pos, 6.0, Color32::WHITE);
        painter.circle_stroke(handle_pos, 6.0, Stroke::new(1.5_f32, Color32::from_rgb(15, 18, 25)));

        // Swatch centrale
        let cur_col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        painter.circle_filled(center, inner_r * 0.62, cur_col);
        painter.circle_stroke(
            center,
            inner_r * 0.62,
            Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 50)),
        );

        ui.add_space(10.0);

        // 2. Barra verticale Luminosità / Saturazione
        let bar_w = 16.0_f32;
        let bar_h = 116.0_f32;
        let (bar_rect, bar_resp) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::click_and_drag());
        let bp = ui.painter_at(bar_rect);
        let pure_col = hsv_to_color32(h, 1.0, 1.0);
        let top_y = bar_rect.min.y + 4.0;
        let mid_y = bar_rect.center().y;
        let bot_y = bar_rect.max.y - 4.0;
        let lx = bar_rect.min.x + 3.0;
        let rx = bar_rect.max.x - 3.0;

        let mut bar_mesh = Mesh::default();
        bar_mesh.colored_vertex(Pos2::new(lx, top_y), Color32::WHITE);
        bar_mesh.colored_vertex(Pos2::new(rx, top_y), Color32::WHITE);
        bar_mesh.colored_vertex(Pos2::new(lx, mid_y), pure_col);
        bar_mesh.colored_vertex(Pos2::new(rx, mid_y), pure_col);
        bar_mesh.colored_vertex(Pos2::new(lx, bot_y), Color32::BLACK);
        bar_mesh.colored_vertex(Pos2::new(rx, bot_y), Color32::BLACK);
        bar_mesh.add_triangle(0, 1, 2);
        bar_mesh.add_triangle(1, 2, 3);
        bar_mesh.add_triangle(2, 3, 4);
        bar_mesh.add_triangle(3, 4, 5);
        bp.add(egui::Shape::mesh(bar_mesh));
        bp.rect_stroke(
            Rect::from_min_max(Pos2::new(lx, top_y), Pos2::new(rx, bot_y)),
            CornerRadius::same(5),
            Stroke::new(1.0_f32, p.border_subtle),
            egui::StrokeKind::Inside,
        );

        if (bar_resp.clicked() || bar_resp.dragged())
            && let Some(pos) = bar_resp.interact_pointer_pos()
        {
            bar_t = ((pos.y - top_y) / (bot_y - top_y).max(1.0)).clamp(0.0, 1.0);
            let (ns, nv) = if bar_t <= 0.5 {
                (bar_t * 2.0, 1.0)
            } else {
                (1.0, (1.0 - bar_t) * 2.0)
            };
            *rgb = hsv_to_rgb(h, ns, nv);
            changed = true;
        }

        let thumb_y = egui::lerp(top_y..=bot_y, bar_t);
        bp.circle_filled(Pos2::new(bar_rect.center().x, thumb_y), 5.5, Color32::WHITE);
        bp.circle_stroke(
            Pos2::new(bar_rect.center().x, thumb_y),
            5.5,
            Stroke::new(1.4_f32, Color32::from_rgb(15, 18, 25)),
        );

        ui.add_space(10.0);

        // 3. Input numerici R / G / B in card scure + codice Hex
        ui.vertical(|ui| {
            for (idx, lbl, accent) in [
                (0usize, "R", Color32::from_rgb(239, 68, 68)),
                (1usize, "G", Color32::from_rgb(34, 197, 94)),
                (2usize, "B", Color32::from_rgb(56, 189, 248)),
            ] {
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(lbl).monospace().size(11.5).strong().color(accent));
                            let mut val = rgb[idx];
                            if ui
                                .add(
                                    egui::DragValue::new(&mut val)
                                        .range(0..=255)
                                        .speed(1.0),
                                )
                                .changed()
                            {
                                rgb[idx] = val;
                                changed = true;
                            }
                        });
                    });
                ui.add_space(3.0);
            }
            ui.label(
                egui::RichText::new(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
                    .monospace()
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });
    });

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_rgb_roundtrip_preserves_primary_colors() {
        for rgb in [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 250, 147], [229, 36, 59]] {
            let (h, s, v) = rgb_to_hsv(rgb);
            let back = hsv_to_rgb(h, s, v);
            for c in 0..3 {
                assert!((rgb[c] as i16 - back[c] as i16).abs() <= 2);
            }
        }
    }
}
