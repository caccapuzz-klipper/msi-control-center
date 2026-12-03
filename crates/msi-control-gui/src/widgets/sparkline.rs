use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Mesh, Pos2, Rect, Stroke, Vec2};
use std::collections::VecDeque;

/// Grafico storico live multi-traccia con riempimento a gradiente semi-trasparente (stile NZXT CAM).
pub fn draw_history_chart(
    ui: &mut egui::Ui,
    title: &str,
    series: &[(&str, &VecDeque<f32>, Color32)],
    min_y: f32,
    max_y: f32,
    unit: &str,
    height: f32,
    p: &Palette,
) {
    let w = ui.available_width().max(200.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).strong().size(13.5).color(p.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (name, data, col) in series.iter().rev() {
                let last = data.back().copied().unwrap_or(0.0);
                let peak = data.iter().copied().fold(0.0_f32, f32::max);
                ui.label(
                    egui::RichText::new(format!("{name}: {last:.0}{unit} (max {peak:.0})"))
                        .monospace()
                        .size(11.0)
                        .strong()
                        .color(*col),
                );
                ui.add_space(8.0);
            }
        });
    });
    ui.add_space(6.0);

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(10), p.bg_sidebar);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, p.border_subtle),
        egui::StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.min.x + 42.0, rect.min.y + 10.0),
        Pos2::new(rect.max.x - 10.0, rect.max.y - 10.0),
    );

    for (frac, val) in [
        (0.0_f32, min_y),
        (0.5_f32, (min_y + max_y) * 0.5_f32),
        (1.0_f32, max_y),
    ] {
        let y = plot.max.y - frac * plot.height();
        painter.text(
            Pos2::new(plot.min.x - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{val:.0}"),
            egui::FontId::monospace(9.5),
            p.text_secondary,
        );
    }

    for frac in [0.25_f32, 0.5_f32, 0.75_f32] {
        let y = plot.max.y - frac * plot.height();
        painter.line_segment(
            [Pos2::new(plot.min.x, y), Pos2::new(plot.max.x, y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 22)),
        );
    }

    let span_y = (max_y - min_y).max(1.0);
    for (_, data, col) in series {
        if data.len() < 2 {
            continue;
        }
        let n = data.len() - 1;
        let pts: Vec<Pos2> = data
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = plot.min.x + (i as f32 / n as f32) * plot.width();
                let fy = ((*v - min_y) / span_y).clamp(0.0, 1.0);
                let y = plot.max.y - fy * plot.height();
                Pos2::new(x, y)
            })
            .collect();

        // Area gradiente sotto la curva tramite Mesh
        let top_col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 58);
        let bot_col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 4);
        let mut mesh = Mesh::default();
        for (i, pt) in pts.iter().enumerate() {
            let base = (i * 2) as u32;
            mesh.colored_vertex(*pt, top_col);
            mesh.colored_vertex(Pos2::new(pt.x, plot.max.y), bot_col);
            if i > 0 {
                mesh.add_triangle(base - 2, base - 1, base);
                mesh.add_triangle(base - 1, base, base + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        if let Some(&last_pt) = pts.last() {
            painter.circle_filled(last_pt, 4.5_f32, col.linear_multiply(0.32));
            painter.circle_filled(last_pt, 2.8_f32, *col);
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.2_f32, *col)));
    }

    // Hover crosshair con lettura puntuale dei campioni storici
    if resp.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
        && plot.contains(pointer)
    {
        let frac_x = ((pointer.x - plot.min.x) / plot.width().max(1.0)).clamp(0.0, 1.0);
        let hx = plot.min.x + frac_x * plot.width();
        painter.line_segment(
            [Pos2::new(hx, plot.min.y), Pos2::new(hx, plot.max.y)],
            Stroke::new(1.0_f32, p.text_secondary.linear_multiply(0.55)),
        );
        let mut tip_lines = Vec::new();
        for (name, data, col) in series {
            if data.len() >= 2 {
                let idx = ((data.len() - 1) as f32 * frac_x).round() as usize;
                if let Some(&val) = data.get(idx.min(data.len() - 1)) {
                    let fy = ((val - min_y) / span_y).clamp(0.0, 1.0);
                    let hy = plot.max.y - fy * plot.height();
                    painter.circle_filled(Pos2::new(hx, hy), 3.6_f32, *col);
                    tip_lines.push(format!("{name}: {val:.0}{unit}"));
                }
            }
        }
        if !tip_lines.is_empty() {
            resp.on_hover_text(tip_lines.join("  ·  "));
        }
    }
}
