pub mod backend;
pub mod config;
pub mod controller;
pub mod database;
pub mod error;
pub mod modules;
pub mod safety;
pub mod telemetry;
pub mod types;

pub use config::AppConfig;
pub use controller::MsiController;
pub use error::{MsiError, Result};
pub use types::{
    BackendKind, EcFirmwareInfo, EcGeneration, FanMode, FanProfile, FanThreshold, PerfMode,
    TelemetrySnapshot,
};

/// Rileva il nome modello di sistema da Windows/SMBIOS (best-effort).
pub fn detect_system_model_name() -> Option<String> {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("wmic")
            .args(["computersystem", "get", "model", "/value"])
            .output()
            .ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("Model=") {
                let trimmed = rest.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::MockEcBackend;
    use crate::config::{GameRule, SmartScenarioConfig};
    use crate::modules::fps_etw::{is_anticheat_blocked, FrametimeWindow};
    use crate::modules::rgb_hid::{
        build_effect_packet, build_save_packet, build_select_packet, EFF_STEADY, P_EFFECT,
        P_SAVE, P_SELECT, REPORT_WRITE,
    };
    use crate::modules::smart_scenario::evaluate_scenario;
    use crate::safety::validate_fan_profile;

    #[test]
    fn mock_pulse17_firmware_and_model_detection() {
        let ctrl = MsiController::new(
            Box::new(MockEcBackend::new_pulse17()),
            Some("Pulse 17 B13VGK"),
            false,
        );
        assert_eq!(ctrl.firmware.version, "17L5EMS1.109");
        assert_eq!(
            ctrl.firmware.date_formatted.as_deref(),
            Some("2023-02-08 10:15:00")
        );
        assert_eq!(ctrl.spec.generation, EcGeneration::Gen2);
        assert!(ctrl.spec.has_dgpu_fan);
        assert!(ctrl.spec.kbd_backlight_reg.is_none());
        assert_eq!(ctrl.get_charge_limit().unwrap(), Some(80));
        let rpms = ctrl.get_fan_rpms().unwrap();
        assert_eq!(rpms.len(), 2);
        assert!(rpms[0] > 1500 && rpms[1] > 1500);
    }

    #[test]
    fn mock_ec_write_and_read_roundtrip() {
        let ctrl = MsiController::new(Box::new(MockEcBackend::new_pulse17()), None, false);
        ctrl.set_cooler_boost(true).unwrap();
        assert!(ctrl.get_cooler_boost().unwrap());
        ctrl.set_cooler_boost(false).unwrap();
        assert!(!ctrl.get_cooler_boost().unwrap());

        ctrl.set_perf_mode(PerfMode::MaxBattery).unwrap();
        assert_eq!(ctrl.get_perf_mode().unwrap(), Some(PerfMode::MaxBattery));
        // Verifica sync 0xEB in Gen 2
        assert_eq!(ctrl.read_raw_byte(0xEB).unwrap() & 0x0F, 0x0F);

        ctrl.set_charge_limit(60).unwrap();
        assert_eq!(ctrl.get_charge_limit().unwrap(), Some(60));
    }

    #[test]
    fn read_only_mode_blocks_writes() {
        let ctrl = MsiController::new(Box::new(MockEcBackend::new_pulse17()), None, true);
        assert!(matches!(
            ctrl.set_cooler_boost(true),
            Err(MsiError::ReadOnlyMode)
        ));
    }

    #[test]
    fn safety_validator_rejects_dangerous_or_non_monotonic_curves() {
        let mut prof = FanProfile::default();
        assert!(validate_fan_profile(&prof, 150, false).is_ok());

        prof.thresholds[3].t_up = 40; // non monotona
        assert!(validate_fan_profile(&prof, 150, false).is_err());

        let mut risky = FanProfile::default();
        risky.thresholds[6].speed = 0; // 0% a 85°C
        assert!(validate_fan_profile(&risky, 150, false).is_err());
        assert!(validate_fan_profile(&risky, 150, true).is_ok());
    }

    #[test]
    fn yamdcc_xml_v1_and_v2_roundtrip() {
        let sample_v1 = r#"<?xml version="1.0" encoding="utf-8"?>
<YAMDCC_Config Ver="1">
  <Manufacturer>Micro-Star International Co., Ltd.</Manufacturer>
  <Model>Pulse 17 B13VGK</Model>
  <Author>Test</Author>
  <FanConfs>
    <FanConf>
      <Name>CPU Fan</Name>
      <CurveSel>0</CurveSel>
      <FanCurveConfs>
        <FanCurveConf>
          <Name>CustomCPU</Name>
          <Desc>Test CPU</Desc>
          <PerfModeSel>3</PerfModeSel>
          <TempThresholds>
            <TempThreshold><UpThreshold>0</UpThreshold><DownThreshold>0</DownThreshold><FanSpeed>0</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>50</UpThreshold><DownThreshold>47</DownThreshold><FanSpeed>40</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>57</UpThreshold><DownThreshold>54</DownThreshold><FanSpeed>50</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>64</UpThreshold><DownThreshold>61</DownThreshold><FanSpeed>60</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>71</UpThreshold><DownThreshold>68</DownThreshold><FanSpeed>75</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>78</UpThreshold><DownThreshold>75</DownThreshold><FanSpeed>95</FanSpeed></TempThreshold>
            <TempThreshold><UpThreshold>85</UpThreshold><DownThreshold>82</DownThreshold><FanSpeed>150</FanSpeed></TempThreshold>
          </TempThresholds>
        </FanCurveConf>
      </FanCurveConfs>
    </FanConf>
  </FanConfs>
  <ChargeLimitConf><CurVal>80</CurVal></ChargeLimitConf>
  <KeySwapConf><Enabled>true</Enabled></KeySwapConf>
</YAMDCC_Config>"#;

        let mut cfg = AppConfig::default();
        cfg.import_yamdcc_xml(sample_v1).unwrap();
        assert_eq!(cfg.cpu_profiles[0].name, "CustomCPU");
        assert_eq!(cfg.cpu_profiles[0].thresholds[6].speed, 150);
        assert_eq!(cfg.charge_limit_pct, 80);
        assert!(cfg.fn_win_swap);

        let v2_xml = cfg.export_yamdcc_v2_xml("Pulse 17 B13VGK").unwrap();
        let mut cfg2 = AppConfig::default();
        cfg2.import_yamdcc_xml(&v2_xml).unwrap();
        assert_eq!(cfg2.cpu_profiles[0].thresholds[6].speed, 150);
        assert_eq!(cfg2.charge_limit_pct, 80);
    }

    #[test]
    fn frametime_stats_and_anticheat_filter() {
        let mut win = FrametimeWindow::new(200);
        for _ in 0..99 {
            win.push(10.0); // 100 FPS
        }
        win.push(25.0); // 1% spike = 40 FPS
        let stats = win.compute_stats("Cyberpunk2077.exe", false);
        assert!((stats.avg_fps - 98.5).abs() < 2.0);
        assert!((stats.low_1_pct_fps - 40.0).abs() < 0.5);

        assert!(is_anticheat_blocked(
            "RustClient.exe",
            &[],
            &["RustClient.exe".into()]
        ));
    }

    #[test]
    fn smart_scenario_prioritizes_game_rule_over_ac() {
        let cfg = SmartScenarioConfig {
            auto_power_switch: true,
            ac_profile_index: 1,
            ac_perf_mode: PerfMode::Balanced,
            battery_profile_index: 0,
            battery_perf_mode: PerfMode::Silent,
            battery_refresh_hz: Some(60),
            ac_refresh_hz: Some(144),
            game_rules: vec![GameRule {
                process_name: "eldenring.exe".into(),
                profile_index: 2,
                perf_mode: PerfMode::Performance,
                target_refresh_hz: Some(144),
                high_process_priority: true,
                lock_win_key: true,
                auto_show_hud: true,
            }],
        };

        let procs = vec![(1234, "eldenring.exe".to_string())];
        let dec = evaluate_scenario(&cfg, true, &procs).unwrap();
        assert_eq!(dec.profile_index, 2);
        assert_eq!(dec.perf_mode, PerfMode::Performance);
        assert!(dec.auto_show_hud);
    }

    #[test]
    fn rgb_4zone_packet_builder() {
        let sel = build_select_packet(0b0001);
        assert_eq!(sel.len(), 64);
        assert_eq!(sel[0], REPORT_WRITE);
        assert_eq!(sel[1], P_SELECT);
        assert_eq!(sel[2], 0b0001);

        let eff = build_effect_packet(EFF_STEADY, &[(0, [229, 36, 59]), (100, [229, 36, 59])], 300, 1);
        assert_eq!(eff[0], REPORT_WRITE);
        assert_eq!(eff[1], P_EFFECT);
        assert_eq!(eff[2], EFF_STEADY);
        assert_eq!(eff[10], 0);
        assert_eq!(eff[11], 229);
        assert_eq!(eff[14], 100);

        let save = build_save_packet();
        assert_eq!(save[0], REPORT_WRITE);
        assert_eq!(save[1], P_SAVE);
    }

    #[test]
    fn memory_cleanup_report_summary() {
        let rep = modules::memory::MemoryCleanupReport {
            before_used_mb: 10240,
            after_used_mb: 8192,
            freed_mb: 2048,
            total_mb: 16384,
            deep_clean_used: true,
        };
        let s = rep.summary_it();
        assert!(s.contains("2048 MB"));
        assert!(s.contains("10.0 GB -> 8.0 GB"));
    }

    #[test]
    fn cpu_temp_smoothing_dampens_peci_spikes_and_converges() {
        let mut ema = None;
        assert_eq!(telemetry::smooth_temp_sample(&mut ema, 50, true), 50);
        // Spike transitorio di 1 secondo 50 -> 70 -> 50 (tipico Intel 13th Gen all'avvio)
        let spike = telemetry::smooth_temp_sample(&mut ema, 70, true);
        assert!(spike <= 54, "lo spike istantaneo deve essere smorzato (ottenuto {spike})");
        let after = telemetry::smooth_temp_sample(&mut ema, 50, true);
        assert!(after <= 53);

        // Sotto carico reale continuo a 82°C converge fedelmente
        for _ in 0..20 {
            telemetry::smooth_temp_sample(&mut ema, 82, true);
        }
        let steady = telemetry::smooth_temp_sample(&mut ema, 82, true);
        assert!((81..=82).contains(&steady), "atteso ~82°C, ottenuto {steady}");
    }

    #[test]
    fn config_loads_partial_old_toml_without_reset() {
        let old_toml = r#"
language = "It"
theme = "Dark"
backend = "Auto"
read_only_mode = false
allow_risky_cooling = false
minimize_to_tray = true
start_minimized = false
reapply_on_wake = true
disable_cooler_boost_on_exit = true
poll_interval_ms = 750
active_cpu_profile = 2
active_gpu_profile = 2
perf_mode = "Performance"
fan_mode = "Advanced"
charge_limit_pct = 60
fn_win_swap = true
"#;
        let cfg: AppConfig = toml::from_str(old_toml).expect("old partial TOML must parse");
        assert_eq!(cfg.perf_mode, PerfMode::Performance);
        assert_eq!(cfg.charge_limit_pct, 60);
        assert_eq!(cfg.active_cpu_profile, 2);
        assert!(cfg.fn_win_swap);
        // Nuovi campi aggiunti negli aggiornamenti devono prendere i loro default senza azzerare il resto
        assert!(cfg.smooth_temps);
        assert!(cfg.apply_on_startup);
        assert!(cfg.link_cpu_gpu_profiles);
        assert_eq!(cfg.last_tab, "Dashboard");
    }

    #[test]
    fn config_atomic_save_and_reload_roundtrip() {
        let dir = std::env::temp_dir().join("msi_control_cfg_test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");

        let mut cfg = AppConfig::default();
        cfg.perf_mode = PerfMode::Performance;
        cfg.charge_limit_pct = 60;
        cfg.active_cpu_profile = 3;
        cfg.last_tab = "Fans".into();
        cfg.save(&path).unwrap();

        let reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded.perf_mode, PerfMode::Performance);
        assert_eq!(reloaded.charge_limit_pct, 60);
        assert_eq!(reloaded.active_cpu_profile, 3);
        assert_eq!(reloaded.last_tab, "Fans");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_booster_matches_enabled_game_case_insensitive() {
        let cfg = config::GameBoosterConfig {
            games: vec![
                config::BoostedGameEntry {
                    name: "Disabled Game".into(),
                    exe_name: "disabled.exe".into(),
                    enabled: false,
                    ..Default::default()
                },
                config::BoostedGameEntry {
                    name: "Counter-Strike 2".into(),
                    exe_name: "cs2.exe".into(),
                    enabled: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let procs = vec![(100, "disabled.exe".into()), (200, "CS2.EXE".into())];
        let matched = modules::game_booster::match_running_game(&cfg, &procs);
        assert_eq!(
            matched,
            Some((1, 200, "Counter-Strike 2".into(), "cs2.exe".into()))
        );
    }

    #[test]
    fn game_booster_config_defaults_and_backward_compat() {
        let old_toml = r#"
perf_mode = "Balanced"
charge_limit_pct = 80
"#;
        let cfg: AppConfig = toml::from_str(old_toml).expect("old TOML without [game_booster] must load");
        assert!(cfg.game_booster.auto_boost);
        assert!(cfg.game_booster.auto_restore_on_exit);
        assert!(cfg.game_booster.free_ram_on_launch);
        assert!(cfg.game_booster.high_precision_timer_05ms);
        assert!(!cfg.game_booster.non_essential_services.is_empty());
        assert!(!cfg.game_booster.background_apps.is_empty());
    }

    #[test]
    fn find_ultimate_plan_guid_avoids_duplicates() {
        let it_list = "\
Combinazioni per il risparmio di energia esistenti (* attiva)
-----------------------------------
GUID combinazione: 381b4222-f694-41f0-9685-ff5bb260df2e  (Bilanciato) *
GUID combinazione: a1234567-1111-2222-3333-444455556666  (Prestazioni eccellenti)
";
        assert_eq!(
            modules::game_booster::find_ultimate_plan_guid(it_list),
            Some("a1234567-1111-2222-3333-444455556666".into())
        );

        let en_list = "Power Scheme GUID: 99999999-aaaa-bbbb-cccc-dddddddddddd  (Ultimate Performance)\n";
        assert_eq!(
            modules::game_booster::find_ultimate_plan_guid(en_list),
            Some("99999999-aaaa-bbbb-cccc-dddddddddddd".into())
        );

        let none_list = "GUID combinazione: 381b4222-f694-41f0-9685-ff5bb260df2e  (Bilanciato) *\n";
        assert_eq!(modules::game_booster::find_ultimate_plan_guid(none_list), None);
    }

    #[test]
    fn ec_busy_mask_covers_obf_ibf_burst_sci_smi() {
        assert_eq!(backend::acpi_ec::EC_BUSY_MASK, 0x73);
        let def = AppConfig::default();
        assert!(def.poll_interval_ms >= 2000);
        assert!(def.ec_live_polling);
    }
}
