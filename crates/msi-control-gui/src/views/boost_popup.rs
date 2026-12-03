use crate::theme::Palette;
use eframe::egui::{self, Color32, CornerRadius, Margin, Pos2, Rect, Stroke, Vec2, ViewportBuilder, ViewportId};
use std::f32::consts::PI;
use std::time::{Duration, Instant};

pub struct BoostPopupState {
    pub started_at: Instant,
    pub duration_secs: f32,
    pub is_restore: bool,
    pub title: String,
    pub ram_freed_mb: u64,
    pub changes: Vec<String>,
}

pub fn format_ram_mb(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.2} GB", mb as f32 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

fn work_area_bottom_right(ctx: &egui::Context) -> Pos2 {
    let ppp = ctx.pixels_per_point().max(1.0);
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };
        let mut rect = RECT::default();
        if unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut rect as *mut RECT as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            return Pos2::new(rect.right as f32 / ppp, rect.bottom as f32 / ppp);
        }
    }
    let ms = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or(Vec2::new(1920.0, 1080.0));
    Pos2::new(ms.x, (ms.y - 44.0).max(200.0))
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        ((c.a() as f32) * alpha.clamp(0.0, 1.0)).round() as u8,
    )
}

/// Disegna il tachimetro animato stile Razer Cortex (arco 240°, tacche radiali, lancetta e readout).
pub fn draw_tachometer(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    progress: f32,
    is_restore: bool,
    alpha: f32,
    p: &Palette,
) {
    let prog = progress.clamp(0.0, 1.0);
    let start_deg = 150.0_f32;
    let sweep_deg = 240.0_f32;
    let deg_to_rad = |d: f32| d * PI / 180.0;

    // Sfondo quadrante spazzolato scuro + anello metallico
    painter.circle_filled(
        center,
        radius,
        with_alpha(Color32::from_rgb(13, 17, 26), alpha),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.5_f32, with_alpha(Color32::from_rgb(55, 68, 92), alpha)),
    );

    let accent = if is_restore { p.cyan } else { p.emerald };

    // 24 tacche radiali
    let total_ticks = 24usize;
    let arc_r = radius * 0.79;
    for i in 0..=total_ticks {
        let f = i as f32 / total_ticks as f32;
        let ang = deg_to_rad(start_deg + f * sweep_deg);
        let dir = Vec2::new(ang.cos(), ang.sin());
        let major = i % 4 == 0;
        let inner = radius * if major { 0.67 } else { 0.73 };
        let outer = radius * 0.86;
        let col = if f <= prog {
            if is_restore {
                lerp_color(p.amber, p.cyan, f)
            } else if f < 0.55 {
                lerp_color(p.cyan, p.emerald, f / 0.55)
            } else {
                lerp_color(p.emerald, p.crimson, (f - 0.55) / 0.45)
            }
        } else {
            Color32::from_rgb(48, 58, 78)
        };
        painter.line_segment(
            [center + dir * inner, center + dir * outer],
            Stroke::new(if major { 2.0_f32 } else { 1.1_f32 }, with_alpha(col, alpha)),
        );
    }

    // Arco luminoso di avanzamento
    let segs = 36usize;
    let active_segs = ((segs as f32) * prog).round() as usize;
    if active_segs >= 1 {
        for s in 0..active_segs {
            let f0 = s as f32 / segs as f32;
            let f1 = (s + 1) as f32 / segs as f32;
            let a0 = deg_to_rad(start_deg + f0 * sweep_deg);
            let a1 = deg_to_rad(start_deg + f1 * sweep_deg);
            let col = if is_restore {
                lerp_color(p.amber, p.cyan, f0)
            } else if f0 < 0.55 {
                lerp_color(p.cyan, p.emerald, f0 / 0.55)
            } else {
                lerp_color(p.emerald, p.crimson, (f0 - 0.55) / 0.45)
            };
            painter.line_segment(
                [
                    center + Vec2::new(a0.cos(), a0.sin()) * arc_r,
                    center + Vec2::new(a1.cos(), a1.sin()) * arc_r,
                ],
                Stroke::new((radius * 0.095).max(2.6), with_alpha(col, alpha)),
            );
        }
    }

    // Lancetta animata
    let needle_ang = deg_to_rad(start_deg + prog * sweep_deg);
    let needle_dir = Vec2::new(needle_ang.cos(), needle_ang.sin());
    let needle_col = if is_restore {
        p.cyan
    } else if prog > 0.72 {
        p.crimson
    } else {
        p.emerald
    };
    // Alone della lancetta
    painter.line_segment(
        [center - needle_dir * (radius * 0.14), center + needle_dir * (radius * 0.74)],
        Stroke::new((radius * 0.11).max(3.2), with_alpha(needle_col, alpha * 0.28)),
    );
    painter.line_segment(
        [center - needle_dir * (radius * 0.14), center + needle_dir * (radius * 0.74)],
        Stroke::new((radius * 0.05).max(1.8), with_alpha(Color32::WHITE, alpha)),
    );
    painter.circle_filled(center, radius * 0.13, with_alpha(needle_col, alpha));
    painter.circle_filled(
        center,
        radius * 0.06,
        with_alpha(Color32::from_rgb(15, 20, 30), alpha),
    );

    // Etichetta digitale in basso nel quadrante
    let label = if is_restore {
        "OK".to_string()
    } else {
        format!("{}%", (prog * 100.0).round() as u32)
    };
    painter.text(
        center + Vec2::new(0.0, radius * 0.48),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace((radius * 0.27).max(9.5)),
        with_alpha(accent, alpha),
    );
}

