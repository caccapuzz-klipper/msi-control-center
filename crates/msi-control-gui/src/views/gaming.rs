use crate::theme::{badge, bento_card, bento_column, Palette};
use crate::views::boost_popup::{draw_mini_tachometer_widget, format_ram_mb};
use crate::widgets::controls::{confirm_dialog, metric_bar, section_header, segmented_button, toggle_switch};
use crate::widgets::icons::{icon_widget, Icon};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use msi_ec_core::config::{BackgroundTarget, BoostedGameEntry};
use msi_ec_core::modules::display::list_supported_refresh_rates;
use msi_ec_core::AppConfig;
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum GamingSubTab {
    #[default]
    BoostOptions,
    Library,
}

pub struct GamingViewState {
    pub sub_tab: GamingSubTab,
    pub new_game_name: String,
    pub new_game_exe: String,
    pub selected_running_app: String,
    pub new_bg_name: String,
    pub new_bg_exe: String,
    pub search_query: String,
    pub supported_hz: Vec<u32>,
    pub last_scanned_seq: u64,
    /// Indice del gioco in attesa di conferma rimozione.
    pub pending_remove_game: Option<usize>,
    /// Indice dell'app in background in attesa di conferma rimozione.
    pub pending_remove_bg: Option<usize>,
}

impl Default for GamingViewState {
    fn default() -> Self {
        let mut hz = list_supported_refresh_rates();
        if hz.is_empty() {
            hz = vec![60, 120, 144];
        }
        Self {
            sub_tab: GamingSubTab::BoostOptions,
            new_game_name: String::new(),
            new_game_exe: String::new(),
            selected_running_app: String::new(),
            new_bg_name: String::new(),
            new_bg_exe: String::new(),
            search_query: String::new(),
            supported_hz: hz,
            last_scanned_seq: 0,
            pending_remove_game: None,
            pending_remove_bg: None,
        }
    }
}

