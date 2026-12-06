use crate::theme::{badge, bento_card, bento_column, Palette};
use crate::widgets::controls::{confirm_dialog, section_header, segmented_button, toggle_switch};
use crate::widgets::icons::{icon_widget, Icon};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::config::ThemeMode;
use msi_ec_core::modules::power_extras::{is_autostart_enabled, set_autostart_task};
use msi_ec_core::{AppConfig, BackendKind};
use std::sync::mpsc::Sender;

pub struct SettingsViewState {
    pub xml_path: String,
    pub feedback: Option<String>,
    pub autostart_checked: bool,
    /// Backend selezionato in attesa di conferma.
    pub pending_backend: Option<BackendKind>,
}

impl Default for SettingsViewState {
    fn default() -> Self {
        let local_yamdcc = AppConfig::local_yamdcc_config_path();
        Self {
            xml_path: local_yamdcc.to_string_lossy().into_owned(),
            feedback: None,
            autostart_checked: is_autostart_enabled(),
            pending_backend: None,
        }
    }
}

pub fn draw_settings(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut SettingsViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    // 1. Griglia Bento 2 colonne: Moduli Opzionali MSI Center (Zero-Cost quando spenti)
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    "Moduli Opzionali (Debloated MSI Center)",
                    "Attiva solo le funzioni che desideri: i moduli spenti non consumano CPU né memoria.",
                    p,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                badge(ui, "Zero-Cost", p.emerald);
            });
        });
        ui.add_space(12.0);

        let mut changed = false;
        let items: Vec<(Icon, &str, &str, bool)> = vec![
            (Icon::Hud, "Overlay HUD Always-on-Top", "Mostra metriche click-through sopra giochi e app.", cfg.modules.hud_overlay),
            (Icon::Bolt, "Tracking FPS / Frametime", "Calcola FPS, ms e 1% Low con blacklist anti-cheat.", cfg.modules.fps_etw),
            (Icon::Sparkles, "Smart Scenario & Gaming Mode", "Switch automatico AC/Batteria e regole per gioco.", cfg.modules.smart_scenario),
            (Icon::Monitor, "Display & True Color", "Cambio rapido 144Hz/60Hz e profili colore gamma.", cfg.modules.display_control),
            (Icon::Flame, "Mystic Light USB HID RGB", "Controllo 4-Zone RGB tastiera (1462:1601) + termico.", cfg.modules.rgb_keyboard),
            (Icon::Battery, "Power Extras & Watchdog", "CPU Turbo Boost PowrProf e protezione termica.", cfg.modules.power_extras),
            (Icon::Hud, "Crosshair Gaming Overlay", "Mirino vettoriale personalizzabile al centro schermo.", cfg.modules.crosshair),
            (Icon::Chip, "EC Inspector 16×16 Live", "Ispezione esadecimale registri EC in tempo reale.", cfg.modules.ec_inspector),
        ];

        let mut flags = [
            cfg.modules.hud_overlay,
            cfg.modules.fps_etw,
            cfg.modules.smart_scenario,
            cfg.modules.display_control,
            cfg.modules.rgb_keyboard,
            cfg.modules.power_extras,
            cfg.modules.crosshair,
            cfg.modules.ec_inspector,
        ];

        for row in 0..4 {
            ui.columns(2, |cols| {
                for col_i in 0..2 {
                    let idx = row * 2 + col_i;
                    let (icon, title, desc, _) = items[idx];
                    egui::Frame::new()
                        .fill(p.bg_sidebar)
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if flags[idx] { p.crimson.linear_multiply(0.55) } else { p.border_subtle },
                        ))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(12))
                        .show(&mut cols[col_i], |ui| {
                            ui.horizontal(|ui| {
                                icon_widget(ui, icon, 18.0, if flags[idx] { p.crimson } else { p.text_secondary });
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(title).strong().size(13.0).color(p.text_primary));
                                    ui.label(egui::RichText::new(desc).size(11.0).color(p.text_secondary));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if toggle_switch(ui, &mut flags[idx], p.crimson, p).changed() {
                                        changed = true;
                                    }
                                });
                            });
                        });
                }
            });
            ui.add_space(6.0);
        }

        if changed {
            cfg.modules.hud_overlay = flags[0];
            cfg.modules.fps_etw = flags[1];
            cfg.modules.smart_scenario = flags[2];
            cfg.modules.display_control = flags[3];
            cfg.modules.rgb_keyboard = flags[4];
            cfg.modules.power_extras = flags[5];
            cfg.modules.crosshair = flags[6];
            cfg.modules.ec_inspector = flags[7];
            let _ = cfg.save(&AppConfig::default_path());
            let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
        }
    });

    ui.add_space(12.0);

    // 2. Backend Hardware EC & Sicurezza
    bento_card(p, None).show(ui, |ui| {
        section_header(
            ui,
            "Backend Hardware EC & Sicurezza",
            "PawnIO è il driver firmato consigliato su Windows 10/11 con Core Isolation attivo.",
            p,
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for kind in [
                BackendKind::Auto,
                BackendKind::PawnIo,
                BackendKind::WinRing0,
                BackendKind::Wmi2,
                BackendKind::Mock,
            ] {
                let resp = segmented_button(ui, cfg.backend == kind, &kind.to_string(), p.cyan, p);
                let resp = if cfg.backend == kind {
                    resp.on_hover_text("Clicca per riprovare ad aprire il driver (es. dopo aver installato PawnIO).")
                } else {
                    resp
                };
                if resp.clicked() {
                    if cfg.backend == kind {
                        // Stesso backend: nessun cambio, solo un nuovo tentativo di apertura del driver.
                        let _ = tx.send(WorkerCommand::SwitchBackend {
                            kind,
                            read_only: cfg.read_only_mode,
                        });
                    } else {
                        state.pending_backend = Some(kind);
                    }
                }
            }
        });
        if let Some(kind) = state.pending_backend {
            let body = if kind == BackendKind::Mock {
                "Passando alla Simulazione l'app smette di leggere e scrivere l'EC reale: ventole e scenari torneranno gestiti dal firmware.".to_string()
            } else if kind == BackendKind::Auto {
                "Auto prova nell'ordine PawnIO, WinRing0 e WMI2; se nessuno è disponibile usa la Simulazione.".to_string()
            } else {
                format!(
                    "Il driver di accesso all'EC verrà cambiato in {kind}. Se il driver non è installato o non è compatibile il cambio non avviene: resta attivo il backend attuale e l'errore compare in alto."
                )
            };
            match confirm_dialog(ui.ctx(), "switch_backend", "Cambiare backend EC?", &body, "Cambia backend", p) {
                Some(true) => {
                    // `cfg.backend` viene aggiornato solo quando il worker conferma il cambio
                    // (`backend_override`), così un driver mancante non finisce nel config.
                    let _ = tx.send(WorkerCommand::SwitchBackend {
                        kind,
                        read_only: cfg.read_only_mode,
                    });
                    state.pending_backend = None;
                }
                Some(false) => state.pending_backend = None,
                None => {}
            }
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if toggle_switch(ui, &mut cfg.read_only_mode, p.amber, p).changed() {
                let _ = tx.send(WorkerCommand::SetReadOnly(cfg.read_only_mode));
            }
            ui.label("Modalità Sola Lettura (blocca ogni scrittura EC)");
            ui.add_space(16.0);
            if toggle_switch(ui, &mut cfg.allow_risky_cooling, p.crimson, p).changed() {
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
            }
            ui.label("Consenti curve estreme (<50% sopra 90°C)");
            ui.add_space(16.0);
            if toggle_switch(ui, &mut cfg.smooth_temps, p.emerald, p).changed() {
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
            }
            ui.label("Stabilizza temperatura CPU (anti-spike PECI 13th/14th Gen)");
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if toggle_switch(ui, &mut cfg.ec_live_polling, p.cyan, p).changed() {
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
            }
            ui.label("Lettura live sensori EC (solo a finestra aperta — in Tray sempre 0 accessi EC)");
        });
        ui.label(
            egui::RichText::new("Disattivalo per modalità YAMDCC (zero letture EC anche a finestra aperta, scrittura solo al cambio profilo).")
                .size(11.0)
                .color(p.text_secondary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "Attivo ora: {} · Modello: {} · EC: {}",
                st.backend_name, st.spec.model_name, st.firmware.version
            ))
            .size(11.5)
            .color(p.text_secondary),
        );
    });

    ui.add_space(12.0);

    // 3. Interfaccia & Sistema
    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let half_w = (total_w - gap) * 0.5_f32;

    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(175.0);
            section_header(ui, "Aspetto & Interfaccia", "", p);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Tema:").color(p.text_secondary));
                if segmented_button(ui, cfg.theme == ThemeMode::Dark, "Obsidian Dark", p.crimson, p).clicked() {
                    cfg.theme = ThemeMode::Dark;
                    let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                }
                if segmented_button(ui, cfg.theme == ThemeMode::Light, "Light", p.crimson, p).clicked() {
                    cfg.theme = ThemeMode::Light;
                    let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Lingua:").color(p.text_secondary));
                badge(ui, "Italiano", p.cyan);
            });
            ui.add_space(10.0);
            if ui.button("Apri Cartella Config & Log").clicked() {
                let dir = AppConfig::data_dir();
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("explorer.exe")
                        .creation_flags(0x0800_0000)
                        .arg(&dir)
                        .spawn();
                }
            }
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(175.0);
            section_header(ui, "Avvio & System Tray", "", p);
            ui.add_space(8.0);
            let mut tray_changed = false;
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut cfg.minimize_to_tray, p.emerald, p).changed() {
                    tray_changed = true;
                }
                ui.label("Minimizza in Tray alla chiusura");
            });
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut cfg.start_minimized, p.emerald, p).changed() {
                    tray_changed = true;
                    if state.autostart_checked {
                        let _ = set_autostart_task(true, cfg.start_minimized);
                    }
                }
                ui.label("Avvia minimizzato nella Tray");
            });
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut cfg.disable_cooler_boost_on_exit, p.amber, p).changed() {
                    tray_changed = true;
                }
                ui.label("Disattiva Cooler Boost alla chiusura");
            });
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut cfg.reapply_on_wake, p.emerald, p).changed() {
                    tray_changed = true;
                }
                ui.label("Riapplica profilo dopo Standby");
            });
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut cfg.apply_on_startup, p.emerald, p).changed() {
                    tray_changed = true;
                }
                ui.label("Riapplica impostazioni salvate all'avvio");
            });
            ui.horizontal(|ui| {
                if toggle_switch(ui, &mut state.autostart_checked, p.crimson, p).changed() {
                    match set_autostart_task(state.autostart_checked, cfg.start_minimized) {
                        Ok(()) => state.feedback = Some("Task Scheduler aggiornato.".into()),
                        Err(e) => state.feedback = Some(format!("Errore Task Scheduler: {e}")),
                    }
                }
                ui.label("Avvio automatico elevato (zero UAC)");
            });
            if tray_changed {
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
            }
        });
    });

    ui.add_space(12.0);

    // 4. Import / Export YAMDCC XML & Salvataggio Config TOML
    bento_card(p, None).show(ui, |ui| {
        section_header(
            ui,
            "Compatibilità YAMDCC XML & Salvataggio",
            "Importa le curve dalla tua vecchia configurazione YAMDCC o salva le impostazioni locali.",
            p,
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut state.xml_path).desired_width(360.0));
            if ui.button("Importa XML").clicked() {
                match std::fs::read_to_string(&state.xml_path) {
                    Ok(xml) => match cfg.import_yamdcc_xml(&xml) {
                        Ok(()) => {
                            let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                            state.feedback = Some("Configurazione YAMDCC importata con successo!".into());
                        }
                        Err(e) => state.feedback = Some(format!("Errore XML: {e}")),
                    },
                    Err(e) => state.feedback = Some(format!("File non trovato: {e}")),
                }
            }
            if ui.button("Esporta XML v2").clicked() {
                match cfg.export_yamdcc_v2_xml(&st.spec.model_name) {
                    Ok(xml) => {
                        let out = AppConfig::data_dir().join("exported_yamdcc_v2.xml");
                        match std::fs::write(&out, xml) {
                            Ok(()) => state.feedback = Some(format!("Esportato in {}", out.display())),
                            Err(e) => state.feedback = Some(format!("Errore scrittura XML: {e}")),
                        }
                    }
                    Err(e) => state.feedback = Some(format!("Errore export: {e}")),
                }
            }
            if ui
                .add(
                    egui::Button::new(egui::RichText::new("Salva Configurazione").strong().color(egui::Color32::WHITE))
                        .fill(p.crimson),
                )
                .clicked()
            {
                let path = AppConfig::default_path();
                match cfg.save(&path) {
                    Ok(()) => state.feedback = Some(format!("Salvato in {}", path.display())),
                    Err(e) => state.feedback = Some(format!("Errore salvataggio: {e}")),
                }
            }
        });
        if let Some(fb) = &state.feedback {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(fb).color(p.cyan));
        }
    });
}
