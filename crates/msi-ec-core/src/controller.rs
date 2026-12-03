use crate::backend::MsiBackend;
use crate::database::{resolve_model_spec, MsiModelSpec};
use crate::error::{MsiError, Result};
use crate::safety::validate_fan_profile;
use crate::types::{
    BackendKind, EcFirmwareInfo, FanMode, FanProfile, FanThreshold, PerfMode,
};

const CPU_TEMP_REG: u8 = 0x68;
const GPU_TEMP_REG: u8 = 0x80;
const CPU_FAN_SPEED_REG: u8 = 0x71;
const GPU_FAN_SPEED_REG: u8 = 0x89;

const CPU_TUP_REGS: [u8; 6] = [0x6A, 0x6B, 0x6C, 0x6D, 0x6E, 0x6F];
const CPU_TDOWN_REGS: [u8; 6] = [0x7A, 0x7B, 0x7C, 0x7D, 0x7E, 0x7F];
const CPU_SPEED_REGS: [u8; 7] = [0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78];

const GPU_TUP_REGS: [u8; 6] = [0x82, 0x83, 0x84, 0x85, 0x86, 0x87];
const GPU_TDOWN_REGS: [u8; 6] = [0x92, 0x93, 0x94, 0x95, 0x96, 0x97];
const GPU_SPEED_REGS: [u8; 7] = [0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x90];

/// Controller ad alto livello per laptop MSI: incapsula backend EC, modello rilevato e protezioni.
pub struct MsiController {
    backend: Box<dyn MsiBackend>,
    pub spec: MsiModelSpec,
    pub firmware: EcFirmwareInfo,
    pub read_only: bool,
    pub allow_risky_cooling: bool,
    pub stock_cpu_profile: Option<FanProfile>,
    pub stock_gpu_profile: Option<FanProfile>,
}

impl MsiController {
    pub fn new(
        backend: Box<dyn MsiBackend>,
        system_model_hint: Option<&str>,
        read_only: bool,
    ) -> Self {
        let firmware = read_ec_firmware_info(backend.as_ref());
        let spec = resolve_model_spec(&firmware.version, backend.as_ref(), system_model_hint);
        let ctrl = Self {
            backend,
            spec,
            firmware,
            read_only,
            allow_risky_cooling: false,
            stock_cpu_profile: None,
            stock_gpu_profile: None,
        };
        ctrl
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }

    pub fn backend_kind(&self) -> BackendKind {
        self.backend.kind()
    }

    pub fn is_direct_ec(&self) -> bool {
        self.backend.is_direct_ec()
    }

    pub fn tick_simulation(&self) {
        self.backend.tick_simulation();
    }

    pub fn capture_stock_snapshot(&mut self) {
        if self.stock_cpu_profile.is_none() {
            if let Ok(mut p) = self.read_fan_profile(false) {
                p.name = "Stock EC".into();
                p.desc = "Profilo originale letto dall'EC all'avvio".into();
                self.stock_cpu_profile = Some(p);
            }
        }
        if self.spec.has_dgpu_fan && self.stock_gpu_profile.is_none() {
            if let Ok(mut p) = self.read_fan_profile(true) {
                p.name = "Stock EC".into();
                p.desc = "Profilo originale GPU letto dall'EC all'avvio".into();
                self.stock_gpu_profile = Some(p);
            }
        }
    }

    fn ensure_writable(&self) -> Result<()> {
        if self.read_only {
            Err(MsiError::ReadOnlyMode)
        } else {
            Ok(())
        }
    }

    pub fn read_raw_byte(&self, reg: u8) -> Result<u8> {
        self.backend.read_ec_byte(reg)
    }

    pub fn write_raw_byte(&self, reg: u8, val: u8) -> Result<()> {
        self.ensure_writable()?;
        self.backend.write_ec_byte(reg, val)
    }

    pub fn dump_all_256(&self) -> Result<[u8; 256]> {
        self.backend.dump_all_256()
    }

