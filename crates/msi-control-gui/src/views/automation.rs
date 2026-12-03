use crate::theme::{badge, bento_card, Palette};
use crate::widgets::controls::{section_header, toggle_switch};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::modules::display::list_supported_refresh_rates;
use msi_ec_core::{AppConfig, PerfMode};
use std::sync::mpsc::Sender;

pub fn draw_automation(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    tx: &Sender<WorkerCommand>,
    go_gaming: &mut bool,
    p: &Palette,
) {
    let mut changed = false;

    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    "Smart Scenario (Auto AC / Batteria)",
                    "Adatta automaticamente scenario, curva ventole e refresh rate quando colleghi o scolleghi l'alimentatore.",
                    p,
                );
            });
            if let Some(reason) = &st.active_scenario_reason {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(ui, &format!("Attivo: {reason}"), p.cyan);
                });
            }
        });
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            if toggle_switch(ui, &mut cfg.smart_scenario.auto_power_switch, p.crimson, p).changed() {
                changed = true;
            }
            ui.label("Cambia automaticamente profilo, ventole e refresh rate tra AC e Batteria");
        });

        ui.add_space(10.0);
        let rates = list_supported_refresh_rates();
        let rates = if rates.is_empty() { vec![60, 144] } else { rates };

        egui::Grid::new("smart_ac_bat")
            .num_columns(4)
            .spacing([14.0, 8.0])
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Alimentazione AC:").strong());
                egui::ComboBox::from_id_salt("ac_perf")
                    .selected_text(cfg.smart_scenario.ac_perf_mode.to_string())
                    .show_ui(ui, |ui| {
                        for m in PerfMode::all() {
                            if ui
                                .selectable_value(&mut cfg.smart_scenario.ac_perf_mode, m, m.to_string())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                let ac_fan_name = cfg
                    .cpu_profiles
                    .get(cfg.smart_scenario.ac_profile_index)
                    .map(|pr| pr.name.clone())
                    .unwrap_or_else(|| "Bilanciato".into());
                egui::ComboBox::from_id_salt("ac_fan")
                    .selected_text(format!("Ventole: {ac_fan_name}"))
                    .show_ui(ui, |ui| {
                        for (i, pr) in cfg.cpu_profiles.iter().enumerate() {
                            if ui
                                .selectable_value(&mut cfg.smart_scenario.ac_profile_index, i, &pr.name)
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                let ac_hz_lbl = cfg
                    .smart_scenario
                    .ac_refresh_hz
                    .map(|h| format!("{h} Hz"))
                    .unwrap_or_else(|| "Invariato".into());
                egui::ComboBox::from_id_salt("ac_hz")
                    .selected_text(ac_hz_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut cfg.smart_scenario.ac_refresh_hz, None, "Invariato")
                            .changed()
                        {
                            changed = true;
                        }
                        for &hz in &rates {
                            if ui
                                .selectable_value(
                                    &mut cfg.smart_scenario.ac_refresh_hz,
                                    Some(hz),
                                    format!("{hz} Hz"),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label(egui::RichText::new("Su Batteria:").strong());
                egui::ComboBox::from_id_salt("bat_perf")
                    .selected_text(cfg.smart_scenario.battery_perf_mode.to_string())
                    .show_ui(ui, |ui| {
                        for m in PerfMode::all() {
                            if ui
                                .selectable_value(
                                    &mut cfg.smart_scenario.battery_perf_mode,
                                    m,
                                    m.to_string(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                let bat_fan_name = cfg
                    .cpu_profiles
                    .get(cfg.smart_scenario.battery_profile_index)
                    .map(|pr| pr.name.clone())
                    .unwrap_or_else(|| "Silenzioso".into());
                egui::ComboBox::from_id_salt("bat_fan")
                    .selected_text(format!("Ventole: {bat_fan_name}"))
                    .show_ui(ui, |ui| {
                        for (i, pr) in cfg.cpu_profiles.iter().enumerate() {
                            if ui
                                .selectable_value(
                                    &mut cfg.smart_scenario.battery_profile_index,
                                    i,
                                    &pr.name,
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                let bat_hz_lbl = cfg
                    .smart_scenario
                    .battery_refresh_hz
                    .map(|h| format!("{h} Hz"))
                    .unwrap_or_else(|| "Invariato".into());
                egui::ComboBox::from_id_salt("bat_hz")
                    .selected_text(bat_hz_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut cfg.smart_scenario.battery_refresh_hz,
                                None,
                                "Invariato",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        for &hz in &rates {
                            if ui
                                .selectable_value(
                                    &mut cfg.smart_scenario.battery_refresh_hz,
                                    Some(hz),
                                    format!("{hz} Hz"),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();
            });
    });

    ui.add_space(12.0);

    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    "Regole per Giochi & App",
                    "Le regole per singolo gioco (boost RAM, timer 0.5ms, priorità, ventole e Hz) sono centralizzate nella scheda Gaming.",
                    p,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Apri Scheda Gaming →").clicked() {
                    *go_gaming = true;
                }
            });
        });
    });

    if changed {
        let _ = cfg.save(&AppConfig::default_path());
        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
    }
}