pub fn draw_gaming(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut GamingViewState,
    tx: &Sender<WorkerCommand>,
    preview_popup: &mut bool,
    p: &Palette,
) {
    // Sync giochi rilevati da Steam/Epic senza sovrascrivere quelli già presenti
    if st.scanned_games_seq != state.last_scanned_seq {
        state.last_scanned_seq = st.scanned_games_seq;
        let mut added_any = false;
        for g in &st.scanned_games {
            let low = g.exe_name.to_ascii_lowercase();
            if !cfg
                .game_booster
                .games
                .iter()
                .any(|existing| existing.exe_name.to_ascii_lowercase() == low)
            {
                cfg.game_booster.games.push(g.clone());
                added_any = true;
            }
        }
        if added_any {
            let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
        }
    }

    let boost_active = st.game_boost.active;
    let neon_green = p.emerald;

    // 1. Hero Boost Banner (stile Razer Cortex con mini tachimetro)
    let hero_glow = if boost_active { Some(neon_green) } else { None };
    bento_card(p, hero_glow).show(ui, |ui| {
        ui.horizontal(|ui| {
            draw_mini_tachometer_widget(
                ui,
                boost_active,
                if boost_active { 0.94 } else { 0.28 },
                64.0,
                p,
            );
            ui.add_space(10.0);

            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("GAMING BOOSTER")
                            .size(18.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    if boost_active {
                        let lbl = st
                            .game_boost
                            .active_game_name
                            .as_deref()
                            .unwrap_or("BOOST ATTIVO");
                        badge(ui, &format!("ATTIVO · {lbl}"), neon_green);
                    } else if cfg.game_booster.auto_boost {
                        badge(ui, "AUTO-BOOST IN ASCOLTO", p.cyan);
                    } else {
                        badge(ui, "IN PAUSA", p.text_secondary);
                    }
                });
                ui.add_space(4.0);
                let sub = if boost_active {
                    st.game_boost.summary.clone()
                } else {
                    "Avvia un gioco/app nella lista per liberare RAM, attivare Extreme Performance e ottimizzare CPU/Timer 0.5 ms."
                        .to_string()
                };
                ui.label(egui::RichText::new(sub).size(12.0).color(p.text_secondary));
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    if toggle_switch(ui, &mut cfg.game_booster.auto_boost, neon_green, p).changed()
                    {
                        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                    }
                    ui.label(egui::RichText::new("Auto-Boost").size(12.0));
                    ui.add_space(8.0);
                    if toggle_switch(
                        ui,
                        &mut cfg.game_booster.auto_restore_on_exit,
                        p.cyan,
                        p,
                    )
                    .changed()
                    {
                        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                    }
                    ui.label(egui::RichText::new("Ripristina all'uscita").size(12.0));
                    ui.add_space(8.0);
                    if toggle_switch(ui, &mut cfg.game_booster.show_boost_popup, p.amber, p)
                        .changed()
                    {
                        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                    }
                    ui.label(egui::RichText::new("Popup Tachimetro").size(12.0));
                    if ui.small_button("Test Popup").clicked() {
                        *preview_popup = true;
                    }
                });
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if boost_active {
                    let btn = egui::Button::new(
                        egui::RichText::new("RIPRISTINA ORA")
                            .size(13.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(p.crimson)
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(146.0, 40.0));
                    if ui.add(btn).clicked() {
                        let _ = tx.send(WorkerCommand::ManualGameRestore);
                    }
                } else {
                    let btn = egui::Button::new(
                        egui::RichText::new("BOOST ORA")
                            .size(13.5)
                            .strong()
                            .color(Color32::from_rgb(10, 14, 18)),
                    )
                    .fill(neon_green)
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(146.0, 40.0));
                    if ui.add(btn).clicked() {
                        let _ = tx.send(WorkerCommand::ManualGameBoost);
                    }
                }
            });
        });
    });

    ui.add_space(12.0);

    // 2. Tre KPI Card allineate alla stessa altezza
    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let third_w = (total_w - gap * 2.0) / 3.0_f32;

    ui.horizontal_top(|ui| {
        bento_column(ui, third_w, p, None, |ui| {
            ui.set_min_height(106.0);
            ui.label(
                egui::RichText::new("MEMORIA RAM LIBERATA")
                    .size(11.0)
                    .strong()
                    .color(p.text_secondary),
            );
            ui.add_space(4.0);
            let shown_mb = if boost_active {
                st.game_boost.last_ram_freed_mb
            } else {
                cfg.game_booster.total_ram_freed_mb
            };
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format_ram_mb(shown_mb))
                        .monospace()
                        .size(25.0)
                        .strong()
                        .color(neon_green),
                );
                ui.label(
                    egui::RichText::new(if boost_active {
                        "(sessione)"
                    } else {
                        "(totale)"
                    })
                    .size(11.5)
                    .color(p.text_secondary),
                );
            });
            ui.add_space(6.0);
            let ram_frac = if st.snapshot.ram_total_gb > 0.0 {
                st.snapshot.ram_used_gb / st.snapshot.ram_total_gb
            } else {
                0.0
            };
            metric_bar(
                ui,
                "RAM Sistema",
                &format!(
                    "{:.1} / {:.0} GB",
                    st.snapshot.ram_used_gb, st.snapshot.ram_total_gb
                ),
                ram_frac,
                p.violet,
                p,
            );
        });

        ui.add_space(gap);

        bento_column(ui, third_w, p, None, |ui| {
            ui.set_min_height(106.0);
            ui.label(
                egui::RichText::new("OTTIMIZZAZIONI CONFIGURATE")
                    .size(11.0)
                    .strong()
                    .color(p.text_secondary),
            );
            ui.add_space(4.0);
            let gb = &cfg.game_booster;
            let count = [
                gb.free_ram_on_launch,
                gb.ec_extreme_performance,
                gb.ec_apply_fan_profile,
                gb.ec_cooler_boost,
                gb.switch_high_perf_power_plan,
                gb.disable_cpu_core_parking,
                gb.cpu_turbo_aggressive,
                gb.high_precision_timer_05ms,
                gb.high_process_priority,
                gb.stop_non_essential_services,
                gb.close_background_apps,
            ]
            .into_iter()
            .filter(|&b| b)
            .count();
            ui.label(
                egui::RichText::new(format!("{count} / 11 attive"))
                    .monospace()
                    .size(25.0)
                    .strong()
                    .color(p.cyan),
            );
            ui.add_space(6.0);
            metric_bar(
                ui,
                "Profilo Boost",
                &format!("{}%", (count * 100) / 11),
                count as f32 / 11.0,
                p.cyan,
                p,
            );
        });

        ui.add_space(gap);

        bento_column(ui, third_w, p, None, |ui| {
            ui.set_min_height(106.0);
            ui.label(
                egui::RichText::new("LIBRERIA & SERVIZI")
                    .size(11.0)
                    .strong()
                    .color(p.text_secondary),
            );
            ui.add_space(4.0);
            let enabled_games = cfg.game_booster.games.iter().filter(|g| g.enabled).count();
            ui.label(
                egui::RichText::new(format!("{enabled_games} app monitorate"))
                    .monospace()
                    .size(23.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(6.0);
            let svc_count = if boost_active {
                st.game_boost.stopped_services_count
            } else {
                cfg.game_booster
                    .non_essential_services
                    .iter()
                    .filter(|s| s.enabled)
                    .count()
            };
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    &format!("Boost eseguiti: {}", cfg.game_booster.total_boosts),
                    p.emerald,
                );
                badge(ui, &format!("Servizi: {svc_count}"), p.amber);
            });
        });
    });

    ui.add_space(12.0);

    // 3. Sub-tab switcher: Ottimizzazioni vs Libreria Giochi & App
    ui.horizontal(|ui| {
        if segmented_button(
            ui,
            state.sub_tab == GamingSubTab::BoostOptions,
            "Boost & Ottimizzazioni",
            neon_green,
            p,
        )
        .clicked()
        {
            state.sub_tab = GamingSubTab::BoostOptions;
        }
        if segmented_button(
            ui,
            state.sub_tab == GamingSubTab::Library,
            &format!("Libreria Giochi & App ({})", cfg.game_booster.games.len()),
            p.crimson,
            p,
        )
        .clicked()
        {
            state.sub_tab = GamingSubTab::Library;
            let _ = tx.send(WorkerCommand::RefreshRunningApps);
        }
    });

    ui.add_space(10.0);

    match state.sub_tab {
        GamingSubTab::BoostOptions => draw_boost_options(ui, cfg, st, state, tx, p),
        GamingSubTab::Library => draw_games_library(ui, cfg, st, state, tx, p),
    }

    ui.add_space(16.0);
}