    pub fn get_temp(&self, gpu: bool) -> Result<u8> {
        if self.backend.is_direct_ec() {
            self.backend
                .read_ec_byte(if gpu { GPU_TEMP_REG } else { CPU_TEMP_REG })
        } else {
            self.backend.wmi_get_temp(gpu)
        }
    }

    pub fn get_fan_speed_pct(&self, gpu: bool) -> Result<u8> {
        if self.backend.is_direct_ec() {
            self.backend
                .read_ec_byte(if gpu { GPU_FAN_SPEED_REG } else { CPU_FAN_SPEED_REG })
        } else {
            self.backend.wmi_get_fan_speed(gpu)
        }
    }

    pub fn get_fan_rpms(&self) -> Result<Vec<i32>> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_fan_rpms();
        }
        let mut rpms = Vec::with_capacity(self.spec.rpm_channels.len());
        for ch in &self.spec.rpm_channels {
            let raw = self.backend.read_ec_word_be(ch.reg)?;
            let rpm = if raw > 0 { (478_000 / raw as u32) as i32 } else { 0 };
            rpms.push(rpm);
        }
        Ok(rpms)
    }

    pub fn read_fan_profile(&self, gpu: bool) -> Result<FanProfile> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_fan_profile(gpu, self.spec.offset_dt);
        }
        let tup_regs = if gpu { &GPU_TUP_REGS } else { &CPU_TUP_REGS };
        let tdown_regs = if gpu { &GPU_TDOWN_REGS } else { &CPU_TDOWN_REGS };
        let spd_regs = if gpu { &GPU_SPEED_REGS } else { &CPU_SPEED_REGS };

        let mut prof = FanProfile::default();
        for i in 0..7 {
            let speed = self.backend.read_ec_byte(spd_regs[i])?;
            if i == 0 {
                prof.thresholds[0] = FanThreshold {
                    t_up: 0,
                    t_down: 0,
                    speed,
                };
            } else {
                let t_up = self.backend.read_ec_byte(tup_regs[i - 1])?;
                let raw_down = self.backend.read_ec_byte(tdown_regs[i - 1])?;
                let t_down = if self.spec.offset_dt {
                    t_up.saturating_sub(raw_down)
                } else {
                    raw_down
                };
                prof.thresholds[i] = FanThreshold {
                    t_up,
                    t_down,
                    speed,
                };
            }
        }
        Ok(prof)
    }

    pub fn write_fan_profile(&self, prof: &FanProfile, gpu: bool) -> Result<()> {
        self.ensure_writable()?;
        validate_fan_profile(prof, self.spec.max_fan_speed, self.allow_risky_cooling)?;

        if !self.backend.is_direct_ec() {
            return self
                .backend
                .wmi_set_fan_profile(prof, gpu, self.spec.offset_dt);
        }

        let tup_regs = if gpu { &GPU_TUP_REGS } else { &CPU_TUP_REGS };
        let tdown_regs = if gpu { &GPU_TDOWN_REGS } else { &CPU_TDOWN_REGS };
        let spd_regs = if gpu { &GPU_SPEED_REGS } else { &CPU_SPEED_REGS };

        for i in 0..7 {
            let thr = prof.thresholds[i];
            self.backend.write_ec_byte(spd_regs[i], thr.speed)?;
            std::thread::sleep(std::time::Duration::from_millis(1));
            if i > 0 {
                self.backend.write_ec_byte(tup_regs[i - 1], thr.t_up)?;
                std::thread::sleep(std::time::Duration::from_millis(1));
                let down_val = if self.spec.offset_dt {
                    thr.t_up.saturating_sub(thr.t_down)
                } else {
                    thr.t_down
                };
                self.backend.write_ec_byte(tdown_regs[i - 1], down_val)?;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        Ok(())
    }

    pub fn get_cooler_boost(&self) -> Result<bool> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_full_blast();
        }
        let val = self.backend.read_ec_byte(self.spec.cooler_boost_reg)?;
        Ok((val & (1 << self.spec.cooler_boost_bit)) != 0)
    }

    pub fn set_cooler_boost(&self, enabled: bool) -> Result<()> {
        self.ensure_writable()?;
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_set_full_blast(enabled);
        }
        let mask = 1u8 << self.spec.cooler_boost_bit;
        let cur = self.backend.read_ec_byte(self.spec.cooler_boost_reg)?;
        let next = if enabled { cur | mask } else { cur & !mask };
        self.backend.write_ec_byte(self.spec.cooler_boost_reg, next)
    }

    pub fn get_perf_mode(&self) -> Result<Option<PerfMode>> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_perf_mode().map(Some);
        }
        let val = self.backend.read_ec_byte(self.spec.perf_mode_reg)?;
        Ok(PerfMode::from_ec_byte(val))
    }

    pub fn set_perf_mode(&self, mode: PerfMode) -> Result<()> {
        self.ensure_writable()?;
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_set_perf_mode(mode);
        }
        let target = mode.to_ec_byte();
        if self.backend.read_ec_byte(self.spec.perf_mode_reg).ok() != Some(target) {
            self.backend.write_ec_byte(self.spec.perf_mode_reg, target)?;
        }
        // Gen 2 sincronizza anche registro Super Battery 0xEB (0x0F in MaxBattery, 0x00 altrove)
        if let Some(sb_reg) = self.spec.super_battery_reg {
            let cur = self.backend.read_ec_byte(sb_reg).unwrap_or(0);
            let next = if mode == PerfMode::MaxBattery {
                (cur & 0xF0) | 0x0F
            } else {
                cur & 0xF0
            };
            let _ = self.backend.write_ec_byte(sb_reg, next);
        }
        Ok(())
    }

    pub fn get_fan_mode(&self) -> Result<Option<FanMode>> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_fan_mode().map(Some);
        }
        let val = self.backend.read_ec_byte(self.spec.fan_mode_reg)?;
        Ok(FanMode::from_ec_byte(val))
    }

    pub fn set_fan_mode(&self, mode: FanMode) -> Result<()> {
        self.ensure_writable()?;
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_set_fan_mode(mode);
        }
        let target = mode.to_ec_byte();
        if self.backend.read_ec_byte(self.spec.fan_mode_reg).ok() == Some(target) {
            return Ok(());
        }
        self.backend.write_ec_byte(self.spec.fan_mode_reg, target)
    }

    pub fn get_charge_limit(&self) -> Result<Option<u8>> {
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_get_charge_limit().map(Some);
        }
        let val = self.backend.read_ec_byte(self.spec.charge_limit_reg)?;
        if (val & 0x80) != 0 {
            Ok(Some(val & 0x7F))
        } else {
            Ok(None)
        }
    }

    pub fn set_charge_limit(&self, pct: u8) -> Result<()> {
        self.ensure_writable()?;
        let clamped = pct.clamp(50, 100);
        if !self.backend.is_direct_ec() {
            return self.backend.wmi_set_charge_limit(clamped);
        }
        let target = clamped | 0x80;
        if self.backend.read_ec_byte(self.spec.charge_limit_reg).ok() == Some(target) {
            return Ok(());
        }
        self.backend.write_ec_byte(self.spec.charge_limit_reg, target)
    }

    pub fn get_fn_win_swap(&self) -> Result<Option<bool>> {
        let Some(cfg) = self.spec.fn_win_swap else {
            return Ok(None);
        };
        if !self.backend.is_direct_ec() {
            return Ok(None);
        }
        let val = self.backend.read_ec_byte(cfg.reg)?;
        let bit_on = (val & (1 << cfg.bit)) != 0;
        Ok(Some(if cfg.invert { !bit_on } else { bit_on }))
    }

    pub fn set_fn_win_swap(&self, swapped: bool) -> Result<()> {
        self.ensure_writable()?;
        let Some(cfg) = self.spec.fn_win_swap else {
            return Ok(());
        };
        if !self.backend.is_direct_ec() {
            return Ok(());
        }
        let mask = 1u8 << cfg.bit;
        let cur = self.backend.read_ec_byte(cfg.reg)?;
        let bit_val = if cfg.invert { !swapped } else { swapped };
        let next = if bit_val { cur | mask } else { cur & !mask };
        self.backend.write_ec_byte(cfg.reg, next)
    }

    pub fn get_webcam_state(&self) -> Result<(Option<bool>, Option<bool>)> {
        if !self.backend.is_direct_ec() {
            return Ok((None, None));
        }
        let mask = 1u8 << self.spec.webcam_bit;
        let enabled = self
            .spec
            .webcam_reg
            .and_then(|r| self.backend.read_ec_byte(r).ok())
            .map(|v| (v & mask) != 0);
        let locked = self
            .spec
            .webcam_block_reg
            .and_then(|r| self.backend.read_ec_byte(r).ok())
            .map(|v| (v & mask) == 0);
        Ok((enabled, locked))
    }

    pub fn set_webcam_enabled(&self, enabled: bool) -> Result<()> {
        self.ensure_writable()?;
        let Some(reg) = self.spec.webcam_reg else {
            return Ok(());
        };
        let mask = 1u8 << self.spec.webcam_bit;
        let cur = self.backend.read_ec_byte(reg)?;
        let next = if enabled { cur | mask } else { cur & !mask };
        self.backend.write_ec_byte(reg, next)
    }

    pub fn set_webcam_locked(&self, locked: bool) -> Result<()> {
        self.ensure_writable()?;
        let Some(reg) = self.spec.webcam_block_reg else {
            return Ok(());
        };
        let mask = 1u8 << self.spec.webcam_bit;
        let cur = self.backend.read_ec_byte(reg)?;
        let next = if locked { cur & !mask } else { cur | mask };
        self.backend.write_ec_byte(reg, next)
    }

    pub fn get_mono_kbd_backlight(&self) -> Result<Option<u8>> {
        let Some(reg) = self.spec.kbd_backlight_reg else {
            return Ok(None);
        };
        if !self.backend.is_direct_ec() {
            return Ok(None);
        }
        let val = self.backend.read_ec_byte(reg)?;
        if (val & 0x80) != 0 {
            Ok(Some(val & 0x03))
        } else {
            Ok(None)
        }
    }

    pub fn set_mono_kbd_backlight(&self, level: u8) -> Result<()> {
        self.ensure_writable()?;
        let Some(reg) = self.spec.kbd_backlight_reg else {
            return Ok(());
        };
        let clamped = level.min(3);
        self.backend.write_ec_byte(reg, 0x80 | clamped)
    }
}

