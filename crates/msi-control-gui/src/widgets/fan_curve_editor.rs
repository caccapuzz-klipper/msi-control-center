use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Mesh, Pos2, Rect, Sense, Stroke, Vec2};
use msi_ec_core::FanProfile;

/// Garantisce che una curva (anche se letta grezza da un EC) sia sempre valida e monotona
/// così i range di drag/slider non possono mai avere `min > max`.
pub fn sanitize_profile_thresholds(profile: &mut FanProfile, max_speed: u8) {
    let cap = max_speed.max(100);
    profile.thresholds[0].t_up = 0;
    profile.thresholds[0].t_down = 0;
    profile.thresholds[0].speed = profile.thresholds[0].speed.min(cap);

    let mut prev_t = 25u8;
    for i in 1..7 {
        let t = profile.thresholds[i].t_up.clamp(prev_t, 100);
        let d = profile.thresholds[i].t_down.min(t);
        profile.thresholds[i].t_up = t;
        profile.thresholds[i].t_down = d;
        profile.thresholds[i].speed = profile.thresholds[i].speed.min(cap);
        prev_t = t;
    }
}

/// Editor grafico interattivo della curva ventole a 7 punti con area sfumata, banda isteresi e pill badge.
pub fn draw_fan_curve_editor(
    ui: &mut egui::Ui,
    profile: &mut FanProfile,
    current_temp_c: u8,
    max_speed: u8,
    dragging_idx: &mut Option<usize>,
    p: &Palette,
) -> bool {
    sanitize_profile_thresholds(profile, max_speed);
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("● Salita T↑").size(11.0).strong().color(p.crimson));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("● Isteresi T↓").size(11.0).strong().color(p.cyan));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("│ Temp live").size(11.0).strong().color(p.emerald));
    });
    ui.add_space(4.0);
    let avail_w = ui.available_width().max(320.0);
    let canvas_h = 260.0;
    let (outer_rect, response) =
        ui.allocate_exact_size(Vec2::new(avail_w, canvas_h), Sense::click_and_drag());
    let pad_l = 44.0;
    let pad_r = 18.0;
    let pad_t = 16.0;
    let pad_b = 28.0;
    let plot_rect = Rect::from_min_max(
        Pos2::new(outer_rect.min.x + pad_l, outer_rect.min.y + pad_t),
        Pos2::new(outer_rect.max.x - pad_r, outer_rect.max.y - pad_b),
    );

    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, CornerRadius::same(10), p.bg_sidebar);
    painter.rect_stroke(
        outer_rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, p.border_subtle),
        egui::StrokeKind::Inside,
    );

    let min_t = 20.0_f32;
    let max_t = 100.0_f32;
    let max_s = max_speed.max(100) as f32;

    let temp_to_x = |t: f32| -> f32 {
        let f = ((t - min_t) / (max_t - min_t)).clamp(0.0, 1.0);
        plot_rect.min.x + f * plot_rect.width()
    };
    let spd_to_y = |s: f32| -> f32 {
        let f = (s / max_s).clamp(0.0, 1.0);
        plot_rect.max.y - f * plot_rect.height()
    };
    let x_to_temp = |x: f32| -> u8 {
        let f = ((x - plot_rect.min.x) / plot_rect.width().max(1.0)).clamp(0.0, 1.0);
        (min_t + f * (max_t - min_t)).round() as u8
    };
    let y_to_spd = |y: f32| -> u8 {
        let f = ((plot_rect.max.y - y) / plot_rect.height().max(1.0)).clamp(0.0, 1.0);
        (f * max_s).round() as u8
    };

    for s in [0, 25, 50, 75, 100, 125, 150] {
        if s as f32 > max_s {
            continue;
        }
        let y = spd_to_y(s as f32);
        let col = if s == 100 {
            Color32::from_rgba_unmultiplied(p.amber.r(), p.amber.g(), p.amber.b(), 85)
        } else {
            Color32::from_rgba_unmultiplied(148, 163, 184, 24)
        };
        painter.line_segment(
            [Pos2::new(plot_rect.min.x, y), Pos2::new(plot_rect.max.x, y)],
            Stroke::new(1.0_f32, col),
        );
        painter.text(
            Pos2::new(plot_rect.min.x - 8.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{s}%"),
            egui::FontId::monospace(10.5),
            p.text_secondary,
        );
    }

    for t in [20, 30, 40, 50, 60, 70, 80, 90, 100] {
        let x = temp_to_x(t as f32);
        painter.line_segment(
            [Pos2::new(x, plot_rect.min.y), Pos2::new(x, plot_rect.max.y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 22)),
        );
        painter.text(
            Pos2::new(x, plot_rect.max.y + 13.0),
            egui::Align2::CENTER_CENTER,
            format!("{t}°"),
            egui::FontId::monospace(10.5),
            p.text_secondary,
        );
    }

    let down_pts: Vec<Pos2> = profile
        .thresholds
        .iter()
        .enumerate()
        .map(|(i, thr)| {
            let t = if i == 0 { min_t } else { thr.t_down as f32 };
            Pos2::new(temp_to_x(t), spd_to_y(thr.speed as f32))
        })
        .collect();

    let up_pts: Vec<Pos2> = profile
        .thresholds
        .iter()
        .enumerate()
        .map(|(i, thr)| {
            let t = if i == 0 { min_t } else { thr.t_up as f32 };
            Pos2::new(temp_to_x(t), spd_to_y(thr.speed as f32))
        })
        .collect();

    // Area gradiente sotto curva Tup
    let top_col = Color32::from_rgba_unmultiplied(p.crimson.r(), p.crimson.g(), p.crimson.b(), 48);
    let bot_col = Color32::from_rgba_unmultiplied(p.crimson.r(), p.crimson.g(), p.crimson.b(), 4);
    let mut area_mesh = Mesh::default();
    for (i, pt) in up_pts.iter().enumerate() {
        let base = (i * 2) as u32;
        area_mesh.colored_vertex(*pt, top_col);
        area_mesh.colored_vertex(Pos2::new(pt.x, plot_rect.max.y), bot_col);
        if i > 0 {
            area_mesh.add_triangle(base - 2, base - 1, base);
            area_mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    painter.add(egui::Shape::mesh(area_mesh));

    // Banda isteresi tra Tdown e Tup
    let hyst_col = Color32::from_rgba_unmultiplied(p.cyan.r(), p.cyan.g(), p.cyan.b(), 30);
    let mut hyst_mesh = Mesh::default();
    for i in 0..up_pts.len() {
        let base = (i * 2) as u32;
        hyst_mesh.colored_vertex(down_pts[i], hyst_col);
        hyst_mesh.colored_vertex(up_pts[i], hyst_col);
        if i > 0 {
            hyst_mesh.add_triangle(base - 2, base - 1, base);
            hyst_mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    painter.add(egui::Shape::mesh(hyst_mesh));

    painter.add(egui::Shape::line(
        down_pts,
        Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(p.cyan.r(), p.cyan.g(), p.cyan.b(), 135)),
    ));
    painter.add(egui::Shape::line(up_pts.clone(), Stroke::new(2.6_f32, p.crimson)));

    // Cursore termico live + pallino operativo
    if current_temp_c > 0 {
        let cx = temp_to_x(current_temp_c as f32);
        let tc = p.thermal_color(current_temp_c);
        painter.line_segment(
            [Pos2::new(cx, plot_rect.min.y), Pos2::new(cx, plot_rect.max.y)],
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(tc.r(), tc.g(), tc.b(), 160)),
        );
        let mut active_spd = profile.thresholds[0].speed as f32;
        for i in 1..7 {
            if current_temp_c >= profile.thresholds[i].t_up {
                active_spd = profile.thresholds[i].speed as f32;
            }
        }
        let op_pt = Pos2::new(cx, spd_to_y(active_spd));
        painter.circle_filled(op_pt, 4.5_f32, tc);
    }

    // Drag immediato e fluido a 60-144 FPS: cattura sul primo click dentro outer_rect
    let (primary_pressed, primary_down, interact_pos) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
        )
    });

    if primary_pressed
        && let Some(pointer) = interact_pos
        && outer_rect.contains(pointer)
    {
        let mut best = None;
        let mut best_dist = 24.0_f32;
        for (i, pt) in up_pts.iter().enumerate() {
            let d = pt.distance(pointer);
            if d < best_dist {
                best_dist = d;
                best = Some(i);
            }
        }
        *dragging_idx = best;
    }

    if primary_down
        && let (Some(idx), Some(pointer)) = (*dragging_idx, interact_pos)
    {
        let new_spd = y_to_spd(pointer.y).min(max_speed);
        if idx == 0 {
            profile.thresholds[0].speed = new_spd;
        } else {
            let raw_min = if idx == 1 { 25 } else { profile.thresholds[idx - 1].t_up };
            let raw_max = if idx == 6 { 100 } else { profile.thresholds[idx + 1].t_up };
            let (min_allowed, max_allowed) = if raw_min <= raw_max {
                (raw_min, raw_max)
            } else {
                (raw_max, raw_min)
            };
            let new_t = x_to_temp(pointer.x).clamp(min_allowed, max_allowed);
            let hyst = profile.thresholds[idx].t_up.saturating_sub(profile.thresholds[idx].t_down);
            profile.thresholds[idx].t_up = new_t;
            profile.thresholds[idx].t_down = new_t.saturating_sub(hyst);
            profile.thresholds[idx].speed = new_spd;
        }
        changed = true;
        ui.ctx().request_repaint();
    } else if !primary_down {
        *dragging_idx = None;
    }

    if response.hovered() {
        ui.ctx().request_repaint();
    }

    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let mut hovered_idx = None;
    if let Some(hp) = hover_pos
        && outer_rect.contains(hp)
    {
        let mut best_dist = 18.0_f32;
        for (i, pt) in up_pts.iter().enumerate() {
            let d = pt.distance(hp);
            if d < best_dist {
                best_dist = d;
                hovered_idx = Some(i);
            }
        }
    }
    if dragging_idx.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hovered_idx.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    for (i, pt) in up_pts.iter().enumerate() {
        let is_active = *dragging_idx == Some(i) || hovered_idx == Some(i);
        let r = if *dragging_idx == Some(i) {
            7.8_f32
        } else if is_active {
            7.0_f32
        } else {
            5.8_f32
        };
        painter.circle_filled(*pt, r, p.bg_card);
        painter.circle_stroke(*pt, r, Stroke::new(2.2_f32, if is_active { p.cyan } else { p.crimson }));

        if is_active {
            let thr = profile.thresholds[i];
            let label = if i == 0 {
                format!("Base · {}%", thr.speed)
            } else {
                format!("{}°C · {}%", thr.t_up, thr.speed)
            };
            let badge_pos = Pos2::new((pt.x + 8.0).min(plot_rect.max.x - 65.0), (pt.y - 24.0).max(plot_rect.min.y + 4.0));
            let badge_rect = Rect::from_min_size(badge_pos, Vec2::new(72.0, 20.0));
            painter.rect_filled(badge_rect, CornerRadius::same(6), p.bg_card_elevated);
            painter.rect_stroke(badge_rect, CornerRadius::same(6), Stroke::new(1.0_f32, p.cyan), egui::StrokeKind::Inside);
            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::monospace(10.5),
                p.text_primary,
            );
        }
    }

    ui.add_space(10.0);

    // Tabella numerica compatta sincronizzata
    egui::Grid::new(ui.make_persistent_id("fan_curve_table"))
        .num_columns(8)
        .spacing([10.0, 5.0])
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Punto").size(11.5).color(p.text_secondary));
            for i in 0..7 {
                ui.label(egui::RichText::new(format!("P{i}")).monospace().size(11.5).strong());
            }
            ui.end_row();

            ui.label(egui::RichText::new("T↑ (°C)").size(11.5).color(p.text_secondary));
            for i in 0..7 {
                if i == 0 {
                    ui.label(egui::RichText::new("Base").size(11.0).color(p.text_secondary));
                } else {
                    let raw_min = if i == 1 { 25 } else { profile.thresholds[i - 1].t_up };
                    let raw_max = if i == 6 { 100 } else { profile.thresholds[i + 1].t_up };
                    let (min_t_i, max_t_i) = if raw_min <= raw_max {
                        (raw_min, raw_max)
                    } else {
                        (raw_max, raw_min)
                    };
                    let mut v = profile.thresholds[i].t_up.clamp(min_t_i, max_t_i);
                    if ui.add(egui::DragValue::new(&mut v).range(min_t_i..=max_t_i).suffix("°")).changed() {
                        let hyst = profile.thresholds[i].t_up.saturating_sub(profile.thresholds[i].t_down);
                        profile.thresholds[i].t_up = v;
                        profile.thresholds[i].t_down = v.saturating_sub(hyst);
                        changed = true;
                    }
                }
            }
            ui.end_row();

            ui.label(egui::RichText::new("T↓ (°C)").size(11.5).color(p.text_secondary));
            for i in 0..7 {
                if i == 0 {
                    ui.label(egui::RichText::new("—").size(11.0).color(p.text_secondary));
                } else {
                    let max_d = profile.thresholds[i].t_up;
                    let mut d = profile.thresholds[i].t_down;
                    if ui.add(egui::DragValue::new(&mut d).range(0..=max_d).suffix("°")).changed() {
                        profile.thresholds[i].t_down = d;
                        changed = true;
                    }
                }
            }
            ui.end_row();

            ui.label(egui::RichText::new("Speed %").size(11.5).color(p.text_secondary));
            for i in 0..7 {
                let mut s = profile.thresholds[i].speed;
                if ui.add(egui::DragValue::new(&mut s).range(0..=max_speed).suffix("%")).changed() {
                    profile.thresholds[i].speed = s;
                    changed = true;
                }
            }
            ui.end_row();
        });

    changed
}
