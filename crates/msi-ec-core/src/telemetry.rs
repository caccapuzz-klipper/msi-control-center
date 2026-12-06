use crate::controller::MsiController;
use crate::types::{
    BatteryHealthInfo, DgpuProcessInfo, FanMode, GpuTelemetry, PerfMode, TelemetrySnapshot,
};
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::Nvml;
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Clone, Default)]
struct SlowEcCache {
    perf_mode: Option<PerfMode>,
    fan_mode: Option<FanMode>,
    charge_limit_pct: Option<u8>,
    fn_win_swapped: Option<bool>,
    webcam_enabled: Option<bool>,
    webcam_locked: Option<bool>,
    kbd_backlight_level: Option<u8>,
}

/// Filtra i micro-spike PECI tipici delle CPU Intel 12th/13th/14th Gen (es. salti 50->70->50°C di 200ms)
/// mantenendo convergenza rapida e fedele sotto carico reale prolungato (stile MSI Center).
pub fn smooth_temp_sample(prev: &mut Option<f32>, raw: u8, smooth: bool) -> u8 {
    if raw == 0 || raw > 115 {
        return prev.map(|p| p.round() as u8).unwrap_or(0);
    }
    if !smooth {
        *prev = Some(raw as f32);
        return raw;
    }
    let r = raw as f32;
    let next = match *prev {
        None => r,
        Some(p) => {
            let delta = (r - p).clamp(-6.0, 10.0);
            let clamped = p + delta;
            p * 0.70 + clamped * 0.30
        }
    };
    *prev = Some(next);
    next.round() as u8
}

/// Aggregatore non bloccante per telemetria EC, sistema (`sysinfo`), GPU NVIDIA (`nvml`) e Batteria.
pub struct TelemetryAggregator {
    sys: System,
    nvml: Option<Nvml>,
    tick_idx: u64,
    ema_cpu_temp: Option<f32>,
    ema_gpu_temp: Option<f32>,
    slow_cache: Option<SlowEcCache>,
    /// Ultimi valori EC letti con successo: usati quando una lettura fallisce, invece di zeri.
    last_slow: SlowEcCache,
    last_fast: LastFastEc,
    last_os_cpu_temp: Option<(std::time::Instant, u8)>,
}

#[derive(Clone, Default)]
struct LastFastEc {
    cpu_fan_speed_pct: u8,
    gpu_fan_speed_pct: u8,
    fan_rpms: Vec<i32>,
    cooler_boost: bool,
}

/// Valore letto, o l'ultimo valido se la lettura fallisce (segnalandolo in `stale`).
fn keep_last<T: Clone>(read: crate::error::Result<T>, last: &mut T, stale: &mut bool) -> T {
    match read {
        Ok(v) => {
            *last = v.clone();
            v
        }
        Err(_) => {
            *stale = true;
            last.clone()
        }
    }
}

