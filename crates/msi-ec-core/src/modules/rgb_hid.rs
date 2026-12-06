use crate::config::{RgbConfig, RgbEffect};
use crate::error::{MsiError, Result};
use hidapi::{HidApi, HidDevice};

pub const MSI_VID: u16 = 0x1462;
pub const STEELSERIES_VID: u16 = 0x1038;
pub const MSI_4ZONE_PIDS: &[u16] = &[0x1601, 0x1602, 0x1603, 0x1605, 0x1562, 0x1563, 0x1564, 0x1565, 0x1570, 0x1572];

pub const REPORT_READ: u8 = 0x01;
pub const REPORT_WRITE: u8 = 0x02;
pub const PACKET_SIZE: usize = 64;
pub const P_SELECT: u8 = 0x01;
pub const P_EFFECT: u8 = 0x02;
pub const P_SAVE: u8 = 0xA0;

pub const EFF_DISABLE: u8 = 0;
pub const EFF_STEADY: u8 = 1;
pub const EFF_BREATH: u8 = 2;
pub const EFF_WAVE: u8 = 4;

#[derive(Debug, Clone)]
pub struct RgbDeviceInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: String,
}

/// Rileva tastiere RGB MSI (`1462:1601`, ecc.) o SteelSeries (`1038:*`) collegate via USB HID.
pub fn detect_rgb_keyboards() -> Vec<RgbDeviceInfo> {
    let Ok(api) = HidApi::new() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for dev in api.device_list() {
        let vid = dev.vendor_id();
        let pid = dev.product_id();
        let is_msi = vid == MSI_VID && MSI_4ZONE_PIDS.contains(&pid);
        let is_ss = vid == STEELSERIES_VID;
        if (is_msi || is_ss)
            && !found
                .iter()
                .any(|d: &RgbDeviceInfo| d.vendor_id == vid && d.product_id == pid)
        {
            found.push(RgbDeviceInfo {
                vendor_id: vid,
                product_id: pid,
                product_name: dev
                    .product_string()
                    .unwrap_or("MSI Mystic Light Keyboard")
                    .to_string(),
            });
        }
    }
    found
}

/// Pacchetto `P_SELECT` (0x02, 0x01, zone_mask) per selezionare una o più zone (bit 0..3, 0xFF=tutte).
pub fn build_select_packet(zone_mask: u8) -> [u8; PACKET_SIZE] {
    let mut pkt = [0u8; PACKET_SIZE];
    pkt[0] = REPORT_WRITE;
    pkt[1] = P_SELECT;
    pkt[2] = zone_mask;
    pkt
}

/// Pacchetto `P_EFFECT` per `1462:16xx` (compatibile con `blue0x1/mystickeys`).
/// I keyframe hanno formato `(time 0..=100, [r, g, b])`; l'MCU richiede il keyframe finale a `t=100`.
pub fn build_effect_packet(
    eff: u8,
    keyframes: &[(u8, [u8; 3])],
    speed_ticks: u16,
    direction: u8,
) -> [u8; PACKET_SIZE] {
    let mut pkt = [0u8; PACKET_SIZE];
    pkt[0] = REPORT_WRITE;
    pkt[1] = P_EFFECT;
    pkt[2] = eff;
    let ticks = speed_ticks.max(1).to_le_bytes();
    pkt[3] = ticks[0];
    pkt[4] = ticks[1];
    pkt[5] = 0;
    pkt[6] = 0;
    pkt[7] = 15;
    pkt[8] = 1;
    pkt[9] = direction;

    let mut offset = 10;
    for &(t, [r, g, b]) in keyframes.iter().take(10) {
        if offset + 4 > PACKET_SIZE {
            break;
        }
        pkt[offset] = t.min(100);
        pkt[offset + 1] = r;
        pkt[offset + 2] = g;
        pkt[offset + 3] = b;
        offset += 4;
    }
    pkt
}

