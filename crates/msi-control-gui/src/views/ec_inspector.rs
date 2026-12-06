use crate::theme::{badge, bento_card, Palette};
use crate::widgets::controls::confirm_dialog;
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::AppConfig;
use std::sync::mpsc::Sender;

pub struct EcInspectorState {
    pub expert_write: bool,
    pub selected_reg: u8,
    pub write_hex: String,
    pub last_export_msg: Option<String>,
    /// Scrittura (registro, valore) in attesa di conferma.
    pub pending_write: Option<(u8, u8)>,
    pub write_error: Option<String>,
}

impl Default for EcInspectorState {
    fn default() -> Self {
        Self {
            expert_write: false,
            selected_reg: 0x68,
            write_hex: "00".into(),
            last_export_msg: None,
            pending_write: None,
            write_error: None,
        }
    }
}

pub fn draw_ec_inspector(
    ui: &mut egui::Ui,
    st: &SharedRuntimeState,
    state: &mut EcInspectorState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("EC Inspector Live (16 × 16)").size(16.0).strong());
            if ui.button("Aggiorna Dump 256B").clicked() {
                let _ = tx.send(WorkerCommand::DumpEc256);
            }
            if ui.button("Esporta Dump JSON").clicked() {
                let path = AppConfig::data_dir().join("ec_dump.json");
                let hex_rows: Vec<String> = (0..16)
                    .map(|r| {
                        (0..16)
                            .map(|c| format!("{:02X}", st.ec_dump_256[r * 16 + c]))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect();
                if let Ok(json) = serde_json::to_string_pretty(&hex_rows) {
                    if std::fs::write(&path, json).is_ok() {
                        state.last_export_msg = Some(format!("Salvato in {}", path.display()));
                    }
                }
            }
            ui.add_enabled_ui(!st.read_only, |ui| {
                if ui
                    .checkbox(&mut state.expert_write, "Modalità Esperto (Abilita Scrittura Byte)")
                    .on_disabled_hover_text("Modalità Sola Lettura attiva: la scrittura sull'EC è bloccata.")
                    .changed()
                {
                    state.write_error = None;
                }
            });
        });
        if st.ec_dump_256.iter().all(|&b| b == 0) {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Dump on-demand (per sicurezza ACPI non viene eseguito all'avvio): premi 'Aggiorna Dump 256B' per leggere i registri.",
                )
                .size(11.5)
                .color(p.amber),
            );
        }
        if let Some(msg) = &state.last_export_msg {
            ui.label(egui::RichText::new(msg).size(11.5).color(p.emerald));
        }
        ui.add_space(8.0);

        egui::Grid::new("ec_hex_grid")
            .spacing([4.0, 3.0])
            .show(ui, |ui| {
                ui.label(egui::RichText::new("  ").monospace().size(11.5));
                for col in 0..16 {
                    ui.label(
                        egui::RichText::new(format!("{col:02X}"))
                            .monospace()
                            .size(11.5)
                            .color(p.text_secondary),
                    );
                }
                ui.end_row();

                for row in 0..16 {
                    ui.label(
                        egui::RichText::new(format!("{:02X}", row * 16))
                            .monospace()
                            .size(11.5)
                            .color(p.text_secondary),
                    );
                    for col in 0..16 {
                        let reg = (row * 16 + col) as u8;
                        let val = st.ec_dump_256[reg as usize];
                        let changed = st.ec_dump_changed_at[reg as usize]
                            .map(|t| t.elapsed().as_secs_f32() < 3.0)
                            .unwrap_or(false);
                        let is_sel = state.selected_reg == reg;

                        let txt = egui::RichText::new(format!("{val:02X}"))
                            .monospace()
                            .size(11.5)
                            .color(if is_sel {
                                p.crimson
                            } else if changed {
                                p.amber
                            } else if val == 0 {
                                p.text_secondary
                            } else {
                                p.text_primary
                            });

                        let resp = ui.selectable_label(is_sel, txt);
                        if resp.clicked() {
                            state.selected_reg = reg;
                            state.write_hex = format!("{val:02X}");
                            state.write_error = None;
                        }
                        if let Some(desc) = known_msi_reg_desc(reg) {
                            resp.on_hover_text(format!("0x{reg:02X}: {desc}"));
                        }
                    }
                    ui.end_row();
                }
            });

        ui.add_space(10.0);
        let sel_val = st.ec_dump_256[state.selected_reg as usize];
        ui.horizontal_wrapped(|ui| {
            badge(ui, &format!("0x{:02X}", state.selected_reg), p.crimson);
            badge(ui, &format!("Hex: 0x{sel_val:02X}"), p.cyan);
            badge(ui, &format!("Dec: {sel_val}"), p.emerald);
            badge(ui, &format!("Bin: {sel_val:08b}"), p.amber);
            if let Some(desc) = known_msi_reg_desc(state.selected_reg) {
                ui.label(egui::RichText::new(desc).size(12.0).strong().color(p.text_primary));
            } else {
                ui.label(egui::RichText::new("Registro non mappato / specifico modello").size(11.5).color(p.text_secondary));
            }
        });

        if state.expert_write && !st.read_only {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(format!("Registro selezionato: 0x{:02X}", state.selected_reg));
                ui.label("Valore Hex:");
                if ui.add(egui::TextEdit::singleline(&mut state.write_hex).desired_width(48.0)).changed() {
                    state.write_error = None;
                }
                if ui.button("Scrivi Byte").clicked() {
                    let raw = state.write_hex.trim();
                    let raw = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")).unwrap_or(raw);
                    match u8::from_str_radix(raw, 16) {
                        Ok(v) => {
                            state.write_error = None;
                            state.pending_write = Some((state.selected_reg, v));
                        }
                        Err(_) => {
                            state.write_error =
                                Some(format!("Valore non valido: \"{}\" (usa 00–FF)", state.write_hex.trim()));
                        }
                    }
                }
            });
            if let Some(err) = &state.write_error {
                ui.label(egui::RichText::new(err).size(11.5).color(p.amber));
            }
        }

        if let Some((reg, val)) = state.pending_write {
            // Dump tutto a zero = mai letto (stesso criterio del banner sopra la griglia).
            let dump_read = st.ec_dump_256.iter().any(|&b| b != 0);
            let cur = if dump_read {
                format!("0x{:02X}", st.ec_dump_256[reg as usize])
            } else {
                "non letto (premi 'Aggiorna Dump 256B')".to_string()
            };
            let desc = known_msi_reg_desc(reg).unwrap_or("registro non mappato / specifico del modello");
            match confirm_dialog(
                ui.ctx(),
                "ec_raw_write",
                "Scrivere direttamente sull'EC?",
                &format!(
                    "Registro 0x{reg:02X} ({desc})\nValore attuale: {cur}
Nuovo valore: 0x{val:02X}\n\nUn valore errato può bloccare ventole, ricarica o tastiera fino al riavvio. Procedi solo se sai cosa stai facendo."
                ),
                "Scrivi sull'EC",
                p,
            ) {
                Some(true) => {
                    if !st.read_only {
                        let _ = tx.send(WorkerCommand::WriteRawEcByte { reg, val });
                        let _ = tx.send(WorkerCommand::DumpEc256);
                    }
                    state.pending_write = None;
                }
                Some(false) => state.pending_write = None,
                None => {}
            }
        }
    });
}