/// Widget compatto per l'Hero Card della vista Gaming.
pub fn draw_mini_tachometer_widget(
    ui: &mut egui::Ui,
    active: bool,
    progress: f32,
    size: f32,
    p: &Palette,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    draw_tachometer(
        &ui.painter_at(rect),
        rect.center(),
        size * 0.47,
        progress,
        !active && progress < 0.2,
        1.0,
        p,
    );
}

/// Mostra il popup flottante Always-on-Top in basso a destra (stile Razer Cortex).
/// Restituisce `true` mentre il popup è ancora attivo/animato.
pub fn show_boost_popup_viewport(
    ctx: &egui::Context,
    popup: &mut Option<BoostPopupState>,
    p: &Palette,
) -> bool {
    let Some(st) = popup.as_ref() else {
        return false;
    };

    let elapsed = st.started_at.elapsed().as_secs_f32();
    if elapsed >= st.duration_secs {
        *popup = None;
        return false;
    }

    let slide_t = (elapsed / 0.30).clamp(0.0, 1.0);
    let slide_ease = 1.0 - (1.0 - slide_t).powi(3);

    let fade_in = (elapsed / 0.22).clamp(0.0, 1.0);
    let remaining = st.duration_secs - elapsed;
    let fade_out = (remaining / 0.60).clamp(0.0, 1.0);
    let alpha = fade_in.min(fade_out);

    let needle_progress = if st.is_restore {
        let t = (elapsed / 1.15).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        0.92 - ease * 0.74
    } else {
        let t = (elapsed / 1.35).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let idle_jitter = if t >= 1.0 {
            ((elapsed * 4.2).sin() * 0.015).abs()
        } else {
            0.0
        };
        (ease * 0.94 + idle_jitter).clamp(0.0, 0.98)
    };

    let ram_anim_t = (elapsed / 1.25).clamp(0.0, 1.0);
    let ram_ease = 1.0 - (1.0 - ram_anim_t).powi(3);
    let shown_ram_mb = ((st.ram_freed_mb as f32) * ram_ease).round() as u64;

    let size = Vec2::new(372.0, 158.0);
    let br = work_area_bottom_right(ctx);
    let pos_x = (br.x - size.x - 16.0).max(8.0);
    let pos_y = (br.y - size.y - 16.0 + (1.0 - slide_ease) * 26.0).max(8.0);

    let id = ViewportId::from_hash_of("msi_gaming_boost_popup_vp");
    let builder = ViewportBuilder::default()
        .with_title("MSI Gaming Boost")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_active(false)
        .with_inner_size(size)
        .with_position([pos_x, pos_y]);

    let is_restore = st.is_restore;
    let title = st.title.clone();
    let changes = st.changes.clone();
    let timer_frac = (1.0 - elapsed / st.duration_secs).clamp(0.0, 1.0);
    let accent = if is_restore { p.cyan } else { p.emerald };

    ctx.show_viewport_immediate(id, builder, |ctx, _class| {
        let bg = with_alpha(Color32::from_rgb(13, 17, 26), alpha * 0.95);
        let border = with_alpha(accent, alpha * 0.72);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.4_f32, border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (gauge_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(94.0), egui::Sense::hover());
                    draw_tachometer(
                        &ui.painter_at(gauge_rect),
                        gauge_rect.center(),
                        45.0,
                        needle_progress,
                        is_restore,
                        alpha,
                        p,
                    );

                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let pill_col = with_alpha(accent, alpha * 0.22);
                            egui::Frame::new()
                                .fill(pill_col)
                                .stroke(Stroke::new(1.0_f32, with_alpha(accent, alpha * 0.65)))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(if is_restore {
                                            "SISTEMA RIPRISTINATO"
                                        } else {
                                            "GAMING BOOST"
                                        })
                                        .size(10.0)
                                        .strong()
                                        .color(with_alpha(accent, alpha)),
                                    );
                                });
                        });

                        ui.add_space(2.0);
                        let hud_text_primary = Color32::from_rgb(241, 245, 249);
                        let hud_text_secondary = Color32::from_rgb(164, 178, 200);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&title)
                                    .size(13.5)
                                    .strong()
                                    .color(with_alpha(hud_text_primary, alpha)),
                            )
                            .truncate(),
                        );

                        if !is_restore {
                            ui.label(
                                egui::RichText::new(format!(
                                    "+{} RAM liberata",
                                    format_ram_mb(shown_ram_mb)
                                ))
                                .monospace()
                                .size(14.5)
                                .strong()
                                .color(with_alpha(p.emerald, alpha)),
                            );
                        }

                        ui.add_space(2.0);
                        for line in changes.iter().take(3) {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("• {line}"))
                                        .size(10.8)
                                        .color(with_alpha(hud_text_secondary, alpha)),
                                )
                                .truncate(),
                            );
                        }
                    });
                });

                // Sottile barra di countdown in basso
                let (bar_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 3.0),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(bar_rect);
                painter.rect_filled(
                    bar_rect,
                    CornerRadius::same(2),
                    with_alpha(Color32::from_rgb(34, 42, 60), alpha),
                );
                let fill_rect = Rect::from_min_size(
                    bar_rect.min,
                    Vec2::new(bar_rect.width() * timer_frac, bar_rect.height()),
                );
                painter.rect_filled(fill_rect, CornerRadius::same(2), with_alpha(accent, alpha));
            });
    });

    ctx.request_repaint_after(Duration::from_millis(16));
    true
}
