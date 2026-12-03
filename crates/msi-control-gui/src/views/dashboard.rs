use crate::theme::{badge, bento_column, thermal_status_label, Palette};
use crate::widgets::animated_fan::{draw_animated_fan, FanAnimState};
use crate::widgets::controls::{metric_bar, segmented_button};
use crate::widgets::icons::{icon_widget, Icon};
use crate::widgets::sparkline::draw_history_chart;
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::safety::{is_process_elevated, relaunch_as_admin};
use msi_ec_core::{AppConfig, BackendKind, PerfMode};
use std::collections::VecDeque;
use std::sync::mpsc::Sender;

#[allow(clippy::too_many_arguments)]
pub fn draw_dashboard(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    cpu_fan_anim: &FanAnimState,
    gpu_fan_anim: &FanAnimState,
    cpu_hist: &VecDeque<f32>,
    gpu_hist: &VecDeque<f32>,
    rpm_cpu_hist: &VecDeque<f32>,
    rpm_gpu_hist: &VecDeque<f32>,
    tx: &Sender<WorkerCommand>,
    request_exit: &mut bool,
    p: &Palette,
) {
    let snap = &st.snapshot;

    if !st.conflicts.is_empty() {
        egui::Frame::new()
            .fill(p.amber.linear_multiply(0.16))
            .stroke(egui::Stroke::new(1.0_f32, p.amber))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    icon_widget(ui, Icon::Warning, 16.0, p.amber);
                    ui.label(egui::RichText::new("Conflitto rilevato:").strong().color(p.amber));
                    ui.label(format!("{} è in esecuzione.", st.conflicts.join(", ")));
                    if ui.button("Ferma YAMDCC ora").clicked() {
                        let _ = tx.send(WorkerCommand::StopYamdcc);
                    }
                    if ui.button("Ferma e Disabilita all'avvio").clicked() {
                        let _ = tx.send(WorkerCommand::DisableYamdcc);
                    }
                });
            });
        ui.add_space(10.0);
    }

    if st.backend_kind == BackendKind::Mock {
        egui::Frame::new()
            .fill(p.cyan.linear_multiply(0.14))
            .stroke(egui::Stroke::new(1.0_f32, p.cyan))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    icon_widget(ui, Icon::Chip, 16.0, p.cyan);
                    let elevated = is_process_elevated();
                    let msg = if elevated {
                        "Modalità Simulazione attiva: installa PawnIO (o seleziona WinRing0/PawnIO in Impostazioni) per accedere all'EC reale."
                    } else {
                        "Modalità Simulazione attiva (permessi standard): riavvia come Amministratore per accedere all'EC hardware."
                    };
                    ui.label(egui::RichText::new(msg).color(p.text_primary));
                    if !elevated && ui.button("Riavvia come Amministratore").clicked() && relaunch_as_admin().is_ok() {
                        *request_exit = true;
                    }
                });
            });
        ui.add_space(10.0);
    }

    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let half_w = (total_w - gap) * 0.5_f32;

    // Riga 1: Hero Bento Cards (CPU & GPU) con layout top_down garantito
    ui.horizontal_top(|ui| {
        let cpu_glow = if snap.cpu_temp_c >= 85 { Some(p.crimson) } else { None };
        bento_column(ui, half_w, p, cpu_glow, |ui| {
            ui.set_min_height(172.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Chip, 16.0, p.cyan);
                ui.label(egui::RichText::new("PROCESSORE (CPU)").size(12.0).strong().color(p.text_secondary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(
                        ui,
                        thermal_status_label(snap.cpu_temp_c),
                        p.thermal_color(snap.cpu_temp_c),
                    );
                });
            });
            ui.add_space(10.0);

            ui.horizontal_top(|ui| {
                let cpu_rpm = snap.fan_rpms.first().copied().unwrap_or(0);
                draw_animated_fan(
                    ui,
                    cpu_fan_anim,
                    "CPU Fan",
                    cpu_rpm,
                    snap.cpu_fan_speed_pct,
                    snap.cpu_temp_c,
                    snap.cooler_boost,
                    112.0,
                    p,
                );
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    let temp_resp = ui.label(
                        egui::RichText::new(format!("{}°C", snap.cpu_temp_c))
                            .monospace()
                            .size(30.0)
                            .strong()
                            .color(p.thermal_color(snap.cpu_temp_c)),
                    );
                    if snap.cpu_temp_raw_c > 0 {
                        temp_resp.on_hover_text(format!(
                            "Temperatura CPU stabilizzata: {}°C\nLettura istantanea PECI EC (0x68): {}°C",
                            snap.cpu_temp_c, snap.cpu_temp_raw_c
                        ));
                    }
                    ui.add_space(8.0);
                    metric_bar(
                        ui,
                        "Carico CPU",
                        &format!("{:.0}%", snap.cpu_usage_pct),
                        snap.cpu_usage_pct / 100.0,
                        p.cyan,
                        p,
                    );
                    ui.add_space(8.0);
                    let ram_frac = if snap.ram_total_gb > 0.0 {
                        snap.ram_used_gb / snap.ram_total_gb
                    } else {
                        0.0
                    };
                    metric_bar(
                        ui,
                        "Memoria RAM",
                        &format!("{:.1} / {:.0} GB", snap.ram_used_gb, snap.ram_total_gb),
                        ram_frac,
                        p.violet,
                        p,
                    );
                });
            });
        });

        ui.add_space(gap);

        let gpu_t = if snap.gpu_temp_c > 0 {
            snap.gpu_temp_c
        } else {
            snap.gpu_extra.as_ref().map(|g| g.temp_c as u8).unwrap_or(0)
        };
        let gpu_glow = if gpu_t >= 85 { Some(p.crimson) } else { None };
        bento_column(ui, half_w, p, gpu_glow, |ui| {
            ui.set_min_height(172.0);
            let gpu_title = snap
                .gpu_extra
                .as_ref()
                .map(|g| g.name.as_str())
                .unwrap_or("GRAFICA (GPU)");
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Monitor, 16.0, p.emerald);
                ui.label(egui::RichText::new(gpu_title).size(12.0).strong().color(p.text_secondary));
                if let Some(g) = &snap.gpu_extra {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        badge(ui, &format!("{:.0} W · {} MHz", g.power_watts, g.graphics_clock_mhz), p.emerald);
                    });
                }
            });
            ui.add_space(10.0);

            ui.horizontal_top(|ui| {
                let gpu_rpm = snap.fan_rpms.get(1).copied().unwrap_or(0);
                draw_animated_fan(
                    ui,
                    gpu_fan_anim,
                    if st.spec.has_dgpu_fan { "GPU Fan" } else { "Single Fan" },
                    gpu_rpm,
                    snap.gpu_fan_speed_pct,
                    gpu_t,
                    snap.cooler_boost,
                    112.0,
                    p,
                );
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(if gpu_t == 0 { "Sleep".into() } else { format!("{gpu_t}°C") })
                            .monospace()
                            .size(30.0)
                            .strong()
                            .color(if gpu_t == 0 { p.text_secondary } else { p.thermal_color(gpu_t) }),
                    );
                    ui.add_space(8.0);
                    if let Some(g) = &snap.gpu_extra {
                        metric_bar(
                            ui,
                            "Carico GPU",
                            &format!("{}%", g.utilization_pct),
                            g.utilization_pct as f32 / 100.0,
                            p.emerald,
                            p,
                        );
                        ui.add_space(8.0);
                        let vram_f = if g.vram_total_mb > 0 {
                            g.vram_used_mb as f32 / g.vram_total_mb as f32
                        } else {
                            0.0
                        };
                        metric_bar(
                            ui,
                            "VRAM",
                            &format!("{} / {} MB", g.vram_used_mb, g.vram_total_mb),
                            vram_f,
                            p.amber,
                            p,
                        );
                    } else {
                        ui.label(egui::RichText::new("dGPU in risparmio energetico").size(12.0).color(p.text_secondary));
                    }
                });
            });
        });
    });

    ui.add_space(12.0);

    // Riga 2: Scenario + Batteria & Salute
    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(96.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Bolt, 15.0, p.amber);
                ui.label(egui::RichText::new("SCENARIO PRESTAZIONI").size(12.0).strong().color(p.text_secondary));
            });
            ui.add_space(8.0);
            let active_mode = snap.perf_mode.unwrap_or(cfg.perf_mode);
            ui.add_enabled_ui(!st.read_only, |ui| ui.horizontal_wrapped(|ui| {
                for mode in PerfMode::all() {
                    let selected = active_mode == mode;
                    if segmented_button(ui, selected, &mode.to_string(), p.crimson, p)
                        .on_disabled_hover_text("Modalità Sola Lettura attiva: disattivala in Impostazioni per scrivere sull'EC.")
                        .clicked()
                    {
                        cfg.perf_mode = mode;
                        let _ = tx.send(WorkerCommand::SetPerfMode(mode));
                    }
                }
            }));
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(96.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Battery, 15.0, p.emerald);
                ui.label(egui::RichText::new("BATTERIA & SALUTE").size(12.0).strong().color(p.text_secondary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(ui, &format!("Limite {}%", cfg.charge_limit_pct), p.cyan);
                    if let Some(bat) = &snap.battery
                        && let Some(wear) = bat.wear_pct
                    {
                        badge(ui, &format!("Usura {:.1}%", wear), if wear < 15.0 { p.emerald } else { p.amber });
                    }
                });
            });
            ui.add_space(8.0);
            if let Some(bat) = &snap.battery {
                let mut state_txt = if bat.ac_online {
                    if bat.charging { "In carica (AC)".to_string() } else { "AC Collegato".to_string() }
                } else {
                    "Su Batteria".to_string()
                };
                if let Some(mw) = bat.charge_rate_mw
                    && mw != 0
                {
                    state_txt.push_str(&format!(" · {:+.1} W", mw as f32 / 1000.0));
                }
                metric_bar(
                    ui,
                    &state_txt,
                    &format!("{}%", bat.charge_pct),
                    bat.charge_pct as f32 / 100.0,
                    p.emerald,
                    p,
                );
            } else {
                ui.label(egui::RichText::new("Stato batteria non disponibile").size(12.0).color(p.text_secondary));
            }
        });
    });

    ui.add_space(12.0);

    // Riga 3: Grafici storici
    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            draw_history_chart(
                ui,
                "Storico Temperature",
                &[("CPU", cpu_hist, p.crimson), ("GPU", gpu_hist, p.cyan)],
                25.0,
                100.0,
                "°C",
                142.0,
                p,
            );
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            draw_history_chart(
                ui,
                "Storico RPM Ventole",
                &[("CPU Fan", rpm_cpu_hist, p.amber), ("GPU Fan", rpm_gpu_hist, p.emerald)],
                0.0,
                6500.0,
                " RPM",
                142.0,
                p,
            );
        });
    });
}
