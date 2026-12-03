use clap::{Parser, Subcommand, ValueEnum};
use msi_ec_core::backend::create_backend;
use msi_ec_core::safety::detect_conflicting_services;
use msi_ec_core::{detect_system_model_name, AppConfig, BackendKind, MsiController, PerfMode};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "msi-control-cli", version, about = "CLI leggera per controllo EC MSI")]
struct Cli {
    #[arg(long, value_enum, default_value_t = CliBackend::Auto)]
    backend: CliBackend,

    #[arg(long, default_value_t = false)]
    read_only: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum CliBackend {
    Auto,
    Pawnio,
    Winring0,
    Wmi2,
    Mock,
}

impl From<CliBackend> for BackendKind {
    fn from(value: CliBackend) -> Self {
        match value {
            CliBackend::Auto => BackendKind::Auto,
            CliBackend::Pawnio => BackendKind::PawnIo,
            CliBackend::Winring0 => BackendKind::WinRing0,
            CliBackend::Wmi2 => BackendKind::Wmi2,
            CliBackend::Mock => BackendKind::Mock,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum ToggleArg {
    On,
    Off,
    Toggle,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum PerfArg {
    Performance,
    Balanced,
    Silent,
    Battery,
}

#[derive(Subcommand)]
enum Commands {
    /// Mostra modello rilevato, firmware EC, temperature, RPM e stato attuale
    Info,
    /// Stampa una tabella esadecimale 16x16 dei 256 registri EC
    DumpEc,
    /// Attiva/disattiva Cooler Boost (Full Blast)
    CoolerBoost { state: ToggleArg },
    /// Imposta la soglia massima di ricarica batteria (50..100%)
    ChargeLimit { percent: u8 },
    /// Imposta la modalità prestazioni (Shift Mode)
    PerfMode { mode: PerfArg },
    /// Importa un file XML YAMDCC nella configurazione locale
    ImportYamdcc { path: PathBuf },
}

fn main() {
    let cli = Cli::parse();

    if let Commands::ImportYamdcc { path } = &cli.command {
        let cfg_path = AppConfig::default_path();
        let mut cfg = AppConfig::load_or_default(&cfg_path);
        let xml = match std::fs::read_to_string(path) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("Errore lettura XML {}: {e}", path.display());
                std::process::exit(1);
            }
        };
        if let Err(e) = cfg.import_yamdcc_xml(&xml) {
            eprintln!("Errore importazione YAMDCC: {e}");
            std::process::exit(1);
        }
        if let Err(e) = cfg.save(&cfg_path) {
            eprintln!("Errore salvataggio config: {e}");
            std::process::exit(1);
        }
        println!("Configurazione YAMDCC importata con successo in {}", cfg_path.display());
        return;
    }

    let backend = match create_backend(cli.backend.into()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Impossibile inizializzare il backend: {e}");
            std::process::exit(1);
        }
    };
    let model_hint = detect_system_model_name();
    let ctrl = MsiController::new(backend, model_hint.as_deref(), cli.read_only);

    let conflicts = detect_conflicting_services();
    if !conflicts.is_empty() {
        eprintln!("[AVVISO] Servizi in conflitto attivi: {}", conflicts.join(", "));
    }

    match cli.command {
        Commands::Info => {
            println!("Modello       : {}", ctrl.spec.model_name);
            println!("Backend       : {}", ctrl.backend_name());
            println!("Generazione   : {}", ctrl.spec.generation);
            println!(
                "Firmware EC   : {} ({})",
                ctrl.firmware.version,
                ctrl.firmware
                    .date_formatted
                    .as_deref()
                    .unwrap_or(&ctrl.firmware.date_raw)
            );
            println!(
                "Temp CPU/GPU  : {}°C / {}°C",
                ctrl.get_temp(false).unwrap_or(0),
                if ctrl.spec.has_dgpu_fan {
                    ctrl.get_temp(true).unwrap_or(0)
                } else {
                    0
                }
            );
            println!("RPM Ventole   : {:?}", ctrl.get_fan_rpms().unwrap_or_default());
            println!(
                "Cooler Boost  : {}",
                ctrl.get_cooler_boost().unwrap_or(false)
            );
            println!(
                "Perf Mode     : {:?}",
                ctrl.get_perf_mode().ok().flatten()
            );
            println!(
                "Fan Mode      : {:?}",
                ctrl.get_fan_mode().ok().flatten()
            );
            println!(
                "Charge Limit  : {:?}%",
                ctrl.get_charge_limit().ok().flatten()
            );
        }
        Commands::DumpEc => match ctrl.dump_all_256() {
            Ok(bytes) => {
                println!("     00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F");
                for row in 0..16 {
                    print!("{:02X} |", row * 16);
                    for col in 0..16 {
                        print!(" {:02X}", bytes[row * 16 + col]);
                    }
                    println!();
                }
            }
            Err(e) => {
                eprintln!("Dump EC fallito: {e}");
                std::process::exit(1);
            }
        },
        Commands::CoolerBoost { state } => {
            let next = match state {
                ToggleArg::On => true,
                ToggleArg::Off => false,
                ToggleArg::Toggle => !ctrl.get_cooler_boost().unwrap_or(false),
            };
            if let Err(e) = ctrl.set_cooler_boost(next) {
                eprintln!("Errore Cooler Boost: {e}");
                std::process::exit(1);
            }
            println!("Cooler Boost: {}", if next { "ON" } else { "OFF" });
        }
        Commands::ChargeLimit { percent } => {
            if let Err(e) = ctrl.set_charge_limit(percent) {
                eprintln!("Errore Charge Limit: {e}");
                std::process::exit(1);
            }
            println!("Charge Limit impostato a {}%", percent.clamp(50, 100));
        }
        Commands::PerfMode { mode } => {
            let pm = match mode {
                PerfArg::Performance => PerfMode::Performance,
                PerfArg::Balanced => PerfMode::Balanced,
                PerfArg::Silent => PerfMode::Silent,
                PerfArg::Battery => PerfMode::MaxBattery,
            };
            if let Err(e) = ctrl.set_perf_mode(pm) {
                eprintln!("Errore Perf Mode: {e}");
                std::process::exit(1);
            }
            println!("Performance Mode: {pm}");
        }
        Commands::ImportYamdcc { .. } => unreachable!(),
    }
}
