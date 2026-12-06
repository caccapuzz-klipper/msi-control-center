use eframe::egui;
use msi_ec_core::backend::create_backend;
use msi_ec_core::config::{BoostedGameEntry, DisplayConfig, TrueColorPreset};
use msi_ec_core::database::MsiModelSpec;
use msi_ec_core::modules::display::{apply_true_color, current_refresh_rate, set_refresh_rate};
use msi_ec_core::modules::fps_etw::{
    foreground_process_info, is_anticheat_blocked, DxgiEtwTracker,
};
use msi_ec_core::modules::game_booster::{
    activate_high_perf_power_plan, close_background_processes, match_running_game,
    pause_windows_services, query_powercfg_ac_value, restore_power_plan, restore_windows_services,
    scan_installed_games, set_cpu_core_parking_min, set_high_precision_timer, GameBoostStatus,
    SavedPreBoostState,
};
use msi_ec_core::modules::memory::{free_system_memory, trim_current_process_memory};
use msi_ec_core::modules::power_extras::{
    set_cpu_turbo_mode, set_process_high_priority, CpuTurboMode, WinKeyBlocker,
};
use msi_ec_core::modules::rgb_hid::{
    apply_rgb_keyboard, apply_rgb_live_preview, apply_rgb_thermal_live, scaled_thermal_color,
};
use msi_ec_core::modules::session_logger::SessionLogger;
use msi_ec_core::modules::smart_scenario::evaluate_scenario;
use msi_ec_core::safety::{
    detect_conflicting_services, disable_yamdcc_service, stop_yamdcc_service,
};
use msi_ec_core::telemetry::TelemetryAggregator;
use msi_ec_core::{
    detect_system_model_name, AppConfig, BackendKind, EcFirmwareInfo, FanMode, FanProfile,
    MsiController, PerfMode, TelemetrySnapshot,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, SyncSender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[allow(dead_code)]
pub enum WorkerCommand {
    ApplyAll(AppConfig),
    SetCoolerBoost(bool),
    SetPerfMode(PerfMode),
    SetFanMode(FanMode),
    SetChargeLimit(u8),
    /// `id` != 0: l'esito viene pubblicato in `fan_write_results` con lo stesso id.
    WriteFanProfile { profile: FanProfile, gpu: bool, id: u64 },
    ReadFanProfile { gpu: bool },
    SetFnWinSwap(bool),
    SetWebcam { enabled: bool, locked: bool },
    SetMonoKbdBacklight(u8),
    WriteRawEcByte { reg: u8, val: u8 },
    DumpEc256,
    SwitchBackend { kind: BackendKind, read_only: bool },
    SetReadOnly(bool),
    UpdateConfig(AppConfig),
    StartCsvLog(PathBuf),
    StopCsvLog,
    ApplyDisplay(msi_ec_core::config::DisplayConfig),
    SetRefreshRate(u32),
    ApplyRgb(msi_ec_core::config::RgbConfig),
    PreviewRgb(msi_ec_core::config::RgbConfig),
    SetCpuTurbo(CpuTurboMode),
    ReapplyOnWake,
    StopYamdcc,
    DisableYamdcc,
    RefreshConflicts,
    FreeMemory,
    CycleFanProfile,
    ManualGameBoost,
    ManualGameRestore,
    ScanInstalledGames,
    RefreshRunningApps,
    Shutdown {
        disable_cooler_boost: bool,
        ack: SyncSender<()>,
    },
}

#[derive(Clone)]
pub struct SharedRuntimeState {
    pub snapshot: TelemetrySnapshot,
    pub spec: MsiModelSpec,
    pub firmware: EcFirmwareInfo,
    pub backend_name: String,
    pub backend_kind: BackendKind,
    pub is_direct_ec: bool,
    pub read_only: bool,
    pub conflicts: Vec<String>,
    pub ec_dump_256: [u8; 256],
    pub ec_dump_prev_256: [u8; 256],
    pub ec_dump_changed_at: [Option<Instant>; 256],
    pub last_status: String,
    pub last_error: Option<String>,
    pub csv_logging_path: Option<PathBuf>,
    pub csv_samples: u64,
    pub read_back_cpu_profile: Option<FanProfile>,
    pub read_back_gpu_profile: Option<FanProfile>,
    pub read_back_seq: u64,
    pub stock_cpu_profile: Option<FanProfile>,
    pub stock_gpu_profile: Option<FanProfile>,
    pub active_scenario_reason: Option<String>,
    pub game_boost: GameBoostStatus,
    pub running_user_apps: Vec<String>,
    pub scanned_games: Vec<BoostedGameEntry>,
    pub scanned_games_seq: u64,
    pub auto_hud_override: Option<bool>,
    pub active_cpu_profile_override: Option<usize>,
    pub active_gpu_profile_override: Option<usize>,
    pub perf_mode_override: Option<PerfMode>,
    /// Backend confermato dal worker dopo un `SwitchBackend` riuscito (la GUI lo salva nel config).
    pub backend_override: Option<BackendKind>,
    /// Ventola dell'ultima lettura curva (`ReadFanProfile`): `true` = GPU.
    pub read_back_last_gpu: bool,
    /// Esiti delle ultime `WriteFanProfile` con id: (id, riuscita). Tenuti gli ultimi
    /// `FAN_WRITE_RESULTS_KEPT`, così la GUI ritrova l'esito della propria scrittura anche se
    /// nel frattempo ne sono arrivate altre.
    pub fan_write_results: std::collections::VecDeque<(u64, bool)>,
}

pub fn spawn_worker(
    initial_cfg: AppConfig,
    wake_flag: Arc<AtomicBool>,
    window_visible: Arc<AtomicBool>,
    egui_ctx: egui::Context,
) -> (Sender<WorkerCommand>, Arc<AtomicBool>, Arc<RwLock<SharedRuntimeState>>) {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<WorkerCommand>();
    let has_new_sample = Arc::new(AtomicBool::new(false));

    let model_hint = detect_system_model_name();
    let backend = create_backend(initial_cfg.backend)
        .unwrap_or_else(|_| create_backend(BackendKind::Mock).unwrap());
    let mut ctrl = MsiController::new(backend, model_hint.as_deref(), initial_cfg.read_only_mode);
    ctrl.allow_risky_cooling = initial_cfg.allow_risky_cooling;
    let conflicts = detect_conflicting_services();
    let initial_dump = [0u8; 256];

    let shared = Arc::new(RwLock::new(SharedRuntimeState {
        snapshot: TelemetrySnapshot::default(),
        spec: ctrl.spec.clone(),
        firmware: ctrl.firmware.clone(),
        backend_name: ctrl.backend_name().to_string(),
        backend_kind: ctrl.backend_kind(),
        is_direct_ec: ctrl.is_direct_ec(),
        read_only: ctrl.read_only,
        conflicts,
        ec_dump_256: initial_dump,
        ec_dump_prev_256: initial_dump,
        ec_dump_changed_at: [None; 256],
        last_status: "Pronto".into(),
        last_error: None,
        csv_logging_path: None,
        csv_samples: 0,
        read_back_cpu_profile: None,
        read_back_gpu_profile: None,
        read_back_seq: 0,
        stock_cpu_profile: None,
        stock_gpu_profile: None,
        active_scenario_reason: None,
        game_boost: GameBoostStatus::default(),
        running_user_apps: Vec::new(),
        scanned_games: Vec::new(),
        scanned_games_seq: 0,
        auto_hud_override: None,
        active_cpu_profile_override: None,
        active_gpu_profile_override: None,
        perf_mode_override: None,
        backend_override: None,
        read_back_last_gpu: false,
        fan_write_results: std::collections::VecDeque::new(),
    }));

    let apply_startup_conflicts_empty = shared
        .read()
        .map(|s| s.conflicts.is_empty())
        .unwrap_or(false);

    let shared_clone = Arc::clone(&shared);
    let sample_flag = Arc::clone(&has_new_sample);
    std::thread::Builder::new()
        .name("msi-ec-worker".into())
        .spawn(move || {
            let mut cfg = initial_cfg;
            let mut agg = TelemetryAggregator::new();
            let mut csv_logger: Option<SessionLogger> = None;
            let mut etw_tracker: Option<DxgiEtwTracker> = None;
            let mut win_key_blocker: Option<WinKeyBlocker> = None;
            let mut last_rgb_thermal_color: Option<[u8; 3]> = None;
            let startup_time = Instant::now();
            let mut startup_apply_pending = cfg.apply_on_startup
                && !ctrl.read_only
                && ctrl.is_direct_ec()
                && apply_startup_conflicts_empty;
            let mut last_tick = Instant::now();
            // Riapplicazione dopo lo standby, rimandata finché l'EC non ha finito di gestire il risveglio.
            let mut wake_apply_at: Option<Instant> = None;
            let mut last_snap = TelemetrySnapshot::default();
            let mut last_proc_scan = Instant::now() - Duration::from_secs(5);
            let mut last_scenario_reason: Option<String> = None;
            let mut sys_procs = sysinfo::System::new();
            let mut saved_boost: Option<SavedPreBoostState> = None;
            let mut active_boost = GameBoostStatus::default();
            // Momento in cui il Thermal Watchdog ha acceso il Cooler Boost. `Some` solo se è stato il
            // watchdog ad accenderlo: così lo spegne quando la temperatura rientra, senza mai toccare un
            // Cooler Boost acceso dall'utente (pulsante, tray, hotkey) o dal Gaming Boost.
            let mut watchdog_cb_since: Option<Instant> = None;
            // `true` dopo un tentativo fallito di accendere il Cooler Boost (EC non disponibile):
            // il watchdog riprova a ogni campione e avvisa una sola volta.
            let mut watchdog_engage_failed = false;
            trim_current_process_memory();

            loop {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        WorkerCommand::Shutdown {
                            disable_cooler_boost,
                            ack,
                        } => {
                            if let Some(tracker) = etw_tracker.take() {
                                tracker.stop();
                            }
                            if let Some(blocker) = win_key_blocker.take() {
                                blocker.stop();
                            }
                            if let Some(saved) = saved_boost.take() {
                                restore_game_boost(
                                    &ctrl,
                                    &cfg,
                                    saved,
                                    &shared_clone,
                                    &mut active_boost,
                                );
                            }
                            if let Some(logger) = csv_logger.take() {
                                let _ = logger.finish();
                            }
                            // Un Cooler Boost acceso dal watchdog non deve sopravvivere all'app.
                            if (disable_cooler_boost || watchdog_cb_since.is_some()) && !ctrl.read_only {
                                let _ = ctrl.set_cooler_boost(false);
                            }
                            let _ = ack.send(());
                            return;
                        }
                        WorkerCommand::ManualGameBoost => {
                            if !active_boost.active {
                                sys_procs.refresh_processes_specifics(
                                    sysinfo::ProcessesToUpdate::All,
                                    true,
                                    sysinfo::ProcessRefreshKind::nothing(),
                                );
                                let procs = collect_proc_list(&sys_procs);
                                activate_game_boost(
                                    &ctrl,
                                    &mut cfg,
                                    None,
                                    &procs,
                                    &mut saved_boost,
                                    &mut active_boost,
                                    &mut win_key_blocker,
                                    &shared_clone,
                                );
                                egui_ctx.request_repaint();
                            }
                        }
                        WorkerCommand::ManualGameRestore => {
                            if let Some(blocker) = win_key_blocker.take() {
                                blocker.stop();
                            }
                            if let Some(saved) = saved_boost.take() {
                                restore_game_boost(
                                    &ctrl,
                                    &cfg,
                                    saved,
                                    &shared_clone,
                                    &mut active_boost,
                                );
                                egui_ctx.request_repaint();
                            }
                        }
                        WorkerCommand::ScanInstalledGames => {
                            let games = scan_installed_games();
                            if let Ok(mut st) = shared_clone.write() {
                                st.last_status =
                                    format!("Trovati {} giochi Steam/Epic", games.len());
                                st.scanned_games = games;
                                st.scanned_games_seq = st.scanned_games_seq.wrapping_add(1);
                            }
                        }
                        WorkerCommand::RefreshRunningApps => {
                            sys_procs.refresh_processes_specifics(
                                sysinfo::ProcessesToUpdate::All,
                                true,
                                sysinfo::ProcessRefreshKind::nothing(),
                            );
                            let procs = collect_proc_list(&sys_procs);
                            let unique: BTreeSet<String> = procs
                                .into_iter()
                                .map(|(_, n)| n)
                                .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
                                .collect();
                            if let Ok(mut st) = shared_clone.write() {
                                st.running_user_apps = unique.into_iter().collect();
                            }
                            let need_scan = cfg.modules.smart_scenario
                                || (cfg.game_booster.auto_boost
                                    && !cfg.game_booster.games.is_empty());
                            if !need_scan {
                                sys_procs = sysinfo::System::new();
                            }
                        }
                        other => {
                            if matches!(other, WorkerCommand::ApplyRgb(_)) {
                                last_rgb_thermal_color = None;
                            }
                            if matches!(other, WorkerCommand::SetCoolerBoost(_)) {
                                // Comando esplicito dell'utente: da qui in poi il Cooler Boost è suo.
                                watchdog_cb_since = None;
                            }
                            let cb_request = match other {
                                WorkerCommand::SetCoolerBoost(on) => Some(on),
                                _ => None,
                            };
                            handle_command(
                                other,
                                &mut ctrl,
                                &mut cfg,
                                &mut csv_logger,
                                &shared_clone,
                            );
                            // Scrittura riuscita (handle_command aggiorna subito lo stato): la telemetria
                            // deve ripartire da qui se la prossima lettura EC fallisce.
                            if let Some(on) = cb_request
                                && shared_clone.read().is_ok_and(|st| {
                                    st.snapshot.cooler_boost == on && st.last_error.is_none()
                                })
                            {
                                agg.note_cooler_boost(on);
                            }
                        }
                    }
                    agg.force_slow_refresh();
                    last_tick = Instant::now() - Duration::from_secs(10);
                }

                if startup_apply_pending && startup_time.elapsed() >= EC_STARTUP_APPLY_DELAY {
                    startup_apply_pending = false;
                    apply_config_to_ec(&ctrl, &cfg, &shared_clone);
                    if cfg.modules.rgb_keyboard {
                        let _ = apply_rgb_keyboard(&cfg.rgb, 50);
                    }
                    if cfg.modules.display_control {
                        let _ = apply_true_color(&cfg.display);
                    }
                    agg.force_slow_refresh();
                    if let Ok(mut st) = shared_clone.write() {
                        st.last_status = "Impostazioni precedenti ripristinate sull'EC".into();
                    }
                }

                if wake_flag.swap(false, Ordering::SeqCst) && cfg.reapply_on_wake && !ctrl.read_only {
                    wake_apply_at = Some(Instant::now() + EC_WAKE_APPLY_DELAY);
                }
                if wake_apply_at.is_some_and(|at| Instant::now() >= at) {
                    wake_apply_at = None;
                    if cfg.reapply_on_wake && !ctrl.read_only {
                        apply_config_to_ec(&ctrl, &cfg, &shared_clone);
                        agg.force_slow_refresh();
                    }
                }

                let need_proc_scan = cfg.modules.smart_scenario
                    || (cfg.game_booster.auto_boost && !cfg.game_booster.games.is_empty());
                let is_vis = window_visible.load(Ordering::Relaxed);
                let ui_needs_ec = (is_vis || cfg.hud.visible) && cfg.ec_live_polling;
                let poll_ms = if ui_needs_ec {
                    cfg.poll_interval_ms.clamp(EC_MIN_POLL_MS, 5000)
                } else {
                    3000
                };

                if last_tick.elapsed() >= Duration::from_millis(poll_ms) {
                    last_tick = Instant::now();

                    let mut snap = if ui_needs_ec {
                        agg.poll_with_ec(&ctrl, cfg.power_extras.watchdog_temp_c, cfg.smooth_temps)
                    } else {
                        agg.poll_os_only(
                            &last_snap,
                            is_vis || cfg.hud.visible,
                            cfg.power_extras.watchdog_temp_c,
                            cfg.modules.power_extras && cfg.power_extras.thermal_watchdog_enabled,
                        )
                    };
                    last_snap = snap.clone();

                    // Thermal Watchdog opzionale
                    let watchdog_on = cfg.modules.power_extras
                        && cfg.power_extras.thermal_watchdog_enabled
                        && cfg.power_extras.watchdog_auto_cooler_boost;
                    if let Some(since) = watchdog_cb_since {
                        // Solo una lettura EC riuscita prova che qualcuno l'ha spento: durante la pausa
                        // di sicurezza `cooler_boost` è l'ultimo valore noto, non una lettura fresca.
                        if ui_needs_ec && !snap.ec_stale && !snap.cooler_boost {
                            // Lettura EC aggiornata: qualcuno (es. tasto fisico) l'ha già spento.
                            watchdog_cb_since = None;
                        } else {
                            let hottest = snap.cpu_temp_c.max(snap.gpu_temp_c);
                            let cooled = snap.cpu_temp_c > 0
                                && hottest.saturating_add(WATCHDOG_RELEASE_HYSTERESIS_C)
                                    < cfg.power_extras.watchdog_temp_c;
                            let min_on_elapsed = since.elapsed() >= WATCHDOG_MIN_ON;
                            // Il Gaming Boost con "Cooler Boost" attivo lo vuole acceso: non rilasciare.
                            let boost_wants_cb =
                                active_boost.active && cfg.game_booster.ec_cooler_boost;
                            let release = !boost_wants_cb
                                && (!watchdog_on || (cooled && min_on_elapsed));
                            if release && !ctrl.read_only {
                                let r = ctrl.set_cooler_boost(false);
                                if r.is_ok() {
                                    watchdog_cb_since = None;
                                    snap.cooler_boost = false;
                                    if let Ok(mut st) = shared_clone.write() {
                                        st.last_status = format!(
                                            "Watchdog: temperatura rientrata ({hottest}°C), Cooler Boost disattivato"
                                        );
                                    }
                                }
                            }
                        }
                    } else if watchdog_on
                        && snap.thermal_throttling_risk
                        && !snap.cooler_boost
                        && !ctrl.read_only
                    {
                        match ctrl.set_cooler_boost(true) {
                            Ok(()) => {
                                snap.cooler_boost = true;
                                watchdog_cb_since = Some(Instant::now());
                                let had_failed = std::mem::take(&mut watchdog_engage_failed);
                                if let Ok(mut st) = shared_clone.write() {
                                    if had_failed {
                                        st.last_error = None;
                                    }
                                    st.last_status = format!(
                                        "Watchdog: soglia {}°C superata, Cooler Boost attivato",
                                        cfg.power_extras.watchdog_temp_c
                                    );
                                }
                            }
                            Err(e) => {
                                // Si riprova al prossimo campione (la condizione viene ricontrollata).
                                if !watchdog_engage_failed {
                                    watchdog_engage_failed = true;
                                    if let Ok(mut st) = shared_clone.write() {
                                        st.last_error = Some(format!(
                                            "Watchdog: soglia {}°C superata ma il Cooler Boost non si è attivato ({e}). Nuovo tentativo in corso…",
                                            cfg.power_extras.watchdog_temp_c
                                        ));
                                    }
                                }
                            }
                        }
                    } else if !snap.thermal_throttling_risk {
                        watchdog_engage_failed = false;
                    }

                    // Modulo FPS/Frametime reale via ETW DXGI (attivo solo se `fps_etw` è abilitato)
                    if cfg.modules.fps_etw {
                        let (fg_pid, fg_name) = foreground_process_info();
                        let paused =
                            is_anticheat_blocked(&fg_name, &[], &cfg.hud.anticheat_blacklist);
                        if paused {
                            if let Some(tracker) = etw_tracker.take() {
                                tracker.stop();
                            }
                            snap.fps = Some(msi_ec_core::types::FpsStats {
                                foreground_process: fg_name,
                                paused_for_anticheat: true,
                                ..Default::default()
                            });
                        } else {
                            let tracker = etw_tracker.get_or_insert_with(DxgiEtwTracker::start);
                            tracker.set_foreground_pid(fg_pid);
                            snap.fps = Some(tracker.compute_stats(&fg_name, false));
                        }
                    } else if let Some(tracker) = etw_tracker.take() {
                        tracker.stop();
                    }

                    // Scansione processi leggera (Smart Scenario + Gaming Auto-Boost)
                    if need_proc_scan && last_proc_scan.elapsed() >= Duration::from_secs(2) {
                        last_proc_scan = Instant::now();
                        sys_procs.refresh_processes_specifics(
                            sysinfo::ProcessesToUpdate::All,
                            true,
                            sysinfo::ProcessRefreshKind::nothing(),
                        );
                        let procs = collect_proc_list(&sys_procs);

                        if cfg.game_booster.auto_boost && !cfg.game_booster.games.is_empty() {
                            if !active_boost.active {
                                if let Some((g_idx, pid, g_name, g_exe)) =
                                    match_running_game(&cfg.game_booster, &procs)
                                {
                                    activate_game_boost(
                                        &ctrl,
                                        &mut cfg,
                                        Some((g_idx, pid, g_name, g_exe)),
                                        &procs,
                                        &mut saved_boost,
                                        &mut active_boost,
                                        &mut win_key_blocker,
                                        &shared_clone,
                                    );
                                    egui_ctx.request_repaint();
                                }
                            } else if !active_boost.manual_boost
                                && cfg.game_booster.auto_restore_on_exit
                                && let Some(ref exe) = active_boost.active_game_exe
                            {
                                let low = exe.to_ascii_lowercase();
                                let still_running =
                                    procs.iter().any(|(_, n)| n.to_ascii_lowercase() == low);
                                if !still_running
                                    && let Some(saved) = saved_boost.take()
                                {
                                    if let Some(blocker) = win_key_blocker.take() {
                                        blocker.stop();
                                    }
                                    restore_game_boost(
                                        &ctrl,
                                        &cfg,
                                        saved,
                                        &shared_clone,
                                        &mut active_boost,
                                    );
                                    egui_ctx.request_repaint();
                                }
                            }
                        }

                        if cfg.modules.smart_scenario && !active_boost.active {
                            let ac = snap.battery.as_ref().map(|b| b.ac_online).unwrap_or(true);
                            if let Some(dec) = evaluate_scenario(&cfg.smart_scenario, ac, &procs)
                                && last_scenario_reason.as_deref() != Some(&dec.reason)
                            {
                                last_scenario_reason = Some(dec.reason.clone());
                                if !ctrl.read_only {
                                    let _ = ctrl.set_perf_mode(dec.perf_mode);
                                    if let Some(p) = cfg.cpu_profiles.get(dec.profile_index) {
                                        let _ = ctrl.write_fan_profile(p, false);
                                    }
                                    if ctrl.spec.has_dgpu_fan
                                        && let Some(p) = gpu_profile_for_ref(&cfg, dec.profile_index)
                                    {
                                        let _ = ctrl.write_fan_profile(p, true);
                                    }
                                }
                                if let Some(hz) = dec.target_refresh_hz {
                                    let _ = set_refresh_rate(hz);
                                }
                                if let Some(pid) = dec.high_priority_pid {
                                    let _ = set_process_high_priority(pid);
                                }
                            }
                        }
                    } else if !need_proc_scan && !sys_procs.processes().is_empty() {
                        sys_procs = sysinfo::System::new();
                    }

                    // Modulo RGB Thermal Reactive opzionale (aggiorna solo al cambio fascia colore, zero write su flash)
                    if cfg.modules.rgb_keyboard
                        && cfg.rgb.effect == msi_ec_core::config::RgbEffect::ThermalReactive
                    {
                        let tc = scaled_thermal_color(cfg.rgb.brightness, snap.cpu_temp_c);
                        if last_rgb_thermal_color != Some(tc)
                            && apply_rgb_thermal_live(&cfg.rgb, snap.cpu_temp_c).is_ok()
                        {
                            last_rgb_thermal_color = Some(tc);
                        }
                    } else {
                        last_rgb_thermal_color = None;
                    }

                    // CSV Session Logger
                    if let Some(ref mut logger) = csv_logger {
                        let _ = logger.record(&snap);
                    }

                    if let Ok(mut st) = shared_clone.write() {
                        st.snapshot = snap;
                        st.active_scenario_reason = last_scenario_reason.clone();
                        if let Some(ref logger) = csv_logger {
                            st.csv_samples = logger.sample_count;
                        }
                    }
                    sample_flag.store(true, Ordering::Release);
                    if is_vis || cfg.hud.visible {
                        egui_ctx.request_repaint();
                    }
                }

                std::thread::sleep(Duration::from_millis(40));
            }
        })
        .ok();

    (cmd_tx, has_new_sample, shared)
}