/// Pacchetto `P_SAVE` (0x02, 0xA0) per salvare/applicare l'effetto nella flash della tastiera.
pub fn build_save_packet() -> [u8; PACKET_SIZE] {
    let mut pkt = [0u8; PACKET_SIZE];
    pkt[0] = REPORT_WRITE;
    pkt[1] = P_SAVE;
    pkt
}

fn send_packet(dev: &HidDevice, pkt: &[u8; PACKET_SIZE]) -> Result<()> {
    dev.send_feature_report(pkt)
        .map_err(|e| MsiError::Hid(format!("send_feature_report: {e}")))?;
    let mut ack = [0u8; PACKET_SIZE];
    ack[0] = REPORT_READ;
    let _ = dev.get_feature_report(&mut ack);
    Ok(())
}

/// Esponente gamma dei LED: i colori dell'interfaccia sono sRGB (pensati per un monitor), mentre il
/// PWM dei LED è lineare. Senza conversione i canali a metà intensità risultano troppo forti e la
/// tinta cambia (arancione → giallo, rosa → quasi bianco).
const LED_GAMMA: f32 = 2.2;

/// Converte un colore sRGB dell'interfaccia (con luminosità 0..100%, applicata come nell'anteprima)
/// nei valori PWM da inviare ai LED della tastiera.
fn scale_rgb(rgb: [u8; 3], brightness_pct: u8) -> [u8; 3] {
    let s = (brightness_pct.min(100) as f32) / 100.0;
    rgb.map(|c| {
        let v = (c as f32 / 255.0) * s;
        (v.powf(LED_GAMMA) * 255.0).round() as u8
    })
}

/// Durata di un ciclo degli effetti animati (Respiro, Onda) in centesimi di secondo, come la usa
/// l'MCU della tastiera. Velocità UI 1..100 → ~7.5 s (lento) .. ~0.57 s (veloce).
pub fn effect_speed_ticks(speed: u8) -> u16 {
    ((101 - speed.clamp(1, 100)) as u16) * 7 + 50
}

/// Durata di un ciclo in secondi: l'anteprima nell'app deve usare questa per restare in sync.
pub fn effect_cycle_secs(speed: u8) -> f32 {
    effect_speed_ticks(speed) as f32 / 100.0
}

pub fn thermal_color_rgb(temp_c: u8) -> [u8; 3] {
    if temp_c < 50 {
        [56, 189, 248]
    } else if temp_c < 68 {
        [34, 197, 94]
    } else if temp_c < 82 {
        [245, 158, 11]
    } else {
        [229, 36, 59]
    }
}

pub fn scaled_thermal_color(brightness: u8, cpu_temp_c: u8) -> [u8; 3] {
    scale_rgb(thermal_color_rgb(cpu_temp_c), brightness)
}

fn send_rgb_sequence(
    dev: &HidDevice,
    cfg: &RgbConfig,
    cpu_temp_c: u8,
    save_to_flash: bool,
) -> Result<()> {
    let speed_ticks = effect_speed_ticks(cfg.speed);
    let z = [
        scale_rgb(cfg.zones[0], cfg.brightness),
        scale_rgb(cfg.zones[1], cfg.brightness),
        scale_rgb(cfg.zones[2], cfg.brightness),
        scale_rgb(cfg.zones[3], cfg.brightness),
    ];

    match cfg.effect {
        RgbEffect::Static => {
            for (idx, col) in z.iter().enumerate() {
                send_packet(dev, &build_select_packet(1u8 << idx))?;
                send_packet(
                    dev,
                    &build_effect_packet(EFF_STEADY, &[(0, *col), (100, *col)], 300, 1),
                )?;
            }
            if save_to_flash {
                send_packet(dev, &build_save_packet())?;
            }
        }
        RgbEffect::Off => {
            send_packet(dev, &build_select_packet(0xFF))?;
            send_packet(
                dev,
                &build_effect_packet(EFF_DISABLE, &[(0, [0, 0, 0]), (100, [0, 0, 0])], 300, 1),
            )?;
            if save_to_flash {
                send_packet(dev, &build_save_packet())?;
            }
        }
        RgbEffect::Breathing => {
            send_packet(dev, &build_select_packet(0xFF))?;
            send_packet(
                dev,
                &build_effect_packet(EFF_BREATH, &[(0, z[0]), (50, z[1]), (100, z[0])], speed_ticks, 1),
            )?;
            if save_to_flash {
                send_packet(dev, &build_save_packet())?;
            }
        }
        RgbEffect::Wave => {
            send_packet(dev, &build_select_packet(0xFF))?;
            send_packet(
                dev,
                &build_effect_packet(
                    EFF_WAVE,
                    &[(0, z[0]), (25, z[1]), (50, z[2]), (75, z[3]), (100, z[0])],
                    speed_ticks,
                    1,
                ),
            )?;
            if save_to_flash {
                send_packet(dev, &build_save_packet())?;
            }
        }
        RgbEffect::ThermalReactive => {
            let tc = scaled_thermal_color(cfg.brightness, cpu_temp_c);
            send_packet(dev, &build_select_packet(0xFF))?;
            send_packet(
                dev,
                &build_effect_packet(EFF_STEADY, &[(0, tc), (100, tc)], 300, 1),
            )?;
            if save_to_flash {
                send_packet(dev, &build_save_packet())?;
            }
        }
    }
    Ok(())
}

