use crate::i18n::Strings;
use crate::power_events::spawn_wake_listener;
use crate::theme::{apply_theme, badge, configure_fonts, Palette};
use crate::tray::{TrayController, TrayMenuIds};
use crate::views::automation::draw_automation;
use crate::views::boost_popup::{show_boost_popup_viewport, BoostPopupState};
use crate::views::dashboard::draw_dashboard;
use crate::views::display_rgb::{draw_display_rgb, DisplayRgbViewState};
use crate::views::ec_inspector::{draw_ec_inspector, EcInspectorState};
use crate::views::fans::{draw_fans, FanViewState};
use crate::views::gaming::{draw_gaming, GamingViewState};
use crate::views::hardware::draw_hardware;
use crate::views::hud_overlay::NativeOverlayManager;
use crate::views::overlay_settings::draw_overlay_settings;
use crate::views::performance::draw_performance;
use crate::views::settings::{draw_settings, SettingsViewState};
use crate::widgets::animated_fan::FanAnimState;
use crate::widgets::icons::{draw_icon, Icon};
use crate::worker::{spawn_worker, SharedRuntimeState, WorkerCommand};
use eframe::egui::{self, Color32, CornerRadius, Margin, Rect, Sense, Stroke, Vec2};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use msi_ec_core::modules::memory::trim_current_process_memory;
use msi_ec_core::safety::SingleInstanceGuard;
use msi_ec_core::AppConfig;
use std::collections::VecDeque;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Dashboard,
    Gaming,
    Fans,
    Performance,
    Hardware,
    Automation,
    DisplayRgb,
    Overlay,
    EcInspector,
    Settings,
}

