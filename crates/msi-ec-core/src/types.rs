use serde::{Deserialize, Serialize};
use std::fmt;

/// Generazione dell'Embedded Controller MSI (Gen 1 = WMI1/vecchi, Gen 2 = WMI2/10th-gen+)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EcGeneration {
    Gen1,
    Gen2,
}

impl fmt::Display for EcGeneration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gen1 => write!(f, "Gen 1 (WMI1)"),
            Self::Gen2 => write!(f, "Gen 2 (WMI2)"),
        }
    }
}

/// Tipo di backend hardware selezionabile
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackendKind {
    #[default]
    Auto,
    PawnIo,
    WinRing0,
    Wmi2,
    Mock,
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "Auto"),
            Self::PawnIo => write!(f, "PawnIO (LpcACPIEC)"),
            Self::WinRing0 => write!(f, "WinRing0"),
            Self::Wmi2 => write!(f, "MSI ACPI WMI2"),
            Self::Mock => write!(f, "Simulazione (Mock)"),
        }
    }
}

/// Informazioni firmware lette da EC `0xA0..0xBC`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EcFirmwareInfo {
    pub version: String,
    pub date_raw: String,
    pub date_formatted: Option<String>,
}

/// Singolo punto della curva ventole (7 punti totali; il punto 0 ha `t_up=0, t_down=0`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FanThreshold {
    pub t_up: u8,
    pub t_down: u8,
    pub speed: u8,
}

/// Profilo curva ventole a 7 punti
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FanProfile {
    pub name: String,
    pub desc: String,
    pub linked_perf_mode: Option<PerfMode>,
    pub thresholds: [FanThreshold; 7],
}

impl Default for FanProfile {
    fn default() -> Self {
        Self {
            name: "Bilanciato".to_string(),
            desc: "Profilo bilanciato predefinito".to_string(),
            linked_perf_mode: None,
            thresholds: [
                FanThreshold { t_up: 0, t_down: 0, speed: 0 },
                FanThreshold { t_up: 50, t_down: 47, speed: 40 },
                FanThreshold { t_up: 57, t_down: 54, speed: 48 },
                FanThreshold { t_up: 64, t_down: 61, speed: 56 },
                FanThreshold { t_up: 71, t_down: 68, speed: 64 },
                FanThreshold { t_up: 78, t_down: 75, speed: 75 },
                FanThreshold { t_up: 85, t_down: 82, speed: 100 },
            ],
        }
    }
}

/// Modalità prestazioni / Shift Mode MSI
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PerfMode {
    MaxBattery,
    Silent,
    #[default]
    Balanced,
    Performance,
}

impl PerfMode {
    pub fn to_ec_byte(self) -> u8 {
        match self {
            Self::MaxBattery => 0xC2,
            Self::Silent => 0xC1,
            Self::Balanced => 0xC0,
            Self::Performance => 0xC4,
        }
    }

    pub fn from_ec_byte(val: u8) -> Option<Self> {
        match val {
            0xC2 => Some(Self::MaxBattery),
            0xC1 => Some(Self::Silent),
            0xC0 => Some(Self::Balanced),
            0xC4 => Some(Self::Performance),
            _ => None,
        }
    }

    pub fn all() -> [Self; 4] {
        [
            Self::Performance,
            Self::Balanced,
            Self::Silent,
            Self::MaxBattery,
        ]
    }
}

impl fmt::Display for PerfMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxBattery => write!(f, "Super Battery"),
            Self::Silent => write!(f, "Silent"),
            Self::Balanced => write!(f, "Balanced"),
            Self::Performance => write!(f, "Extreme Performance"),
        }
    }
}

/// Modalità controllo ventole EC
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FanMode {
    Auto,
    Silent,
    Basic,
    #[default]
    Advanced,
}

impl FanMode {
    pub fn to_ec_byte(self) -> u8 {
        match self {
            Self::Auto => 0x0D,
            Self::Silent => 0x1D,
            Self::Basic => 0x4D,
            Self::Advanced => 0x8D,
        }
    }

    pub fn from_ec_byte(val: u8) -> Option<Self> {
        match val {
            0x0D => Some(Self::Auto),
            0x1D => Some(Self::Silent),
            0x4D => Some(Self::Basic),
            0x8D => Some(Self::Advanced),
            _ => None,
        }
    }

    pub fn all() -> [Self; 4] {
        [Self::Auto, Self::Silent, Self::Basic, Self::Advanced]
    }
}

impl fmt::Display for FanMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "Automatic"),
            Self::Silent => write!(f, "Silent"),
            Self::Basic => write!(f, "Basic"),
            Self::Advanced => write!(f, "Advanced"),
        }
    }
}

/// Stato live completo letto da EC e sensori
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub cpu_temp_c: u8,
    #[serde(default)]
    pub cpu_temp_raw_c: u8,
    pub gpu_temp_c: u8,
    pub cpu_fan_speed_pct: u8,
    pub gpu_fan_speed_pct: u8,
    pub fan_rpms: Vec<i32>,
    pub cooler_boost: bool,
    pub perf_mode: Option<PerfMode>,
    pub fan_mode: Option<FanMode>,
    pub charge_limit_pct: Option<u8>,
    pub fn_win_swapped: Option<bool>,
    pub webcam_enabled: Option<bool>,
    pub webcam_locked: Option<bool>,
    pub kbd_backlight_level: Option<u8>,
    /// `true` se in questo campione almeno una lettura EC è fallita: i valori EC sono gli ultimi
    /// validi, non letture fresche (es. durante la pausa di sicurezza dopo un timeout).
    #[serde(default)]
    pub ec_stale: bool,

    // Sensori extra di sistema (sysinfo)
    pub cpu_usage_pct: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,

    // Sensori GPU NVIDIA (NVML, opzionali)
    pub gpu_extra: Option<GpuTelemetry>,

    // Stato batteria Windows / WMI
    pub battery: Option<BatteryHealthInfo>,

    // FPS / Frametime (ETW, opzionali)
    pub fps: Option<FpsStats>,

    // Watchdog termico
    pub thermal_throttling_risk: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuTelemetry {
    pub name: String,
    pub temp_c: u32,
    pub utilization_pct: u32,
    pub power_watts: f32,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub graphics_clock_mhz: u32,
    pub memory_clock_mhz: u32,
    pub active_processes: Vec<DgpuProcessInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DgpuProcessInfo {
    pub pid: u32,
    pub name: String,
    pub used_vram_mb: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryHealthInfo {
    pub ac_online: bool,
    pub charge_pct: u8,
    pub charging: bool,
    pub designed_capacity_mwh: Option<u32>,
    pub full_charged_capacity_mwh: Option<u32>,
    pub remaining_capacity_mwh: Option<u32>,
    pub charge_rate_mw: Option<i32>,
    pub cycle_count: Option<u32>,
    pub wear_pct: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FpsStats {
    pub current_fps: f32,
    pub avg_fps: f32,
    pub low_1_pct_fps: f32,
    pub low_0_1_pct_fps: f32,
    pub frametime_ms: f32,
    pub foreground_process: String,
    pub paused_for_anticheat: bool,
}
