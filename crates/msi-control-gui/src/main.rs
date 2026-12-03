#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod power_events;
mod theme;
mod tray;
mod views;
mod widgets;
mod worker;

use app::MsiControlApp;
use eframe::egui;
use msi_ec_core::safety::SingleInstanceGuard;
use msi_ec_core::AppConfig;
use std::io::Write;

fn install_crash_logger() {
    std::panic::set_hook(Box::new(|info| {
        let log_path = AppConfig::data_dir().join("crash.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".into());
            let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "panic".into()
            };
            let bt = std::backtrace::Backtrace::force_capture();
            let _ = writeln!(f, "[{ts}] PANIC at {loc}: {msg}\n{bt}\n---");
        }
    }));
}

fn main() -> eframe::Result<()> {
    install_crash_logger();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let start_minimized = std::env::args().any(|a| a == "--minimized");
    let replace_existing = std::env::args().any(|a| a == "--replace");

    let Some(instance_guard) = SingleInstanceGuard::acquire(replace_existing) else {
        // Esiste già un'istanza attiva: le abbiamo inviato il segnale Show e chiudiamo questa.
        return Ok(());
    };

    let icon_rgba = include_bytes!("../../../assets/app_icon_64.rgba").to_vec();
    let app_icon = std::sync::Arc::new(egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MSI Control Center")
            .with_icon(app_icon)
            .with_inner_size([1160.0, 760.0])
            .with_min_inner_size([960.0, 640.0])
            .with_visible(!start_minimized),
        ..Default::default()
    };

    eframe::run_native(
        "MSI Control Center",
        options,
        Box::new(move |cc| Ok(Box::new(MsiControlApp::new(cc, start_minimized, instance_guard)))),
    )
}