impl NavTab {
    fn as_str(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Gaming => "Gaming",
            Self::Fans => "Fans",
            Self::Performance => "Performance",
            Self::Hardware => "Hardware",
            Self::Automation => "Automation",
            Self::DisplayRgb => "DisplayRgb",
            Self::Overlay => "Overlay",
            Self::EcInspector => "EcInspector",
            Self::Settings => "Settings",
        }
    }

    fn from_str_name(s: &str) -> Self {
        match s {
            "Gaming" => Self::Gaming,
            "Fans" => Self::Fans,
            "Performance" => Self::Performance,
            "Hardware" => Self::Hardware,
            "Automation" => Self::Automation,
            "DisplayRgb" => Self::DisplayRgb,
            "Overlay" => Self::Overlay,
            "EcInspector" => Self::EcInspector,
            "Settings" => Self::Settings,
            _ => Self::Dashboard,
        }
    }

    /// Una scheda legata a un modulo opzionale è raggiungibile solo se il modulo è attivo
    /// (altrimenti la sua voce non compare nella sidebar).
    fn is_available(self, cfg: &AppConfig) -> bool {
        let m = &cfg.modules;
        match self {
            Self::Automation => m.smart_scenario,
            Self::DisplayRgb => m.display_control || m.rgb_keyboard,
            Self::Overlay => m.hud_overlay || m.crosshair,
            Self::EcInspector => m.ec_inspector,
            _ => true,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct HotkeyIds {
    cb: Option<u32>,
    prof: Option<u32>,
    hud: Option<u32>,
    lock: Option<u32>,
}

#[derive(Default, Clone)]
pub struct HotkeyStatus {
    pub cb_ok: bool,
    pub prof_ok: bool,
    pub hud_ok: bool,
    pub lock_ok: bool,
}

pub struct MsiControlApp {
    cfg: AppConfig,
    tab: NavTab,
    tx: Sender<WorkerCommand>,
    has_new_sample: Arc<AtomicBool>,
    shared: Arc<RwLock<SharedRuntimeState>>,
    tray: Option<TrayController>,
    window_visible: Arc<AtomicBool>,
    allow_real_close: bool,
    quit_started: bool,
    _instance_guard: Arc<SingleInstanceGuard>,

    hotkey_mgr: Option<GlobalHotKeyManager>,
    hotkey_ids: Arc<RwLock<HotkeyIds>>,
    hotkey_status: HotkeyStatus,
    disable_cb_on_exit: Arc<AtomicBool>,
    pending_quit: Arc<AtomicBool>,
    pending_toggle_hud: Arc<AtomicBool>,
    pending_toggle_hud_lock: Arc<AtomicBool>,

    cpu_fan_anim: FanAnimState,
    gpu_fan_anim: FanAnimState,
    last_frame_time: Instant,

    cpu_hist: VecDeque<f32>,
    gpu_hist: VecDeque<f32>,
    rpm_cpu_hist: VecDeque<f32>,
    rpm_gpu_hist: VecDeque<f32>,

    fan_state: FanViewState,
    gaming_state: GamingViewState,
    display_rgb_state: DisplayRgbViewState,
    ec_state: EcInspectorState,
    settings_state: SettingsViewState,
    logo_tex: egui::TextureHandle,

    last_saved_toml: String,
    last_autosave_check: Instant,
    last_boost_seq: u64,
    last_restore_seq: u64,
    boost_popup: Option<BoostPopupState>,
    popup_woke_hidden_root: bool,
    native_overlay: NativeOverlayManager,
}

impl MsiControlApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start_minimized: bool,
        instance_guard: SingleInstanceGuard,
    ) -> Self {
        configure_fonts(&cc.egui_ctx);

        let cfg = AppConfig::load_or_default(&AppConfig::default_path());
        let wake_flag = Arc::new(AtomicBool::new(false));
        let window_visible = Arc::new(AtomicBool::new(!start_minimized));
        spawn_wake_listener(Arc::clone(&wake_flag));

        let (tx, has_new_sample, shared) = spawn_worker(
            cfg.clone(),
            wake_flag,
            Arc::clone(&window_visible),
            cc.egui_ctx.clone(),
        );
        let tray = TrayController::create();
        let tray_ids = tray.as_ref().map(|t| t.menu_ids());
        let instance_guard = Arc::new(instance_guard);
        let hotkey_ids = Arc::new(RwLock::new(HotkeyIds::default()));
        let pending_quit = Arc::new(AtomicBool::new(false));
        let pending_toggle_hud = Arc::new(AtomicBool::new(false));
        let pending_toggle_hud_lock = Arc::new(AtomicBool::new(false));

        let last_saved_toml = serde_json::to_string(&cfg).unwrap_or_default();
        let initial_tab = NavTab::from_str_name(&cfg.last_tab);
        let logo_rgba = include_bytes!("../../../assets/app_icon_64.rgba");
        let logo_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], logo_rgba);
        let logo_tex = cc.egui_ctx.load_texture(
            "msi_app_logo",
            logo_img,
            egui::TextureOptions::LINEAR,
        );

        let mut app = Self {
            cfg,
            tab: initial_tab,
            tx: tx.clone(),
            has_new_sample,
            shared: Arc::clone(&shared),
            tray,
            window_visible: Arc::clone(&window_visible),
            allow_real_close: false,
            quit_started: false,
            _instance_guard: Arc::clone(&instance_guard),
            hotkey_mgr: GlobalHotKeyManager::new().ok(),
            hotkey_ids: Arc::clone(&hotkey_ids),
            hotkey_status: HotkeyStatus::default(),
            disable_cb_on_exit: Arc::new(AtomicBool::new(false)),
            pending_quit: Arc::clone(&pending_quit),
            pending_toggle_hud: Arc::clone(&pending_toggle_hud),
            pending_toggle_hud_lock: Arc::clone(&pending_toggle_hud_lock),
            cpu_fan_anim: FanAnimState::default(),
            gpu_fan_anim: FanAnimState::default(),
            last_frame_time: Instant::now(),
            cpu_hist: VecDeque::with_capacity(120),
            gpu_hist: VecDeque::with_capacity(120),
            rpm_cpu_hist: VecDeque::with_capacity(120),
            rpm_gpu_hist: VecDeque::with_capacity(120),
            fan_state: FanViewState::default(),
            gaming_state: GamingViewState::default(),
            display_rgb_state: DisplayRgbViewState::default(),
            ec_state: EcInspectorState::default(),
            settings_state: SettingsViewState::default(),
            logo_tex,
            last_saved_toml,
            last_autosave_check: Instant::now(),
            last_boost_seq: 0,
            last_restore_seq: 0,
            boost_popup: None,
            popup_woke_hidden_root: false,
            native_overlay: NativeOverlayManager::spawn(),
        };
        app.disable_cb_on_exit
            .store(app.cfg.disable_cooler_boost_on_exit, Ordering::SeqCst);
        app.rebind_hotkeys();
        spawn_tray_hotkey_bridge(
            cc.egui_ctx.clone(),
            tx,
            shared,
            tray_ids,
            hotkey_ids,
            instance_guard,
            window_visible,
            pending_quit,
            pending_toggle_hud,
            pending_toggle_hud_lock,
            Arc::clone(&app.disable_cb_on_exit),
        );
        app
    }

    fn rebind_hotkeys(&mut self) {
        self.hotkey_mgr = GlobalHotKeyManager::new().ok();
        let mut ids = HotkeyIds::default();
        let mut status = HotkeyStatus::default();

        if let Some(ref mgr) = self.hotkey_mgr {
            if let Ok(hk) = HotKey::from_str(&self.cfg.hotkeys.toggle_cooler_boost)
                && mgr.register(hk).is_ok()
            {
                ids.cb = Some(hk.id());
                status.cb_ok = true;
            }
            if let Ok(hk) = HotKey::from_str(&self.cfg.hotkeys.cycle_fan_profile)
                && mgr.register(hk).is_ok()
            {
                ids.prof = Some(hk.id());
                status.prof_ok = true;
            }
            if let Ok(hk) = HotKey::from_str(&self.cfg.hotkeys.toggle_hud)
                && mgr.register(hk).is_ok()
            {
                ids.hud = Some(hk.id());
                status.hud_ok = true;
            }
            if let Ok(hk) = HotKey::from_str(&self.cfg.hotkeys.toggle_hud_lock)
                && mgr.register(hk).is_ok()
            {
                ids.lock = Some(hk.id());
                status.lock_ok = true;
            }
        }
        self.hotkey_status = status;
        if let Ok(mut guard) = self.hotkey_ids.write() {
            *guard = ids;
        }
    }

    fn maybe_autosave(&mut self, force: bool) {
        if !force && self.last_autosave_check.elapsed() < Duration::from_millis(600) {
            return;
        }
        self.last_autosave_check = Instant::now();
        if let Ok(cur) = serde_json::to_string(&self.cfg)
            && cur != self.last_saved_toml
            && self.cfg.save(&AppConfig::default_path()).is_ok()
        {
            self.last_saved_toml = cur;
        }
    }

    fn quit_cleanly(&mut self, ctx: &egui::Context) {
        if self.quit_started {
            return;
        }
        self.quit_started = true;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let _ = self.tx.send(WorkerCommand::Shutdown {
            disable_cooler_boost: self.cfg.disable_cooler_boost_on_exit,
            ack: ack_tx,
        });
        let _ = ack_rx.recv_timeout(Duration::from_millis(1500));
        self.maybe_autosave(true);
        self.native_overlay.shutdown();
        // Drop immediato dell'icona Tray così non restano icone fantasma su Windows!
        self.tray = None;
        self.allow_real_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn push_history(&mut self, st: &SharedRuntimeState) {
        let push_cap = |q: &mut VecDeque<f32>, v: f32| {
            if q.len() >= 120 {
                q.pop_front();
            }
            q.push_back(v);
        };
        let s = &st.snapshot;
        // Prima della prima lettura EC valida i valori sono 0: non vanno nei grafici.
        let skip_zero = |v: f32| s.ec_stale && v == 0.0;
        let mut push_ec = |q: &mut VecDeque<f32>, v: f32| {
            if !skip_zero(v) {
                push_cap(q, v);
            }
        };
        push_ec(&mut self.cpu_hist, s.cpu_temp_c as f32);
        let gt = if s.gpu_temp_c > 0 {
            s.gpu_temp_c as f32
        } else {
            s.gpu_extra.as_ref().map(|g| g.temp_c as f32).unwrap_or(0.0)
        };
        push_cap(&mut self.gpu_hist, gt);
        push_ec(&mut self.rpm_cpu_hist, s.fan_rpms.first().copied().unwrap_or(0) as f32);
        push_ec(&mut self.rpm_gpu_hist, s.fan_rpms.get(1).copied().unwrap_or(0) as f32);
    }
}

