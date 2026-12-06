use crate::theme::{badge, bento_card, Palette};
use crate::widgets::controls::{confirm_dialog, segmented_button};
use crate::widgets::fan_curve_editor::{draw_fan_curve_editor, sanitize_profile_thresholds};
use crate::worker::{SharedRuntimeState, WorkerCommand};
use eframe::egui;
use msi_ec_core::config::builtin_preset_thresholds;
use msi_ec_core::safety::validate_fan_profile;
use msi_ec_core::{AppConfig, FanMode, FanProfile, FanThreshold, PerfMode};
use std::collections::HashMap;
use std::sync::mpsc::Sender;

type Thresholds = [FanThreshold; 7];

const READ_ONLY_HINT: &str = "Modalità Sola Lettura attiva: disattivala in Impostazioni per scrivere sull'EC.";

#[derive(Default)]
pub struct FanViewState {
    pub gpu_tab: bool,
    pub dragging_idx: Option<usize>,
    pub last_applied_read_seq: u64,
    /// Curve modificate ma non ancora scritte sull'EC, per (gpu, indice profilo).
    /// Restano fuori da `cfg`: il config salvato (e riapplicato all'avvio / dopo lo standby)
    /// contiene solo curve effettivamente applicate.
    pub drafts: HashMap<(bool, usize), Thresholds>,
    /// Profilo (gpu, indice) in attesa di conferma eliminazione.
    pub pending_delete: Option<(bool, usize)>,
    /// Curve inviate all'EC in attesa dell'esito dal worker, per ventola (`true` = GPU):
    /// (id scrittura, indice profilo, curva). Finiscono in `cfg` solo se quella scrittura riesce.
    pub pending_writes: HashMap<bool, (u64, usize, Thresholds)>,
    /// Ultimo id usato per `WriteFanProfile` (0 = scrittura senza esito da seguire).
    pub last_write_id: u64,
    /// Motivo per cui l'ultima applicazione non è andata a buon fine.
    pub apply_error: Option<String>,
}

/// Dopo l'eliminazione del profilo `removed`, aggiorna i riferimenti per indice (scenari AC/Batteria,
/// regole, Gaming Boost, giochi) così continuano a puntare allo stesso profilo.
fn remap_profile_refs(cfg: &mut AppConfig, removed: usize) {
    let fix = |r: &mut usize| {
        if *r > removed {
            *r -= 1;
        } else if *r == removed {
            *r = 0;
        }
    };
    fix(&mut cfg.smart_scenario.ac_profile_index);
    fix(&mut cfg.smart_scenario.battery_profile_index);
    fix(&mut cfg.game_booster.ec_fan_profile_index);
    for rule in &mut cfg.smart_scenario.game_rules {
        fix(&mut rule.profile_index);
    }
    for g in &mut cfg.game_booster.games {
        g.custom_fan_profile = match g.custom_fan_profile {
            Some(r) if r == removed => None,
            Some(r) if r > removed => Some(r - 1),
            other => other,
        };
    }
}

