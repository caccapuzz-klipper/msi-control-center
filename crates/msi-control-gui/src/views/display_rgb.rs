use crate::theme::{badge, bento_card, bento_column, Palette};
use crate::widgets::color_wheel::{draw_fnatic_color_picker, hsv_to_rgb};
use crate::widgets::controls::{confirm_dialog, section_header, segmented_button, toggle_switch};
use crate::widgets::keyboard_studio::draw_msi_keyboard;
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use msi_ec_core::config::{RgbEffect, RgbProfile, TrueColorPreset};
use msi_ec_core::modules::display::{current_refresh_rate, list_supported_refresh_rates};
use msi_ec_core::modules::rgb_hid::{detect_rgb_keyboards, RgbDeviceInfo};
use msi_ec_core::AppConfig;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayRgbTab {
    #[default]
    KeyboardStudio,
    DisplayColor,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioStageTab {
    #[default]
    Lighting,
    Presets,
}

pub struct DisplayRgbViewState {
    pub initialized: bool,
    pub main_tab: DisplayRgbTab,
    pub stage_tab: StudioStageTab,
    pub selected_zone: Option<usize>, // None = Tutte le Zone, Some(0..3) = Zona specifica
    pub live_preview: bool,
    pub last_preview_sent: Instant,
    pub rand_seed: u32,
    pub current_hz: u32,
    pub supported_hz: Vec<u32>,
    pub rgb_devices: Vec<RgbDeviceInfo>,
    /// Profilo RGB in attesa di conferma eliminazione.
    pub pending_delete_profile: Option<usize>,
}

impl Default for DisplayRgbViewState {
    fn default() -> Self {
        Self {
            initialized: false,
            main_tab: DisplayRgbTab::KeyboardStudio,
            stage_tab: StudioStageTab::Lighting,
            selected_zone: Some(0),
            live_preview: true,
            last_preview_sent: Instant::now() - Duration::from_secs(5),
            rand_seed: 0x1337_BEEF,
            current_hz: 0,
            supported_hz: Vec::new(),
            rgb_devices: Vec::new(),
            pending_delete_profile: None,
        }
    }
}

impl DisplayRgbViewState {
    pub fn refresh(&mut self) {
        self.current_hz = current_refresh_rate().unwrap_or(0);
        self.supported_hz = list_supported_refresh_rates();
        self.rgb_devices = detect_rgb_keyboards();
        self.initialized = true;
    }

    fn next_rand(&mut self) -> u32 {
        let mut x = self.rand_seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rand_seed = x;
        x
    }
}

pub fn draw_display_rgb(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut DisplayRgbViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    if !state.initialized {
        state.refresh();
    }

    if !cfg.modules.rgb_keyboard && cfg.modules.display_control {
        state.main_tab = DisplayRgbTab::DisplayColor;
    } else if cfg.modules.rgb_keyboard && !cfg.modules.display_control {
        state.main_tab = DisplayRgbTab::KeyboardStudio;
    }

    if cfg.modules.rgb_keyboard && cfg.modules.display_control {
        ui.horizontal(|ui| {
            if segmented_button(
                ui,
                state.main_tab == DisplayRgbTab::KeyboardStudio,
                "Tastiera RGB Studio (Mystic Light)",
                p.crimson,
                p,
            )
            .clicked()
            {
                state.main_tab = DisplayRgbTab::KeyboardStudio;
            }
            if segmented_button(
                ui,
                state.main_tab == DisplayRgbTab::DisplayColor,
                "Display & True Color",
                p.cyan,
                p,
            )
            .clicked()
            {
                state.main_tab = DisplayRgbTab::DisplayColor;
            }
        });
        ui.add_space(10.0);
    }

    match state.main_tab {
        DisplayRgbTab::KeyboardStudio if cfg.modules.rgb_keyboard => {
            draw_keyboard_studio(ui, cfg, st, state, tx, p);
        }
        DisplayRgbTab::DisplayColor if cfg.modules.display_control => {
            draw_display_panel(ui, cfg, state, tx, p);
        }
        _ => {}
    }
}

fn draw_display_panel(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    state: &mut DisplayRgbViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                section_header(
                    ui,
                    "Display & True Color",
                    "Cambio refresh rate e calibrazione gamma/colore.",
                    p,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                badge(ui, &format!("Attuale: {} Hz", state.current_hz), p.cyan);
            });
        });
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Refresh Rate:").color(p.text_secondary));
            for &hz in &state.supported_hz {
                if segmented_button(ui, state.current_hz == hz, &format!("{hz} Hz"), p.cyan, p)
                    .clicked()
                {
                    let _ = tx.send(WorkerCommand::SetRefreshRate(hz));
                    state.current_hz = hz;
                }
            }
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("True Color:").color(p.text_secondary));
            for (preset, name) in [
                (TrueColorPreset::Default, "Default (6500K)"),
                (TrueColorPreset::Gamer, "Gamer"),
                (TrueColorPreset::AntiBlue, "Anti-Blue (4500K)"),
                (TrueColorPreset::Movie, "Cinema"),
                (TrueColorPreset::Office, "Ufficio"),
                (TrueColorPreset::Custom, "Personalizzato"),
            ] {
                if segmented_button(
                    ui,
                    cfg.display.true_color_preset == preset,
                    name,
                    p.crimson,
                    p,
                )
                .clicked()
                {
                    cfg.display.true_color_preset = preset;
                    let _ = tx.send(WorkerCommand::ApplyDisplay(cfg.display.clone()));
                }
            }
        });

        if cfg.display.true_color_preset == TrueColorPreset::Custom {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Slider::new(&mut cfg.display.color_temp_k, 3500..=7500)
                        .text("Temperatura K"),
                );
                ui.add(egui::Slider::new(&mut cfg.display.gamma, 0.7_f32..=1.4_f32).text("Gamma"));
                if ui.button("Applica Colore").clicked() {
                    let _ = tx.send(WorkerCommand::ApplyDisplay(cfg.display.clone()));
                }
            });
        }
    });
}

