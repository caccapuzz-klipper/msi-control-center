use crate::config::{GameRule, SmartScenarioConfig};
use crate::types::PerfMode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioDecision {
    pub reason: String,
    pub profile_index: usize,
    pub perf_mode: PerfMode,
    pub target_refresh_hz: Option<u32>,
    pub lock_win_key: bool,
    pub auto_show_hud: bool,
    pub high_priority_pid: Option<u32>,
}

/// Valuta la priorità delle regole Smart Scenario:
/// 1) Regola gioco/processo attiva -> 2) Cambio AC/Batteria (se abilitato) -> None.
pub fn evaluate_scenario(
    cfg: &SmartScenarioConfig,
    ac_online: bool,
    running_processes: &[(u32, String)],
) -> Option<ScenarioDecision> {
    for rule in &cfg.game_rules {
        if let Some((pid, proc_name)) = find_matching_process(rule, running_processes) {
            return Some(ScenarioDecision {
                reason: format!("Regola gioco: {proc_name}"),
                profile_index: rule.profile_index,
                perf_mode: rule.perf_mode,
                target_refresh_hz: rule.target_refresh_hz,
                lock_win_key: rule.lock_win_key,
                auto_show_hud: rule.auto_show_hud,
                high_priority_pid: if rule.high_process_priority {
                    Some(pid)
                } else {
                    None
                },
            });
        }
    }

    if cfg.auto_power_switch {
        if ac_online {
            return Some(ScenarioDecision {
                reason: "Alimentazione AC".into(),
                profile_index: cfg.ac_profile_index,
                perf_mode: cfg.ac_perf_mode,
                target_refresh_hz: cfg.ac_refresh_hz,
                lock_win_key: false,
                auto_show_hud: false,
                high_priority_pid: None,
            });
        } else {
            return Some(ScenarioDecision {
                reason: "Batteria".into(),
                profile_index: cfg.battery_profile_index,
                perf_mode: cfg.battery_perf_mode,
                target_refresh_hz: cfg.battery_refresh_hz,
                lock_win_key: false,
                auto_show_hud: false,
                high_priority_pid: None,
            });
        }
    }

    None
}

fn find_matching_process<'a>(
    rule: &GameRule,
    running: &'a [(u32, String)],
) -> Option<(u32, &'a str)> {
    let target = rule.process_name.trim().to_ascii_lowercase();
    if target.is_empty() {
        return None;
    }
    running
        .iter()
        .find(|(_, name)| name.to_ascii_lowercase() == target)
        .map(|(pid, name)| (*pid, name.as_str()))
}
