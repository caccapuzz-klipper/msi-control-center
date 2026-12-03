use crate::error::Result;
use crate::types::TelemetrySnapshot;
use chrono::Local;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Registra in CSV una sessione di gioco/benchmark (timestamp, FPS, frametime, temp, RPM, watt).
pub struct SessionLogger {
    writer: BufWriter<File>,
    pub path: PathBuf,
    pub sample_count: u64,
}

impl SessionLogger {
    pub fn start(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let fname = format!("msi_session_{}.csv", Local::now().format("%Y%m%d_%H%M%S"));
        let path = dir.join(fname);
        let file = File::create(&path)?;
        let mut writer = BufWriter::new(file);
        writeln!(
            writer,
            "timestamp,cpu_temp_c,gpu_temp_c,cpu_rpm,gpu_rpm,cpu_usage_pct,gpu_load_pct,gpu_power_w,ram_used_gb,fps,frametime_ms,low_1pct_fps"
        )?;
        Ok(Self {
            writer,
            path,
            sample_count: 0,
        })
    }

    pub fn record(&mut self, snap: &TelemetrySnapshot) -> Result<()> {
        let ts = Local::now().format("%H:%M:%S%.3f");
        let cpu_rpm = snap.fan_rpms.first().copied().unwrap_or(0);
        let gpu_rpm = snap.fan_rpms.get(1).copied().unwrap_or(0);
        let (gpu_load, gpu_w) = snap
            .gpu_extra
            .as_ref()
            .map(|g| (g.utilization_pct, g.power_watts))
            .unwrap_or((0, 0.0));
        let (fps, ft, low1) = snap
            .fps
            .as_ref()
            .map(|f| (f.current_fps, f.frametime_ms, f.low_1_pct_fps))
            .unwrap_or((0.0, 0.0, 0.0));

        writeln!(
            self.writer,
            "{ts},{},{},{},{},{:.1},{},{:.1},{:.2},{:.1},{:.2},{:.1}",
            snap.cpu_temp_c,
            snap.gpu_temp_c,
            cpu_rpm,
            gpu_rpm,
            snap.cpu_usage_pct,
            gpu_load,
            gpu_w,
            snap.ram_used_gb,
            fps,
            ft,
            low1
        )?;
        self.sample_count += 1;
        if self.sample_count % 10 == 0 {
            self.writer.flush()?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        self.writer.flush()?;
        Ok(self.path)
    }
}
