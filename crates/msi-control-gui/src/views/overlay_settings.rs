use crate::theme::{badge, bento_card, Palette};
use crate::widgets::controls::{section_header, segmented_button, toggle_switch};
use crate::widgets::icons::{icon_widget, Icon};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::config::HudLayout;
use msi_ec_core::AppConfig;
use std::sync::mpsc::Sender;

pub fn draw_overlay_settings(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    "Overlay HUD Always-on-Top & Tracking FPS",
                    "Sovrimpressione trasparente click-through con metriche personalizzabili e blacklist anti-cheat.",
                    p,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                badge(
                    ui,
                    if cfg.hud.visible { "HUD VISIBILE" } else { "HUD NASCOSTO" },
                    if cfg.hud.visible { p.emerald } else { p.text_secondary },
                );
            });
        });
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            let mut sync = false;
            if toggle_switch(ui, &mut cfg.hud.visible, p.emerald, p).changed() {
                sync = true;
            }
            ui.label("Mostra Overlay HUD");
            ui.add_space(12.0);
            if toggle_switch(ui, &mut cfg.hud.click_through, p.cyan, p).changed() {
                sync = true;
            }
            ui.label("Click-Through (blocca posizione)");
            ui.add_space(12.0);
            if toggle_switch(ui, &mut cfg.modules.fps_etw, p.crimson, p).changed() {
                sync = true;
            }
            ui.label("Tracking FPS / Frametime");
            if sync {
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
            }
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Layout:");
            if segmented_button(ui, cfg.hud.layout == HudLayout::CompactBar, "Barra Compatta", p.cyan, p).clicked() {
                cfg.hud.layout = HudLayout::CompactBar;
            }
            if segmented_button(ui, cfg.hud.layout == HudLayout::VerticalPanel, "Pannello Verticale", p.cyan, p).clicked() {
                cfg.hud.layout = HudLayout::VerticalPanel;
            }
            ui.add(
                egui::Slider::new(&mut cfg.hud.opacity, 0.10_f32..=1.0_f32)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                    .text("Opacità"),
            );
            if ui.button("Reimposta Posizione HUD").clicked() {
                cfg.hud.pos_x = 24.0;
                cfg.hud.pos_y = 24.0;
            }
        });
        ui.label(
            egui::RichText::new("Suggerimento: disattiva 'Click-Through' per trascinare liberamente l'HUD con il mouse.")
                .size(11.0)
                .color(p.text_secondary),
        );

        ui.add_space(10.0);
        ui.label(egui::RichText::new("Metriche visualizzate sull'HUD:").strong());
        ui.add_space(4.0);
        ui.columns(3, |cols| {
            cols[0].label(egui::RichText::new("FPS & Prestazioni").size(11.0).strong().color(p.emerald));
            cols[0].checkbox(&mut cfg.hud.show_fps, "FPS (DXGI ETW)");
            cols[0].checkbox(&mut cfg.hud.show_frametime, "Frametime (ms)");
            cols[0].checkbox(&mut cfg.hud.show_1pct_low, "1% Low FPS");

            cols[1].label(egui::RichText::new("CPU & GPU").size(11.0).strong().color(p.cyan));
            cols[1].checkbox(&mut cfg.hud.show_cpu_temp, "CPU °C");
            cols[1].checkbox(&mut cfg.hud.show_cpu_load, "CPU %");
            cols[1].checkbox(&mut cfg.hud.show_gpu_temp, "GPU °C");
            cols[1].checkbox(&mut cfg.hud.show_gpu_load_watt, "GPU % / Watt");

            cols[2].label(egui::RichText::new("Sistema").size(11.0).strong().color(p.amber));
            cols[2].checkbox(&mut cfg.hud.show_fan_rpms, "Ventole RPM");
            cols[2].checkbox(&mut cfg.hud.show_ram, "RAM GB");
            cols[2].checkbox(&mut cfg.hud.show_battery, "Batteria %");
        });
    });

    ui.add_space(12.0);

    bento_card(p, None).show(ui, |ui| {
        section_header(ui, "Registratore Sessione Benchmark (CSV)", "", p);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if let Some(path) = &st.csv_logging_path {
                icon_widget(ui, Icon::Stop, 16.0, p.crimson);
                if ui.button("Ferma Registrazione CSV").clicked() {
                    let _ = tx.send(WorkerCommand::StopCsvLog);
                }
                ui.label(format!("Registrando {} campioni in {}", st.csv_samples, path.display()));
            } else {
                icon_widget(ui, Icon::Record, 16.0, p.crimson);
                if ui.button("Avvia Registrazione CSV").clicked() {
                    let dir = AppConfig::data_dir().join("benchmarks");
                    let _ = tx.send(WorkerCommand::StartCsvLog(dir));
                }
            }
        });
    });

    if cfg.modules.crosshair {
        ui.add_space(12.0);
        bento_card(p, None).show(ui, |ui| {
            section_header(ui, "Crosshair Gaming Overlay", "", p);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                toggle_switch(ui, &mut cfg.crosshair.enabled, p.crimson, p);
                ui.label("Mostra Crosshair");
                ui.checkbox(&mut cfg.crosshair.show_center_dot, "Punto centrale");
                let mut col = egui::Color32::from_rgba_unmultiplied(
                    cfg.crosshair.color_rgba[0],
                    cfg.crosshair.color_rgba[1],
                    cfg.crosshair.color_rgba[2],
                    cfg.crosshair.color_rgba[3],
                );
                ui.label("Colore:");
                if ui.color_edit_button_srgba(&mut col).changed() {
                    cfg.crosshair.color_rgba = [col.r(), col.g(), col.b(), col.a()];
                }
                ui.add(egui::Slider::new(&mut cfg.crosshair.size, 4.0_f32..=24.0_f32).text("Lunghezza"));
                ui.add(egui::Slider::new(&mut cfg.crosshair.gap, 0.0_f32..=16.0_f32).text("Gap"));
                ui.add(egui::Slider::new(&mut cfg.crosshair.thickness, 1.0_f32..=4.0_f32).text("Spessore"));
            });
        });
    }
}
