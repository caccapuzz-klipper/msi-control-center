use crate::theme::Palette;
use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use std::f32::consts::TAU;

/// Stato animazione di una singola ventola vettoriale (angolo + velocità angolare smorzata).
#[derive(Default)]
pub struct FanAnimState {
    pub angle_rad: f32,
    pub smoothed_rpm: f32,
}

impl FanAnimState {
    /// Avanza l'angolo di rotazione in base agli RPM reali letti dall'EC.
    /// Restituisce `true` se la ventola è in movimento e serve un repaint fluido.
    pub fn step(&mut self, target_rpm: i32, cooler_boost: bool, dt: f32) -> bool {
        let target = if cooler_boost {
            target_rpm.max(5400) as f32
        } else {
            target_rpm.max(0) as f32
        };
        let alpha = (dt * 4.8_f32).clamp(0.0_f32, 1.0_f32);
        self.smoothed_rpm += (target - self.smoothed_rpm) * alpha;

        if self.smoothed_rpm < 5.0_f32 {
            self.smoothed_rpm = 0.0_f32;
            return false;
        }

        let visual_rps = (self.smoothed_rpm / 1150.0_f32).clamp(0.45_f32, 5.5_f32);
        self.angle_rad = (self.angle_rad + visual_rps * TAU * dt) % TAU;
        true
    }
}

/// Disegna la girante vettoriale animata a 9 pale curve + shroud metallico + effetto Cooler Boost.
pub fn draw_animated_fan(
    ui: &mut egui::Ui,
    state: &FanAnimState,
    label: &str,
    rpm: i32,
    speed_pct: u8,
    temp_c: u8,
    cooler_boost: bool,
    size: f32,
    p: &Palette,
) {
    ui.allocate_ui(Vec2::new(size + 32.0, size + 48.0), |ui| {
        ui.vertical_centered(|ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            let center = rect.center();
            let radius = size * 0.45;
            let time_s = ui.input(|i| i.time) as f32;

        let accent = if cooler_boost {
            p.crimson
        } else {
            p.thermal_color(temp_c)
        };

        // Shroud esterno scuro + bordo sottile
        painter.circle_filled(center, radius + 3.0_f32, p.bg_sidebar);
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(4.5_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 34)),
        );

        // Arco luminoso proporzionale alla % target
        let frac = (speed_pct.min(150) as f32) / 150.0_f32;
        if frac > 0.01_f32 {
            let segments = 42;
            let start_a = -TAU * 0.25_f32;
            let sweep = TAU * frac;
            let pts: Vec<Pos2> = (0..=segments)
                .map(|i| {
                    let a = start_a + sweep * (i as f32 / segments as f32);
                    Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(pts, Stroke::new(4.5_f32, accent)));
        }

        // Alone pulsante in Cooler Boost
        if cooler_boost {
            let pulse = 0.5_f32 + 0.5_f32 * (time_s * 5.2_f32).sin();
            let glow_alpha = (38.0_f32 + pulse * 64.0_f32) as u8;
            painter.circle_stroke(
                center,
                radius + 4.8_f32,
                Stroke::new(
                    2.4_f32,
                    Color32::from_rgba_unmultiplied(p.crimson.r(), p.crimson.g(), p.crimson.b(), glow_alpha),
                ),
            );
        }

        let inner_r = radius * 0.84_f32;
        let disc_bg = if p.is_dark {
            Color32::from_rgb(11, 14, 21)
        } else {
            Color32::from_rgb(226, 232, 240)
        };
        let disc_ring = if p.is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 32)
        };
        painter.circle_filled(center, inner_r, disc_bg);
        painter.circle_stroke(center, inner_r, Stroke::new(1.0_f32, disc_ring));

        // 9 pale aerodinamiche curve
        let blades = 9usize;
        let hub_r = inner_r * 0.27_f32;
        let blade_color = if state.smoothed_rpm < 5.0_f32 {
            if p.is_dark {
                Color32::from_rgb(90, 102, 122)
            } else {
                Color32::from_rgb(148, 163, 184)
            }
        } else if cooler_boost {
            Color32::from_rgb(248, 113, 113)
        } else if p.is_dark {
            Color32::from_rgb(212, 222, 236)
        } else {
            Color32::from_rgb(51, 65, 85)
        };
        let blade_stroke = if p.is_dark {
            Color32::from_rgba_unmultiplied(15, 23, 42, 140)
        } else {
            Color32::from_rgba_unmultiplied(248, 250, 252, 120)
        };

        for b in 0..blades {
            let base_a = state.angle_rad + (b as f32) * (TAU / blades as f32);
            let mid_a = base_a + 0.16_f32;
            let tip_a = base_a + 0.42_f32;
            let edge_a = base_a + 0.60_f32;

            let p0 = Pos2::new(center.x + hub_r * base_a.cos(), center.y + hub_r * base_a.sin());
            let p1 = Pos2::new(center.x + (inner_r * 0.62_f32) * mid_a.cos(), center.y + (inner_r * 0.62_f32) * mid_a.sin());
            let p2 = Pos2::new(center.x + (inner_r * 0.94_f32) * tip_a.cos(), center.y + (inner_r * 0.94_f32) * tip_a.sin());
            let p3 = Pos2::new(center.x + (inner_r * 0.85_f32) * edge_a.cos(), center.y + (inner_r * 0.85_f32) * edge_a.sin());
            let p4 = Pos2::new(center.x + (hub_r * 1.05_f32) * (base_a + 0.35_f32).cos(), center.y + (hub_r * 1.05_f32) * (base_a + 0.35_f32).sin());

            painter.add(egui::Shape::convex_polygon(
                vec![p0, p1, p2, p3, p4],
                blade_color,
                Stroke::new(0.8_f32, blade_stroke),
            ));
        }

        // Scie aerodinamiche ad alta velocità
        if state.smoothed_rpm > 3100.0_f32 || cooler_boost {
            for k in 0..3 {
                let a0 = -state.angle_rad * 1.35_f32 + (k as f32) * (TAU / 3.0_f32);
                let pts: Vec<Pos2> = (0..=8)
                    .map(|s| {
                        let a = a0 + (s as f32) * 0.08_f32;
                        let rr = inner_r * 0.91_f32;
                        Pos2::new(center.x + rr * a.cos(), center.y + rr * a.sin())
                    })
                    .collect();
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(1.7_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 145)),
                ));
            }
        }

        // Mozzo centrale metallizzato
        painter.circle_filled(center, hub_r, p.bg_card_elevated);
        painter.circle_stroke(center, hub_r, Stroke::new(1.5_f32, accent));
        painter.circle_filled(center, hub_r * 0.36_f32, accent);

        ui.add_space(4.0);
        ui.label(egui::RichText::new(label).strong().size(12.5).color(p.text_primary));
        let rpm_txt = if rpm <= 0 {
            "0 RPM · Silent".to_string()
        } else {
            format!("{rpm} RPM · {speed_pct}%")
        };
        ui.label(egui::RichText::new(rpm_txt).monospace().size(11.5).strong().color(accent));
        resp.on_hover_text(format!(
            "{label}: {rpm} RPM ({speed_pct}%){}",
            if cooler_boost { " · Cooler Boost attivo" } else { "" }
        ));
        });
    });
}