impl eframe::App for MsiControlApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dt = self.last_frame_time.elapsed().as_secs_f32().clamp(0.001_f32, 0.1_f32);
        self.last_frame_time = Instant::now();

        if self.pending_quit.load(Ordering::SeqCst) {
            self.quit_cleanly(ctx);
            return;
        }
        if self.pending_toggle_hud.swap(false, Ordering::SeqCst) {
            self.cfg.hud.visible = !self.cfg.hud.visible;
            let _ = self.tx.send(WorkerCommand::UpdateConfig(self.cfg.clone()));
        }
        if self.pending_toggle_hud_lock.swap(false, Ordering::SeqCst) {
            self.cfg.hud.click_through = !self.cfg.hud.click_through;
            let _ = self.tx.send(WorkerCommand::UpdateConfig(self.cfg.clone()));
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            if self.cfg.minimize_to_tray && !self.allow_real_close && !self.pending_quit.load(Ordering::SeqCst) {
                self.maybe_autosave(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.window_visible.store(false, Ordering::SeqCst);
                win32_set_window_visible(false);
                trim_current_process_memory();
            } else {
                self.quit_cleanly(ctx);
                return;
            }
        }

        let got_new_sample = self.has_new_sample.swap(false, Ordering::Acquire);

        let st_snapshot = self.shared.read().unwrap_or_else(|e| e.into_inner()).clone();
        if st_snapshot.auto_hud_override.is_some()
            || st_snapshot.active_cpu_profile_override.is_some()
            || st_snapshot.active_gpu_profile_override.is_some()
            || st_snapshot.perf_mode_override.is_some()
            || st_snapshot.backend_override.is_some()
        {
            if let Some(hud_ov) = st_snapshot.auto_hud_override {
                self.cfg.hud.visible = hud_ov;
            }
            if let Some(cpu_idx) = st_snapshot.active_cpu_profile_override {
                self.cfg.active_cpu_profile = cpu_idx;
            }
            if let Some(gpu_idx) = st_snapshot.active_gpu_profile_override {
                self.cfg.active_gpu_profile = gpu_idx;
            }
            if let Some(pm) = st_snapshot.perf_mode_override {
                self.cfg.perf_mode = pm;
            }
            if let Some(kind) = st_snapshot.backend_override {
                self.cfg.backend = kind;
            }
            if let Ok(mut w) = self.shared.write() {
                w.auto_hud_override = None;
                w.active_cpu_profile_override = None;
                w.active_gpu_profile_override = None;
                w.perf_mode_override = None;
                w.backend_override = None;
            }
        }
        self.disable_cb_on_exit
            .store(self.cfg.disable_cooler_boost_on_exit, Ordering::Relaxed);
        if st_snapshot.game_boost.boost_seq != self.last_boost_seq {
            self.last_boost_seq = st_snapshot.game_boost.boost_seq;
            self.cfg.game_booster.total_boosts = st_snapshot.game_boost.total_boosts;
            self.cfg.game_booster.total_ram_freed_mb = st_snapshot.game_boost.total_ram_freed_mb;
            if let Some(ref exe) = st_snapshot.game_boost.active_game_exe
                && let Some(entry) = self
                    .cfg
                    .game_booster
                    .games
                    .iter_mut()
                    .find(|g| g.exe_name.eq_ignore_ascii_case(exe))
            {
                entry.times_boosted = entry.times_boosted.saturating_add(1);
                entry.last_ram_freed_mb = st_snapshot.game_boost.last_ram_freed_mb;
            }
            if self.cfg.game_booster.show_boost_popup {
                self.boost_popup = Some(BoostPopupState {
                    started_at: Instant::now(),
                    duration_secs: 5.5,
                    is_restore: false,
                    title: st_snapshot
                        .game_boost
                        .active_game_name
                        .clone()
                        .unwrap_or_else(|| "Gaming Boost".into()),
                    ram_freed_mb: st_snapshot.game_boost.last_ram_freed_mb,
                    changes: st_snapshot.game_boost.applied_changes.clone(),
                });
            }
        }
        if st_snapshot.game_boost.restore_seq != self.last_restore_seq {
            self.last_restore_seq = st_snapshot.game_boost.restore_seq;
            if self.cfg.game_booster.show_boost_popup {
                self.boost_popup = Some(BoostPopupState {
                    started_at: Instant::now(),
                    duration_secs: 3.8,
                    is_restore: true,
                    title: st_snapshot
                        .game_boost
                        .active_game_name
                        .clone()
                        .unwrap_or_else(|| "Sessione Gaming".into()),
                    ram_freed_mb: 0,
                    changes: st_snapshot.game_boost.applied_changes.clone(),
                });
            }
        }
        if got_new_sample {
            self.push_history(&st_snapshot);
            if let Some(ref tray) = self.tray {
                tray.update_tooltip(
                    st_snapshot.snapshot.cpu_temp_c,
                    st_snapshot.snapshot.gpu_temp_c,
                    st_snapshot.snapshot.fan_rpms.first().copied().unwrap_or(0),
                    st_snapshot.snapshot.cooler_boost,
                );
            }
        }

        let p_popup = Palette::from_mode(self.cfg.theme);
        let popup_active = show_boost_popup_viewport(ctx, &mut self.boost_popup, &p_popup);
        self.native_overlay.sync(&mut self.cfg, &st_snapshot.snapshot);
        let overlay_active = popup_active;

        if !self.window_visible.load(Ordering::Relaxed) {
            if overlay_active && !self.popup_woke_hidden_root {
                self.popup_woke_hidden_root = true;
                win32_park_hidden_for_popup(true);
            } else if !overlay_active && self.popup_woke_hidden_root {
                self.popup_woke_hidden_root = false;
                win32_park_hidden_for_popup(false);
            }
            ctx.request_repaint_after(Duration::from_millis(if popup_active {
                16
            } else {
                350
            }));
            return;
        }
        if self.popup_woke_hidden_root {
            self.popup_woke_hidden_root = false;
            win32_park_hidden_for_popup(false);
            win32_set_window_visible(true);
        }

        let p = apply_theme(ctx, self.cfg.theme);
        let tr = Strings::get(self.cfg.language);

        if !self.tab.is_available(&self.cfg) {
            self.tab = NavTab::Dashboard;
        }

        let cpu_rpm = st_snapshot.snapshot.fan_rpms.first().copied().unwrap_or(0);
        let gpu_rpm = st_snapshot.snapshot.fan_rpms.get(1).copied().unwrap_or(0);
        let anim_cpu = self.cpu_fan_anim.step(cpu_rpm, st_snapshot.snapshot.cooler_boost, dt);
        let anim_gpu = self.gpu_fan_anim.step(gpu_rpm, st_snapshot.snapshot.cooler_boost, dt);

        egui::SidePanel::left("msi_sidebar")
            .exact_width(226.0)
            .frame(
                egui::Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.image((self.logo_tex.id(), Vec2::splat(34.0)));
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("MSI CONTROL").size(16.0).strong().color(p.text_primary));
                        ui.label(egui::RichText::new("DEBLOATED EDITION").size(9.5).color(p.crimson));
                    });
                });
                ui.add_space(16.0);

                sidebar_nav_item(ui, &mut self.tab, NavTab::Dashboard, Icon::Dashboard, tr.nav_dashboard, false, &p);
                sidebar_nav_item(
                    ui,
                    &mut self.tab,
                    NavTab::Gaming,
                    Icon::Gamepad,
                    tr.nav_gaming,
                    st_snapshot.game_boost.active,
                    &p,
                );
                sidebar_nav_item(ui, &mut self.tab, NavTab::Fans, Icon::Fan, tr.nav_fans, false, &p);
                sidebar_nav_item(ui, &mut self.tab, NavTab::Performance, Icon::Bolt, tr.nav_perf, false, &p);
                sidebar_nav_item(ui, &mut self.tab, NavTab::Hardware, Icon::Chip, tr.nav_hardware, false, &p);

                let has_extras = self.cfg.modules.smart_scenario
                    || self.cfg.modules.display_control
                    || self.cfg.modules.rgb_keyboard
                    || self.cfg.modules.hud_overlay
                    || self.cfg.modules.crosshair
                    || self.cfg.modules.ec_inspector;
                if has_extras {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("MODULI ATTIVI").size(10.0).strong().color(p.text_secondary));
                    ui.add_space(4.0);
                }

                if self.cfg.modules.smart_scenario {
                    sidebar_nav_item(ui, &mut self.tab, NavTab::Automation, Icon::Sparkles, tr.nav_automation, false, &p);
                }
                if self.cfg.modules.display_control || self.cfg.modules.rgb_keyboard {
                    sidebar_nav_item(ui, &mut self.tab, NavTab::DisplayRgb, Icon::Monitor, tr.nav_display_rgb, false, &p);
                }
                if self.cfg.modules.hud_overlay || self.cfg.modules.crosshair {
                    sidebar_nav_item(ui, &mut self.tab, NavTab::Overlay, Icon::Hud, tr.nav_overlay, false, &p);
                }
                if self.cfg.modules.ec_inspector {
                    sidebar_nav_item(ui, &mut self.tab, NavTab::EcInspector, Icon::Chip, tr.nav_ec_inspector, false, &p);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    egui::Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            let dot_col = if st_snapshot.backend_kind == msi_ec_core::BackendKind::Mock {
                                p.cyan
                            } else if st_snapshot.read_only || !self.cfg.ec_live_polling {
                                p.amber
                            } else {
                                p.emerald
                            };
                            ui.horizontal(|ui| {
                                let (d_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(d_rect.center(), 3.5, dot_col);
                                ui.label(egui::RichText::new(&st_snapshot.backend_name).size(11.0).strong().color(p.cyan));
                            });
                            ui.label(
                                egui::RichText::new(format!("v{} · {}", env!("CARGO_PKG_VERSION"), st_snapshot.spec.generation))
                                    .size(10.0)
                                    .color(p.text_secondary),
                            );
                        });
                    ui.add_space(8.0);
                    sidebar_nav_item(ui, &mut self.tab, NavTab::Settings, Icon::Settings, tr.nav_settings, false, &p);
                });
            });

        let mut request_exit = false;
        let mut rebind_hotkeys = false;
        let mut preview_boost_popup = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                let page_title = match self.tab {
                    NavTab::Dashboard => tr.nav_dashboard,
                    NavTab::Gaming => tr.nav_gaming,
                    NavTab::Fans => tr.nav_fans,
                    NavTab::Performance => tr.nav_perf,
                    NavTab::Hardware => tr.nav_hardware,
                    NavTab::Automation => tr.nav_automation,
                    NavTab::DisplayRgb => tr.nav_display_rgb,
                    NavTab::Overlay => tr.nav_overlay,
                    NavTab::EcInspector => tr.nav_ec_inspector,
                    NavTab::Settings => tr.nav_settings,
                };

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(page_title).size(20.0).strong().color(p.text_primary));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&st_snapshot.spec.model_name).size(11.5).color(p.text_secondary));
                            badge(ui, &format!("EC {}", st_snapshot.firmware.version), p.cyan);
                            if st_snapshot.read_only {
                                badge(ui, tr.read_only_badge, p.amber);
                            }
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cb_on = st_snapshot.snapshot.cooler_boost;
                        let cb_btn = egui::Button::new(
                            egui::RichText::new(if cb_on { "Cooler Boost ON" } else { "Cooler Boost" })
                                .size(12.5)
                                .strong()
                                .color(if cb_on { Color32::WHITE } else { p.text_primary }),
                        )
                        .fill(if cb_on { p.crimson } else { p.bg_card_elevated })
                        .stroke(Stroke::new(1.0_f32, if cb_on { p.crimson } else { p.border_subtle }))
                        .corner_radius(CornerRadius::same(20));
                        let cb_resp = ui
                            .add_enabled(!st_snapshot.read_only, cb_btn)
                            .on_hover_text("Ventole al massimo finché non lo disattivi.")
                            .on_disabled_hover_text("Modalità Sola Lettura attiva: disattivala in Impostazioni per scrivere sull'EC.");
                        if cb_resp.clicked() {
                            let _ = self.tx.send(WorkerCommand::SetCoolerBoost(!cb_on));
                        }

                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Libera RAM").size(12.0).strong().color(p.cyan))
                                    .fill(p.bg_card_elevated)
                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                    .corner_radius(CornerRadius::same(20)),
                            )
                            .clicked()
                        {
                            let _ = self.tx.send(WorkerCommand::FreeMemory);
                        }

                        let (status_txt, status_col) = if let Some(err) = &st_snapshot.last_error {
                            (err.as_str(), p.crimson)
                        } else {
                            (st_snapshot.last_status.as_str(), p.text_secondary)
                        };
                        if !status_txt.is_empty() {
                            ui.allocate_ui_with_layout(
                                Vec2::new(260.0, 26.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(status_txt).size(11.5).color(status_col),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(status_txt);
                                },
                            );
                        }
                    });
                });

                ui.add_space(14.0);

                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    NavTab::Dashboard => draw_dashboard(
                        ui,
                        &mut self.cfg,
                        &st_snapshot,
                        &self.cpu_fan_anim,
                        &self.gpu_fan_anim,
                        &self.cpu_hist,
                        &self.gpu_hist,
                        &self.rpm_cpu_hist,
                        &self.rpm_gpu_hist,
                        &self.tx,
                        &mut request_exit,
                        &p,
                    ),
                    NavTab::Gaming => draw_gaming(
                        ui,
                        &mut self.cfg,
                        &st_snapshot,
                        &mut self.gaming_state,
                        &self.tx,
                        &mut preview_boost_popup,
                        &p,
                    ),
                    NavTab::Fans => draw_fans(ui, &mut self.cfg, &st_snapshot, &mut self.fan_state, &self.tx, &p),
                    NavTab::Performance => draw_performance(ui, &mut self.cfg, &st_snapshot, &self.tx, &p),
                    NavTab::Hardware => draw_hardware(
                        ui,
                        &mut self.cfg,
                        &st_snapshot,
                        &self.hotkey_status,
                        &self.tx,
                        &mut rebind_hotkeys,
                        &p,
                    ),
                    NavTab::Automation => {
                        let mut go_gaming = false;
                        draw_automation(
                            ui,
                            &mut self.cfg,
                            &st_snapshot,
                            &self.tx,
                            &mut go_gaming,
                            &p,
                        );
                        if go_gaming {
                            self.tab = NavTab::Gaming;
                        }
                    }
                    NavTab::DisplayRgb => draw_display_rgb(ui, &mut self.cfg, &st_snapshot, &mut self.display_rgb_state, &self.tx, &p),
                    NavTab::Overlay => draw_overlay_settings(ui, &mut self.cfg, &st_snapshot, &self.tx, &p),
                    NavTab::EcInspector => draw_ec_inspector(ui, &st_snapshot, &mut self.ec_state, &self.tx, &p),
                    NavTab::Settings => draw_settings(ui, &mut self.cfg, &st_snapshot, &mut self.settings_state, &self.tx, &p),
                });
            });

        if rebind_hotkeys {
            self.rebind_hotkeys();
        }
        if preview_boost_popup {
            self.boost_popup = Some(BoostPopupState {
                started_at: Instant::now(),
                duration_secs: 5.5,
                is_restore: false,
                title: st_snapshot
                    .game_boost
                    .active_game_name
                    .clone()
                    .unwrap_or_else(|| "Anteprima Gaming Boost".into()),
                ram_freed_mb: st_snapshot.game_boost.last_ram_freed_mb.max(1840),
                changes: if st_snapshot.game_boost.applied_changes.is_empty() {
                    vec![
                        "EC Extreme · Ventole Gaming".into(),
                        "Piano Ultimate · CPU Unpark".into(),
                        "Timer 0.5 ms · Display 144 Hz".into(),
                    ]
                } else {
                    st_snapshot.game_boost.applied_changes.clone()
                },
            });
        }
        if request_exit {
            self.quit_cleanly(ctx);
            return;
        }

        let cur_tab_str = self.tab.as_str();
        if self.cfg.last_tab != cur_tab_str {
            self.cfg.last_tab = cur_tab_str.to_string();
        }
        self.maybe_autosave(false);

        if self.fan_state.dragging_idx.is_some() || ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint();
        } else if anim_cpu || anim_gpu {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

fn sidebar_nav_item(
    ui: &mut egui::Ui,
    current: &mut NavTab,
    tab: NavTab,
    icon: Icon,
    label: &str,
    live_dot: bool,
    p: &Palette,
) {
    let active = *current == tab;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let painter = ui.painter_at(rect);

    if active {
        painter.rect_filled(rect, CornerRadius::same(8), p.bg_card_elevated);
        let bar = Rect::from_min_size(
            egui::Pos2::new(rect.min.x + 2.0, rect.min.y + 7.0),
            Vec2::new(3.0, rect.height() - 14.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), p.crimson);
    } else if resp.hovered() {
        let hover_col = if p.is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 12)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 14)
        };
        painter.rect_filled(rect, CornerRadius::same(8), hover_col);
    }

    let icon_col = if active { p.crimson } else { p.text_secondary };
    let text_col = if active { p.text_primary } else { p.text_secondary };
    draw_icon(
        &painter,
        egui::Pos2::new(rect.min.x + 20.0, rect.center().y),
        16.0,
        icon,
        icon_col,
    );
    painter.text(
        egui::Pos2::new(rect.min.x + 38.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_col,
    );

    if live_dot {
        let dot_center = egui::Pos2::new(rect.max.x - 14.0, rect.center().y);
        painter.circle_filled(dot_center, 5.5, p.emerald.linear_multiply(0.28));
        painter.circle_filled(dot_center, 3.2, p.emerald);
    }

    if resp.clicked() {
        *current = tab;
    }
    ui.add_space(3.0);
}

