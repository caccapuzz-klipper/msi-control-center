use crate::config::{DisplayConfig, TrueColorPreset};
use crate::error::{MsiError, Result};

/// Elenca i refresh rate supportati dal display principale (es. [60, 144]).
pub fn list_supported_refresh_rates() -> Vec<u32> {
    #[cfg(windows)]
    {
        use std::collections::BTreeSet;
        use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW};

        let mut rates = BTreeSet::new();
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let mut cur_w = 0u32;
        let mut cur_h = 0u32;
        if unsafe { EnumDisplaySettingsW(None, windows::Win32::Graphics::Gdi::ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
            cur_w = dm.dmPelsWidth;
            cur_h = dm.dmPelsHeight;
        }
        let mut idx = 0u32;
        while unsafe { EnumDisplaySettingsW(None, windows::Win32::Graphics::Gdi::ENUM_DISPLAY_SETTINGS_MODE(idx), &mut dm) }.as_bool() {
            if (cur_w == 0 || (dm.dmPelsWidth == cur_w && dm.dmPelsHeight == cur_h)) && dm.dmDisplayFrequency > 1 {
                rates.insert(dm.dmDisplayFrequency);
            }
            idx += 1;
        }
        rates.into_iter().collect()
    }
    #[cfg(not(windows))]
    {
        vec![60, 144]
    }
}

pub fn current_refresh_rate() -> Option<u32> {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
            Some(dm.dmDisplayFrequency)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        Some(144)
    }
}

pub fn set_refresh_rate(hz: u32) -> Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Gdi::{
            ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_UPDATEREGISTRY, DEVMODEW,
            DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS,
        };
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
            return Err(MsiError::Win32("EnumDisplaySettingsW fallito".into()));
        }
        if dm.dmDisplayFrequency == hz {
            return Ok(());
        }
        dm.dmDisplayFrequency = hz;
        dm.dmFields |= DM_DISPLAYFREQUENCY;
        let res = unsafe { ChangeDisplaySettingsExW(None, Some(&dm), None, CDS_UPDATEREGISTRY, None) };
        if res == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else {
            Err(MsiError::Win32(format!(
                "ChangeDisplaySettingsExW({hz}Hz) codice={}",
                res.0
            )))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hz;
        Ok(())
    }
}

/// Calcola i moltiplicatori RGB normalizzati per temperatura colore (3500K-7500K) e preset True Color.
pub fn compute_color_multipliers(cfg: &DisplayConfig) -> [f32; 3] {
    let (temp_k, gamma_boost) = match cfg.true_color_preset {
        TrueColorPreset::Default => (6500, 1.0),
        TrueColorPreset::Gamer => (6800, 1.05),
        TrueColorPreset::AntiBlue => (4500, 0.98),
        TrueColorPreset::Movie => (6000, 1.02),
        TrueColorPreset::Office => (5800, 1.0),
        TrueColorPreset::Custom => (cfg.color_temp_k.clamp(3500, 7500), cfg.brightness),
    };
    let kelvin = temp_k as f32 / 100.0;
    let r = if kelvin <= 66.0 {
        1.0
    } else {
        (1.292_936_2 * (kelvin - 60.0).powf(-0.133_204_76)).clamp(0.4, 1.0)
    };
    let g = if kelvin <= 66.0 {
        (0.390_081_58 * kelvin.ln() - 0.631_841_44).clamp(0.4, 1.0)
    } else {
        (1.129_890_9 * (kelvin - 60.0).powf(-0.075_514_84)).clamp(0.4, 1.0)
    };
    let b = if kelvin >= 66.0 {
        1.0
    } else if kelvin <= 19.0 {
        0.0
    } else {
        (0.543_206_8 * (kelvin - 10.0).ln() - 1.196_254_1).clamp(0.25, 1.0)
    };
    [
        (r * gamma_boost).clamp(0.2, 1.0),
        (g * gamma_boost).clamp(0.2, 1.0),
        (b * gamma_boost).clamp(0.2, 1.0),
    ]
}

pub fn apply_true_color(cfg: &DisplayConfig) -> Result<()> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
        use windows::Win32::UI::ColorSystem::SetDeviceGammaRamp;

        let mult = compute_color_multipliers(cfg);
        let gamma = if cfg.true_color_preset == TrueColorPreset::Custom {
            cfg.gamma.clamp(0.6, 1.6)
        } else {
            1.0
        };

        let mut ramp = [[0u16; 256]; 3];
        for i in 0..256 {
            let norm = (i as f32 / 255.0).powf(1.0 / gamma);
            for c in 0..3 {
                let val = (norm * mult[c] * 65535.0).round().clamp(0.0, 65535.0) as u16;
                ramp[c][i] = val;
            }
        }

        let hdc = unsafe { GetDC(None) };
        if hdc.is_invalid() {
            return Err(MsiError::Win32("GetDC(None) fallito".into()));
        }
        let ok = unsafe { SetDeviceGammaRamp(hdc, ramp.as_ptr() as *const c_void) }.as_bool();
        unsafe {
            ReleaseDC(None, hdc);
        }
        if ok {
            Ok(())
        } else {
            Err(MsiError::Win32(
                "SetDeviceGammaRamp rifiutato dal driver display".into(),
            ))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cfg;
        Ok(())
    }
}