/// Il watchdog spegne il Cooler Boost solo quando la temperatura più alta è scesa di almeno
/// questi gradi sotto la soglia (isteresi: evita accensioni/spegnimenti a raffica).
const WATCHDOG_RELEASE_HYSTERESIS_C: u8 = 8;
/// Tempo minimo di attivazione prima che il watchdog possa spegnerlo.
const WATCHDOG_MIN_ON: Duration = Duration::from_secs(60);
const FAN_WRITE_RESULTS_KEPT: usize = 16;
/// Per i comandi dell'utente: se l'EC è occupato (ACPI.sys) o in pausa di sicurezza, si riprova
/// fino a questo tempo invece di fallire al primo tentativo (un click = un'azione).
const USER_EC_RETRY_FOR: Duration = Duration::from_secs(6);

fn retry_while_ec_busy<T>(mut op: impl FnMut() -> msi_ec_core::Result<T>) -> msi_ec_core::Result<T> {
    let start = Instant::now();
    loop {
        match op() {
            Err(msi_ec_core::MsiError::EcTimeout { .. } | msi_ec_core::MsiError::Mutex(_))
                if start.elapsed() < USER_EC_RETRY_FOR =>
            {
                std::thread::sleep(Duration::from_millis(150));
            }
            other => return other,
        }
    }
}

