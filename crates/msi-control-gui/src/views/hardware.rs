use crate::app::HotkeyStatus;
use crate::theme::{badge, bento_card, bento_column, Palette};
use crate::widgets::controls::{section_header, toggle_switch};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::AppConfig;
use std::sync::mpsc::Sender;

pub fn draw_hardware(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    hk_status: &HotkeyStatus,
    tx: &Sender<WorkerCommand>,
    rebind_hotkeys: &mut bool,
    p: &Palette,
) {
    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let half_w = (total_w - gap) * 0.5_f32;

    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(210.0);
            section_header(ui, "Controlli Hardware EC", "Funzioni fisiche dell'Embedded Controller MSI.", p);
            ui.add_space(10.0);
            if st.read_only {
                badge(ui, "Sola Lettura: controlli disattivati", p.amber);
                ui.add_space(6.0);
            }
            ui.add_enabled_ui(!st.read_only, |ui| {

            if st.spec.fn_win_swap.is_some() {
                ui.horizontal(|ui| {
                    let mut swapped = st.snapshot.fn_win_swapped.unwrap_or(cfg.fn_win_swap);
                    if toggle_switch(ui, &mut swapped, p.crimson, p).changed() {
                        cfg.fn_win_swap = swapped;
                        let _ = tx.send(WorkerCommand::SetFnWinSwap(swapped));
                    }
                    ui.label("Scambia tasti Windows ↔ Fn (Win/Fn Swap)");
                });
                ui.add_space(4.0);
            }

            if st.spec.webcam_reg.is_some() {
                ui.horizontal_wrapped(|ui| {
                    let mut enabled = st.snapshot.webcam_enabled.unwrap_or(true);
                    let mut locked = st.snapshot.webcam_locked.unwrap_or(false);
                    if toggle_switch(ui, &mut enabled, p.emerald, p).changed() {
                        let _ = tx.send(WorkerCommand::SetWebcam { enabled, locked });
                    }
                    ui.label("Webcam (0x2E)");
                    ui.add_space(12.0);
                    if toggle_switch(ui, &mut locked, p.amber, p).changed() {
                        let _ = tx.send(WorkerCommand::SetWebcam { enabled, locked });
                    }
                    ui.label("Blocco HW (0x2F)");
                });
                ui.add_space(4.0);
            }

            if st.spec.kbd_backlight_reg.is_some() {
                let mut lvl = st.snapshot.kbd_backlight_level.unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.label("Retroilluminazione Mono:");
                    if ui.add(egui::Slider::new(&mut lvl, 0..=3)).changed() {
                        let _ = tx.send(WorkerCommand::SetMonoKbdBacklight(lvl));
                    }
                });
            } else {
                ui.label(
                    egui::RichText::new("Tastiera 4-Zone RGB USB HID rilevata: abilita Mystic Light nelle Impostazioni per gestirla.")
                        .size(11.5)
                        .color(p.text_secondary),
                );
            }
            });
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(210.0);
            section_header(ui, "Scorciatoie Globali (Hotkeys)", "Formato es: Ctrl+Alt+B — clicca Applica per registrare.", p);
            ui.add_space(8.0);
            egui::Grid::new("hotkey_grid").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                let mut row = |label: &str, val: &mut String, ok: bool| {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(val).desired_width(120.0));
                    badge(ui, if ok { "OK" } else { "Errore" }, if ok { p.emerald } else { p.crimson });
                    ui.end_row();
                };
                row("Cooler Boost:", &mut cfg.hotkeys.toggle_cooler_boost, hk_status.cb_ok);
                row("Profilo Ventole:", &mut cfg.hotkeys.cycle_fan_profile, hk_status.prof_ok);
                row("Overlay HUD:", &mut cfg.hotkeys.toggle_hud, hk_status.hud_ok);
                row("Lock HUD:", &mut cfg.hotkeys.toggle_hud_lock, hk_status.lock_ok);
            });
            ui.add_space(8.0);
            if ui.button("Applica & Salva Hotkeys").clicked() {
                let _ = cfg.save(&AppConfig::default_path());
                *rebind_hotkeys = true;
            }
        });
    });

    ui.add_space(12.0);

    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(ui, "dGPU Wake Monitor (NVIDIA NVML)", "Processi che mantengono sveglia la GPU dedicata.", p);
            });
            if let Some(g) = &st.snapshot.gpu_extra {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(
                        ui,
                        if g.active_processes.is_empty() {
                            "Nessun processo su dGPU"
                        } else {
                            "dGPU Attiva"
                        },
                        if g.active_processes.is_empty() { p.emerald } else { p.amber },
                    );
                });
            }
        });
        ui.add_space(6.0);
        if let Some(g) = &st.snapshot.gpu_extra {
            if g.active_processes.is_empty() {
                ui.label(egui::RichText::new("La GPU dedicata non ha processi grafici attivi al momento.").color(p.text_secondary));
            } else {
                for proc_info in &g.active_processes {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&proc_info.name).strong().color(p.text_primary));
                        ui.label(
                            egui::RichText::new(format!("PID {}", proc_info.pid))
                                .monospace()
                                .size(11.0)
                                .color(p.text_secondary),
                        );
                        badge(ui, &format!("{} MB VRAM", proc_info.used_vram_mb), p.cyan);
                    });
                }
            }
        } else {
            ui.label(egui::RichText::new("NVML non disponibile o GPU NVIDIA in sleep profondo.").color(p.text_secondary));
        }
    });
}
