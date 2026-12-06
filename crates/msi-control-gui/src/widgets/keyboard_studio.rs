use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};
use msi_ec_core::config::{RgbConfig, RgbEffect};
use msi_ec_core::modules::rgb_hid::{effect_cycle_secs, thermal_color_rgb};
use std::f32::consts::TAU;

struct KeyDef {
    label: &'static str,
    units: f32,
    zone: usize,
    highlight_wasd: bool,
}

const fn k(label: &'static str, units: f32, zone: usize) -> KeyDef {
    KeyDef {
        label,
        units,
        zone,
        highlight_wasd: false,
    }
}

const fn kw(label: &'static str, units: f32, zone: usize) -> KeyDef {
    KeyDef {
        label,
        units,
        zone,
        highlight_wasd: true,
    }
}

const ROW_0: &[KeyDef] = &[
    k("ESC", 1.0, 0), k("F1", 1.0, 0), k("F2", 1.0, 0), k("F3", 1.0, 0), k("F4", 1.0, 0),
    k("F5", 1.0, 1), k("F6", 1.0, 1), k("F7", 1.0, 1), k("F8", 1.0, 1),
    k("F9", 1.0, 2), k("F10", 1.0, 2), k("F11", 1.0, 2), k("F12", 1.0, 2),
    k("PRT", 1.0, 2), k("DEL", 1.0, 2),
    k("HOME", 1.0, 3), k("PGUP", 1.0, 3), k("PGDN", 1.0, 3), k("PWR", 1.0, 3),
];

const ROW_1: &[KeyDef] = &[
    k("~", 1.0, 0), k("1", 1.0, 0), k("2", 1.0, 0), k("3", 1.0, 0), k("4", 1.0, 0),
    k("5", 1.0, 1), k("6", 1.0, 1), k("7", 1.0, 1), k("8", 1.0, 1), k("9", 1.0, 1),
    k("0", 1.0, 2), k("-", 1.0, 2), k("=", 1.0, 2), k("BKSP", 2.0, 2),
    k("NUM", 1.0, 3), k("/", 1.0, 3), k("*", 1.0, 3), k("-", 1.0, 3),
];

const ROW_2: &[KeyDef] = &[
    k("TAB", 1.5, 0), k("Q", 1.0, 0), kw("W", 1.0, 0), k("E", 1.0, 0), k("R", 1.0, 0),
    k("T", 1.0, 1), k("Y", 1.0, 1), k("U", 1.0, 1), k("I", 1.0, 1), k("O", 1.0, 1),
    k("P", 1.0, 2), k("[", 1.0, 2), k("]", 1.0, 2), k("\\", 1.5, 2),
    k("7", 1.0, 3), k("8", 1.0, 3), k("9", 1.0, 3), k("+", 1.0, 3),
];

const ROW_3: &[KeyDef] = &[
    k("CAPS", 1.75, 0), kw("A", 1.0, 0), kw("S", 1.0, 0), kw("D", 1.0, 0), k("F", 1.0, 0),
    k("G", 1.0, 1), k("H", 1.0, 1), k("J", 1.0, 1), k("K", 1.0, 1), k("L", 1.0, 1),
    k(";", 1.0, 2), k("'", 1.0, 2), k("ENTER", 2.25, 2),
    k("4", 1.0, 3), k("5", 1.0, 3), k("6", 1.0, 3), k("+", 1.0, 3),
];

const ROW_4: &[KeyDef] = &[
    k("SHIFT", 2.25, 0), k("Z", 1.0, 0), k("X", 1.0, 0), k("C", 1.0, 0),
    k("V", 1.0, 1), k("B", 1.0, 1), k("N", 1.0, 1), k("M", 1.0, 1),
    k(",", 1.0, 2), k(".", 1.0, 2), k("/", 1.0, 2), k("SHIFT", 1.75, 2), k("↑", 1.0, 2),
    k("1", 1.0, 3), k("2", 1.0, 3), k("3", 1.0, 3), k("ENT", 1.0, 3),
];