/// Scenari, regole e giochi indicano il profilo ventole con l'indice dell'elenco CPU (i menu mostrano
/// i nomi CPU). Il profilo GPU corrispondente è quello con lo stesso nome; l'indice serve solo se
/// non esiste. Così eliminare o aggiungere un profilo su un solo lato non sposta l'altro.
fn gpu_profile_for_ref(cfg: &AppConfig, cpu_idx: usize) -> Option<&FanProfile> {
    cfg.cpu_profiles
        .get(cpu_idx)
        .and_then(|c| cfg.gpu_profiles.iter().find(|g| g.name == c.name))
        .or_else(|| cfg.gpu_profiles.get(cpu_idx))
}
/// L'EC è condiviso con BIOS e ACPI.sys, che dopo l'avvio e il risveglio lo usano molto
/// (batteria, eventi SCI): le scritture dell'app aspettano che si calmi.
const EC_STARTUP_APPLY_DELAY: Duration = Duration::from_secs(20);
const EC_WAKE_APPLY_DELAY: Duration = Duration::from_secs(20);
/// Intervallo minimo tra due letture dei sensori EC con la finestra aperta.
const EC_MIN_POLL_MS: u64 = 2500;

fn handle_command(
    cmd: WorkerCommand,
    ctrl: &mut MsiController,
    cfg: &mut AppConfig,
    csv_logger: &mut Option<SessionLogger>,
    shared: &Arc<RwLock<SharedRuntimeState>>,
) {
    let set_err = |res: msi_ec_core::Result<()>, ok_msg: &str| {
        if let Ok(mut st) = shared.write() {
            match res {
                Ok(()) => {
                    st.last_status = ok_msg.to_string();
                    st.last_error = None;
                }
                Err(e) => {
                    st.last_error = Some(e.to_string());
                }
            }
        }
    };

    match cmd {
        WorkerCommand::UpdateConfig(new_cfg) => {
            ctrl.allow_risky_cooling = new_cfg.allow_risky_cooling;
            *cfg = new_cfg;
        }
        WorkerCommand::ApplyAll(new_cfg) => {
            ctrl.allow_risky_cooling = new_cfg.allow_risky_cooling;
            *cfg = new_cfg;
            apply_config_to_ec(ctrl, cfg, shared);
        }
        WorkerCommand::SetCoolerBoost(on) => {
            let r = retry_while_ec_busy(|| ctrl.set_cooler_boost(on));
            if r.is_ok()
                && let Ok(mut st) = shared.write()
            {
                // Il pulsante mostra subito il nuovo stato, senza aspettare la prossima lettura EC.
                st.snapshot.cooler_boost = on;
            }
            set_err(r, if on { "Cooler Boost ON" } else { "Cooler Boost OFF" });
        }
        WorkerCommand::SetPerfMode(m) => {
            cfg.perf_mode = m;
            let r = retry_while_ec_busy(|| ctrl.set_perf_mode(m));
            if r.is_ok()
                && let Ok(mut st) = shared.write()
            {
                st.perf_mode_override = Some(m);
            }
            set_err(r, &format!("Perf Mode: {m}"));
        }
        WorkerCommand::SetFanMode(m) => {
            cfg.fan_mode = m;
            let r = retry_while_ec_busy(|| ctrl.set_fan_mode(m));
            set_err(r, &format!("Fan Mode: {m}"));
        }
        WorkerCommand::SetChargeLimit(pct) => {
            cfg.charge_limit_pct = pct;
            let r = retry_while_ec_busy(|| ctrl.set_charge_limit(pct));
            set_err(r, &format!("Charge Limit: {pct}%"));
        }
        WorkerCommand::WriteFanProfile { profile, gpu, id } => {
            let r = ctrl.write_fan_profile(&profile, gpu);
            if id != 0
                && let Ok(mut st) = shared.write()
            {
                if st.fan_write_results.len() >= FAN_WRITE_RESULTS_KEPT {
                    st.fan_write_results.pop_front();
                }
                st.fan_write_results.push_back((id, r.is_ok()));
            }
            set_err(
                r,
                if gpu {
                    "Curva GPU applicata"
                } else {
                    "Curva CPU applicata"
                },
            );
        }
        WorkerCommand::ReadFanProfile { gpu } => {
            if ctrl.stock_cpu_profile.is_none() {
                ctrl.capture_stock_snapshot();
            }
            match ctrl.read_fan_profile(gpu) {
                Ok(p) => {
                    if let Ok(mut st) = shared.write() {
                        if st.stock_cpu_profile.is_none() {
                            st.stock_cpu_profile = ctrl.stock_cpu_profile.clone();
                        }
                        if st.stock_gpu_profile.is_none() {
                            st.stock_gpu_profile = ctrl.stock_gpu_profile.clone();
                        }
                        if gpu {
                            st.read_back_gpu_profile = Some(p);
                        } else {
                            st.read_back_cpu_profile = Some(p);
                        }
                        st.read_back_last_gpu = gpu;
                        st.read_back_seq = st.read_back_seq.wrapping_add(1);
                        st.last_status = "Curva letta dall'EC".into();
                        st.last_error = None;
                    }
                }
                Err(e) => {
                    if let Ok(mut st) = shared.write() {
                        st.last_error = Some(e.to_string());
                    }
                }
            }
        }
        WorkerCommand::SetFnWinSwap(swapped) => {
            cfg.fn_win_swap = swapped;
            let r = ctrl.set_fn_win_swap(swapped);
            set_err(r, "Win/Fn Swap aggiornato");
        }
        WorkerCommand::SetWebcam { enabled, locked } => {
            let r1 = ctrl.set_webcam_enabled(enabled);
            let r2 = ctrl.set_webcam_locked(locked);
            set_err(r1.and(r2), "Stato Webcam aggiornato");
        }
        WorkerCommand::SetMonoKbdBacklight(lvl) => {
            let r = ctrl.set_mono_kbd_backlight(lvl);
            set_err(r, "Luminosità tastiera aggiornata");
        }
        WorkerCommand::WriteRawEcByte { reg, val } => {
            let r = ctrl.write_raw_byte(reg, val);
            set_err(r, &format!("Scritto EC[{reg:#04X}] = {val:#04X}"));
        }
        WorkerCommand::DumpEc256 => {
            if let Ok(new_dump) = ctrl.dump_all_256()
                && let Ok(mut st) = shared.write()
            {
                let now = Instant::now();
                for (i, &byte_val) in new_dump.iter().enumerate() {
                    if byte_val != st.ec_dump_256[i] {
                        st.ec_dump_changed_at[i] = Some(now);
                    }
                }
                st.ec_dump_prev_256 = st.ec_dump_256;
                st.ec_dump_256 = new_dump;
            }
        }
        WorkerCommand::SwitchBackend { kind, read_only } => {
            match create_backend(kind) {
                Ok(b) => {
                    let hint = detect_system_model_name();
                    let mut new_ctrl = MsiController::new(b, hint.as_deref(), read_only);
                    new_ctrl.allow_risky_cooling = cfg.allow_risky_cooling;
                    *ctrl = new_ctrl;
                    if let Ok(mut st) = shared.write() {
                        st.spec = ctrl.spec.clone();
                        st.firmware = ctrl.firmware.clone();
                        st.backend_name = ctrl.backend_name().to_string();
                        st.backend_kind = ctrl.backend_kind();
                        st.is_direct_ec = ctrl.is_direct_ec();
                        st.read_only = ctrl.read_only;
                        st.stock_cpu_profile = ctrl.stock_cpu_profile.clone();
                        st.stock_gpu_profile = ctrl.stock_gpu_profile.clone();
                        st.last_status = format!("Backend cambiato: {}", ctrl.backend_name());
                        st.backend_override = Some(kind);
                        st.last_error = None;
                    }
                }
                Err(e) => {
                    if let Ok(mut st) = shared.write() {
                        st.last_error = Some(e.to_string());
                    }
                }
            }
        }
        WorkerCommand::SetReadOnly(ro) => {
            ctrl.read_only = ro;
            if let Ok(mut st) = shared.write() {
                st.read_only = ro;
                st.last_status = if ro {
                    "Modalità sola lettura attiva".into()
                } else {
                    "Scrittura EC abilitata".into()
                };
            }
        }
        WorkerCommand::StartCsvLog(dir) => match SessionLogger::start(&dir) {
            Ok(logger) => {
                if let Ok(mut st) = shared.write() {
                    st.csv_logging_path = Some(logger.path.clone());
                    st.csv_samples = 0;
                }
                *csv_logger = Some(logger);
            }
            Err(e) => set_err(Err(e), ""),
        },
        WorkerCommand::StopCsvLog => {
            if let Some(logger) = csv_logger.take() {
                let res = logger.finish();
                if let Ok(mut st) = shared.write() {
                    st.csv_logging_path = None;
                    if let Ok(p) = res {
                        st.last_status = format!("CSV salvato: {}", p.display());
                    }
                }
            }
        }
        WorkerCommand::ApplyDisplay(d_cfg) => {
            let r = apply_true_color(&d_cfg);
            set_err(r, "Profilo True Color applicato");
        }
        WorkerCommand::SetRefreshRate(hz) => {
            let r = set_refresh_rate(hz);
            set_err(r, &format!("Refresh rate impostato a {hz} Hz"));
        }
        WorkerCommand::ApplyRgb(r_cfg) => {
            let temp = shared
                .read()
                .map(|s| s.snapshot.cpu_temp_c)
                .unwrap_or(50);
            let r = apply_rgb_keyboard(&r_cfg, temp);
            set_err(r, "RGB tastiera aggiornato");
        }
        WorkerCommand::PreviewRgb(r_cfg) => {
            let temp = shared
                .read()
                .map(|s| s.snapshot.cpu_temp_c)
                .unwrap_or(50);
            if let Err(e) = apply_rgb_live_preview(&r_cfg, temp)
                && let Ok(mut st) = shared.write()
            {
                st.last_error = Some(e.to_string());
            }
        }
        WorkerCommand::SetCpuTurbo(mode) => {
            let r = set_cpu_turbo_mode(mode);
            set_err(r, &format!("CPU Turbo: {}", mode.label_it()));
        }
        WorkerCommand::ReapplyOnWake => {
            apply_config_to_ec(ctrl, cfg, shared);
        }
        WorkerCommand::StopYamdcc => {
            let r = stop_yamdcc_service();
            if let Ok(mut st) = shared.write() {
                st.conflicts = detect_conflicting_services();
            }
            set_err(r, "Servizio YAMDCC fermato");
        }
        WorkerCommand::DisableYamdcc => {
            let r = disable_yamdcc_service();
            if let Ok(mut st) = shared.write() {
                st.conflicts = detect_conflicting_services();
            }
            set_err(r, "Servizio YAMDCC fermato e disabilitato all'avvio");
        }
        WorkerCommand::RefreshConflicts => {
            if let Ok(mut st) = shared.write() {
                st.conflicts = detect_conflicting_services();
            }
        }
        WorkerCommand::FreeMemory => match free_system_memory() {
            Ok(rep) => {
                if let Ok(mut st) = shared.write() {
                    st.last_status = rep.summary_it();
                    st.last_error = None;
                }
            }
            Err(e) => {
                if let Ok(mut st) = shared.write() {
                    st.last_error = Some(e.to_string());
                }
            }
        },
        WorkerCommand::CycleFanProfile => {
            if !cfg.cpu_profiles.is_empty() {
                cfg.active_cpu_profile = (cfg.active_cpu_profile + 1) % cfg.cpu_profiles.len();
                if let Some(p) = cfg.cpu_profiles.get(cfg.active_cpu_profile).cloned() {
                    let name = p.name.clone();
                    let _ = ctrl.set_fan_mode(FanMode::Advanced);
                    let mut r = ctrl.write_fan_profile(&p, false);
                    let mut gpu_idx_ov = None;
                    if cfg.link_cpu_gpu_profiles && ctrl.spec.has_dgpu_fan && !cfg.gpu_profiles.is_empty() {
                        let g_idx = cfg
                            .gpu_profiles
                            .iter()
                            .position(|gp| gp.name == name)
                            .unwrap_or(cfg.active_cpu_profile % cfg.gpu_profiles.len());
                        cfg.active_gpu_profile = g_idx;
                        gpu_idx_ov = Some(g_idx);
                        if let Some(gp) = cfg.gpu_profiles.get(g_idx) {
                            let _ = ctrl.write_fan_profile(gp, true);
                        }
                        if r.is_err() {
                            r = Ok(());
                        }
                    }
                    if let Ok(mut st) = shared.write() {
                        st.active_cpu_profile_override = Some(cfg.active_cpu_profile);
                        if gpu_idx_ov.is_some() {
                            st.active_gpu_profile_override = gpu_idx_ov;
                        }
                    }
                    set_err(r, &format!("Profilo ventole: {name}"));
                }
            }
        }
        WorkerCommand::ManualGameBoost
        | WorkerCommand::ManualGameRestore
        | WorkerCommand::ScanInstalledGames
        | WorkerCommand::RefreshRunningApps
        | WorkerCommand::Shutdown { .. } => {}
    }
}

