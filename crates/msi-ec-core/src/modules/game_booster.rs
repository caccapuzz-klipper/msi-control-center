use crate::config::{BackgroundTarget, BoostedGameEntry, DisplayConfig, GameBoosterConfig};
use crate::modules::power_extras::CpuTurboMode;
use crate::types::{FanMode, FanProfile, PerfMode};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct SavedPreBoostState {
    pub prev_power_plan_guid: Option<String>,
    pub prev_perf_mode: Option<PerfMode>,
    pub prev_fan_mode: Option<FanMode>,
    pub prev_cpu_profile: Option<FanProfile>,
    pub prev_gpu_profile: Option<FanProfile>,
    pub prev_cooler_boost: bool,
    pub applied_ec_perf: bool,
    pub applied_ec_fan: bool,
    pub applied_ec_cb: bool,
    pub prev_core_parking_ac: Option<u32>,
    pub prev_cpu_turbo_ac: Option<CpuTurboMode>,
    pub prev_refresh_hz: Option<u32>,
    pub prev_display_cfg: Option<DisplayConfig>,
    pub stopped_services: Vec<String>,
    pub timer_resolution_active: bool,
    pub win_key_blocked: bool,
    pub hud_was_visible: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GameBoostStatus {
    pub active: bool,
    pub manual_boost: bool,
    pub active_game_name: Option<String>,
    pub active_game_exe: Option<String>,
    pub active_game_pid: Option<u32>,
    pub last_ram_freed_mb: u64,
    pub stopped_services_count: usize,
    pub closed_apps_count: usize,
    pub power_plan_switched: bool,
    pub timer_05ms_active: bool,
    pub started_at_epoch_s: Option<i64>,
    pub summary: String,
    pub boost_seq: u64,
    pub restore_seq: u64,
    pub total_boosts: u32,
    pub total_ram_freed_mb: u64,
    pub applied_changes: Vec<String>,
}

/// Restituisce `(indice_gioco, pid, nome_gioco, exe_name)` per il primo gioco abilitato in esecuzione.
pub fn match_running_game(
    cfg: &GameBoosterConfig,
    running_processes: &[(u32, String)],
) -> Option<(usize, u32, String, String)> {
    for (idx, g) in cfg.games.iter().enumerate() {
        if !g.enabled {
            continue;
        }
        let target = g.exe_name.trim().to_ascii_lowercase();
        if target.is_empty() {
            continue;
        }
        if let Some((pid, _)) = running_processes
            .iter()
            .find(|(_, name)| name.to_ascii_lowercase() == target)
        {
            return Some((idx, *pid, g.name.clone(), g.exe_name.clone()));
        }
    }
    None
}

/// Legge il GUID dello schema energetico Windows attualmente attivo via `powercfg /getactivescheme`.
pub fn get_active_power_plan_guid() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let out = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/getactivescheme"])
            .output()
            .ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        for token in txt.split_whitespace() {
            if token.len() == 36 && token.chars().filter(|&c| c == '-').count() == 4 {
                return Some(token.to_string());
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Cerca in `powercfg /list` uno schema Ultimate Performance / Prestazioni eccellenti già esistente
/// così da evitare di creare duplicati ad ogni sessione di gioco.
pub fn find_ultimate_plan_guid(powercfg_list: &str) -> Option<String> {
    const ULTIMATE_GUID: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
    for line in powercfg_list.lines() {
        let low = line.to_ascii_lowercase();
        if low.contains(ULTIMATE_GUID)
            || low.contains("ultimate performance")
            || low.contains("prestazioni eccellenti")
        {
            for token in line.split_whitespace() {
                if token.len() == 36 && token.chars().filter(|&c| c == '-').count() == 4 {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

/// Attiva Ultimate Performance (o High Performance come fallback) e restituisce il GUID precedente.
pub fn activate_high_perf_power_plan() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const ULTIMATE_GUID: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
        const HIGH_PERF_GUID: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

        let prev = get_active_power_plan_guid();
        let list_out = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/list"])
            .output()
            .ok();
        let list_txt = list_out
            .as_ref()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();

        if let Some(existing_guid) = find_ultimate_plan_guid(&list_txt) {
            let st = std::process::Command::new("powercfg")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["/setactive", &existing_guid])
                .status();
            if matches!(st, Ok(s) if s.success()) {
                return prev;
            }
        }

        // Duplica Ultimate Performance solo se non è già presente in `powercfg /list`
        if let Ok(dup) = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-duplicatescheme", ULTIMATE_GUID])
            .output()
        {
            let dup_txt = String::from_utf8_lossy(&dup.stdout);
            for token in dup_txt.split_whitespace() {
                if token.len() == 36 && token.chars().filter(|&c| c == '-').count() == 4 {
                    let st = std::process::Command::new("powercfg")
                        .creation_flags(CREATE_NO_WINDOW)
                        .args(["/setactive", token])
                        .status();
                    if matches!(st, Ok(s) if s.success()) {
                        return prev;
                    }
                }
            }
        }

        let _ = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/setactive", HIGH_PERF_GUID])
            .status();
        prev
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn restore_power_plan(guid: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/setactive", guid])
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = guid;
    }
}

/// Legge il valore AC corrente di un'impostazione `powercfg /Q SCHEME_CURRENT <subgroup> <setting>`.
pub fn query_powercfg_ac_value(subgroup_guid: &str, setting_guid: &str) -> Option<u32> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/Q", "SCHEME_CURRENT", subgroup_guid, setting_guid])
            .output()
            .ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        for line in txt.lines() {
            let low = line.to_ascii_lowercase();
            if (low.contains("current ac") || low.contains("corrente ca") || low.contains("impostazione ca"))
                && let Some(idx) = low.find("0x")
            {
                let hex = low[idx + 2..].split_whitespace().next()?;
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    return Some(v);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup_guid, setting_guid);
        None
    }
}

/// Imposta la percentuale minima di core CPU non parcheggiati (`100` = 0% core parking; `10` = default).
pub fn set_cpu_core_parking_min(pct: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let val = pct.min(100).to_string();
        for flag in ["-setacvalueindex", "-setdcvalueindex"] {
            let _ = std::process::Command::new("powercfg")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    flag,
                    "SCHEME_CURRENT",
                    "54533251-82be-4824-96c1-47b60b740d00",
                    "0cc5b647-c1df-4637-891a-dec35c318583",
                    &val,
                ])
                .status();
        }
        let _ = std::process::Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-setactive", "SCHEME_CURRENT"])
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pct;
    }
}

/// Richiede al kernel Windows una risoluzione timer da 0.5 ms (5000 * 100ns) per ridurre stutter e 1% Low.
pub fn set_high_precision_timer(enable: bool) -> bool {
    #[cfg(windows)]
    {
        use windows::core::s;
        use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

        type FnNtSetTimerResolution = unsafe extern "system" fn(u32, u8, *mut u32) -> i32;
        unsafe {
            let Ok(ntdll) = GetModuleHandleA(s!("ntdll.dll")) else {
                return false;
            };
            let Some(addr) = GetProcAddress(ntdll, s!("NtSetTimerResolution")) else {
                return false;
            };
            let nt_set_timer: FnNtSetTimerResolution = std::mem::transmute(addr);
            let mut current = 0u32;
            let status = nt_set_timer(5000, u8::from(enable), &mut current);
            status >= 0
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        false
    }
}

/// Mette in pausa solo i servizi selezionati che risultano effettivamente `RUNNING`,
/// restituendo la lista esatta di quelli fermati per poterli ripristinare all'uscita.
pub fn pause_windows_services(targets: &[BackgroundTarget]) -> Vec<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut stopped = Vec::new();
        for t in targets {
            if !t.enabled {
                continue;
            }
            let svc = t.process_or_service.trim();
            if svc.is_empty() {
                continue;
            }
            let Ok(q) = std::process::Command::new("sc.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["query", svc])
                .output()
            else {
                continue;
            };
            let qtxt = String::from_utf8_lossy(&q.stdout);
            if !qtxt.contains("RUNNING") {
                continue;
            }
            if let Ok(st) = std::process::Command::new("sc.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["stop", svc])
                .status()
                && st.success()
            {
                stopped.push(svc.to_string());
            }
        }
        stopped
    }
    #[cfg(not(windows))]
    {
        let _ = targets;
        Vec::new()
    }
}

pub fn restore_windows_services(stopped: &[String]) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        for svc in stopped {
            let _ = std::process::Command::new("sc.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["start", svc])
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = stopped;
    }
}

const CRITICAL_PROCESSES: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "winlogon.exe",
    "dwm.exe",
    "explorer.exe",
    "taskmgr.exe",
    "msi-control-gui.exe",
    "msi-control-cli.exe",
];

/// Chiude in sicurezza i processi in background selezionati (escludendo sempre i processi critici di sistema).
pub fn close_background_processes(targets: &[BackgroundTarget], running: &[(u32, String)]) -> usize {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

        let enabled_exes: HashSet<String> = targets
            .iter()
            .filter(|t| t.enabled)
            .map(|t| t.process_or_service.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        if enabled_exes.is_empty() {
            return 0;
        }

        let mut closed = 0usize;
        for (pid, name) in running {
            let low = name.to_ascii_lowercase();
            if CRITICAL_PROCESSES.contains(&low.as_str()) {
                continue;
            }
            if enabled_exes.contains(&low)
                && let Ok(handle) = unsafe { OpenProcess(PROCESS_TERMINATE, false, *pid) }
            {
                if unsafe { TerminateProcess(handle, 0) }.is_ok() {
                    closed += 1;
                }
                unsafe {
                    let _ = CloseHandle(handle);
                }
            }
        }
        closed
    }
    #[cfg(not(windows))]
    {
        let _ = (targets, running);
        0
    }
}

/// Rileva automaticamente i giochi installati da Steam ed Epic Games Launcher.
pub fn scan_installed_games() -> Vec<BoostedGameEntry> {
    let mut found: Vec<BoostedGameEntry> = Vec::new();
    let mut seen_exes: HashSet<String> = HashSet::new();

    // 1. Steam libraryfolders.vdf
    let steam_roots = [
        PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps"),
        PathBuf::from(r"C:\Program Files\Steam\steamapps"),
    ];
    let mut steam_libs: Vec<PathBuf> = Vec::new();
    for root in &steam_roots {
        if root.is_dir() {
            steam_libs.push(root.clone());
            let vdf = root.join("libraryfolders.vdf");
            if let Ok(txt) = std::fs::read_to_string(vdf) {
                for line in txt.lines() {
                    if let Some(p) = extract_vdf_kv(line, "path") {
                        let lib = PathBuf::from(p.replace("\\\\", "\\")).join("steamapps");
                        if lib.is_dir() && !steam_libs.contains(&lib) {
                            steam_libs.push(lib);
                        }
                    }
                }
            }
        }
    }

    for lib in steam_libs {
        let Ok(entries) = std::fs::read_dir(&lib) else {
            continue;
        };
        for ent in entries.flatten() {
            let path = ent.path();
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Ok(txt) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut game_name = None;
            let mut install_dir = None;
            for line in txt.lines() {
                if game_name.is_none() {
                    game_name = extract_vdf_kv(line, "name");
                }
                if install_dir.is_none() {
                    install_dir = extract_vdf_kv(line, "installdir");
                }
            }
            if let (Some(name), Some(dir)) = (game_name, install_dir) {
                if name.contains("Steamworks Common Redistributables") || name.contains("Proton") {
                    continue;
                }
                let game_path = lib.join("common").join(&dir);
                if let Some(exe) = find_main_game_exe(&game_path) {
                    let low = exe.to_ascii_lowercase();
                    if seen_exes.insert(low) {
                        found.push(BoostedGameEntry {
                            name,
                            exe_name: exe,
                            enabled: true,
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    // 2. Epic Games manifests
    let epic_dir = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    if let Ok(entries) = std::fs::read_dir(epic_dir) {
        for ent in entries.flatten() {
            let path = ent.path();
            if path.extension().and_then(|s| s.to_str()) != Some("item") {
                continue;
            }
            if let Ok(txt) = std::fs::read_to_string(&path)
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt)
            {
                let name = val.get("DisplayName").and_then(|v| v.as_str()).unwrap_or("");
                let launch = val
                    .get("LaunchExecutable")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let exe = Path::new(launch)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if !name.is_empty() && exe.to_ascii_lowercase().ends_with(".exe") {
                    let low = exe.to_ascii_lowercase();
                    if seen_exes.insert(low) {
                        found.push(BoostedGameEntry {
                            name: name.to_string(),
                            exe_name: exe.to_string(),
                            enabled: true,
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    found.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    found
}

fn extract_vdf_kv(line: &str, key: &str) -> Option<String> {
    let trimmed = line.trim();
    let prefix = format!("\"{key}\"");
    if !trimmed.starts_with(&prefix) {
        return None;
    }
    let rest = trimmed[prefix.len()..].trim();
    let rest = rest.strip_prefix('"')?;
    let end = rest.rfind('"')?;
    Some(rest[..end].to_string())
}

fn find_main_game_exe(dir: &Path) -> Option<String> {
    let mut candidates: Vec<(u64, String)> = Vec::new();
    collect_game_exes(dir, 0, &mut candidates);
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, n)| n)
}

fn collect_game_exes(dir: &Path, depth: u8, out: &mut Vec<(u64, String)>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    const SKIP_DIRS: &[&str] = &[
        "_commonredist",
        "redist",
        "directx",
        "easyanticheat",
        "battleye",
        "vcredist",
        "extras",
        "support",
        "crashreportclient",
        "installer",
    ];
    for ent in entries.flatten() {
        let p = ent.path();
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let low = name.to_ascii_lowercase();
        if p.is_dir() {
            if !SKIP_DIRS.iter().any(|s| low == *s) {
                collect_game_exes(&p, depth + 1, out);
            }
            continue;
        }
        if !p.is_file() || !low.ends_with(".exe") {
            continue;
        }
        if low.contains("unins")
            || low.contains("crash")
            || low.contains("redist")
            || low.contains("prereq")
            || low.contains("setup")
            || low.contains("launcher")
            || low.contains("updater")
        {
            continue;
        }
        let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
        out.push((sz, name.to_string()));
    }
}
