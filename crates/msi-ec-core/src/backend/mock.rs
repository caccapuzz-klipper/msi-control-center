use crate::backend::MsiBackend;
use crate::error::Result;
use crate::types::BackendKind;
use std::sync::Mutex;

struct MockState {
    ec: [u8; 256],
    tick_counter: u64,
}

/// Simulatore virtuale dell'EC MSI (256 byte) pre-popolato con i registri del
/// MSI Pulse 17 B13VGK (`17L5EMS1.109`, Gen 2 Dual-Fan) per test sicuri offline.
pub struct MockEcBackend {
    state: Mutex<MockState>,
}

impl MockEcBackend {
    pub fn new_pulse17() -> Self {
        let mut ec = [0u8; 256];

        // Webcam abilitata & sbloccata
        ec[0x2E] = 0x0B;
        ec[0x2F] = 0x0B;

        // CPU temp & target fan speed
        ec[0x68] = 48;
        ec[0x71] = 35;
        // CPU curve up thresholds (0x69..0x70)
        ec[0x69] = 0;
        ec[0x6A] = 50;
        ec[0x6B] = 57;
        ec[0x6C] = 64;
        ec[0x6D] = 71;
        ec[0x6E] = 78;
        ec[0x6F] = 85;
        ec[0x70] = 100;
        // CPU curve speeds (0x72..0x79)
        ec[0x72] = 0;
        ec[0x73] = 40;
        ec[0x74] = 48;
        ec[0x75] = 56;
        ec[0x76] = 64;
        ec[0x77] = 72;
        ec[0x78] = 85;
        ec[0x79] = 100;
        // CPU down offsets (0x7A..0x7F)
        for r in 0x7A..=0x7F {
            ec[r] = 3;
        }

        // GPU temp & target fan speed
        ec[0x80] = 44;
        ec[0x89] = 28;
        // GPU curve up thresholds (0x81..0x88)
        ec[0x81] = 0;
        ec[0x82] = 45;
        ec[0x83] = 55;
        ec[0x84] = 63;
        ec[0x85] = 70;
        ec[0x86] = 77;
        ec[0x87] = 84;
        ec[0x88] = 100;
        // GPU curve speeds (0x8A..0x91)
        ec[0x8A] = 0;
        ec[0x8B] = 25;
        ec[0x8C] = 40;
        ec[0x8D] = 55;
        ec[0x8E] = 70;
        ec[0x8F] = 88;
        ec[0x90] = 120;
        ec[0x91] = 150;
        // GPU down offsets (0x92..0x97)
        for r in 0x92..=0x97 {
            ec[r] = 3;
        }

        // Cooler Boost off (bit 7 = 0)
        ec[0x98] = 0x06;

        // EC Firmware version & date (17L5EMS1.109)
        let fw = b"17L5EMS1.109";
        ec[0xA0..0xA0 + fw.len()].copy_from_slice(fw);
        let dt = b"0208202310:15:00";
        ec[0xAC..0xAC + dt.len()].copy_from_slice(dt);

        // RPM raw big endian (478000 / 2400 ~= 199, 478000 / 2100 ~= 228)
        let cpu_raw: u16 = 199;
        let gpu_raw: u16 = 228;
        ec[0xC8] = (cpu_raw >> 8) as u8;
        ec[0xC9] = (cpu_raw & 0xFF) as u8;
        ec[0xCA] = (gpu_raw >> 8) as u8;
        ec[0xCB] = (gpu_raw & 0xFF) as u8;

        // Gen 2 control registers
        ec[0xD2] = 0xC4; // Performance
        ec[0xD3] = 0x00; // Mono kbd backlight NOT supported (bit 7 = 0)
        ec[0xD4] = 0x8D; // Advanced fan mode
        ec[0xD7] = 0x80 | 80; // Charge limit 80%
        ec[0xE8] = 0x00; // Win/Fn swap
        ec[0xEB] = 0x00; // Super battery off

        Self {
            state: Mutex::new(MockState {
                ec,
                tick_counter: 0,
            }),
        }
    }
}

impl MsiBackend for MockEcBackend {
    fn name(&self) -> &'static str {
        "Simulazione (Mock Pulse 17)"
    }

    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    fn is_direct_ec(&self) -> bool {
        true
    }

    fn read_ec_byte(&self, reg: u8) -> Result<u8> {
        let guard = self.state.lock().unwrap();
        Ok(guard.ec[reg as usize])
    }

    fn write_ec_byte(&self, reg: u8, val: u8) -> Result<()> {
        let mut guard = self.state.lock().unwrap();
        guard.ec[reg as usize] = val;
        Ok(())
    }

    fn tick_simulation(&self) {
        let mut guard = self.state.lock().unwrap();
        guard.tick_counter = guard.tick_counter.wrapping_add(1);
        let t = guard.tick_counter as f32 * 0.25;

        let cooler_boost = (guard.ec[0x98] & 0x80) != 0;
        let perf = guard.ec[0xD2];

        let base_cpu = match perf {
            0xC4 => 56.0,
            0xC0 => 49.0,
            0xC1 => 45.0,
            _ => 40.0,
        };
        let cpu_temp = (base_cpu + (t.sin() * 6.0) - if cooler_boost { 7.0 } else { 0.0 })
            .clamp(32.0, 95.0) as u8;
        let gpu_temp = (base_cpu - 5.0 + ((t * 0.7).cos() * 5.0) - if cooler_boost { 6.0 } else { 0.0 })
            .clamp(30.0, 88.0) as u8;

        guard.ec[0x68] = cpu_temp;
        guard.ec[0x80] = gpu_temp;

        let eval_curve = |ec: &[u8; 256], temp: u8, up_base: usize, spd_base: usize| -> u8 {
            if cooler_boost {
                return 150;
            }
            let mut spd = ec[spd_base];
            for i in 0..6 {
                if temp >= ec[up_base + i] {
                    spd = ec[spd_base + 1 + i];
                }
            }
            spd
        };

        let cpu_spd = eval_curve(&guard.ec, cpu_temp, 0x6A, 0x72);
        let gpu_spd = eval_curve(&guard.ec, gpu_temp, 0x82, 0x8A);
        guard.ec[0x71] = cpu_spd.min(100);
        guard.ec[0x89] = gpu_spd.min(100);

        let speed_to_raw = |spd: u8| -> u16 {
            if spd == 0 {
                return 0;
            }
            let rpm = 1400 + (spd as u32 * 34);
            (478_000 / rpm.max(500)) as u16
        };

        let cpu_raw = speed_to_raw(cpu_spd);
        let gpu_raw = speed_to_raw(gpu_spd);
        guard.ec[0xC8] = (cpu_raw >> 8) as u8;
        guard.ec[0xC9] = (cpu_raw & 0xFF) as u8;
        guard.ec[0xCA] = (gpu_raw >> 8) as u8;
        guard.ec[0xCB] = (gpu_raw & 0xFF) as u8;
    }
}