const ROW_5: &[KeyDef] = &[
    k("CTRL", 1.25, 0), k("WIN", 1.0, 0), k("ALT", 1.25, 0),
    k("SPACE", 5.5, 1),
    k("ALT", 1.0, 2), k("FN", 1.0, 2), k("CTRL", 1.0, 2),
    k("←", 1.0, 2), k("↓", 1.0, 2), k("→", 1.0, 2),
    k("0", 2.0, 3), k(".", 1.0, 3), k("ENT", 1.0, 3),
];

const ALL_ROWS: &[&[KeyDef]] = &[ROW_0, ROW_1, ROW_2, ROW_3, ROW_4, ROW_5];

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

fn live_zone_colors(rgb: &RgbConfig, cpu_temp_c: u8, time_s: f64) -> [[u8; 3]; 4] {
    let scale = rgb.brightness.min(100) as f32 / 100.0;
    // Stessa durata di ciclo inviata all'MCU della tastiera, così anteprima e LED restano in sync.
    // `t` = numero di cicli trascorsi (la parte frazionaria è la posizione nel ciclo).
    let cycle_s = effect_cycle_secs(rgb.speed) as f64;
    let t = (time_s / cycle_s).rem_euclid(1.0) as f32;

    let raw = match rgb.effect {
        RgbEffect::Off => [[0, 0, 0]; 4],
        RgbEffect::Static => rgb.zones,
        RgbEffect::ThermalReactive => [thermal_color_rgb(cpu_temp_c); 4],
        RgbEffect::Breathing => {
            // Come i keyframe inviati alla tastiera: zona 1 → zona 2 (a metà ciclo) → zona 1.
            let phase = 0.5 - 0.5 * (t * TAU).cos();
            let c = lerp_rgb(rgb.zones[0], rgb.zones[1], phase);
            let pulse = 0.25 + 0.75 * phase;
            let scaled = [
                (c[0] as f32 * pulse) as u8,
                (c[1] as f32 * pulse) as u8,
                (c[2] as f32 * pulse) as u8,
            ];
            [scaled; 4]
        }
        RgbEffect::Wave => {
            let mut out = [[0u8; 3]; 4];
            for (z, slot) in out.iter_mut().enumerate() {
                let pos = (t + z as f32 * 0.25).rem_euclid(1.0) * 4.0;
                let idx0 = (pos.floor() as usize) % 4;
                let idx1 = (idx0 + 1) % 4;
                let frac = pos - pos.floor();
                *slot = lerp_rgb(rgb.zones[idx0], rgb.zones[idx1], frac);
            }
            out
        }
    };

    let mut res = [[0u8; 3]; 4];
    for i in 0..4 {
        res[i] = [
            (raw[i][0] as f32 * scale).round() as u8,
            (raw[i][1] as f32 * scale).round() as u8,
            (raw[i][2] as f32 * scale).round() as u8,
        ];
    }
    res
}