fn read_ec_firmware_info(backend: &dyn MsiBackend) -> EcFirmwareInfo {
    if !backend.is_direct_ec() {
        return backend.wmi_get_ec_info().unwrap_or_default();
    }
    let version = backend.read_ec_string(0xA0, 12).unwrap_or_default();
    let date_raw = backend.read_ec_string(0xAC, 16).unwrap_or_default();
    let date_formatted = parse_ec_date(&date_raw);
    EcFirmwareInfo {
        version,
        date_raw,
        date_formatted,
    }
}

/// Converte `MMDDYYYYHH:mm:ss` (es. `0208202310:15:00`) in `YYYY-MM-DD HH:mm:ss`.
pub fn parse_ec_date(raw: &str) -> Option<String> {
    let b = raw.as_bytes();
    if b.len() < 16 {
        return None;
    }
    let mm = std::str::from_utf8(&b[0..2]).ok()?;
    let dd = std::str::from_utf8(&b[2..4]).ok()?;
    let yyyy = std::str::from_utf8(&b[4..8]).ok()?;
    let hh = std::str::from_utf8(&b[8..10]).ok()?.replace(' ', "0");
    let min = std::str::from_utf8(&b[11..13]).ok()?;
    let ss = std::str::from_utf8(&b[14..16]).ok()?;
    Some(format!("{yyyy}-{mm}-{dd} {hh}:{min}:{ss}"))
}