pub fn draw_fans(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    st: &SharedRuntimeState,
    state: &mut FanViewState,
    tx: &Sender<WorkerCommand>,
    p: &Palette,
) {
    let ro = st.read_only;
    let active_fm = st.snapshot.fan_mode.unwrap_or(cfg.fan_mode);
    bento_card(p, None).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if segmented_button(ui, !state.gpu_tab, "Ventola CPU", p.crimson, p).clicked() {
                state.gpu_tab = false;
                state.dragging_idx = None;
            }
            if st.spec.has_dgpu_fan
                && segmented_button(ui, state.gpu_tab, "Ventola GPU", p.cyan, p).clicked()
            {
                state.gpu_tab = true;
                state.dragging_idx = None;
            }

            ui.separator();
            ui.label(egui::RichText::new("Fan Mode EC:").color(p.text_secondary));
            ui.add_enabled_ui(!ro, |ui| {
                for fm in FanMode::all() {
                    if segmented_button(ui, active_fm == fm, &fm.to_string(), p.emerald, p)
                        .on_disabled_hover_text(READ_ONLY_HINT)
                        .clicked()
                    {
                        cfg.fan_mode = fm;
                        let _ = tx.send(WorkerCommand::SetFanMode(fm));
                        let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
                    }
                }
            });

            if active_fm != FanMode::Advanced {
                badge(
                    ui,
                    "Curve custom richiedono Advanced (auto-attivato all'applicazione)",
                    p.amber,
                );
            }
        });
    });

    ui.add_space(12.0);

    let is_gpu = state.gpu_tab && st.spec.has_dgpu_fan;
    if cfg.cpu_profiles.is_empty() {
        cfg.cpu_profiles.push(FanProfile::default());
    }
    if cfg.gpu_profiles.is_empty() {
        cfg.gpu_profiles.push(FanProfile::default());
    }
    if cfg.active_cpu_profile >= cfg.cpu_profiles.len() {
        cfg.active_cpu_profile = 0;
    }
    if cfg.active_gpu_profile >= cfg.gpu_profiles.len() {
        cfg.active_gpu_profile = 0;
    }

    let mut clicked_profile_idx: Option<usize> = None;
    let mut add_max_cooling = false;
    let mut need_worker_sync = false;

    // Esito delle scritture curve: la bozza entra in `cfg` solo se l'EC ha accettato la curva.
    for gpu in [false, true] {
        let Some(&(id, idx, thr)) = state.pending_writes.get(&gpu) else {
            continue;
        };
        let Some(&(_, ok)) = st.fan_write_results.iter().find(|(rid, _)| *rid == id) else {
            continue;
        };
        state.pending_writes.remove(&gpu);
        {
            let profiles = if gpu { &mut cfg.gpu_profiles } else { &mut cfg.cpu_profiles };
            if ok && idx < profiles.len() {
                profiles[idx].thresholds = thr;
                if state.drafts.get(&(gpu, idx)) == Some(&thr) {
                    state.drafts.remove(&(gpu, idx));
                }
                need_worker_sync = true;
            } else if !ok {
                state.apply_error = Some(format!(
                    "La curva {} non è stata applicata (vedi errore in alto): le modifiche restano da applicare.",
                    if gpu { "GPU" } else { "CPU" }
                ));
            }
        }
    }

    // Curva letta dall'EC: va alla ventola effettivamente letta, non alla scheda aperta ora.
    if st.read_back_seq != state.last_applied_read_seq {
        state.last_applied_read_seq = st.read_back_seq;
        let gpu = st.read_back_last_gpu;
        let maybe_read = if gpu { &st.read_back_gpu_profile } else { &st.read_back_cpu_profile };
        if let Some(read_p) = maybe_read {
            let (profiles, idx) = if gpu {
                (&mut cfg.gpu_profiles, cfg.active_gpu_profile)
            } else {
                (&mut cfg.cpu_profiles, cfg.active_cpu_profile)
            };
            let mut sanitized = read_p.clone();
            sanitize_profile_thresholds(&mut sanitized, st.spec.max_fan_speed);
            profiles[idx].thresholds = sanitized.thresholds;
            state.drafts.remove(&(gpu, idx));
            need_worker_sync = true;
        }
    }

    bento_card(p, None).show(ui, |ui| {
        {
            let profiles = if is_gpu {
                &mut cfg.gpu_profiles
            } else {
                &mut cfg.cpu_profiles
            };
            let sel_idx = if is_gpu {
                &mut cfg.active_gpu_profile
            } else {
                &mut cfg.active_cpu_profile
            };

            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Profilo:").strong().color(p.text_secondary));
                // In Sola Lettura il cambio profilo è bloccato: cambierebbe il profilo attivo salvato,
                // che verrebbe poi scritto sull'EC all'avvio o dopo lo standby.
                ui.add_enabled_ui(!ro, |ui| {
                    for (i, prof) in profiles.iter().enumerate() {
                        if segmented_button(ui, *sel_idx == i, &prof.name, p.crimson, p)
                            .on_hover_text("Attiva subito questo profilo sull'EC (imposta Fan Mode Advanced).")
                            .on_disabled_hover_text(READ_ONLY_HINT)
                            .clicked()
                        {
                            *sel_idx = i;
                            clicked_profile_idx = Some(i);
                            state.dragging_idx = None;
                        }
                    }
                });

                if !profiles.iter().any(|pr| pr.name == "Max Cooling")
                    && ui.button("+ Aggiungi Max Cooling").clicked()
                {
                    add_max_cooling = true;
                }

                ui.separator();
                if ui.button("Duplica").clicked() {
                    let mut cloned = profiles[*sel_idx].clone();
                    if let Some(d) = state.drafts.get(&(is_gpu, *sel_idx)) {
                        cloned.thresholds = *d;
                    }
                    cloned.name = format!("{} (Copia)", cloned.name);
                    let thr = cloned.thresholds;
                    profiles.push(cloned);
                    *sel_idx = profiles.len() - 1;
                    // Il duplicato non è ancora sull'EC: lo marchiamo come da applicare.
                    state.drafts.insert((is_gpu, *sel_idx), thr);
                    need_worker_sync = true;
                }
                if profiles.len() > 1 && ui.button("Elimina").clicked() {
                    state.pending_delete = Some((is_gpu, *sel_idx));
                }

                if st.spec.has_dgpu_fan {
                    ui.separator();
                    if ui
                        .checkbox(&mut cfg.link_cpu_gpu_profiles, "Collega CPU+GPU")
                        .changed()
                    {
                        need_worker_sync = true;
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.pending_writes.get(&is_gpu).is_some_and(|(_, i, _)| *i == *sel_idx) {
                        badge(ui, "Applicazione in corso…", p.cyan);
                    } else if state.drafts.contains_key(&(is_gpu, *sel_idx)) {
                        badge(ui, "Modificato (premi Applica)", p.amber);
                    } else {
                        badge(ui, "Applicato", p.emerald);
                    }
                });
            });
        }

        if let Some((del_gpu, del_idx)) = state.pending_delete {
            let profiles = if del_gpu { &cfg.gpu_profiles } else { &cfg.cpu_profiles };
            let name = profiles.get(del_idx).map(|pr| pr.name.clone()).unwrap_or_default();
            match confirm_dialog(
                ui.ctx(),
                "delete_fan_profile",
                "Eliminare il profilo ventole?",
                &format!(
                    "Il profilo \"{name}\" ({}) verrà rimosso definitivamente. L'operazione non si può annullare.",
                    if del_gpu { "GPU" } else { "CPU" }
                ),
                "Elimina",
                p,
            ) {
                Some(true) => {
                    let (profiles, sel_idx) = if del_gpu {
                        (&mut cfg.gpu_profiles, &mut cfg.active_gpu_profile)
                    } else {
                        (&mut cfg.cpu_profiles, &mut cfg.active_cpu_profile)
                    };
                    if profiles.len() > 1 && del_idx < profiles.len() {
                        profiles.remove(del_idx);
                        if *sel_idx >= profiles.len() {
                            *sel_idx = profiles.len() - 1;
                        }
                        let new_sel = *sel_idx;
                        // Gli indici sono cambiati: le bozze e le scritture in attesa di quel lato non
                        // sono più valide.
                        state.drafts.retain(|(g, _), _| *g != del_gpu);
                        state.pending_writes.remove(&del_gpu);
                        // Scenari, regole e giochi indicano il profilo con l'indice CPU (il worker trova
                        // il profilo GPU per nome): vanno aggiornati solo se cambia l'elenco CPU.
                        if !del_gpu {
                            remap_profile_refs(cfg, del_idx);
                        }
                        // Il profilo che diventa attivo va anche scritto sull'EC, come un click.
                        if del_gpu == is_gpu {
                            clicked_profile_idx = Some(new_sel);
                        }
                        need_worker_sync = true;
                    }
                    state.pending_delete = None;
                }
                Some(false) => state.pending_delete = None,
                None => {}
            }
        }

        if add_max_cooling {
            if let Some(thr) = builtin_preset_thresholds("Max Cooling", st.spec.max_fan_speed) {
                let max_p = FanProfile {
                    name: "Max Cooling".into(),
                    desc: "Massima dissipazione termica continua".into(),
                    linked_perf_mode: Some(PerfMode::Performance),
                    thresholds: thr,
                };
                if !cfg.cpu_profiles.iter().any(|pr| pr.name == "Max Cooling") {
                    cfg.cpu_profiles.push(max_p.clone());
                }
                if !cfg.gpu_profiles.iter().any(|pr| pr.name == "Max Cooling") {
                    cfg.gpu_profiles.push(max_p);
                }
                need_worker_sync = true;
            }
        }

        if let Some(i) = clicked_profile_idx {
            let selected_name = if is_gpu {
                cfg.gpu_profiles[i].name.clone()
            } else {
                cfg.cpu_profiles[i].name.clone()
            };
            if cfg.link_cpu_gpu_profiles && st.spec.has_dgpu_fan {
                if is_gpu {
                    if let Some(match_idx) =
                        cfg.cpu_profiles.iter().position(|pr| pr.name == selected_name)
                    {
                        cfg.active_cpu_profile = match_idx;
                    } else if i < cfg.cpu_profiles.len() {
                        cfg.active_cpu_profile = i;
                    }
                } else if let Some(match_idx) =
                    cfg.gpu_profiles.iter().position(|pr| pr.name == selected_name)
                {
                    cfg.active_gpu_profile = match_idx;
                } else if i < cfg.gpu_profiles.len() {
                    cfg.active_gpu_profile = i;
                }
            }

            // In Sola Lettura il click serve solo a visualizzare il profilo.
            if !ro {
                if cfg.fan_mode != FanMode::Advanced || active_fm != FanMode::Advanced {
                    cfg.fan_mode = FanMode::Advanced;
                    let _ = tx.send(WorkerCommand::SetFanMode(FanMode::Advanced));
                }
                // Si attiva la versione salvata del profilo: eventuali bozze restano da applicare.
                if cfg.link_cpu_gpu_profiles && st.spec.has_dgpu_fan {
                    let cpu_p = cfg.cpu_profiles[cfg.active_cpu_profile].clone();
                    let gpu_p = cfg.gpu_profiles[cfg.active_gpu_profile].clone();
                    let _ = tx.send(WorkerCommand::WriteFanProfile {
                        profile: cpu_p,
                        gpu: false,
                        id: 0,
                    });
                    let _ = tx.send(WorkerCommand::WriteFanProfile {
                        profile: gpu_p,
                        gpu: true,
                        id: 0,
                    });
                } else {
                    let p_to_write = if is_gpu {
                        cfg.gpu_profiles[cfg.active_gpu_profile].clone()
                    } else {
                        cfg.cpu_profiles[cfg.active_cpu_profile].clone()
                    };
                    let _ = tx.send(WorkerCommand::WriteFanProfile {
                        profile: p_to_write,
                        gpu: is_gpu,
                        id: 0,
                    });
                }
            }
            need_worker_sync = true;
        }

        ui.add_space(8.0);
        let mut apply_now = false;
        {
            let sel = if is_gpu { cfg.active_gpu_profile } else { cfg.active_cpu_profile };
            let key = (is_gpu, sel);
            let other_thresholds: Thresholds = if is_gpu {
                state
                    .drafts
                    .get(&(false, cfg.active_cpu_profile))
                    .copied()
                    .unwrap_or(cfg.cpu_profiles[cfg.active_cpu_profile].thresholds)
            } else {
                state
                    .drafts
                    .get(&(true, cfg.active_gpu_profile))
                    .copied()
                    .unwrap_or(cfg.gpu_profiles[cfg.active_gpu_profile].thresholds)
            };
            let active_prof = if is_gpu {
                &mut cfg.gpu_profiles[sel]
            } else {
                &mut cfg.cpu_profiles[sel]
            };

            ui.horizontal_wrapped(|ui| {
                ui.label("Nome:");
                if ui
                    .add(egui::TextEdit::singleline(&mut active_prof.name).desired_width(180.0))
                    .changed()
                {
                    need_worker_sync = true;
                }
                ui.label("Note:");
                if ui
                    .add(egui::TextEdit::singleline(&mut active_prof.desc).desired_width(300.0))
                    .changed()
                {
                    need_worker_sync = true;
                }
            });

            // L'editor lavora su una copia: le modifiche finiscono nella bozza, non in `cfg`.
            let mut working = active_prof.clone();
            if let Some(d) = state.drafts.get(&key) {
                working.thresholds = *d;
            }

            ui.add_space(10.0);
            let cur_temp = if is_gpu {
                st.snapshot.gpu_temp_c
            } else {
                st.snapshot.cpu_temp_c
            };
            if draw_fan_curve_editor(
                ui,
                &mut working,
                cur_temp,
                st.spec.max_fan_speed,
                &mut state.dragging_idx,
                p,
            ) {
                state.drafts.insert(key, working.thresholds);
            }

            ui.add_space(10.0);
            let val_res =
                validate_fan_profile(&working, st.spec.max_fan_speed, cfg.allow_risky_cooling);
            if let Err(e) = &val_res {
                ui.label(egui::RichText::new(format!("Attenzione: {e}")).color(p.amber));
            }
            if let Some(err) = &state.apply_error {
                ui.label(egui::RichText::new(err).color(p.amber));
            }

            ui.horizontal_wrapped(|ui| {
                let apply_resp = ui.add_enabled(
                    val_res.is_ok() && !ro,
                    egui::Button::new(
                        egui::RichText::new("Applica Curva sull'EC")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(p.crimson),
                );
                let apply_resp = if ro {
                    apply_resp.on_disabled_hover_text(READ_ONLY_HINT)
                } else {
                    apply_resp
                };
                if apply_resp.clicked() {
                    apply_now = true;
                }

                if state.drafts.contains_key(&key)
                    && ui
                        .button("Annulla modifiche")
                        .on_hover_text("Scarta le modifiche non applicate e torna alla curva salvata.")
                        .clicked()
                {
                    state.drafts.remove(&key);
                    state.dragging_idx = None;
                    state.apply_error = None;
                }

                if ui
                    .button("Leggi da EC")
                    .on_hover_text("Carica nell'editor la curva attualmente scritta nell'EC.")
                    .clicked()
                {
                    let _ = tx.send(WorkerCommand::ReadFanProfile { gpu: is_gpu });
                }

                if let Some(default_thr) =
                    builtin_preset_thresholds(&working.name, st.spec.max_fan_speed)
                    && ui
                        .button("Ripristina Default")
                        .on_hover_text("Carica nell'editor la curva predefinita: premi Applica per scriverla.")
                        .clicked()
                {
                    state.drafts.insert(key, default_thr);
                }

                if let Some(stock) = if is_gpu {
                    &st.stock_gpu_profile
                } else {
                    &st.stock_cpu_profile
                } && ui
                    .button("Ripristina Stock EC")
                    .on_hover_text("Carica nell'editor la curva originale dell'EC: premi Applica per scriverla.")
                    .clicked()
                {
                    let mut sanitized = stock.clone();
                    sanitize_profile_thresholds(&mut sanitized, st.spec.max_fan_speed);
                    state.drafts.insert(key, sanitized.thresholds);
                }

                if st.spec.has_dgpu_fan
                    && ui
                        .button(if is_gpu {
                            "Copia da CPU → GPU"
                        } else {
                            "Copia da GPU → CPU"
                        })
                        .on_hover_text("Carica nell'editor la curva dell'altra ventola: premi Applica per scriverla.")
                        .clicked()
                {
                    state.drafts.insert(key, other_thresholds);
                }
            });
        }

        if apply_now {
            let linked = cfg.link_cpu_gpu_profiles && st.spec.has_dgpu_fan;
            let sides: &[bool] = if linked { &[false, true] } else { std::slice::from_ref(&is_gpu) };
            // Ogni curva da scrivere (anche la bozza dell'altra ventola, se collegate) viene validata;
            // `cfg` cambia solo quando il worker conferma la scrittura (vedi `fan_write_ack`).
            let mut writes: Vec<(bool, usize, FanProfile)> = Vec::new();
            let mut invalid: Option<String> = None;
            for &gpu in sides {
                let idx = if gpu { cfg.active_gpu_profile } else { cfg.active_cpu_profile };
                let mut prof = if gpu { cfg.gpu_profiles[idx].clone() } else { cfg.cpu_profiles[idx].clone() };
                if let Some(d) = state.drafts.get(&(gpu, idx)) {
                    prof.thresholds = *d;
                }
                if let Err(e) = validate_fan_profile(&prof, st.spec.max_fan_speed, cfg.allow_risky_cooling) {
                    invalid = Some(format!(
                        "Curva {} non valida, nulla è stato scritto: {e}",
                        if gpu { "GPU" } else { "CPU" }
                    ));
                    break;
                }
                writes.push((gpu, idx, prof));
            }
            if let Some(msg) = invalid {
                state.apply_error = Some(msg);
            } else {
                state.apply_error = None;
                if cfg.fan_mode != FanMode::Advanced || active_fm != FanMode::Advanced {
                    cfg.fan_mode = FanMode::Advanced;
                    let _ = tx.send(WorkerCommand::SetFanMode(FanMode::Advanced));
                }
                for (gpu, idx, profile) in writes {
                    state.last_write_id += 1;
                    let id = state.last_write_id;
                    // Un'eventuale scrittura precedente ancora in attesa viene sostituita: conta l'ultima.
                    state.pending_writes.insert(gpu, (id, idx, profile.thresholds));
                    let _ = tx.send(WorkerCommand::WriteFanProfile { profile, gpu, id });
                }
            }
        }

        if need_worker_sync {
            let _ = tx.send(WorkerCommand::UpdateConfig(cfg.clone()));
        }
    });
}
