use crate::error::{MsiError, Result};
use crate::types::{BackendKind, FanMode, FanProfile, FanThreshold, PerfMode};
use directories::ProjectDirs;
use quick_xml::events::{BytesDecl, Event};
use quick_xml::{Reader, Writer};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    It,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Flag modulari: ogni funzionalità extra stile MSI Center è opt-in e a costo zero quando disabilitata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModuleFlags {
    pub hud_overlay: bool,
    pub fps_etw: bool,
    pub smart_scenario: bool,
    pub display_control: bool,
    pub rgb_keyboard: bool,
    pub power_extras: bool,
    pub ec_inspector: bool,
    pub crosshair: bool,
}

impl Default for ModuleFlags {
    fn default() -> Self {
        Self {
            hud_overlay: true,
            fps_etw: false,
            smart_scenario: false,
            display_control: false,
            rgb_keyboard: false,
            power_extras: false,
            ec_inspector: false,
            crosshair: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HudLayout {
    #[default]
    CompactBar,
    VerticalPanel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub visible: bool,
    pub click_through: bool,
    pub layout: HudLayout,
    pub opacity: f32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub show_fps: bool,
    pub show_frametime: bool,
    pub show_1pct_low: bool,
    pub show_cpu_temp: bool,
    pub show_cpu_load: bool,
    pub show_gpu_temp: bool,
    pub show_gpu_load_watt: bool,
    pub show_fan_rpms: bool,
    pub show_ram: bool,
    pub show_battery: bool,
    pub anticheat_blacklist: Vec<String>,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            visible: false,
            click_through: true,
            layout: HudLayout::CompactBar,
            opacity: 0.86,
            pos_x: 24.0,
            pos_y: 24.0,
            show_fps: true,
            show_frametime: true,
            show_1pct_low: true,
            show_cpu_temp: true,
            show_cpu_load: true,
            show_gpu_temp: true,
            show_gpu_load_watt: true,
            show_fan_rpms: true,
            show_ram: false,
            show_battery: false,
            anticheat_blacklist: vec![
                "EasyAntiCheat.exe".into(),
                "EasyAntiCheat_EOS.exe".into(),
                "vgc.exe".into(),
                "vgtray.exe".into(),
                "BEService.exe".into(),
                "RustClient.exe".into(),
                "VALORANT-Win64-Shipping.exe".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CrosshairConfig {
    pub enabled: bool,
    pub size: f32,
    pub thickness: f32,
    pub gap: f32,
    pub color_rgba: [u8; 4],
    pub show_center_dot: bool,
}

impl Default for CrosshairConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 10.0,
            thickness: 2.0,
            gap: 4.0,
            color_rgba: [56, 189, 248, 220],
            show_center_dot: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameRule {
    pub process_name: String,
    pub profile_index: usize,
    pub perf_mode: PerfMode,
    pub target_refresh_hz: Option<u32>,
    pub high_process_priority: bool,
    pub lock_win_key: bool,
    pub auto_show_hud: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartScenarioConfig {
    pub auto_power_switch: bool,
    pub ac_profile_index: usize,
    pub ac_perf_mode: PerfMode,
    pub battery_profile_index: usize,
    pub battery_perf_mode: PerfMode,
    pub battery_refresh_hz: Option<u32>,
    pub ac_refresh_hz: Option<u32>,
    pub game_rules: Vec<GameRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrueColorPreset {
    #[default]
    Default,
    Gamer,
    AntiBlue,
    Movie,
    Office,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    pub true_color_preset: TrueColorPreset,
    pub color_temp_k: u32,
    pub gamma: f32,
    pub brightness: f32,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            true_color_preset: TrueColorPreset::Default,
            color_temp_k: 6500,
            gamma: 1.0,
            brightness: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RgbEffect {
    #[default]
    Static,
    Breathing,
    Wave,
    ThermalReactive,
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbConfig {
    pub effect: RgbEffect,
    pub brightness: u8,
    pub speed: u8,
    pub zones: [[u8; 3]; 4],
    pub off_on_battery: bool,
}

impl Default for RgbConfig {
    fn default() -> Self {
        Self {
            effect: RgbEffect::Static,
            brightness: 100,
            speed: 50,
            zones: [
                [229, 36, 59],
                [229, 36, 59],
                [229, 36, 59],
                [229, 36, 59],
            ],
            off_on_battery: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbProfile {
    pub name: String,
    pub effect: RgbEffect,
    pub brightness: u8,
    pub speed: u8,
    pub zones: [[u8; 3]; 4],
}

impl Default for RgbProfile {
    fn default() -> Self {
        Self {
            name: "MSI Crimson".into(),
            effect: RgbEffect::Static,
            brightness: 100,
            speed: 50,
            zones: [
                [229, 36, 59],
                [229, 36, 59],
                [229, 36, 59],
                [229, 36, 59],
            ],
        }
    }
}

pub fn default_rgb_profiles() -> Vec<RgbProfile> {
    vec![
        RgbProfile::default(),
        RgbProfile {
            name: "Cyber Pulse".into(),
            effect: RgbEffect::Wave,
            brightness: 100,
            speed: 62,
            zones: [
                [0, 229, 255],
                [45, 108, 255],
                [168, 85, 247],
                [236, 72, 153],
            ],
        },
        RgbProfile {
            name: "Fnatic Gold".into(),
            effect: RgbEffect::Static,
            brightness: 100,
            speed: 50,
            zones: [
                [255, 185, 40],
                [255, 224, 110],
                [245, 158, 11],
                [255, 185, 40],
            ],
        },
        RgbProfile {
            name: "Termico Live".into(),
            effect: RgbEffect::ThermalReactive,
            brightness: 100,
            speed: 50,
            zones: [
                [56, 189, 248],
                [34, 197, 94],
                [245, 158, 11],
                [229, 36, 59],
            ],
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerExtrasConfig {
    pub thermal_watchdog_enabled: bool,
    pub watchdog_temp_c: u8,
    pub watchdog_auto_cooler_boost: bool,
    pub win_key_locked: bool,
    pub cpu_turbo_mode: Option<crate::modules::power_extras::CpuTurboMode>,
}

impl Default for PowerExtrasConfig {
    fn default() -> Self {
        Self {
            thermal_watchdog_enabled: false,
            watchdog_temp_c: 94,
            watchdog_auto_cooler_boost: false,
            win_key_locked: false,
            cpu_turbo_mode: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub toggle_cooler_boost: String,
    pub cycle_fan_profile: String,
    pub toggle_hud: String,
    pub toggle_hud_lock: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_cooler_boost: "Ctrl+Alt+B".into(),
            cycle_fan_profile: "Ctrl+Alt+F".into(),
            toggle_hud: "Ctrl+Alt+H".into(),
            toggle_hud_lock: "Ctrl+Alt+L".into(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_hz_144() -> Option<u32> {
    Some(144)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BoostedGameEntry {
    pub name: String,
    pub exe_name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub custom_fan_profile: Option<usize>,
    pub custom_refresh_hz: Option<u32>,
    pub times_boosted: u32,
    pub last_ram_freed_mb: u64,
}

impl Default for BoostedGameEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            exe_name: String::new(),
            enabled: true,
            custom_fan_profile: None,
            custom_refresh_hz: None,
            times_boosted: 0,
            last_ram_freed_mb: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BackgroundTarget {
    pub name: String,
    pub process_or_service: String,
    pub enabled: bool,
    pub custom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameBoosterConfig {
    pub auto_boost: bool,
    pub auto_restore_on_exit: bool,
    pub free_ram_on_launch: bool,
    pub ec_extreme_performance: bool,
    pub ec_apply_fan_profile: bool,
    pub ec_fan_profile_index: usize,
    pub ec_cooler_boost: bool,
    pub switch_high_perf_power_plan: bool,
    pub disable_cpu_core_parking: bool,
    pub cpu_turbo_aggressive: bool,
    pub high_process_priority: bool,
    pub high_precision_timer_05ms: bool,
    pub lock_win_key: bool,
    #[serde(default = "default_hz_144")]
    pub target_refresh_hz: Option<u32>,
    pub apply_gamer_true_color: bool,
    pub auto_show_hud: bool,
    pub stop_non_essential_services: bool,
    pub close_background_apps: bool,
    #[serde(default = "default_true")]
    pub show_boost_popup: bool,
    pub total_ram_freed_mb: u64,
    pub total_boosts: u32,
    pub games: Vec<BoostedGameEntry>,
    pub background_apps: Vec<BackgroundTarget>,
    pub non_essential_services: Vec<BackgroundTarget>,
}

impl Default for GameBoosterConfig {
    fn default() -> Self {
        Self {
            auto_boost: true,
            auto_restore_on_exit: true,
            free_ram_on_launch: true,
            ec_extreme_performance: true,
            ec_apply_fan_profile: true,
            ec_fan_profile_index: 2,
            ec_cooler_boost: false,
            switch_high_perf_power_plan: true,
            disable_cpu_core_parking: true,
            cpu_turbo_aggressive: true,
            high_process_priority: true,
            high_precision_timer_05ms: true,
            lock_win_key: false,
            target_refresh_hz: Some(144),
            apply_gamer_true_color: false,
            auto_show_hud: false,
            stop_non_essential_services: true,
            close_background_apps: false,
            show_boost_popup: true,
            total_ram_freed_mb: 0,
            total_boosts: 0,
            games: Vec::new(),
            background_apps: vec![
                BackgroundTarget { name: "Windows Widget Service".into(), process_or_service: "WidgetService.exe".into(), enabled: true, custom: false },
                BackgroundTarget { name: "Collegamento al Telefono".into(), process_or_service: "PhoneExperienceHost.exe".into(), enabled: true, custom: false },
                BackgroundTarget { name: "Microsoft OneDrive".into(), process_or_service: "OneDrive.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Microsoft Teams".into(), process_or_service: "ms-teams.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Teams Classic".into(), process_or_service: "Teams.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Spotify".into(), process_or_service: "Spotify.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Adobe Creative Cloud".into(), process_or_service: "CCXProcess.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Adobe IPC Broker".into(), process_or_service: "AdobeIPCBroker.exe".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Discord".into(), process_or_service: "Discord.exe".into(), enabled: false, custom: false },
            ],
            non_essential_services: vec![
                BackgroundTarget { name: "Windows Search Indexer".into(), process_or_service: "WSearch".into(), enabled: true, custom: false },
                BackgroundTarget { name: "SysMain (Superfetch)".into(), process_or_service: "SysMain".into(), enabled: true, custom: false },
                BackgroundTarget { name: "Telemetria Windows (DiagTrack)".into(), process_or_service: "DiagTrack".into(), enabled: true, custom: false },
                BackgroundTarget { name: "Spooler di Stampa".into(), process_or_service: "Spooler".into(), enabled: false, custom: false },
                BackgroundTarget { name: "Gestore Mappe Scaricate".into(), process_or_service: "MapsBroker".into(), enabled: false, custom: false },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: Language,
    pub theme: ThemeMode,
    pub backend: BackendKind,
    pub read_only_mode: bool,
    pub allow_risky_cooling: bool,
    pub minimize_to_tray: bool,
    pub start_minimized: bool,
    pub reapply_on_wake: bool,
    pub disable_cooler_boost_on_exit: bool,
    #[serde(default = "default_true")]
    pub smooth_temps: bool,
    #[serde(default = "default_true")]
    pub apply_on_startup: bool,
    #[serde(default = "default_true")]
    pub link_cpu_gpu_profiles: bool,
    #[serde(default = "default_true")]
    pub ec_live_polling: bool,
    pub last_tab: String,
    pub poll_interval_ms: u64,

    pub active_cpu_profile: usize,
    pub active_gpu_profile: usize,
    pub perf_mode: PerfMode,
    pub fan_mode: FanMode,
    pub charge_limit_pct: u8,
    pub fn_win_swap: bool,

    pub cpu_profiles: Vec<FanProfile>,
    pub gpu_profiles: Vec<FanProfile>,

    pub modules: ModuleFlags,
    pub hud: HudConfig,
    pub crosshair: CrosshairConfig,
    pub smart_scenario: SmartScenarioConfig,
    pub display: DisplayConfig,
    pub rgb: RgbConfig,
    #[serde(default = "default_rgb_profiles")]
    pub rgb_profiles: Vec<RgbProfile>,
    pub active_rgb_profile: usize,
    pub power_extras: PowerExtrasConfig,
    pub hotkeys: HotkeyConfig,
    pub game_booster: GameBoosterConfig,
}

pub fn builtin_preset_thresholds(name: &str, max_speed: u8) -> Option<[FanThreshold; 7]> {
    let cap = max_speed.max(100);
    match name {
        "Silenzioso" => Some([
            FanThreshold { t_up: 0, t_down: 0, speed: 0 },
            FanThreshold { t_up: 54, t_down: 50, speed: 30 },
            FanThreshold { t_up: 62, t_down: 58, speed: 38 },
            FanThreshold { t_up: 69, t_down: 65, speed: 46 },
            FanThreshold { t_up: 76, t_down: 72, speed: 58 },
            FanThreshold { t_up: 83, t_down: 79, speed: 75 },
            FanThreshold { t_up: 90, t_down: 86, speed: 100.min(cap) },
        ]),
        "Bilanciato" => Some(FanProfile::default().thresholds),
        "Gaming" => Some([
            FanThreshold { t_up: 0, t_down: 0, speed: 0 },
            FanThreshold { t_up: 45, t_down: 42, speed: 38 },
            FanThreshold { t_up: 53, t_down: 50, speed: 52 },
            FanThreshold { t_up: 61, t_down: 58, speed: 68 },
            FanThreshold { t_up: 69, t_down: 66, speed: 85 },
            FanThreshold { t_up: 76, t_down: 73, speed: 105.min(cap) },
            FanThreshold { t_up: 83, t_down: 80, speed: 150.min(cap) },
        ]),
        "Max Cooling" => Some([
            FanThreshold { t_up: 0, t_down: 0, speed: 35 },
            FanThreshold { t_up: 45, t_down: 42, speed: 55 },
            FanThreshold { t_up: 52, t_down: 49, speed: 75 },
            FanThreshold { t_up: 60, t_down: 57, speed: 95 },
            FanThreshold { t_up: 68, t_down: 65, speed: 115.min(cap) },
            FanThreshold { t_up: 75, t_down: 72, speed: 135.min(cap) },
            FanThreshold { t_up: 82, t_down: 79, speed: cap },
        ]),
        _ => None,
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        let silent = FanProfile {
            name: "Silenzioso".into(),
            desc: "Bassa rumorosità per navigazione e lavoro leggero".into(),
            linked_perf_mode: Some(PerfMode::Silent),
            thresholds: builtin_preset_thresholds("Silenzioso", 150).unwrap(),
        };
        let balanced = FanProfile::default();
        let gaming = FanProfile {
            name: "Gaming".into(),
            desc: "Curva aggressiva per carichi CPU/GPU sostenuti".into(),
            linked_perf_mode: Some(PerfMode::Performance),
            thresholds: builtin_preset_thresholds("Gaming", 150).unwrap(),
        };
        let max_cooling = FanProfile {
            name: "Max Cooling".into(),
            desc: "Massima dissipazione termica continua".into(),
            linked_perf_mode: Some(PerfMode::Performance),
            thresholds: builtin_preset_thresholds("Max Cooling", 150).unwrap(),
        };

        Self {
            language: Language::It,
            theme: ThemeMode::Dark,
            backend: BackendKind::Auto,
            read_only_mode: false,
            allow_risky_cooling: false,
            minimize_to_tray: true,
            start_minimized: false,
            reapply_on_wake: true,
            disable_cooler_boost_on_exit: true,
            smooth_temps: true,
            apply_on_startup: true,
            link_cpu_gpu_profiles: true,
            ec_live_polling: true,
            last_tab: "Dashboard".into(),
            poll_interval_ms: 2000,
            active_cpu_profile: 1,
            active_gpu_profile: 1,
            perf_mode: PerfMode::Balanced,
            fan_mode: FanMode::Advanced,
            charge_limit_pct: 80,
            fn_win_swap: false,
            cpu_profiles: vec![
                silent.clone(),
                balanced.clone(),
                gaming.clone(),
                max_cooling.clone(),
            ],
            gpu_profiles: vec![silent, balanced, gaming, max_cooling],
            modules: ModuleFlags::default(),
            hud: HudConfig::default(),
            crosshair: CrosshairConfig::default(),
            smart_scenario: SmartScenarioConfig::default(),
            display: DisplayConfig::default(),
            rgb: RgbConfig::default(),
            rgb_profiles: default_rgb_profiles(),
            active_rgb_profile: 0,
            power_extras: PowerExtrasConfig::default(),
            hotkeys: HotkeyConfig::default(),
            game_booster: GameBoosterConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn data_dir() -> PathBuf {
        let dir = if let Some(proj) = ProjectDirs::from("com", "MSIControl", "MSIControlCenter") {
            proj.config_dir().to_path_buf()
        } else {
            PathBuf::from(".")
        };
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    pub fn default_path() -> PathBuf {
        if let Some(proj) = ProjectDirs::from("com", "MSIControl", "MSIControlCenter") {
            proj.config_dir().join("config.toml")
        } else {
            PathBuf::from("config.toml")
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(txt) => match toml::from_str(&txt) {
                Ok(cfg) => cfg,
                Err(e) => {
                    tracing::error!("Errore parsing config {}: {e} — salvo backup .bak", path.display());
                    let _ = std::fs::copy(path, path.with_extension("toml.bak"));
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let s = toml::to_string_pretty(self).map_err(|e| MsiError::Config(e.to_string()))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, &s)?;
        if std::fs::rename(&tmp, path).is_err() {
            std::fs::write(path, &s)?;
            let _ = std::fs::remove_file(&tmp);
        }
        Ok(())
    }

    /// Percorso predefinito della config attiva di YAMDCC su Windows (se presente).
    pub fn local_yamdcc_config_path() -> PathBuf {
        PathBuf::from(r"C:\ProgramData\Sparronator9999\YAMDCC\CurrentConfig.xml")
    }

    /// Importa configurazione XML di YAMDCC (supporta sia Ver="1" come `CurrentConfig.xml` sia v2).
    pub fn import_yamdcc_xml(&mut self, xml: &str) -> Result<()> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);

        let mut stack: Vec<String> = Vec::new();
        let mut in_fan_confs = false;
        let mut fan_idx: usize = 0; // 0 = CPU, 1 = GPU
        let mut current_fan_is_gpu = false;

        let mut cpu_profs: Vec<FanProfile> = Vec::new();
        let mut gpu_profs: Vec<FanProfile> = Vec::new();
        let mut cur_prof: Option<FanProfile> = None;
        let mut cur_thresholds: Vec<FanThreshold> = Vec::new();
        let mut cur_thr: Option<FanThreshold> = None;

        let mut cur_perf_values: Vec<u8> = Vec::new();
        let mut perf_sel: usize = 0;
        let mut cur_fan_mode_values: Vec<u8> = Vec::new();
        let mut fan_mode_sel: usize = 0;
        let mut in_perf_conf = false;
        let mut in_fan_mode_conf = false;
        let mut in_charge_lim = false;
        let mut in_key_swap = false;

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                    match tag.as_str() {
                        "FanConfs" => in_fan_confs = true,
                        "FanConf" => {
                            current_fan_is_gpu = fan_idx == 1;
                        }
                        "CpuFan" => {
                            in_fan_confs = true;
                            current_fan_is_gpu = false;
                        }
                        "GpuFan" => {
                            in_fan_confs = true;
                            current_fan_is_gpu = true;
                        }
                        "FanCurveConf" | "FanProf" => {
                            cur_prof = Some(FanProfile::default());
                            cur_thresholds.clear();
                        }
                        "TempThreshold" | "Threshold" => {
                            cur_thr = Some(FanThreshold {
                                t_up: 0,
                                t_down: 0,
                                speed: 0,
                            });
                        }
                        "PerfModeConf" => in_perf_conf = true,
                        "FanModeConf" => in_fan_mode_conf = true,
                        "ChargeLimitConf" => in_charge_lim = true,
                        "KeySwapConf" => in_key_swap = true,
                        _ => {}
                    }
                    stack.push(tag);
                }
                Ok(Event::End(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                    match tag.as_str() {
                        "FanConfs" | "CpuFan" | "GpuFan" => in_fan_confs = false,
                        "FanConf" => fan_idx += 1,
                        "TempThreshold" | "Threshold" => {
                            if let Some(t) = cur_thr.take() {
                                cur_thresholds.push(t);
                            }
                        }
                        "FanCurveConf" | "FanProf" => {
                            if let Some(mut p) = cur_prof.take() {
                                for (i, slot) in p.thresholds.iter_mut().enumerate() {
                                    if let Some(src) = cur_thresholds.get(i) {
                                        *slot = *src;
                                    }
                                }
                                if current_fan_is_gpu {
                                    gpu_profs.push(p);
                                } else {
                                    cpu_profs.push(p);
                                }
                            }
                        }
                        "PerfModeConf" => in_perf_conf = false,
                        "FanModeConf" => in_fan_mode_conf = false,
                        "ChargeLimitConf" => in_charge_lim = false,
                        "KeySwapConf" => in_key_swap = false,
                        _ => {}
                    }
                    stack.pop();
                }
                Ok(Event::Text(e)) => {
                    let text = e.unescape().map_err(|err| MsiError::Xml(err.to_string()))?;
                    let val = text.trim();
                    let top = stack.last().map(String::as_str).unwrap_or("");
                    let parent = stack
                        .len()
                        .checked_sub(2)
                        .and_then(|i| stack.get(i))
                        .map(String::as_str)
                        .unwrap_or("");

                    if let Some(ref mut thr) = cur_thr {
                        match top {
                            "UpThreshold" | "Tup" => {
                                if let Ok(v) = val.parse::<u8>() {
                                    thr.t_up = v;
                                }
                            }
                            "DownThreshold" | "Tdown" => {
                                if let Ok(v) = val.parse::<u8>() {
                                    thr.t_down = v;
                                }
                            }
                            "FanSpeed" | "Speed" => {
                                if let Ok(v) = val.parse::<u8>() {
                                    thr.speed = v;
                                }
                            }
                            _ => {}
                        }
                    } else if let Some(ref mut prof) = cur_prof {
                        match top {
                            "Name" => prof.name = val.to_string(),
                            "Desc" => prof.desc = val.to_string(),
                            "PerfModeSel" => {
                                if let Ok(v) = val.parse::<i32>() {
                                    prof.linked_perf_mode = match v {
                                        0 => Some(PerfMode::MaxBattery),
                                        1 => Some(PerfMode::Silent),
                                        2 => Some(PerfMode::Balanced),
                                        3 => Some(PerfMode::Performance),
                                        _ => None,
                                    };
                                }
                            }
                            _ => {}
                        }
                    } else if in_fan_confs && (top == "CurveSel" || top == "ProfSel") {
                        if let Ok(sel) = val.parse::<usize>() {
                            if current_fan_is_gpu {
                                self.active_gpu_profile = sel;
                            } else {
                                self.active_cpu_profile = sel;
                            }
                        }
                    } else if in_charge_lim && top == "CurVal" {
                        if let Ok(v) = val.parse::<u8>() {
                            self.charge_limit_pct = v.clamp(50, 100);
                        }
                    } else if top == "ChargeLim" {
                        if let Ok(v) = val.parse::<u8>() {
                            self.charge_limit_pct = if v == 0 { 100 } else { v.clamp(50, 100) };
                        }
                    } else if in_perf_conf && top == "ModeSel" {
                        if let Ok(v) = val.parse::<usize>() {
                            perf_sel = v;
                        }
                    } else if in_perf_conf && parent == "PerfMode" && top == "Value" {
                        if let Ok(v) = val.parse::<u8>() {
                            cur_perf_values.push(v);
                        }
                    } else if in_fan_mode_conf && top == "ModeSel" {
                        if let Ok(v) = val.parse::<usize>() {
                            fan_mode_sel = v;
                        }
                    } else if in_fan_mode_conf && parent == "FanMode" && top == "Value" {
                        if let Ok(v) = val.parse::<u8>() {
                            cur_fan_mode_values.push(v);
                        }
                    } else if in_key_swap && top == "Enabled" {
                        self.fn_win_swap = val.eq_ignore_ascii_case("true");
                    } else if top == "KeySwapEnabled" {
                        self.fn_win_swap = val.eq_ignore_ascii_case("true");
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(MsiError::Xml(e.to_string())),
                _ => {}
            }
            buf.clear();
        }

        if cpu_profs.is_empty() {
            return Err(MsiError::Xml(
                "Nessun profilo ventola CPU trovato nel file XML YAMDCC".into(),
            ));
        }
        self.cpu_profiles = cpu_profs;
        if !gpu_profs.is_empty() {
            self.gpu_profiles = gpu_profs;
        }
        if self.active_cpu_profile >= self.cpu_profiles.len() {
            self.active_cpu_profile = 0;
        }
        if self.active_gpu_profile >= self.gpu_profiles.len() {
            self.active_gpu_profile = 0;
        }
        if let Some(&ec_val) = cur_perf_values.get(perf_sel) {
            if let Some(pm) = PerfMode::from_ec_byte(ec_val) {
                self.perf_mode = pm;
            }
        }
        if let Some(&ec_val) = cur_fan_mode_values.get(fan_mode_sel) {
            if let Some(fm) = FanMode::from_ec_byte(ec_val) {
                self.fan_mode = fm;
            }
        }
        Ok(())
    }

    /// Esporta le curve correnti in formato XML YAMDCC v2 (`YamdccCfg`).
    pub fn export_yamdcc_v2_xml(&self, model_name: &str) -> Result<String> {
        let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b'\t', 1);
        writer
            .write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))
            .map_err(|e| MsiError::Xml(e.to_string()))?;

        let write_tag = |w: &mut Writer<Cursor<Vec<u8>>>, name: &str, val: &str| -> Result<()> {
            w.create_element(name)
                .write_text_content(quick_xml::events::BytesText::new(val))
                .map_err(|e| MsiError::Xml(e.to_string()))?;
            Ok(())
        };

        writer
            .create_element("YamdccCfg")
            .with_attribute(("Ver", "2"))
            .write_inner_content(|w| {
                w.create_element("Manufacturer").write_text_content(quick_xml::events::BytesText::new("Micro-Star International Co., Ltd."))?;
                w.create_element("Model").write_text_content(quick_xml::events::BytesText::new(model_name))?;
                w.create_element("Author").write_text_content(quick_xml::events::BytesText::new("MSI Control Center"))?;
                w.create_element("IsNewEC").write_text_content(quick_xml::events::BytesText::new("true"))?;
                w.create_element("OffsetDT").write_text_content(quick_xml::events::BytesText::new("true"))?;

                for (section, sel, profs) in [
                    ("CpuFan", self.active_cpu_profile, &self.cpu_profiles),
                    ("GpuFan", self.active_gpu_profile, &self.gpu_profiles),
                ] {
                    w.create_element(section).write_inner_content(|w| {
                        w.create_element("ProfSel").write_text_content(quick_xml::events::BytesText::new(&sel.to_string()))?;
                        w.create_element("FanProfs").write_inner_content(|w| {
                            for p in profs {
                                w.create_element("FanProf").write_inner_content(|w| {
                                    w.create_element("Name").write_text_content(quick_xml::events::BytesText::new(&p.name))?;
                                    w.create_element("Desc").write_text_content(quick_xml::events::BytesText::new(&p.desc))?;
                                    w.create_element("Thresholds").write_inner_content(|w| {
                                        for thr in &p.thresholds {
                                            w.create_element("Threshold").write_inner_content(|w| {
                                                w.create_element("Tup").write_text_content(quick_xml::events::BytesText::new(&thr.t_up.to_string()))?;
                                                w.create_element("Tdown").write_text_content(quick_xml::events::BytesText::new(&thr.t_down.to_string()))?;
                                                w.create_element("Speed").write_text_content(quick_xml::events::BytesText::new(&thr.speed.to_string()))?;
                                                Ok(())
                                            })?;
                                        }
                                        Ok(())
                                    })?;
                                    Ok(())
                                })?;
                            }
                            Ok(())
                        })?;
                        Ok(())
                    })?;
                }

                w.create_element("ChargeLim").write_text_content(quick_xml::events::BytesText::new(&self.charge_limit_pct.to_string()))?;
                w.create_element("KeySwapEnabled").write_text_content(quick_xml::events::BytesText::new(&self.fn_win_swap.to_string()))?;
                Ok(())
            })
            .map_err(|e| MsiError::Xml(e.to_string()))?;

        let _ = write_tag;
        let bytes = writer.into_inner().into_inner();
        String::from_utf8(bytes).map_err(|e| MsiError::Xml(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_toml_without_new_fields_loads_cleanly() {
        let old_toml = r#"
theme = "Dark"
[game_booster]
auto_boost = true
[[game_booster.background_apps]]
name = "Discord"
process_or_service = "Discord.exe"
enabled = false
"#;
        let cfg: AppConfig = toml::from_str(old_toml).expect("legacy config must parse");
        assert!(!cfg.game_booster.lock_win_key);
        assert_eq!(cfg.game_booster.background_apps.len(), 1);
        assert!(!cfg.game_booster.background_apps[0].custom);
        assert!(cfg.power_extras.cpu_turbo_mode.is_none());
        assert_eq!(cfg.rgb_profiles.len(), 4);
        assert_eq!(cfg.active_rgb_profile, 0);
    }
}