impl TelemetryAggregator {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let nvml = Nvml::init().ok();
        Self {
            sys,
            nvml,
            tick_idx: 0,
            ema_cpu_temp: None,
            ema_gpu_temp: None,
            slow_cache: None,
            last_slow: SlowEcCache::default(),
            last_fast: LastFastEc::default(),
            last_os_cpu_temp: None,
        }
    }

    /// Stato del Cooler Boost appena scritto con successo: diventa l'ultimo valore noto, così una
    /// lettura fallita subito dopo non riporta il pulsante allo stato precedente.
    pub fn note_cooler_boost(&mut self, on: bool) {
        self.last_fast.cooler_boost = on;
    }

    /// Invalida la cache dei registri lenti così il tick successivo rilegge subito PerfMode/FanMode/ChargeLimit.
    pub fn force_slow_refresh(&mut self) {
        self.slow_cache = None;
    }

    /// Polling completo con lettura sensori EC (solo quando finestra o HUD sono visibili e `ec_live_polling` è attivo).
    /// I registri lenti (`PerfMode`, `FanMode`, `ChargeLimit`, `Webcam`) vengono letti SOLO quando `force_slow_refresh` è attivo
    /// (all'avvio o dopo una scrittura EC), mai ad ogni tick periodico.
    pub fn poll_with_ec(
        &mut self,
        ctrl: &MsiController,
        watchdog_temp_c: u8,
        smooth_temps: bool,
    ) -> TelemetrySnapshot {
        self.tick_idx = self.tick_idx.wrapping_add(1);
        ctrl.tick_simulation();

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let cpu_usage_pct = self.sys.global_cpu_usage();
        let ram_total_gb = self.sys.total_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let ram_used_gb = self.sys.used_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let gpu_extra = self.poll_nvml(self.tick_idx % 8 == 1);

        let mut snap = self.poll_ec_and_battery(ctrl, watchdog_temp_c, smooth_temps, gpu_extra.as_ref());
        snap.cpu_usage_pct = cpu_usage_pct;
        snap.ram_used_gb = ram_used_gb;
        snap.ram_total_gb = ram_total_gb;
        snap.gpu_extra = gpu_extra;
        snap
    }

    /// Polling OS-only: **ZERO (0) accessi alle porte EC 0x62/0x66**!
    /// Usato in System Tray e quando `ec_live_polling` è disattivato.
    pub fn poll_os_only(
        &mut self,
        prev: &TelemetrySnapshot,
        include_system_and_nvml: bool,
        watchdog_temp_c: u8,
        watchdog_enabled: bool,
    ) -> TelemetrySnapshot {
        self.tick_idx = self.tick_idx.wrapping_add(1);
        let battery = poll_battery_info();

        let os_cpu_temp = if watchdog_enabled {
            let need_refresh = self
                .last_os_cpu_temp
                .map(|(t, _)| t.elapsed() >= std::time::Duration::from_secs(4))
                .unwrap_or(true);
            if need_refresh {
                let t = poll_acpi_cpu_temp_os().unwrap_or(prev.cpu_temp_c);
                self.last_os_cpu_temp = Some((std::time::Instant::now(), t));
                t
            } else {
                self.last_os_cpu_temp.map(|(_, t)| t).unwrap_or(prev.cpu_temp_c)
            }
        } else {
            prev.cpu_temp_c
        };

        if !include_system_and_nvml {
            return TelemetrySnapshot {
                cpu_temp_c: os_cpu_temp,
                battery,
                perf_mode: prev.perf_mode,
                fan_mode: prev.fan_mode,
                charge_limit_pct: prev.charge_limit_pct,
                cooler_boost: prev.cooler_boost,
                fn_win_swapped: prev.fn_win_swapped,
                webcam_enabled: prev.webcam_enabled,
                webcam_locked: prev.webcam_locked,
                kbd_backlight_level: prev.kbd_backlight_level,
                thermal_throttling_risk: watchdog_enabled && os_cpu_temp >= watchdog_temp_c,
                ..Default::default()
            };
        }

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let cpu_usage_pct = self.sys.global_cpu_usage();
        let ram_total_gb = self.sys.total_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let ram_used_gb = self.sys.used_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let gpu_extra = self.poll_nvml(self.tick_idx % 8 == 1);
        let gpu_temp_c = gpu_extra.as_ref().map(|g| g.temp_c as u8).unwrap_or(0);

        TelemetrySnapshot {
            cpu_temp_c: os_cpu_temp,
            cpu_temp_raw_c: prev.cpu_temp_raw_c,
            gpu_temp_c,
            cpu_fan_speed_pct: prev.cpu_fan_speed_pct,
            gpu_fan_speed_pct: prev.gpu_fan_speed_pct,
            fan_rpms: prev.fan_rpms.clone(),
            cooler_boost: prev.cooler_boost,
            perf_mode: prev.perf_mode,
            fan_mode: prev.fan_mode,
            charge_limit_pct: prev.charge_limit_pct,
            fn_win_swapped: prev.fn_win_swapped,
            webcam_enabled: prev.webcam_enabled,
            webcam_locked: prev.webcam_locked,
            kbd_backlight_level: prev.kbd_backlight_level,
            thermal_throttling_risk: gpu_temp_c >= watchdog_temp_c
                || (watchdog_enabled && os_cpu_temp >= watchdog_temp_c),
            cpu_usage_pct,
            ram_used_gb,
            ram_total_gb,
            gpu_extra,
            battery,
            ..Default::default()
        }
    }

    fn poll_ec_and_battery(
        &mut self,
        ctrl: &MsiController,
        watchdog_temp_c: u8,
        smooth_temps: bool,
        gpu_extra: Option<&GpuTelemetry>,
    ) -> TelemetrySnapshot {
        let mut stale = false;
        let raw_cpu = ctrl.get_temp(false).unwrap_or_else(|_| {
            stale = true;
            0
        });
        let cpu_temp_raw_c = if raw_cpu > 115 { 0 } else { raw_cpu };
        let cpu_temp_c = smooth_temp_sample(&mut self.ema_cpu_temp, cpu_temp_raw_c, smooth_temps);

        let gpu_temp_c = if let Some(g) = gpu_extra {
            g.temp_c as u8
        } else if ctrl.spec.has_dgpu_fan {
            let raw_gpu = ctrl.get_temp(true).unwrap_or(0);
            let clean_gpu = if raw_gpu > 115 { 0 } else { raw_gpu };
            if clean_gpu == 0 {
                self.ema_gpu_temp = None;
                0
            } else {
                smooth_temp_sample(&mut self.ema_gpu_temp, clean_gpu, smooth_temps)
            }
        } else {
            0
        };

        let last = &mut self.last_fast;
        let cpu_fan_speed_pct = keep_last(ctrl.get_fan_speed_pct(false), &mut last.cpu_fan_speed_pct, &mut stale);
        let gpu_fan_speed_pct = if ctrl.spec.has_dgpu_fan {
            keep_last(ctrl.get_fan_speed_pct(true), &mut last.gpu_fan_speed_pct, &mut stale)
        } else {
            0
        };
        let fan_rpms = keep_last(ctrl.get_fan_rpms(), &mut last.fan_rpms, &mut stale);
        let cooler_boost = keep_last(ctrl.get_cooler_boost(), &mut last.cooler_boost, &mut stale);

        // I registri di stato lenti vengono letti SOLO su richiesta (avvio / dopo scrittura EC),
        // mai in polling periodico!
        let slow = if let Some(ref cached) = self.slow_cache {
            cached.clone()
        } else {
            // Una lettura fallita tiene l'ultimo valore valido e non finisce in cache:
            // il tick successivo riprova invece di ricordare "sconosciuto" fino alla prossima scrittura.
            let mut slow_stale = false;
            let last = &mut self.last_slow;
            let (webcam_enabled, webcam_locked) = keep_last(
                ctrl.get_webcam_state(),
                &mut (last.webcam_enabled, last.webcam_locked),
                &mut slow_stale,
            );
            let s = SlowEcCache {
                perf_mode: keep_last(ctrl.get_perf_mode(), &mut last.perf_mode, &mut slow_stale),
                fan_mode: keep_last(ctrl.get_fan_mode(), &mut last.fan_mode, &mut slow_stale),
                charge_limit_pct: keep_last(ctrl.get_charge_limit(), &mut last.charge_limit_pct, &mut slow_stale),
                fn_win_swapped: keep_last(ctrl.get_fn_win_swap(), &mut last.fn_win_swapped, &mut slow_stale),
                webcam_enabled,
                webcam_locked,
                kbd_backlight_level: keep_last(
                    ctrl.get_mono_kbd_backlight(),
                    &mut last.kbd_backlight_level,
                    &mut slow_stale,
                ),
            };
            *last = s.clone();
            if slow_stale {
                stale = true;
            } else {
                self.slow_cache = Some(s.clone());
            }
            s
        };
        let battery = poll_battery_info();

        let thermal_throttling_risk = cpu_temp_c >= watchdog_temp_c || gpu_temp_c >= watchdog_temp_c;

        TelemetrySnapshot {
            cpu_temp_c,
            cpu_temp_raw_c,
            gpu_temp_c,
            cpu_fan_speed_pct,
            gpu_fan_speed_pct,
            fan_rpms,
            cooler_boost,
            perf_mode: slow.perf_mode,
            fan_mode: slow.fan_mode,
            charge_limit_pct: slow.charge_limit_pct,
            fn_win_swapped: slow.fn_win_swapped,
            webcam_enabled: slow.webcam_enabled,
            webcam_locked: slow.webcam_locked,
            kbd_backlight_level: slow.kbd_backlight_level,
            ec_stale: stale,
            thermal_throttling_risk,
            battery,
            ..Default::default()
        }
    }

    fn poll_nvml(&mut self, include_processes: bool) -> Option<GpuTelemetry> {
        let nvml = self.nvml.as_ref()?;
        let dev = nvml.device_by_index(0).ok()?;
        let name = dev.name().unwrap_or_else(|_| "NVIDIA GPU".into());
        let temp_c = dev.temperature(TemperatureSensor::Gpu).unwrap_or(0);
        let utilization_pct = dev.utilization_rates().map(|u| u.gpu).unwrap_or(0);
        let power_watts = dev.power_usage().map(|mw| mw as f32 / 1000.0).unwrap_or(0.0);
        let mem = dev.memory_info().ok();
        let vram_used_mb = mem.as_ref().map(|m| m.used / (1024 * 1024)).unwrap_or(0);
        let vram_total_mb = mem.as_ref().map(|m| m.total / (1024 * 1024)).unwrap_or(0);
        let graphics_clock_mhz = dev.clock_info(Clock::Graphics).unwrap_or(0);
        let memory_clock_mhz = dev.clock_info(Clock::Memory).unwrap_or(0);

        let mut active_processes = Vec::new();
        if include_processes && let Ok(procs) = dev.running_graphics_processes() {
            let pids: Vec<Pid> = procs.iter().map(|p| Pid::from_u32(p.pid)).collect();
            if !pids.is_empty() {
                self.sys.refresh_processes(ProcessesToUpdate::Some(&pids), false);
            }
            for p in procs {
                let used_mb = match p.used_gpu_memory {
                    UsedGpuMemory::Used(b) => b / (1024 * 1024),
                    UsedGpuMemory::Unavailable => 0,
                };
                let pname = self
                    .sys
                    .process(Pid::from_u32(p.pid))
                    .map(|pr| pr.name().to_string_lossy().into_owned())
                    .unwrap_or_else(|| format!("PID {}", p.pid));
                active_processes.push(DgpuProcessInfo {
                    pid: p.pid,
                    name: pname,
                    used_vram_mb: used_mb,
                });
            }
        }

        Some(GpuTelemetry {
            name,
            temp_c,
            utilization_pct,
            power_watts,
            vram_used_mb,
            vram_total_mb,
            graphics_clock_mhz,
            memory_clock_mhz,
            active_processes,
        })
    }
}