fn collect_proc_list(sys_procs: &sysinfo::System) -> Vec<(u32, String)> {
    sys_procs
        .processes()
        .iter()
        .map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().into_owned()))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn activate_game_boost(
    ctrl: &MsiController,
    cfg: &mut AppConfig,
    matched_game: Option<(usize, u32, String, String)>,
    procs: &[(u32, String)],
    saved_slot: &mut Option<SavedPreBoostState>,
    status_slot: &mut GameBoostStatus,
    win_key_blocker: &mut Option<WinKeyBlocker>,
    shared: &Arc<RwLock<SharedRuntimeState>>,
) {
    let gb = &cfg.game_booster;
    let mut saved = SavedPreBoostState {
        prev_perf_mode: if !ctrl.read_only && gb.ec_extreme_performance {
            ctrl.get_perf_mode().unwrap_or(None)
        } else {
            None
        },
        prev_fan_mode: if !ctrl.read_only && gb.ec_apply_fan_profile {
            ctrl.get_fan_mode().unwrap_or(None)
        } else {
            None
        },
        prev_cpu_profile: if !ctrl.read_only && gb.ec_apply_fan_profile {
            cfg.cpu_profiles.get(cfg.active_cpu_profile).cloned()
        } else {
            None
        },
        prev_gpu_profile: if !ctrl.read_only && gb.ec_apply_fan_profile {
            cfg.gpu_profiles.get(cfg.active_gpu_profile).cloned()
        } else {
            None
        },
        prev_cooler_boost: if !ctrl.read_only && gb.ec_cooler_boost {
            ctrl.get_cooler_boost().unwrap_or(false)
        } else {
            false
        },
        applied_ec_perf: !ctrl.read_only && gb.ec_extreme_performance,
        applied_ec_fan: !ctrl.read_only && gb.ec_apply_fan_profile,
        applied_ec_cb: !ctrl.read_only && gb.ec_cooler_boost,
        prev_refresh_hz: if matched_game
            .as_ref()
            .and_then(|(idx, _, _, _)| gb.games.get(*idx).and_then(|g| g.custom_refresh_hz))
            .or(gb.target_refresh_hz)
            .is_some()
        {
            current_refresh_rate()
        } else {
            None
        },
        prev_display_cfg: gb.apply_gamer_true_color.then(|| cfg.display.clone()),
        hud_was_visible: cfg.hud.visible,
        ..Default::default()
    };

    let mut freed_mb = 0u64;
    if gb.free_ram_on_launch
        && let Ok(rep) = free_system_memory()
    {
        freed_mb = rep.freed_mb;
    }

    if !ctrl.read_only {
        if gb.ec_extreme_performance {
            let _ = ctrl.set_perf_mode(PerfMode::Performance);
        }
        if gb.ec_apply_fan_profile {
            let prof_idx = matched_game
                .as_ref()
                .and_then(|(idx, _, _, _)| gb.games.get(*idx).and_then(|g| g.custom_fan_profile))
                .unwrap_or(gb.ec_fan_profile_index);
            let _ = ctrl.set_fan_mode(FanMode::Advanced);
            if let Some(p) = cfg.cpu_profiles.get(prof_idx) {
                let _ = ctrl.write_fan_profile(p, false);
            }
            if ctrl.spec.has_dgpu_fan
                && let Some(p) = gpu_profile_for_ref(cfg, prof_idx)
            {
                let _ = ctrl.write_fan_profile(p, true);
            }
        }
        if gb.ec_cooler_boost {
            let _ = ctrl.set_cooler_boost(true);
        }
    }

    let mut power_switched = false;
    if gb.switch_high_perf_power_plan {
        saved.prev_power_plan_guid = activate_high_perf_power_plan();
        power_switched = true;
    }
    if gb.disable_cpu_core_parking {
        saved.prev_core_parking_ac = query_powercfg_ac_value(
            "54533251-82be-4824-96c1-47b60b740d00",
            "0cc5b647-c1df-4637-891a-dec35c318583",
        );
        set_cpu_core_parking_min(100);
    }
    if gb.cpu_turbo_aggressive {
        saved.prev_cpu_turbo_ac = query_powercfg_ac_value(
            "54533251-82be-4824-96c1-47b60b740d00",
            "be337238-0d82-4146-a960-4f3749d470c7",
        )
        .and_then(CpuTurboMode::from_powercfg_u32);
        let _ = set_cpu_turbo_mode(CpuTurboMode::Aggressive);
    }
    if gb.lock_win_key {
        if let Some(old) = win_key_blocker.take() {
            old.stop();
        }
        *win_key_blocker = Some(WinKeyBlocker::start());
        saved.win_key_blocked = true;
    }

    let timer_active = if gb.high_precision_timer_05ms {
        set_high_precision_timer(true)
    } else {
        false
    };
    saved.timer_resolution_active = timer_active;

    if gb.high_process_priority
        && let Some((_, pid, _, _)) = &matched_game
    {
        let _ = set_process_high_priority(*pid);
    }

    let target_hz = matched_game
        .as_ref()
        .and_then(|(idx, _, _, _)| gb.games.get(*idx).and_then(|g| g.custom_refresh_hz))
        .or(gb.target_refresh_hz);
    if let Some(hz) = target_hz {
        let _ = set_refresh_rate(hz);
    }

    if gb.apply_gamer_true_color {
        let gamer_disp = DisplayConfig {
            true_color_preset: TrueColorPreset::Gamer,
            ..cfg.display.clone()
        };
        let _ = apply_true_color(&gamer_disp);
    }

    let stopped_services = if gb.stop_non_essential_services {
        pause_windows_services(&gb.non_essential_services)
    } else {
        Vec::new()
    };
    let stopped_services_count = stopped_services.len();
    saved.stopped_services = stopped_services;

    let closed_apps_count = if gb.close_background_apps {
        close_background_processes(&gb.background_apps, procs)
    } else {
        0
    };

    let auto_hud = if gb.auto_show_hud && !cfg.hud.visible {
        Some(true)
    } else {
        None
    };

    let mut applied_changes: Vec<String> = Vec::new();
    if !ctrl.read_only && (gb.ec_extreme_performance || gb.ec_apply_fan_profile) {
        let mut parts = Vec::new();
        if gb.ec_extreme_performance {
            parts.push("EC Extreme".to_string());
        }
        if gb.ec_apply_fan_profile {
            let prof_idx = matched_game
                .as_ref()
                .and_then(|(idx, _, _, _)| gb.games.get(*idx).and_then(|g| g.custom_fan_profile))
                .unwrap_or(gb.ec_fan_profile_index);
            if let Some(p) = cfg.cpu_profiles.get(prof_idx) {
                parts.push(format!("Ventole {}", p.name));
            }
        }
        if gb.ec_cooler_boost {
            parts.push("Cooler Boost".to_string());
        }
        if !parts.is_empty() {
            applied_changes.push(parts.join(" · "));
        }
    }
    if power_switched || gb.disable_cpu_core_parking || gb.cpu_turbo_aggressive {
        let mut parts = Vec::new();
        if power_switched {
            parts.push("Piano Ultimate");
        }
        if gb.disable_cpu_core_parking {
            parts.push("CPU Unpark");
        }
        if gb.cpu_turbo_aggressive {
            parts.push("Turbo Max");
        }
        applied_changes.push(parts.join(" · "));
    }
    if timer_active || target_hz.is_some() {
        let mut parts = Vec::new();
        if timer_active {
            parts.push("Timer 0.5 ms".to_string());
        }
        if let Some(hz) = target_hz {
            parts.push(format!("Display {hz} Hz"));
        }
        applied_changes.push(parts.join(" · "));
    }
    if stopped_services_count > 0 || closed_apps_count > 0 {
        applied_changes.push(format!(
            "{stopped_services_count} servizi in pausa · {closed_apps_count} app chiuse"
        ));
    }
    applied_changes.truncate(4);

    let (manual_boost, g_name, g_exe, g_pid) = match matched_game {
        Some((idx, pid, name, exe)) => {
            if let Some(entry) = cfg.game_booster.games.get_mut(idx) {
                entry.times_boosted = entry.times_boosted.saturating_add(1);
                entry.last_ram_freed_mb = freed_mb;
            }
            (false, Some(name), Some(exe), Some(pid))
        }
        None => (true, Some("Boost Manuale".into()), None, None),
    };

    cfg.game_booster.total_boosts = cfg.game_booster.total_boosts.saturating_add(1);
    cfg.game_booster.total_ram_freed_mb =
        cfg.game_booster.total_ram_freed_mb.saturating_add(freed_mb);

    let title = g_name.as_deref().unwrap_or("Gaming");
    let summary = format!(
        "Gaming Boost attivo: {title} · -{freed_mb} MB RAM · {} servizi in pausa",
        stopped_services_count
    );

    let next_seq = status_slot.boost_seq.wrapping_add(1);
    let kept_restore_seq = status_slot.restore_seq;
    *status_slot = GameBoostStatus {
        active: true,
        manual_boost,
        active_game_name: g_name,
        active_game_exe: g_exe,
        active_game_pid: g_pid,
        last_ram_freed_mb: freed_mb,
        stopped_services_count,
        closed_apps_count,
        power_plan_switched: power_switched,
        timer_05ms_active: timer_active,
        started_at_epoch_s: Some(chrono::Utc::now().timestamp()),
        summary: summary.clone(),
        boost_seq: next_seq,
        restore_seq: kept_restore_seq,
        total_boosts: cfg.game_booster.total_boosts,
        total_ram_freed_mb: cfg.game_booster.total_ram_freed_mb,
        applied_changes,
    };
    *saved_slot = Some(saved);

    if let Ok(mut st) = shared.write() {
        st.game_boost = status_slot.clone();
        st.last_status = summary;
        st.last_error = None;
        if let Some(v) = auto_hud {
            st.auto_hud_override = Some(v);
        }
    }
}

