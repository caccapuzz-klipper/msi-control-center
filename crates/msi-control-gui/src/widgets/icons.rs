use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    Dashboard,
    Fan,
    Bolt,
    Battery,
    Chip,
    Sparkles,
    Monitor,
    Hud,
    Settings,
    Flame,
    Warning,
    Record,
    Stop,
    Save,
    Gamepad,
}

/// Disegna un'icona vettoriale nitida centrata in `center` (niente emoji monocromatiche di sistema).
pub fn draw_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let r = size * 0.44;
    let stroke = Stroke::new((size * 0.11).max(1.3_f32), color);

    match icon {
        Icon::Dashboard => {
            let gap = r * 0.18;
            let cell = r - gap;
            for (dx, dy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let c = Pos2::new(center.x + dx * (cell * 0.5 + gap * 0.5), center.y + dy * (cell * 0.5 + gap * 0.5));
                let rect = Rect::from_center_size(c, Vec2::splat(cell * 0.9));
                painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
            }
        }
        Icon::Fan => {
            painter.circle_stroke(center, r * 0.24, stroke);
            for k in 0..4 {
                let a = (k as f32) * (TAU / 4.0) - 0.3;
                let p1 = Pos2::new(center.x + r * 0.25 * a.cos(), center.y + r * 0.25 * a.sin());
                let p2 = Pos2::new(center.x + r * 0.95 * (a + 0.35).cos(), center.y + r * 0.95 * (a + 0.35).sin());
                painter.line_segment([p1, p2], stroke);
            }
        }
        Icon::Bolt => {
            let pts = vec![
                Pos2::new(center.x + r * 0.15, center.y - r),
                Pos2::new(center.x - r * 0.45, center.y + r * 0.05),
                Pos2::new(center.x + r * 0.05, center.y + r * 0.05),
                Pos2::new(center.x - r * 0.15, center.y + r),
                Pos2::new(center.x + r * 0.48, center.y - r * 0.08),
                Pos2::new(center.x - r * 0.04, center.y - r * 0.08),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Battery => {
            let body = Rect::from_center_size(Pos2::new(center.x - r * 0.08, center.y), Vec2::new(r * 1.65, r * 1.0));
            painter.rect_stroke(body, 2.5, stroke, egui::StrokeKind::Inside);
            let tip = Rect::from_center_size(Pos2::new(center.x + r * 0.88, center.y), Vec2::new(r * 0.22, r * 0.46));
            painter.rect_filled(tip, 1.0, color);
        }
        Icon::Chip => {
            let body = Rect::from_center_size(center, Vec2::splat(r * 1.25));
            painter.rect_stroke(body, 2.5, stroke, egui::StrokeKind::Inside);
            for s in [-0.35_f32, 0.35] {
                let off = r * s;
                painter.line_segment([Pos2::new(center.x + off, center.y - r * 0.65), Pos2::new(center.x + off, center.y - r)], stroke);
                painter.line_segment([Pos2::new(center.x + off, center.y + r * 0.65), Pos2::new(center.x + off, center.y + r)], stroke);
                painter.line_segment([Pos2::new(center.x - r * 0.65, center.y + off), Pos2::new(center.x - r, center.y + off)], stroke);
                painter.line_segment([Pos2::new(center.x + r * 0.65, center.y + off), Pos2::new(center.x + r, center.y + off)], stroke);
            }
        }
        Icon::Sparkles => {
            painter.line_segment([Pos2::new(center.x, center.y - r), Pos2::new(center.x, center.y + r)], stroke);
            painter.line_segment([Pos2::new(center.x - r, center.y), Pos2::new(center.x + r, center.y)], stroke);
            let d = r * 0.55;
            painter.line_segment([Pos2::new(center.x - d, center.y - d), Pos2::new(center.x + d, center.y + d)], stroke);
            painter.line_segment([Pos2::new(center.x + d, center.y - d), Pos2::new(center.x - d, center.y + d)], stroke);
        }
        Icon::Monitor => {
            let scr = Rect::from_center_size(Pos2::new(center.x, center.y - r * 0.14), Vec2::new(r * 1.85, r * 1.2));
            painter.rect_stroke(scr, 2.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(center.x - r * 0.45, center.y + r * 0.85), Pos2::new(center.x + r * 0.45, center.y + r * 0.85)], stroke);
            painter.line_segment([Pos2::new(center.x, center.y + r * 0.46), Pos2::new(center.x, center.y + r * 0.85)], stroke);
        }
        Icon::Hud => {
            let box_r = Rect::from_center_size(center, Vec2::new(r * 1.85, r * 1.3));
            painter.rect_stroke(box_r, 3.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(center.x - r * 0.55, center.y), Pos2::new(center.x + r * 0.55, center.y)], stroke);
            painter.circle_filled(Pos2::new(center.x - r * 0.5, center.y - r * 0.28), r * 0.12, color);
        }
        Icon::Settings => {
            painter.circle_stroke(center, r * 0.45, stroke);
            for k in 0..6 {
                let a = (k as f32) * (TAU / 6.0);
                let p1 = Pos2::new(center.x + r * 0.62 * a.cos(), center.y + r * 0.62 * a.sin());
                let p2 = Pos2::new(center.x + r * 0.96 * a.cos(), center.y + r * 0.96 * a.sin());
                painter.line_segment([p1, p2], stroke);
            }
        }
        Icon::Flame => {
            let pts = vec![
                Pos2::new(center.x, center.y - r),
                Pos2::new(center.x + r * 0.68, center.y + r * 0.18),
                Pos2::new(center.x + r * 0.32, center.y + r * 0.9),
                Pos2::new(center.x - r * 0.35, center.y + r * 0.9),
                Pos2::new(center.x - r * 0.68, center.y + r * 0.15),
                Pos2::new(center.x, center.y - r),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Warning => {
            let pts = vec![
                Pos2::new(center.x, center.y - r * 0.88),
                Pos2::new(center.x + r * 0.92, center.y + r * 0.78),
                Pos2::new(center.x - r * 0.92, center.y + r * 0.78),
                Pos2::new(center.x, center.y - r * 0.88),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            painter.line_segment([Pos2::new(center.x, center.y - r * 0.25), Pos2::new(center.x, center.y + r * 0.25)], stroke);
            painter.circle_filled(Pos2::new(center.x, center.y + r * 0.52), r * 0.1, color);
        }
        Icon::Record => {
            painter.circle_filled(center, r * 0.58, color);
        }
        Icon::Stop => {
            let sq = Rect::from_center_size(center, Vec2::splat(r * 1.1));
            painter.rect_filled(sq, 2.0, color);
        }
        Icon::Save => {
            let b = Rect::from_center_size(center, Vec2::splat(r * 1.6));
            painter.rect_stroke(b, 2.0, stroke, egui::StrokeKind::Inside);
            let inner = Rect::from_center_size(Pos2::new(center.x, center.y - r * 0.32), Vec2::new(r * 0.9, r * 0.5));
            painter.rect_filled(inner, 1.0, color);
        }
        Icon::Gamepad => {
            let body = Rect::from_center_size(center, Vec2::new(r * 1.9, r * 1.15));
            painter.rect_stroke(body, r * 0.52, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(center.x - r * 0.62, center.y), Pos2::new(center.x - r * 0.28, center.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(center.x - r * 0.45, center.y - r * 0.17), Pos2::new(center.x - r * 0.45, center.y + r * 0.17)],
                stroke,
            );
            painter.circle_filled(Pos2::new(center.x + r * 0.36, center.y + r * 0.12), r * 0.12, color);
            painter.circle_filled(Pos2::new(center.x + r * 0.56, center.y - r * 0.12), r * 0.12, color);
        }
    }
}

pub fn icon_widget(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    draw_icon(&ui.painter_at(rect), rect.center(), size, icon, color);
}
