use crate::types::EcGeneration;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitRegister {
    pub reg: u8,
    pub bit: u8,
    pub invert: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpmChannel {
    pub label: String,
    pub reg: u8,
}

/// Specifica completa della mappa registri EC per un modello/famiglia MSI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsiModelSpec {
    pub model_name: String,
    pub firmware_prefix: String,
    pub generation: EcGeneration,
    pub is_auto_detected: bool,
    pub has_dgpu_fan: bool,
    pub max_fan_speed: u8,
    pub offset_dt: bool,

    pub charge_limit_reg: u8,
    pub perf_mode_reg: u8,
    pub fan_mode_reg: u8,
    pub cooler_boost_reg: u8,
    pub cooler_boost_bit: u8,
    pub super_battery_reg: Option<u8>,

    pub fn_win_swap: Option<BitRegister>,
    pub webcam_reg: Option<u8>,
    pub webcam_block_reg: Option<u8>,
    pub webcam_bit: u8,
    pub kbd_backlight_reg: Option<u8>,
    pub mute_led_reg: Option<u8>,
    pub micmute_led_reg: Option<u8>,
    pub led_bit: u8,

    pub rpm_channels: Vec<RpmChannel>,
}

impl MsiModelSpec {
    pub fn gen2_default(model_name: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            model_name: model_name.into(),
            firmware_prefix: prefix.into(),
            generation: EcGeneration::Gen2,
            is_auto_detected: false,
            has_dgpu_fan: true,
            max_fan_speed: 150,
            offset_dt: true,
            charge_limit_reg: 0xD7,
            perf_mode_reg: 0xD2,
            fan_mode_reg: 0xD4,
            cooler_boost_reg: 0x98,
            cooler_boost_bit: 7,
            super_battery_reg: Some(0xEB),
            fn_win_swap: Some(BitRegister {
                reg: 0xE8,
                bit: 4,
                invert: true,
            }),
            webcam_reg: Some(0x2E),
            webcam_block_reg: Some(0x2F),
            webcam_bit: 1,
            kbd_backlight_reg: None,
            mute_led_reg: Some(0x2D),
            micmute_led_reg: Some(0x2C),
            led_bit: 1,
            rpm_channels: vec![
                RpmChannel { label: "CPU Fan".into(), reg: 0xC8 },
                RpmChannel { label: "GPU Fan".into(), reg: 0xCA },
            ],
        }
    }

    pub fn gen1_default(model_name: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            model_name: model_name.into(),
            firmware_prefix: prefix.into(),
            generation: EcGeneration::Gen1,
            is_auto_detected: false,
            has_dgpu_fan: true,
            max_fan_speed: 150,
            offset_dt: true,
            charge_limit_reg: 0xEF,
            perf_mode_reg: 0xF2,
            fan_mode_reg: 0xF4,
            cooler_boost_reg: 0x98,
            cooler_boost_bit: 7,
            super_battery_reg: None,
            fn_win_swap: Some(BitRegister {
                reg: 0xBF,
                bit: 4,
                invert: false,
            }),
            webcam_reg: Some(0x2E),
            webcam_block_reg: Some(0x2F),
            webcam_bit: 1,
            kbd_backlight_reg: Some(0xF3),
            mute_led_reg: Some(0x2C),
            micmute_led_reg: Some(0x2B),
            led_bit: 2,
            rpm_channels: vec![
                RpmChannel { label: "CPU Fan".into(), reg: 0xCC },
                RpmChannel { label: "GPU Fan".into(), reg: 0xCA },
            ],
        }
    }
}