#[allow(clippy::too_many_arguments)]
fn spawn_tray_hotkey_bridge(
    ctx: egui::Context,
    tx: Sender<WorkerCommand>,
    shared: Arc<RwLock<SharedRuntimeState>>,
    tray_ids: Option<TrayMenuIds>,
    hotkey_ids: Arc<RwLock<HotkeyIds>>,
    instance_guard: Arc<SingleInstanceGuard>,
    window_visible: Arc<AtomicBool>,
    pending_quit: Arc<AtomicBool>,
    pending_toggle_hud: Arc<AtomicBool>,
    pending_toggle_hud_lock: Arc<AtomicBool>,
    disable_cb_on_exit: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("tray-hotkey-bridge".into())
        .spawn(move || {
            let set_visible = |show: bool| {
                window_visible.store(show, Ordering::SeqCst);
                win32_set_window_visible(show);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(show));
                if show {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                } else {
                    trim_current_process_memory();
                }
                ctx.request_repaint();
            };

            let trigger_quit = || {
                pending_quit.store(true, Ordering::SeqCst);
                win32_post_close();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();

                let disable_cb = disable_cb_on_exit.load(Ordering::Relaxed);
                let tx_exit = tx.clone();
                let _ = std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2200));
                    let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
                    let _ = tx_exit.send(WorkerCommand::Shutdown {
                        disable_cooler_boost: disable_cb,
                        ack: ack_tx,
                    });
                    let _ = ack_rx.recv_timeout(Duration::from_millis(800));
                    std::process::exit(0);
                });
            };

            loop {
                if let Some(ref ids) = tray_ids {
                    while let Ok(ev) = MenuEvent::receiver().try_recv() {
                        if ev.id == ids.id_show {
                            let show = !window_visible.load(Ordering::SeqCst);
                            set_visible(show);
                        } else if ev.id == ids.id_game_boost {
                            let active = shared.read().map(|s| s.game_boost.active).unwrap_or(false);
                            if active {
                                let _ = tx.send(WorkerCommand::ManualGameRestore);
                            } else {
                                let _ = tx.send(WorkerCommand::ManualGameBoost);
                            }
                            ctx.request_repaint();
                        } else if ev.id == ids.id_cooler_boost {
                            let cb = shared.read().map(|s| s.snapshot.cooler_boost).unwrap_or(false);
                            let _ = tx.send(WorkerCommand::SetCoolerBoost(!cb));
                        } else if ev.id == ids.id_free_mem {
                            let _ = tx.send(WorkerCommand::FreeMemory);
                        } else if ev.id == ids.id_toggle_hud {
                            pending_toggle_hud.store(true, Ordering::SeqCst);
                            ctx.request_repaint();
                        } else if ev.id == ids.id_perf_extreme {
                            let _ = tx.send(WorkerCommand::SetPerfMode(msi_ec_core::PerfMode::Performance));
                        } else if ev.id == ids.id_perf_balanced {
                            let _ = tx.send(WorkerCommand::SetPerfMode(msi_ec_core::PerfMode::Balanced));
                        } else if ev.id == ids.id_perf_silent {
                            let _ = tx.send(WorkerCommand::SetPerfMode(msi_ec_core::PerfMode::Silent));
                        } else if ev.id == ids.id_perf_battery {
                            let _ = tx.send(WorkerCommand::SetPerfMode(msi_ec_core::PerfMode::MaxBattery));
                        } else if ev.id == ids.id_quit {
                            trigger_quit();
                            return;
                        }
                    }
                }

                while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                    match ev {
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                        | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        } => {
                            set_visible(true);
                        }
                        _ => {}
                    }
                }

                while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                    if ev.state == global_hotkey::HotKeyState::Pressed
                        && let Ok(ids) = hotkey_ids.read()
                    {
                        if Some(ev.id) == ids.cb {
                            let cb = shared.read().map(|s| s.snapshot.cooler_boost).unwrap_or(false);
                            let _ = tx.send(WorkerCommand::SetCoolerBoost(!cb));
                        } else if Some(ev.id) == ids.prof {
                            let _ = tx.send(WorkerCommand::CycleFanProfile);
                        } else if Some(ev.id) == ids.hud {
                            pending_toggle_hud.store(true, Ordering::SeqCst);
                            ctx.request_repaint();
                        } else if Some(ev.id) == ids.lock {
                            pending_toggle_hud_lock.store(true, Ordering::SeqCst);
                            ctx.request_repaint();
                        }
                    }
                }

                if instance_guard.poll_show_requested() {
                    set_visible(true);
                }
                if instance_guard.poll_quit_requested() {
                    trigger_quit();
                    return;
                }

                std::thread::sleep(Duration::from_millis(50));
            }
        });
}