/// Disegna la tastiera MSI Pulse 17 4-Zone interattiva in stile studio Fnatic OP.
/// Restituisce `Some(zone_idx)` se l'utente clicca un tasto della zona corrispondente (`0..=3`).
pub fn draw_msi_keyboard(
    ui: &mut egui::Ui,
    rgb: &RgbConfig,
    selected_zone: Option<usize>,
    cpu_temp_c: u8,
    p: &Palette,
) -> Option<usize> {
    if matches!(rgb.effect, RgbEffect::Breathing | RgbEffect::Wave) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(24));
    }

    let time_s = ui.input(|i| i.time);
    let zone_cols = live_zone_colors(rgb, cpu_temp_c, time_s);

    let avail_w = ui.available_width().clamp(420.0, 760.0);
    let chassis_pad_x = 18.0_f32;
    let chassis_pad_top = 30.0_f32;
    let chassis_pad_bot = 16.0_f32;
    let gap = 3.2_f32;
    let total_units = 19.0_f32;
    let unit_w = ((avail_w - chassis_pad_x * 2.0 - gap * 18.0) / total_units).clamp(16.0, 34.0);
    let key_h = (unit_w * 0.94).clamp(16.0, 30.0);
    let chassis_w = unit_w * total_units + gap * 18.0 + chassis_pad_x * 2.0;
    let chassis_h = chassis_pad_top + chassis_pad_bot + 6.0 * key_h + 5.0 * gap;

    let (chassis_rect, resp) =
        ui.allocate_exact_size(Vec2::new(chassis_w, chassis_h), Sense::click());
    let painter = ui.painter_at(chassis_rect);

    // Chassis alluminio anodizzato scuro
    painter.rect_filled(chassis_rect, CornerRadius::same(14), Color32::from_rgb(13, 16, 22));
    painter.rect_stroke(
        chassis_rect,
        CornerRadius::same(14),
        Stroke::new(1.4_f32, Color32::from_rgb(44, 52, 68)),
        egui::StrokeKind::Inside,
    );

    // Stencil brand + 3 LED stato in alto
    painter.text(
        Pos2::new(chassis_rect.min.x + chassis_pad_x, chassis_rect.min.y + 14.0),
        egui::Align2::LEFT_CENTER,
        "MSI PULSE · MYSTIC LIGHT 4-ZONE",
        egui::FontId::proportional(10.0),
        Color32::from_rgb(122, 134, 156),
    );
    for (idx, lit) in [true, false, false].into_iter().enumerate() {
        let lx = chassis_rect.max.x - chassis_pad_x - (2 - idx) as f32 * 12.0;
        let ly = chassis_rect.min.y + 14.0;
        painter.circle_filled(
            Pos2::new(lx, ly),
            2.4,
            if lit { p.emerald } else { Color32::from_rgb(44, 52, 68) },
        );
    }

    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let click_pos = if resp.clicked() { resp.interact_pointer_pos() } else { None };
    let mut clicked_zone: Option<usize> = None;

    for (r_idx, row) in ALL_ROWS.iter().enumerate() {
        let y = chassis_rect.min.y + chassis_pad_top + r_idx as f32 * (key_h + gap);
        let mut x = chassis_rect.min.x + chassis_pad_x;
        let row_h = if r_idx == 0 { key_h * 0.86 } else { key_h };

        for kd in *row {
            let kw = kd.units * unit_w + (kd.units - 1.0).max(0.0) * gap;
            let k_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(kw, row_h));
            x += kw + gap;

            if let Some(cp) = click_pos
                && k_rect.contains(cp)
            {
                clicked_zone = Some(kd.zone);
            }

            let is_zone_sel = selected_zone == Some(kd.zone);
            let is_hovered = hover_pos.map(|hp| k_rect.contains(hp)).unwrap_or(false);
            let [r, g, b] = zone_cols[kd.zone];
            let lit = r > 6 || g > 6 || b > 6;

            // Underglow sotto il tasto
            if lit {
                let glow_alpha = if is_zone_sel { 78 } else { 42 };
                painter.rect_filled(
                    k_rect.expand(1.6),
                    CornerRadius::same(5),
                    Color32::from_rgba_unmultiplied(r, g, b, glow_alpha),
                );
            }

            let key_bg = if is_hovered {
                Color32::from_rgb(36, 42, 54)
            } else {
                Color32::from_rgb(22, 26, 34)
            };
            let rim = if is_zone_sel {
                Color32::from_rgba_unmultiplied(r.max(120), g.max(120), b.max(120), 235)
            } else if lit {
                Color32::from_rgba_unmultiplied(r, g, b, 175)
            } else {
                Color32::from_rgb(46, 54, 70)
            };

            painter.rect_filled(k_rect, CornerRadius::same(4), key_bg);
            painter.rect_stroke(
                k_rect,
                CornerRadius::same(4),
                Stroke::new(if kd.highlight_wasd || is_zone_sel { 1.3_f32 } else { 0.9_f32 }, rim),
                egui::StrokeKind::Inside,
            );

            let label_col = if lit {
                Color32::from_rgb(
                    (r as u16 + 75).min(255) as u8,
                    (g as u16 + 75).min(255) as u8,
                    (b as u16 + 75).min(255) as u8,
                )
            } else {
                Color32::from_rgb(108, 118, 138)
            };
            let font_sz = if kd.label.len() > 2 { 7.8 } else { 9.2 };
            painter.text(
                k_rect.center(),
                egui::Align2::CENTER_CENTER,
                kd.label,
                egui::FontId::proportional(font_sz),
                label_col,
            );
        }
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    clicked_zone
}