impl Default for TelemetryAggregator {
    fn default() -> Self {
        Self::new()
    }
}

pub fn compute_battery_wear_pct(designed_mwh: u32, full_mwh: u32) -> Option<f32> {
    if designed_mwh == 0 || full_mwh == 0 {
        return None;
    }
    Some(((1.0 - (full_mwh as f32 / designed_mwh as f32)) * 100.0).clamp(0.0, 100.0))
}

/// Legge la temperatura della zona termica ACPI tramite WMI (`MSAcpi_ThermalZoneTemperature`)
/// senza alcun accesso diretto alle porte EC `0x62/0x66`.
pub fn poll_acpi_cpu_temp_os() -> Option<u8> {
    #[cfg(windows)]
    {
        use windows::core::{BSTR, VARIANT};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
        };
        use windows::Win32::System::Wmi::{
            IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
            WBEM_INFINITE,
        };

        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let svc = locator
                .ConnectServer(
                    &BSTR::from(r"root\wmi"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .ok()?;
            let _ = CoSetProxyBlanket(
                &svc,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            let enum_obj = svc
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;
            let mut objs = [None];
            let mut ret = 0u32;
            let mut max_c = 0u8;
            while enum_obj.Next(WBEM_INFINITE, &mut objs, &mut ret).is_ok() && ret > 0 {
                if let Some(obj) = objs[0].take() {
                    let mut val = VARIANT::default();
                    if obj.Get(&BSTR::from("CurrentTemperature"), 0, &mut val, None, None).is_ok()
                        && let Ok(tenths_k) = u32::try_from(&val)
                        && tenths_k > 2732
                    {
                        let c = ((tenths_k - 2732) / 10).min(115) as u8;
                        max_c = max_c.max(c);
                    }
                }
            }
            if max_c > 0 { Some(max_c) } else { None }
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct CachedBatteryStatic {
    fetched_at: std::time::Instant,
    designed_mwh: Option<u32>,
    full_mwh: Option<u32>,
    cycle_count: Option<u32>,
    wear_pct: Option<f32>,
}

#[cfg(windows)]
static BATTERY_STATIC_CACHE: std::sync::Mutex<Option<CachedBatteryStatic>> =
    std::sync::Mutex::new(None);

#[cfg(windows)]
#[derive(Default)]
struct BatteryIoctlInfo {
    designed_mwh: Option<u32>,
    full_mwh: Option<u32>,
    remaining_mwh: Option<u32>,
    rate_mw: Option<i32>,
    cycle_count: Option<u32>,
    wear_pct: Option<f32>,
}

#[cfg(windows)]
fn query_battery_health_ioctl() -> BatteryIoctlInfo {
    use std::ffi::c_void;
    use windows::core::GUID;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    // GUID_DEVCLASS_BATTERY {72631E54-78A4-11D0-BCF7-00AA00B7B32A}
    const GUID_DEVINTERFACE_BATTERY: GUID =
        GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
    const IOCTL_BATTERY_QUERY_TAG: u32 = 0x294040;
    const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x294044;
    const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x29404C;
    const BATTERY_UNKNOWN_RATE: i32 = i32::MIN; // 0x80000000

    #[repr(C)]
    struct BatteryQueryInformation {
        battery_tag: u32,
        information_level: u32,
        at_rate: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct BatteryInformation {
        capabilities: u32,
        technology: u8,
        reserved: [u8; 3],
        chemistry: [u8; 4],
        designed_capacity: u32,
        full_charged_capacity: u32,
        default_alert1: u32,
        default_alert2: u32,
        critical_bias: u32,
        cycle_count: u32,
    }

    #[repr(C)]
    struct BatteryWaitStatus {
        battery_tag: u32,
        timeout: u32,
        power_state: u32,
        low_capacity: u32,
        high_capacity: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct BatteryStatus {
        power_state: u32,
        capacity: u32,
        voltage: u32,
        rate: i32,
    }

    unsafe {
        let Ok(hdev) = SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_BATTERY),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return BatteryIoctlInfo::default();
        };

        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if SetupDiEnumDeviceInterfaces(hdev, None, &GUID_DEVINTERFACE_BATTERY, 0, &mut iface_data)
            .is_err()
        {
            let _ = SetupDiDestroyDeviceInfoList(hdev);
            return BatteryIoctlInfo::default();
        }

        let mut req_size = 0u32;
        let _ = SetupDiGetDeviceInterfaceDetailW(
            hdev,
            &iface_data,
            None,
            0,
            Some(&mut req_size),
            None,
        );
        if req_size == 0 || req_size > 4096 {
            let _ = SetupDiDestroyDeviceInfoList(hdev);
            return BatteryIoctlInfo::default();
        }

        let mut buf = vec![0u8; req_size as usize];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        if SetupDiGetDeviceInterfaceDetailW(
            hdev,
            &iface_data,
            Some(detail),
            req_size,
            None,
            None,
        )
        .is_err()
        {
            let _ = SetupDiDestroyDeviceInfoList(hdev);
            return BatteryIoctlInfo::default();
        }

        let path_ptr = windows::core::PCWSTR((*detail).DevicePath.as_ptr());
        let Ok(handle) = CreateFileW(
            path_ptr,
            0xC000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) else {
            let _ = SetupDiDestroyDeviceInfoList(hdev);
            return BatteryIoctlInfo::default();
        };
        let _ = SetupDiDestroyDeviceInfoList(hdev);

        let mut tag = 0u32;
        let mut bytes = 0u32;
        let wait_ms = 0u32;
        if DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_TAG,
            Some(&wait_ms as *const u32 as *const c_void),
            std::mem::size_of::<u32>() as u32,
            Some(&mut tag as *mut u32 as *mut c_void),
            std::mem::size_of::<u32>() as u32,
            Some(&mut bytes),
            None,
        )
        .is_err()
            || tag == 0
        {
            let _ = CloseHandle(handle);
            return BatteryIoctlInfo::default();
        }

        let mut static_cached = BATTERY_STATIC_CACHE
            .lock()
            .ok()
            .and_then(|g| *g)
            .filter(|c| c.fetched_at.elapsed() < std::time::Duration::from_secs(60));

        if static_cached.is_none() {
            let bqi = BatteryQueryInformation {
                battery_tag: tag,
                information_level: 0,
                at_rate: 0,
            };
            let mut bi = BatteryInformation::default();
            if DeviceIoControl(
                handle,
                IOCTL_BATTERY_QUERY_INFORMATION,
                Some(&bqi as *const BatteryQueryInformation as *const c_void),
                std::mem::size_of::<BatteryQueryInformation>() as u32,
                Some(&mut bi as *mut BatteryInformation as *mut c_void),
                std::mem::size_of::<BatteryInformation>() as u32,
                Some(&mut bytes),
                None,
            )
            .is_ok()
            {
                let design = (bi.designed_capacity > 0).then_some(bi.designed_capacity);
                let full = (bi.full_charged_capacity > 0).then_some(bi.full_charged_capacity);
                let cycles = (bi.cycle_count > 0).then_some(bi.cycle_count);
                let wear = match (design, full) {
                    (Some(d), Some(f)) => compute_battery_wear_pct(d, f),
                    _ => None,
                };
                let entry = CachedBatteryStatic {
                    fetched_at: std::time::Instant::now(),
                    designed_mwh: design,
                    full_mwh: full,
                    cycle_count: cycles,
                    wear_pct: wear,
                };
                if let Ok(mut g) = BATTERY_STATIC_CACHE.lock() {
                    *g = Some(entry);
                }
                static_cached = Some(entry);
            }
        }

        let bws = BatteryWaitStatus {
            battery_tag: tag,
            timeout: 0,
            power_state: 0,
            low_capacity: 0,
            high_capacity: 0,
        };
        let mut bs = BatteryStatus::default();
        let (rem_cap, rate_mw) = if DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_STATUS,
            Some(&bws as *const BatteryWaitStatus as *const c_void),
            std::mem::size_of::<BatteryWaitStatus>() as u32,
            Some(&mut bs as *mut BatteryStatus as *mut c_void),
            std::mem::size_of::<BatteryStatus>() as u32,
            Some(&mut bytes),
            None,
        )
        .is_ok()
        {
            let cap = (bs.capacity != u32::MAX).then_some(bs.capacity);
            let rate = (bs.rate != BATTERY_UNKNOWN_RATE).then_some(bs.rate);
            (cap, rate)
        } else {
            (None, None)
        };

        let _ = CloseHandle(handle);

        let st = static_cached.unwrap_or(CachedBatteryStatic {
            fetched_at: std::time::Instant::now(),
            designed_mwh: None,
            full_mwh: None,
            cycle_count: None,
            wear_pct: None,
        });
        BatteryIoctlInfo {
            designed_mwh: st.designed_mwh,
            full_mwh: st.full_mwh,
            remaining_mwh: rem_cap,
            rate_mw,
            cycle_count: st.cycle_count,
            wear_pct: st.wear_pct,
        }
    }
}

pub fn poll_battery_info() -> Option<BatteryHealthInfo> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut sps = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut sps) }.is_err() {
            return None;
        }
        let ac_online = sps.ACLineStatus == 1;
        let charge_pct = if sps.BatteryLifePercent <= 100 {
            sps.BatteryLifePercent
        } else {
            0
        };
        let charging = (sps.BatteryFlag & 8) != 0;

        let ioctl = query_battery_health_ioctl();

        Some(BatteryHealthInfo {
            ac_online,
            charge_pct,
            charging,
            designed_capacity_mwh: ioctl.designed_mwh,
            full_charged_capacity_mwh: ioctl.full_mwh,
            remaining_capacity_mwh: ioctl.remaining_mwh,
            charge_rate_mw: ioctl.rate_mw,
            cycle_count: ioctl.cycle_count,
            wear_pct: ioctl.wear_pct,
        })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_wear_pct_edge_cases() {
        assert_eq!(compute_battery_wear_pct(0, 50000), None);
        assert_eq!(compute_battery_wear_pct(53500, 0), None);
        let w_full = compute_battery_wear_pct(53500, 55000).unwrap();
        assert_eq!(w_full, 0.0);
        let w_ten = compute_battery_wear_pct(50000, 45000).unwrap();
        assert!((w_ten - 10.0).abs() < 0.05);
    }
}