#[cfg(windows)]
fn find_main_hwnd() -> windows::Win32::Foundation::HWND {
    use std::sync::atomic::AtomicIsize;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
    };

    static FOUND: AtomicIsize = AtomicIsize::new(0);
    FOUND.store(0, Ordering::SeqCst);

    unsafe extern "system" fn enum_cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == GetCurrentProcessId() {
                let mut buf = [0u16; 64];
                let len = GetWindowTextW(hwnd, &mut buf);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    if title == "MSI Control Center" {
                        FOUND.store(hwnd.0 as isize, Ordering::SeqCst);
                        return false.into();
                    }
                }
            }
        }
        true.into()
    }

    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(0));
    }
    HWND(FOUND.load(Ordering::SeqCst) as *mut std::ffi::c_void)
}

fn win32_set_window_visible(show: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
        };
        let hwnd = find_main_hwnd();
        if !hwnd.is_invalid() && !hwnd.0.is_null() {
            if show {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = show;
    }
}

fn win32_post_close() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        let hwnd = find_main_hwnd();
        if !hwnd.is_invalid() && !hwnd.0.is_null() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn win32_park_hidden_for_popup(park: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_NOACTIVATE,
            SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WS_EX_TOOLWINDOW,
        };
        let hwnd = find_main_hwnd();
        if hwnd.is_invalid() || hwnd.0.is_null() {
            return;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if park {
            SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0) as i32);
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
            SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_TOOLWINDOW.0) as i32);
            let _ = SetWindowPos(
                hwnd,
                None,
                160,
                100,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = park;
    }
}
