use crate::theme::{badge, bento_card, Palette};
use crate::widgets::controls::{section_header, segmented_button, toggle_switch};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::modules::power_extras::CpuTurboMode;
use msi_ec_core::{AppConfig, PerfMode};
use std::sync::mpsc::Sender;

/// Pausa dopo l'ultima modifica non trascinata (tastiera/click) prima di scrivere la soglia sull'EC.
const CHARGE_COMMIT_DELAY_S: f64 = 0.8;

const READ_ONLY_HINT: &str = "Modalità Sola Lettura attiva: disattivala in Impostazioni per scrivere sull'EC.";

pub fn draw_performance(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    let ro = st.read_only;
    bento_card(p, None).show(ui, |ui| {
        section_header(
            ui,
            "User Scenario (Shift Mode)",
            "Controllo nativo registri EC Performance Mode (Gen2: 0xD2 + sync Super Battery 0xEB; Gen1: 0xF2).",
            p,
        );
        ui.add_space(10.0);

        ui.columns(4, |cols| {
            let cards = [
                (PerfMode::Performance, "Extreme Performance", "Massimo TDP CPU/GPU e ventole libere", p.crimson),
                (PerfMode::Balanced, "Balanced", "Bilanciamento ottimale prestazioni/rumore", p.cyan),
                (PerfMode::Silent, "Silent", "Limita velocità massima ventole per silenzio", p.emerald),
                (PerfMode::MaxBattery, "Super Battery", "Limita CPU ~10W per massima autonomia", p.amber),
            ];
            let active_mode = st.snapshot.perf_mode.unwrap_or(cfg.perf_mode);
            for (idx, (mode, title, desc, col)) in cards.into_iter().enumerate() {
                let active = active_mode == mode;
                egui::Frame::new()
                    .fill(if active { col.linear_multiply(0.18) } else { p.bg_sidebar })
                    .stroke(egui::Stroke::new(if active { 1.8_f32 } else { 1.0_f32 }, if active { col } else { p.border_subtle }))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12))
                    .show(&mut cols[idx], |ui| {
                        ui.set_min_height(106.0);
                        // `ui.columns` usa un layout giustificato: senza questo i testi che vanno a capo
                        // verrebbero stirati (lettere spaziate). Il pulsante sotto resta a tutta larghezza.
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(egui::RichText::new(title).strong().color(if active { col } else { p.text_primary }));
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(desc).size(11.5).color(p.text_secondary));
                        });
                        ui.add_space(8.0);
                        let resp = ui
                            .add_enabled_ui(!ro, |ui| {
                                segmented_button(ui, active, if active { "Attivo" } else { "Seleziona" }, col, p)
                                    .on_disabled_hover_text(READ_ONLY_HINT)
                            })
                            .inner;
                        if resp.clicked() {
                            cfg.perf_mode = mode;
                            let _ = tx.send(WorkerCommand::SetPerfMode(mode));
                        }
                    });
            }
        });
    });

    ui.add_space(12.0);

    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, "Battery Master & Salute Batteria", "", p);
            if let Some(bat) = &st.snapshot.battery {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(
                        ui,
                        &format!(
                            "{}% · {}",
                            bat.charge_pct,
                            if bat.ac_online { "Alimentatore AC" } else { "Su Batteria" }
                        ),
                        p.emerald,
                    );
                });
            }
        });
        ui.add_space(8.0);

        // `cfg.charge_limit_pct` cambia solo quando la soglia viene inviata all'EC. Il cursore lavora
        // su un valore temporaneo e applica al rilascio, così config salvato ed EC non divergono.
        let applied_lim = cfg.charge_limit_pct;
        let draft_id = egui::Id::new("charge_limit_draft");
        let idle_id = egui::Id::new("charge_limit_last_change");
        ui.add_enabled_ui(!ro, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Soglia massima di ricarica:");
                let mut lim: u8 = ui.data(|d| d.get_temp(draft_id)).unwrap_or(applied_lim);
                let resp = ui
                    .add(egui::Slider::new(&mut lim, 50..=100).suffix("%"))
                    .on_hover_text("Rilascia il cursore (o fermati con le frecce) per applicare la soglia.")
                    .on_disabled_hover_text(READ_ONLY_HINT);
                // Le modifiche da tastiera (frecce) o da click non trascinato si applicano dopo una
                // breve pausa o quando il cursore perde il focus: una sola scrittura EC, non una per tasto.
                let now = ui.input(|i| i.time);
                let has_draft = ui.data(|d| d.get_temp::<u8>(draft_id)).is_some();
                if resp.changed() {
                    ui.data_mut(|d| {
                        d.insert_temp(draft_id, lim);
                        d.insert_temp(idle_id, now);
                    });
                }
                let last_change: f64 = ui.data(|d| d.get_temp(idle_id)).unwrap_or(now);
                let idle = !resp.dragged() && now - last_change >= CHARGE_COMMIT_DELAY_S;
                let committed = (has_draft || resp.changed())
                    && (resp.drag_stopped() || resp.lost_focus() || idle);
                if committed {
                    ui.data_mut(|d| {
                        d.remove::<u8>(draft_id);
                        d.remove::<f64>(idle_id);
                    });
                    if lim != applied_lim {
                        cfg.charge_limit_pct = lim;
                        let _ = tx.send(WorkerCommand::SetChargeLimit(lim));
                    }
                } else if has_draft || resp.changed() {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (label, pct) in [
                    ("Massima Longevità (60%)", 60u8),
                    ("Bilanciato (80%)", 80u8),
                    ("Mobilità Completa (100%)", 100u8),
                ] {
                    if segmented_button(ui, applied_lim == pct, label, p.emerald, p)
                        .on_disabled_hover_text(READ_ONLY_HINT)
                        .clicked()
                    {
                        ui.data_mut(|d| d.remove::<u8>(draft_id));
                        cfg.charge_limit_pct = pct;
                        let _ = tx.send(WorkerCommand::SetChargeLimit(pct));
                    }
                }
            });
        });
        ui.add_space(6.0);
        if let Some(bat) = &st.snapshot.battery
            && (bat.designed_capacity_mwh.is_some()
                || bat.full_charged_capacity_mwh.is_some()
                || bat.wear_pct.is_some()
                || bat.cycle_count.is_some())
        {
            ui.horizontal_wrapped(|ui| {
                if let Some(d) = bat.designed_capacity_mwh {
                    badge(ui, &format!("Design: {:.1} Wh", d as f32 / 1000.0), p.text_secondary);
                }
                if let Some(f) = bat.full_charged_capacity_mwh {
                    badge(ui, &format!("Attuale: {:.1} Wh", f as f32 / 1000.0), p.cyan);
                }
                if let Some(w) = bat.wear_pct {
                    let health = (100.0 - w).clamp(0.0, 100.0);
                    badge(
                        ui,
                        &format!("Salute: {:.0}% (Usura {:.1}%)", health, w),
                        if w < 15.0 { p.emerald } else { p.amber },
                    );
                }
                if let Some(c) = bat.cycle_count {
                    badge(ui, &format!("Cicli: {c}"), p.violet);
                }
                if let Some(mw) = bat.charge_rate_mw
                    && mw != 0
                {
                    badge(ui, &format!("Potenza: {:+.1} W", mw as f32 / 1000.0), p.amber);
                }
            });
            ui.add_space(6.0);
        }
        ui.label(
            egui::RichText::new("Nota MSI: la ricarica si ferma alla soglia impostata e riprende automaticamente quando scende del 10% sotto la soglia.")
                .size(11.5)
                .color(p.text_secondary),
        );
    });

    if cfg.modules.power_extras {
        ui.add_space(12.0);
        bento_card(p, None).show(ui, |ui| {
            section_header(ui, "CPU Turbo Boost & Thermal Watchdog", "", p);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("CPU Turbo Boost (Windows PowrProf):");
                for mode in [
                    CpuTurboMode::Disabled,
                    CpuTurboMode::EfficientAggressive,
                    CpuTurboMode::Aggressive,
                ] {
                    let selected = cfg.power_extras.cpu_turbo_mode == Some(mode);
                    if segmented_button(ui, selected, mode.label_it(), p.cyan, p).clicked() {
                        cfg.power_extras.cpu_turbo_mode = Some(mode);
                        let _ = tx.send(WorkerCommand::SetCpuTurbo(mode));
                        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if toggle_switch(ui, &mut cfg.power_extras.thermal_watchdog_enabled, p.crimson, p).changed() {
                    let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                }
                ui.label("Thermal Watchdog");
                if ui.add(egui::Slider::new(&mut cfg.power_extras.watchdog_temp_c, 80..=100).text("Soglia °C")).changed() {
                    let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                }
                if toggle_switch(ui, &mut cfg.power_extras.watchdog_auto_cooler_boost, p.amber, p).changed() {
                    let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                }
                ui.label("Auto Cooler Boost sopra soglia");
            });
        });
    }
}