fn known_msi_reg_desc(reg: u8) -> Option<&'static str> {
    match reg {
        0x2E => Some("Webcam Enable (0x0B on / 0x09 off)"),
        0x2F => Some("Webcam Hardware Lock (0x0B unlocked / 0x09 locked)"),
        0x68 => Some("CPU Temp (°C)"),
        0x6A..=0x6F => Some("CPU Fan Curve Up Thresholds"),
        0x71 => Some("CPU Fan Target Speed (%)"),
        0x72..=0x78 => Some("CPU Fan Curve Speeds (%)"),
        0x7A..=0x7F => Some("CPU Fan Down Hysteresis Offsets"),
        0x80 => Some("GPU Temp (°C)"),
        0x82..=0x87 => Some("GPU Fan Curve Up Thresholds"),
        0x89 => Some("GPU Fan Target Speed (%)"),
        0x8A..=0x90 => Some("GPU Fan Curve Speeds (%)"),
        0x92..=0x97 => Some("GPU Fan Down Hysteresis Offsets"),
        0x98 => Some("Cooler Boost / Full Blast (bit 7)"),
        0xA0..=0xAB => Some("EC Firmware Version String"),
        0xAC..=0xBB => Some("EC Firmware Build Date"),
        0xC8..=0xC9 => Some("CPU Fan RPM (16-bit Big-Endian)"),
        0xCA..=0xCB => Some("GPU Fan RPM (16-bit Big-Endian)"),
        0xD2 => Some("Gen2 Performance / Shift Mode"),
        0xD3 => Some("Gen2 Mono Keyboard Backlight (bit 7 = supported)"),
        0xD4 => Some("Gen2 Fan Mode (0x0D/0x1D/0x4D/0x8D)"),
        0xD7 => Some("Gen2 Charge Limit (0x80 + %)"),
        0xE8 => Some("Gen2 Win/Fn Swap (bit 4)"),
        0xEB => Some("Gen2 Super Battery Sync"),
        0xEF => Some("Gen1 Charge Limit"),
        0xF2 => Some("Gen1 Performance / Shift Mode"),
        0xF3 => Some("Gen1 Mono Keyboard Backlight"),
        0xF4 => Some("Gen1 Fan Mode"),
        _ => None,
    }
}