fn restore_game_boost(
    ctrl: &MsiController,
    cfg: &AppConfig,
    saved: SavedPreBoostState,
    shared: &Arc<RwLock<SharedRuntimeState>>,
    status_slot: &mut GameBoostStatus,
) {
    // 1. Ripristino immediato hardware EC, timer kernel 0.5ms e refresh rate
    if saved.timer_resolution_active {
        let _ = set_high_precision_timer(false);
    }
    if !ctrl.read_only {
        if saved.applied_ec_perf
            && let Some(pm) = saved.prev_perf_mode
        {
            let _ = ctrl.set_perf_mode(pm);
        }
        if saved.applied_ec_fan {
            if let Some(ref p) = saved.prev_cpu_profile {
                let _ = ctrl.write_fan_profile(p, false);
            }
            if ctrl.spec.has_dgpu_fan
                && let Some(ref p) = saved.prev_gpu_profile
            {
                let _ = ctrl.write_fan_profile(p, true);
            }
            if let Some(fm) = saved.prev_fan_mode {
                let _ = ctrl.set_fan_mode(fm);
            }
        }
        if saved.applied_ec_cb {
            let _ = ctrl.set_cooler_boost(saved.prev_cooler_boost);
        }
    }
    if let Some(hz) = saved.prev_refresh_hz {
        let _ = set_refresh_rate(hz);
    }
    if cfg.game_booster.apply_gamer_true_color
        && let Some(ref disp) = saved.prev_display_cfg
    {
        let _ = apply_true_color(disp);
    }

    // 2. Ripristino piano energetico, CPU parking e riavvio asincrono dei servizi messi in pausa
    if cfg.game_booster.disable_cpu_core_parking {
        set_cpu_core_parking_min(saved.prev_core_parking_ac.unwrap_or(10));
    }
    if cfg.game_booster.cpu_turbo_aggressive {
        let _ = set_cpu_turbo_mode(
            saved
                .prev_cpu_turbo_ac
                .unwrap_or(CpuTurboMode::EfficientAggressive),
        );
    }
    if let Some(ref guid) = saved.prev_power_plan_guid {
        restore_power_plan(guid);
    }
    if !saved.stopped_services.is_empty() {
        restore_windows_services(&saved.stopped_services);
    }

    let preserved_seq = status_slot.boost_seq;
    let next_restore_seq = status_slot.restore_seq.wrapping_add(1);
    let preserved_boosts = status_slot.total_boosts;
    let preserved_ram = status_slot.total_ram_freed_mb;
    let mut restored_items = vec!["Profilo EC e ventole ripristinati".to_string()];
    if !saved.stopped_services.is_empty() || saved.prev_power_plan_guid.is_some() {
        restored_items.push(format!(
            "Piano energetico · {} servizi riavviati",
            saved.stopped_services.len()
        ));
    }
    if saved.timer_resolution_active {
        restored_items.push("Timer Kernel ripristinato".to_string());
    }
    *status_slot = GameBoostStatus {
        active_game_name: status_slot.active_game_name.clone(),
        boost_seq: preserved_seq,
        restore_seq: next_restore_seq,
        total_boosts: preserved_boosts,
        total_ram_freed_mb: preserved_ram,
        applied_changes: restored_items,
        ..Default::default()
    };
    if let Ok(mut st) = shared.write() {
        st.game_boost = status_slot.clone();
        st.last_status = "Modalità Gaming terminata: sistema ripristinato".into();
        if cfg.game_booster.auto_show_hud {
            st.auto_hud_override = Some(saved.hud_was_visible);
        }
    }
}