pub fn apply_rgb_keyboard(cfg: &RgbConfig, cpu_temp_c: u8) -> Result<()> {
    apply_rgb_keyboard_inner(cfg, cpu_temp_c, true)
}

/// Anteprima live su tastiera HID senza scrivere nella flash EEPROM dell'MCU (`P_SAVE`).
pub fn apply_rgb_live_preview(cfg: &RgbConfig, cpu_temp_c: u8) -> Result<()> {
    apply_rgb_keyboard_inner(cfg, cpu_temp_c, false)
}

/// Aggiornamento live senza scrivere nella flash EEPROM dell'MCU (`P_SAVE`), evitando usura su `ThermalReactive`.
pub fn apply_rgb_thermal_live(cfg: &RgbConfig, cpu_temp_c: u8) -> Result<()> {
    apply_rgb_keyboard_inner(cfg, cpu_temp_c, false)
}

fn apply_rgb_keyboard_inner(cfg: &RgbConfig, cpu_temp_c: u8, save_to_flash: bool) -> Result<()> {
    let api = HidApi::new().map_err(|e| MsiError::Hid(e.to_string()))?;
    let mut last_err = None;

    // Su Windows un dispositivo HID espone più interfacce: diamo priorità alla pagina vendor (>= 0xFF00)
    let mut candidates: Vec<_> = api
        .device_list()
        .filter(|d| d.vendor_id() == MSI_VID && MSI_4ZONE_PIDS.contains(&d.product_id()))
        .collect();
    candidates.sort_by_key(|d| if d.usage_page() >= 0xFF00 { 0u8 } else { 1u8 });

    for dev_info in candidates {
        match dev_info.open_device(&api) {
            Ok(dev) => match send_rgb_sequence(&dev, cfg, cpu_temp_c, save_to_flash) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = Some(e),
            },
            Err(e) => last_err = Some(MsiError::Hid(e.to_string())),
        }
    }

    Err(last_err.unwrap_or_else(|| {
        MsiError::Hid(
            "Nessuna interfaccia HID MSI 4-Zone (1462:1601) ha risposto al feature report 0x02".into(),
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn led_gamma_keeps_extremes_and_darkens_midtones() {
        assert_eq!(scale_rgb([0, 255, 128], 100), [0, 255, 56]);
        assert_eq!(scale_rgb([255, 255, 255], 0), [0, 0, 0]);
        // Arancione: il verde a metà deve scendere molto più del rosso, così la tinta resta arancione.
        let [r, g, _] = scale_rgb([245, 158, 11], 100);
        assert!(r > 220 && g < 90, "r={r} g={g}");
    }

    #[test]
    fn effect_cycle_matches_keyboard_ticks() {
        assert_eq!(effect_speed_ticks(1), 750);
        assert_eq!(effect_speed_ticks(100), 57);
        assert!((effect_cycle_secs(50) - 4.07).abs() < 0.001);
    }
}