fn draw_keyboard_studio(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut DisplayRgbViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    if cfg.rgb_profiles.is_empty() {
        cfg.rgb_profiles = msi_ec_core::config::default_rgb_profiles();
    }
    if cfg.active_rgb_profile >= cfg.rgb_profiles.len() {
        cfg.active_rgb_profile = 0;
    }

    let mut preview_dirty = false;

    // 1. Barra superiore stile Fnatic OP: Profilo + Sub-tabs + HID Device
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let cur_prof_name = cfg.rgb_profiles[cfg.active_rgb_profile].name.clone();
            let mut switched_profile = None;
            egui::ComboBox::from_id_salt("rgb_profile_sel")
                .selected_text(cur_prof_name)
                .width(150.0)
                .show_ui(ui, |ui| {
                    for (i, prof) in cfg.rgb_profiles.iter().enumerate() {
                        if ui
                            .selectable_value(&mut cfg.active_rgb_profile, i, &prof.name)
                            .changed()
                        {
                            switched_profile = Some(i);
                        }
                    }
                });
            if let Some(idx) = switched_profile {
                let pr = &cfg.rgb_profiles[idx];
                cfg.rgb.effect = pr.effect;
                cfg.rgb.brightness = pr.brightness;
                cfg.rgb.speed = pr.speed;
                cfg.rgb.zones = pr.zones;
                preview_dirty = true;
            }

            if ui.button("+ Nuovo").clicked() {
                let n = cfg.rgb_profiles.len() + 1;
                cfg.rgb_profiles.push(RgbProfile {
                    name: format!("Profilo {n}"),
                    effect: cfg.rgb.effect,
                    brightness: cfg.rgb.brightness,
                    speed: cfg.rgb.speed,
                    zones: cfg.rgb.zones,
                });
                cfg.active_rgb_profile = cfg.rgb_profiles.len() - 1;
            }
            if cfg.rgb_profiles.len() > 1 && ui.button("Elimina").clicked() {
                state.pending_delete_profile = Some(cfg.active_rgb_profile);
            }
            if let Some(del_idx) = state.pending_delete_profile {
                let name = cfg.rgb_profiles.get(del_idx).map(|pr| pr.name.clone()).unwrap_or_default();
                match confirm_dialog(
                    ui.ctx(),
                    "delete_rgb_profile",
                    "Eliminare il profilo RGB?",
                    &format!("Il profilo \"{name}\" verrà rimosso definitivamente. L'operazione non si può annullare."),
                    "Elimina",
                    p,
                ) {
                    Some(true) => {
                        if cfg.rgb_profiles.len() > 1 && del_idx < cfg.rgb_profiles.len() {
                            cfg.rgb_profiles.remove(del_idx);
                            if cfg.active_rgb_profile >= cfg.rgb_profiles.len() {
                                cfg.active_rgb_profile = cfg.rgb_profiles.len() - 1;
                            }
                            let pr = &cfg.rgb_profiles[cfg.active_rgb_profile];
                            cfg.rgb.effect = pr.effect;
                            cfg.rgb.brightness = pr.brightness;
                            cfg.rgb.speed = pr.speed;
                            cfg.rgb.zones = pr.zones;
                            preview_dirty = true;
                        }
                        state.pending_delete_profile = None;
                    }
                    Some(false) => state.pending_delete_profile = None,
                    None => {}
                }
            }

            ui.separator();
            if segmented_button(
                ui,
                state.stage_tab == StudioStageTab::Lighting,
                "Illuminazione",
                p.crimson,
                p,
            )
            .clicked()
            {
                state.stage_tab = StudioStageTab::Lighting;
            }
            if segmented_button(
                ui,
                state.stage_tab == StudioStageTab::Presets,
                "Preset Rapidi",
                p.amber,
                p,
            )
            .clicked()
            {
                state.stage_tab = StudioStageTab::Presets;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Aggiorna HID").clicked() {
                    state.refresh();
                }
                if let Some(d) = state.rgb_devices.first() {
                    badge(
                        ui,
                        &format!("HID {:04X}:{:04X}", d.vendor_id, d.product_id),
                        p.emerald,
                    );
                } else {
                    badge(ui, "Nessun HID rilevato", p.amber);
                }
            });
        });
    });

    ui.add_space(10.0);

    // 2. Layout 2 Colonne: Palco Tastiera (sinistra) + Inspector Colore/Effetti (destra)
    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let right_w = (total_w * 0.36).clamp(310.0, 380.0);
    let left_w = (total_w - right_w - gap).max(320.0);

    ui.horizontal_top(|ui| {
        // Colonna Sinistra: Tastiera interattiva + selettore zone / preset
        bento_column(ui, left_w, p, None, |ui| {
            ui.set_min_height(430.0);
            ui.vertical_centered(|ui| {
                if let Some(clicked_z) = draw_msi_keyboard(
                    ui,
                    &cfg.rgb,
                    state.selected_zone,
                    st.snapshot.cpu_temp_c,
                    p,
                ) {
                    state.selected_zone = Some(clicked_z);
                }
            });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if segmented_button(
                    ui,
                    state.selected_zone.is_none(),
                    "Tutte le Zone",
                    p.crimson,
                    p,
                )
                .clicked()
                {
                    state.selected_zone = None;
                }
                for (z, name) in [
                    (0usize, "Zona 1 · WASD"),
                    (1, "Zona 2 · Centro"),
                    (2, "Zona 3 · Destra"),
                    (3, "Zona 4 · Numpad"),
                ] {
                    let c = cfg.rgb.zones[z];
                    let accent = Color32::from_rgb(c[0].max(60), c[1].max(60), c[2].max(60));
                    if segmented_button(ui, state.selected_zone == Some(z), name, accent, p)
                        .clicked()
                    {
                        state.selected_zone = Some(z);
                    }
                }
            });

            if state.stage_tab == StudioStageTab::Presets {
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("TEMI RAPIDI (1-CLICK)")
                        .size(11.0)
                        .strong()
                        .color(p.text_secondary),
                );
                ui.add_space(6.0);
                let presets: &[(&str, RgbEffect, [[u8; 3]; 4])] = &[
                    ("MSI Dragon", RgbEffect::Static, [[229, 36, 59]; 4]),
                    ("Fnatic Gold", RgbEffect::Static, [[255, 185, 40], [255, 224, 110], [245, 158, 11], [255, 185, 40]]),
                    ("Cyberpunk Wave", RgbEffect::Wave, [[0, 229, 255], [45, 108, 255], [168, 85, 247], [236, 72, 153]]),
                    ("Ice Arctic", RgbEffect::Static, [[56, 189, 248], [147, 197, 253], [96, 165, 250], [56, 189, 248]]),
                    ("Emerald Matrix", RgbEffect::Breathing, [[34, 197, 94], [16, 185, 129], [34, 197, 94], [16, 185, 129]]),
                    ("Sunset Flame", RgbEffect::Wave, [[239, 68, 68], [249, 115, 22], [245, 158, 11], [234, 179, 8]]),
                    ("Amethyst Glow", RgbEffect::Static, [[168, 85, 247], [192, 132, 252], [139, 92, 246], [168, 85, 247]]),
                    ("Stealth Off", RgbEffect::Off, [[0, 0, 0]; 4]),
                ];
                egui::Grid::new("rgb_quick_presets")
                    .num_columns(4)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for (i, (pname, eff, cols)) in presets.iter().enumerate() {
                            let c0 = cols[0];
                            let sw = Color32::from_rgb(c0[0], c0[1], c0[2]);
                            let btn = egui::Button::new(
                                egui::RichText::new(*pname)
                                    .size(11.5)
                                    .strong()
                                    .color(p.text_primary),
                            )
                            .fill(p.bg_sidebar)
                            .stroke(Stroke::new(1.0_f32, sw.linear_multiply(0.75)))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(124.0, 34.0));
                            if ui.add(btn).clicked() {
                                cfg.rgb.effect = *eff;
                                cfg.rgb.zones = *cols;
                                preview_dirty = true;
                            }
                            if i % 4 == 3 {
                                ui.end_row();
                            }
                        }
                    });
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let dev_txt = if let Some(d) = state.rgb_devices.first() {
                    format!("Dispositivo: {} ({:04X}:{:04X})", d.product_name, d.vendor_id, d.product_id)
                } else {
                    "Dispositivo: Modalità anteprima (collega/rileva HID 1462:1601)".into()
                };
                badge(ui, &dev_txt, p.text_secondary);
            });
        });

        ui.add_space(gap);

        // Colonna Destra: Inspector stile Fnatic OP
        bento_column(ui, right_w, p, None, |ui| {
            ui.set_min_height(430.0);
            let target_lbl = match state.selected_zone {
                None => "TUTTE LE 4 ZONE",
                Some(0) => "ZONA 1 · WASD / SINISTRA",
                Some(1) => "ZONA 2 · CENTRO",
                Some(2) => "ZONA 3 · DESTRA / FRECCE",
                Some(3) => "ZONA 4 · NUMPAD",
                _ => "ZONA",
            };
            ui.label(egui::RichText::new(target_lbl).size(12.0).strong().color(p.amber));
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Nome:").size(11.5).color(p.text_secondary));
                ui.add(
                    egui::TextEdit::singleline(&mut cfg.rgb_profiles[cfg.active_rgb_profile].name)
                        .desired_width(180.0),
                );
            });
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new("EFFETTO")
                    .size(10.5)
                    .strong()
                    .color(p.text_secondary),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (eff, label) in [
                    (RgbEffect::Static, "Statico"),
                    (RgbEffect::Breathing, "Respiro"),
                    (RgbEffect::Wave, "Onda"),
                    (RgbEffect::ThermalReactive, "Termico"),
                    (RgbEffect::Off, "Spento"),
                ] {
                    if segmented_button(ui, cfg.rgb.effect == eff, label, p.crimson, p).clicked() {
                        cfg.rgb.effect = eff;
                        preview_dirty = true;
                    }
                }
            });

            ui.add_space(10.0);

            if cfg.rgb.effect == RgbEffect::ThermalReactive {
                ui.label(
                    egui::RichText::new("FASCE TERMICHE CPU")
                        .size(10.5)
                        .strong()
                        .color(p.text_secondary),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    badge(ui, "< 50°C Blu", p.cyan);
                    badge(ui, "50–67°C Verde", p.emerald);
                    badge(ui, "68–81°C Ambra", p.amber);
                    badge(ui, "≥ 82°C Rosso", p.crimson);
                });
            } else if cfg.rgb.effect != RgbEffect::Off {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("COLORE")
                            .size(10.5)
                            .strong()
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Randomizza").clicked() {
                            for z in 0..4 {
                                let h = (state.next_rand() % 360) as f32 / 360.0;
                                cfg.rgb.zones[z] = hsv_to_rgb(h, 0.92, 1.0);
                            }
                            preview_dirty = true;
                        }
                    });
                });
                ui.add_space(6.0);

                let z_idx = state.selected_zone.unwrap_or(0);
                let mut active_rgb = cfg.rgb.zones[z_idx];
                if draw_fnatic_color_picker(ui, &mut active_rgb, p) {
                    if let Some(z) = state.selected_zone {
                        cfg.rgb.zones[z] = active_rgb;
                    } else {
                        cfg.rgb.zones = [active_rgb; 4];
                    }
                    preview_dirty = true;
                }
            }

            if cfg.rgb.effect != RgbEffect::Off {
                ui.add_space(10.0);
                if ui
                    .add(egui::Slider::new(&mut cfg.rgb.brightness, 0..=100).text("Luminosità %"))
                    .changed()
                {
                    preview_dirty = true;
                }
                if matches!(cfg.rgb.effect, RgbEffect::Breathing | RgbEffect::Wave)
                    && ui
                        .add(egui::Slider::new(&mut cfg.rgb.speed, 1..=100).text("Velocità"))
                        .changed()
                {
                    preview_dirty = true;
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                toggle_switch(ui, &mut state.live_preview, p.cyan, p);
                ui.label(egui::RichText::new("Anteprima Live su Tastiera").size(12.0));
            });

            ui.add_space(12.0);
            let save_btn = egui::Button::new(
                egui::RichText::new("Salva & Applica ✓")
                    .size(13.5)
                    .strong()
                    .color(Color32::from_rgb(15, 18, 22)),
            )
            .fill(p.amber)
            .corner_radius(CornerRadius::same(10))
            .min_size(Vec2::new(ui.available_width(), 38.0));
            if ui.add(save_btn).clicked() {
                let pr = &mut cfg.rgb_profiles[cfg.active_rgb_profile];
                pr.effect = cfg.rgb.effect;
                pr.brightness = cfg.rgb.brightness;
                pr.speed = cfg.rgb.speed;
                pr.zones = cfg.rgb.zones;
                let _ = cfg.save(&AppConfig::default_path());
                let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                let _ = tx.send(WorkerCommand::ApplyRgb(cfg.rgb.clone()));
            }
        });
    });

    // Sincronizza il profilo attivo in memoria e invia anteprima throttled (zero flash wear)
    if preview_dirty {
        let pr = &mut cfg.rgb_profiles[cfg.active_rgb_profile];
        pr.effect = cfg.rgb.effect;
        pr.brightness = cfg.rgb.brightness;
        pr.speed = cfg.rgb.speed;
        pr.zones = cfg.rgb.zones;

        if state.live_preview && state.last_preview_sent.elapsed() >= Duration::from_millis(200) {
            state.last_preview_sent = Instant::now();
            let _ = tx.send(WorkerCommand::PreviewRgb(cfg.rgb.clone()));
        }
    }
}