fn draw_boost_options(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut GamingViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    let mut changed = false;
    let neon_green = p.emerald;
    let total_w = ui.available_width().max(640.0);
    let gap = 12.0_f32;
    let half_w = (total_w - gap) * 0.5_f32;

    // Riga A: MSI Hardware & Display | Sistema, RAM & CPU
    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(275.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Chip, 16.0, p.crimson);
                ui.vertical(|ui| {
                    section_header(
                        ui,
                        "MSI Hardware & Display",
                        "Impostazioni EC MSI e schermo applicate automaticamente in gioco.",
                        p,
                    );
                });
            });
            ui.add_space(8.0);

            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.ec_extreme_performance,
                "Attiva Extreme Performance sull'EC",
                p.crimson,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.ec_apply_fan_profile,
                "Applica profilo ventole Gaming sull'EC",
                p.crimson,
                p,
            ) {
                changed = true;
            }
            if cfg.game_booster.ec_apply_fan_profile {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("   Profilo ventole:").color(p.text_secondary));
                    let cur_name = cfg
                        .cpu_profiles
                        .get(cfg.game_booster.ec_fan_profile_index)
                        .map(|pr| pr.name.clone())
                        .unwrap_or_else(|| "Gaming".into());
                    egui::ComboBox::from_id_salt("gb_fan_profile")
                        .selected_text(cur_name)
                        .show_ui(ui, |ui| {
                            for (i, pr) in cfg.cpu_profiles.iter().enumerate() {
                                if ui
                                    .selectable_value(
                                        &mut cfg.game_booster.ec_fan_profile_index,
                                        i,
                                        &pr.name,
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                });
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.ec_cooler_boost,
                "Attiva Cooler Boost (100% ventole)",
                p.crimson,
                p,
            ) {
                changed = true;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Refresh rate target:");
                if segmented_button(
                    ui,
                    cfg.game_booster.target_refresh_hz.is_none(),
                    "Invariato",
                    p.cyan,
                    p,
                )
                .clicked()
                {
                    cfg.game_booster.target_refresh_hz = None;
                    changed = true;
                }
                for &hz in state.supported_hz.iter().rev() {
                    if segmented_button(
                        ui,
                        cfg.game_booster.target_refresh_hz == Some(hz),
                        &format!("{hz} Hz"),
                        p.cyan,
                        p,
                    )
                    .clicked()
                    {
                        cfg.game_booster.target_refresh_hz = Some(hz);
                        changed = true;
                    }
                }
            });
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.apply_gamer_true_color,
                "Profilo True Color Gamer automatico",
                p.crimson,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.auto_show_hud,
                "Mostra Overlay HUD FPS automaticamente",
                p.crimson,
                p,
            ) {
                changed = true;
            }
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(275.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Bolt, 16.0, neon_green);
                ui.vertical(|ui| {
                    section_header(
                        ui,
                        "Sistema, RAM & CPU (Razer Cortex Core)",
                        "Ottimizzazioni kernel Windows e memoria per massimi FPS e 1% Low.",
                        p,
                    );
                });
            });
            ui.add_space(8.0);

            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.free_ram_on_launch,
                "Libera RAM profonda all'apertura (Standby List + Working Set)",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.switch_high_perf_power_plan,
                "Piano energetico Ultimate / High Performance",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.disable_cpu_core_parking,
                "Disabilita CPU Core Parking (100% core sempre attivi)",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.cpu_turbo_aggressive,
                "CPU Turbo Boost Aggressivo",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.high_precision_timer_05ms,
                "Timer risoluzione kernel 0.5 ms (riduce micro-stutter)",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.high_process_priority,
                "Priorità processo Alta (High) sull'app/gioco aperto",
                neon_green,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.show_boost_popup,
                "Popup tachimetro in basso a destra (stile Razer Cortex)",
                p.amber,
                p,
            ) {
                changed = true;
            }
            if boost_toggle_row(
                ui,
                &mut cfg.game_booster.lock_win_key,
                "Blocca tasto Windows durante il gioco (Win-Key Lock)",
                p.crimson,
                p,
            ) {
                changed = true;
            }
        });
    });

    ui.add_space(12.0);

    // Riga B: Servizi Windows in pausa | App in background da chiudere
    ui.horizontal_top(|ui| {
        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(300.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Settings, 15.0, p.amber);
                if toggle_switch(ui, &mut cfg.game_booster.stop_non_essential_services, p.amber, p)
                    .changed()
                {
                    changed = true;
                }
                ui.label(
                    egui::RichText::new("Servizi Windows non essenziali (ripristinati all'uscita)")
                        .strong(),
                );
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("gb_services_scroll")
                .max_height(215.0)
                .show(ui, |ui| {
                    for svc in &mut cfg.game_booster.non_essential_services {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut svc.enabled, &svc.name).changed() {
                                changed = true;
                            }
                            ui.label(
                                egui::RichText::new(format!("({})", svc.process_or_service))
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_secondary),
                            );
                        });
                    }
                });
        });

        ui.add_space(gap);

        bento_column(ui, half_w, p, None, |ui| {
            ui.set_min_height(300.0);
            ui.horizontal(|ui| {
                icon_widget(ui, Icon::Monitor, 15.0, p.crimson);
                if toggle_switch(ui, &mut cfg.game_booster.close_background_apps, p.crimson, p)
                    .changed()
                {
                    changed = true;
                }
                ui.label(egui::RichText::new("App in background da chiudere al boost").strong());
            });
            ui.add_space(6.0);
            let mut remove_idx = None;
            egui::ScrollArea::vertical()
                .id_salt("gb_bg_apps_scroll")
                .max_height(185.0)
                .show(ui, |ui| {
                    for (idx, app) in cfg.game_booster.background_apps.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut app.enabled, &app.name).changed() {
                                changed = true;
                            }
                            ui.label(
                                egui::RichText::new(&app.process_or_service)
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_secondary),
                            );
                            let is_running = st
                                .running_user_apps
                                .iter()
                                .any(|r| r.eq_ignore_ascii_case(&app.process_or_service));
                            if is_running {
                                badge(ui, "ATTIVA", p.amber);
                            }
                            if (app.custom || idx >= 9) && ui.small_button("×").clicked() {
                                remove_idx = Some(idx);
                            }
                        });
                    }
                });
            if remove_idx.is_some() {
                state.pending_remove_bg = remove_idx;
            }
            if let Some(idx) = state.pending_remove_bg {
                let name = cfg
                    .game_booster
                    .background_apps
                    .get(idx)
                    .map(|a| a.name.clone())
                    .unwrap_or_default();
                match confirm_dialog(
                    ui.ctx(),
                    "remove_bg_app",
                    "Rimuovere l'app dalla lista?",
                    &format!("\"{name}\" non verrà più chiusa durante il Gaming Boost."),
                    "Rimuovi",
                    p,
                ) {
                    Some(true) => {
                        if idx < cfg.game_booster.background_apps.len() {
                            cfg.game_booster.background_apps.remove(idx);
                            changed = true;
                        }
                        state.pending_remove_bg = None;
                    }
                    Some(false) => state.pending_remove_bg = None,
                    None => {}
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_bg_name)
                        .hint_text("Nome")
                        .desired_width(90.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_bg_exe)
                        .hint_text("app.exe")
                        .desired_width(110.0),
                );
                if ui.button("+ Aggiungi").clicked() && !state.new_bg_exe.trim().is_empty() {
                    let exe = state.new_bg_exe.trim().to_string();
                    let name = if state.new_bg_name.trim().is_empty() {
                        exe.clone()
                    } else {
                        state.new_bg_name.trim().to_string()
                    };
                    cfg.game_booster.background_apps.push(BackgroundTarget {
                        name,
                        process_or_service: exe,
                        enabled: true,
                        custom: true,
                    });
                    state.new_bg_name.clear();
                    state.new_bg_exe.clear();
                    changed = true;
                }
            });
        });
    });

    if changed {
        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
    }
}