fn apply_config_to_ec(
    ctrl: &MsiController,
    cfg: &AppConfig,
    shared: &Arc<RwLock<SharedRuntimeState>>,
) {
    let mut err: Option<String> = None;
    if let Some(cpu_prof) = cfg.cpu_profiles.get(cfg.active_cpu_profile) {
        if let Err(e) = ctrl.write_fan_profile(cpu_prof, false) {
            err = Some(e.to_string());
        }
    }
    if ctrl.spec.has_dgpu_fan {
        if let Some(gpu_prof) = cfg.gpu_profiles.get(cfg.active_gpu_profile) {
            if let Err(e) = ctrl.write_fan_profile(gpu_prof, true) {
                err = Some(e.to_string());
            }
        }
    }
    if let Err(e) = ctrl.set_fan_mode(cfg.fan_mode) {
        err = Some(e.to_string());
    }
    if let Err(e) = ctrl.set_perf_mode(cfg.perf_mode) {
        err = Some(e.to_string());
    }
    if let Err(e) = ctrl.set_charge_limit(cfg.charge_limit_pct) {
        err = Some(e.to_string());
    }
    if let Err(e) = ctrl.set_fn_win_swap(cfg.fn_win_swap) {
        err = Some(e.to_string());
    }

    if let Ok(mut st) = shared.write() {
        if let Some(e) = err {
            st.last_error = Some(e);
        } else {
            st.last_status = "Configurazione completa applicata sull'EC".into();
            st.last_error = None;
        }
    }
}