fn boost_toggle_row(
    ui: &mut egui::Ui,
    val: &mut bool,
    label: &str,
    col: Color32,
    p: &Palette,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if toggle_switch(ui, val, col, p).changed() {
            changed = true;
        }
        ui.label(label);
    });
    changed
}

fn draw_game_monogram(ui: &mut egui::Ui, name: &str, active: bool, p: &Palette) {
    let initials: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let initials = if initials.is_empty() {
        name.chars().take(2).collect::<String>().to_uppercase()
    } else {
        initials
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let accent = if active { p.emerald } else { p.cyan };
    painter.rect_filled(
        rect,
        CornerRadius::same(8),
        accent.linear_multiply(if active { 0.24 } else { 0.14 }),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.2_f32, accent.linear_multiply(if active { 0.9 } else { 0.45 })),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::proportional(13.5),
        if active { p.emerald } else { p.text_primary },
    );
}

fn draw_games_library(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut GamingViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    let mut changed = false;

    // Barra aggiunta e scansione automatica
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Scansiona Giochi Installati (Steam / Epic)")
                            .strong()
                            .color(Color32::from_rgb(10, 15, 24)),
                    )
                    .fill(p.cyan)
                    .corner_radius(CornerRadius::same(8)),
                )
                .clicked()
            {
                let _ = tx.send(WorkerCommand::ScanInstalledGames);
            }

            if ui.button("Aggiorna App Aperte").clicked() {
                let _ = tx.send(WorkerCommand::RefreshRunningApps);
            }

            if !st.running_user_apps.is_empty() {
                egui::ComboBox::from_id_salt("gb_running_apps")
                    .selected_text(if state.selected_running_app.is_empty() {
                        "Scegli da app aperte..."
                    } else {
                        &state.selected_running_app
                    })
                    .show_ui(ui, |ui| {
                        for exe in &st.running_user_apps {
                            ui.selectable_value(&mut state.selected_running_app, exe.clone(), exe);
                        }
                    });
                if !state.selected_running_app.is_empty()
                    && ui.button("+ Aggiungi Selezionata").clicked()
                {
                    let exe = state.selected_running_app.clone();
                    if !cfg
                        .game_booster
                        .games
                        .iter()
                        .any(|g| g.exe_name.eq_ignore_ascii_case(&exe))
                    {
                        let name = exe.strip_suffix(".exe").unwrap_or(&exe).to_string();
                        cfg.game_booster.games.push(BoostedGameEntry {
                            name,
                            exe_name: exe,
                            enabled: true,
                            ..Default::default()
                        });
                        changed = true;
                    }
                    state.selected_running_app.clear();
                }
            }
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Aggiungi manuale:");
            ui.add(
                egui::TextEdit::singleline(&mut state.new_game_name)
                    .hint_text("Nome (es. Cyberpunk 2077)")
                    .desired_width(180.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_game_exe)
                    .hint_text("Eseguibile (es. Cyberpunk2077.exe)")
                    .desired_width(210.0),
            );
            if ui.button("+ Aggiungi alla Lista").clicked() && !state.new_game_exe.trim().is_empty()
            {
                let exe = state.new_game_exe.trim().to_string();
                let name = if state.new_game_name.trim().is_empty() {
                    exe.strip_suffix(".exe").unwrap_or(&exe).to_string()
                } else {
                    state.new_game_name.trim().to_string()
                };
                if !cfg
                    .game_booster
                    .games
                    .iter()
                    .any(|g| g.exe_name.eq_ignore_ascii_case(&exe))
                {
                    cfg.game_booster.games.push(BoostedGameEntry {
                        name,
                        exe_name: exe,
                        enabled: true,
                        ..Default::default()
                    });
                    changed = true;
                }
                state.new_game_name.clear();
                state.new_game_exe.clear();
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Cerca:");
            ui.add(
                egui::TextEdit::singleline(&mut state.search_query)
                    .hint_text("Filtra giochi o .exe...")
                    .desired_width(220.0),
            );
            if !state.search_query.is_empty() && ui.small_button("Pulisci").clicked() {
                state.search_query.clear();
            }
        });
    });

    ui.add_space(10.0);

    if cfg.game_booster.games.is_empty() {
        bento_card(p, None).show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Nessun gioco o app nella lista Gaming. Clicca 'Scansiona Giochi Installati' oppure aggiungi qualsiasi .exe (es. blender.exe, cs2.exe, valorant.exe).",
                )
                .color(p.text_secondary),
            );
        });
    } else {
        let q = state.search_query.trim().to_ascii_lowercase();
        let mut remove_idx = None;
        let profile_names: Vec<String> = cfg.cpu_profiles.iter().map(|pr| pr.name.clone()).collect();
        for (idx, g) in cfg.game_booster.games.iter_mut().enumerate() {
            if !q.is_empty()
                && !g.name.to_ascii_lowercase().contains(&q)
                && !g.exe_name.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            let is_active = st
                .game_boost
                .active_game_exe
                .as_deref()
                .map(|e| e.eq_ignore_ascii_case(&g.exe_name))
                .unwrap_or(false);
            let glow = if is_active { Some(p.emerald) } else { None };
            bento_card(p, glow).show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_game_monogram(ui, &g.name, is_active, p);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&g.name).size(14.5).strong());
                            if is_active {
                                badge(ui, "BOOST IN CORSO", p.emerald);
                            }
                        });
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · Boost: {} · RAM: {}",
                                g.exe_name,
                                g.times_boosted,
                                format_ram_mb(g.last_ram_freed_mb)
                            ))
                            .monospace()
                            .size(11.0)
                            .color(p.text_secondary),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let rm_btn = egui::Button::new(
                            egui::RichText::new("×").size(15.0).strong().color(p.crimson),
                        )
                        .fill(p.crimson.linear_multiply(0.14))
                        .stroke(Stroke::new(1.0_f32, p.crimson.linear_multiply(0.45)))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(28.0, 26.0));
                        if ui.add(rm_btn).clicked() {
                            remove_idx = Some(idx);
                        }

                        let hz_lbl = match g.custom_refresh_hz {
                            Some(hz) => format!("{hz} Hz"),
                            None => "Hz Globale".into(),
                        };
                        egui::ComboBox::from_id_salt(format!("gb_hz_{idx}"))
                            .selected_text(hz_lbl)
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(&mut g.custom_refresh_hz, None, "Globale")
                                    .changed()
                                {
                                    changed = true;
                                }
                                for &hz in &state.supported_hz {
                                    if ui
                                        .selectable_value(
                                            &mut g.custom_refresh_hz,
                                            Some(hz),
                                            format!("{hz} Hz"),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        let prof_lbl = g
                            .custom_fan_profile
                            .and_then(|pi| profile_names.get(pi).cloned())
                            .unwrap_or_else(|| "Ventola Globale".into());
                        egui::ComboBox::from_id_salt(format!("gb_prof_{idx}"))
                            .selected_text(prof_lbl)
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(&mut g.custom_fan_profile, None, "Globale")
                                    .changed()
                                {
                                    changed = true;
                                }
                                for (pi, pname) in profile_names.iter().enumerate() {
                                    if ui
                                        .selectable_value(
                                            &mut g.custom_fan_profile,
                                            Some(pi),
                                            pname,
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        if toggle_switch(ui, &mut g.enabled, p.emerald, p).changed() {
                            changed = true;
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
        if remove_idx.is_some() {
            state.pending_remove_game = remove_idx;
        }
        if let Some(idx) = state.pending_remove_game {
            let name = cfg.game_booster.games.get(idx).map(|g| g.name.clone()).unwrap_or_default();
            match confirm_dialog(
                ui.ctx(),
                "remove_game",
                "Rimuovere il gioco dalla libreria?",
                &format!(
                    "\"{name}\" verrà rimosso insieme alle sue impostazioni personalizzate (Hz, ventole) e alle statistiche di boost."
                ),
                "Rimuovi",
                p,
            ) {
                Some(true) => {
                    if idx < cfg.game_booster.games.len() {
                        cfg.game_booster.games.remove(idx);
                        changed = true;
                    }
                    state.pending_remove_game = None;
                }
                Some(false) => state.pending_remove_game = None,
                None => {}
            }
        }
    }

    if changed {
        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
    }
}
