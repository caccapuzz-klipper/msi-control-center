pub mod models;

use crate::backend::MsiBackend;
use crate::types::EcGeneration;
pub use models::{BitRegister, MsiModelSpec, RpmChannel};

struct FirmwareEntry {
    prefix: &'static str,
    model: &'static str,
    ec_gen: EcGeneration,
    has_dgpu_fan: bool,
    fn_win_invert: bool,
    mono_kbd_bl: bool,
    rpm_cpu_first: bool,
}

const KNOWN_FIRMWARES: &[FirmwareEntry] = &[
    // === Gen 2 (CONF_G2_10 — 12th/13th/14th/Core Ultra & tuo Pulse 17 B13VGK) ===
    FirmwareEntry { prefix: "17L5EMS1.1", model: "MSI Pulse 17 / Katana 17 B13V (MS-17L5)", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17L5EMS2.1", model: "MSI Katana 17 B12UCXK / B12VEK", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17L7EMS1.1", model: "MSI Katana 17 HX B14WGK", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1585EMS1.1", model: "MSI Pulse 15 / Katana 15 B13V / Creator M16", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1585EMS2.1", model: "MSI Katana 15 B12VEK / B12VFK / B12VGK", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15M1IMS1.1", model: "MSI Vector GP68 HX 12V / 13V", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15M1IMS2.1", model: "MSI Raider GE68 HX / Vector 16 HX A13V/A14V", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15M2IMS1.1", model: "MSI Raider GE68HX 13V / Vector GP68HX 13VF", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15M2IMS2.1", model: "MSI Raider GE68 HX 14VGG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15M3EMS1.1", model: "MSI Vector 16 HX AI A2XWHG / A2XWIG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15P2EMS1.1", model: "MSI Sword 16 HX B13V / B14V", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15P3EMS1.1", model: "MSI Pulse 16 AI C1VGKG / C1VFKG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15P4EMS1.1", model: "MSI Crosshair 16 HX AI D2XW", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15K2EMS1.1", model: "MSI Cyborg 15 AI A1VFK", ec_gen: EcGeneration::Gen2, has_dgpu_fan: false, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "15K1IMS1.1", model: "MSI Cyborg 15 A12VF / A13VF", ec_gen: EcGeneration::Gen2, has_dgpu_fan: false, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17Q1IMS1.1", model: "MSI Titan GT77 12UHS", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17Q2IMS1.1", model: "MSI Titan GT77HX 13VH", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17S1IMS1.1", model: "MSI Raider GE78HX 13VI", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17S1IMS2.1", model: "MSI Raider GE78 HX 14V / Vector 17 HX", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17S3EMS1.1", model: "MSI Vector 17 HX AI A2XWHG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17T2EMS1.1", model: "MSI Sword 17 HX B14VGKG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1822EMS1.1", model: "MSI Titan 18 HX A14V", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1824EMS1.1", model: "MSI Raider 18 HX AI A2XWJG / Titan 18", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17P1EMS1.1", model: "MSI Stealth GS77 12U", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17P2EMS1.1", model: "MSI Stealth 17 Studio A13VI", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17N1EMS1.1", model: "MSI Creator Z17 A12UGST", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },

    // === Gen 2 (CONF_G2_0..G2_6 — 11th/12th/AMD Bravo/Alpha/Prestige/GF) ===
    FirmwareEntry { prefix: "16R6EMS1.1", model: "MSI GF63 Thin 11SC / 11UC", ec_gen: EcGeneration::Gen2, has_dgpu_fan: false, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "16R5EMS1.1", model: "MSI GF63 Thin 10SC", ec_gen: EcGeneration::Gen2, has_dgpu_fan: false, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1581EMS1.1", model: "MSI Katana GF66 11UE / 11UG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1582EMS1.1", model: "MSI Pulse GL66 11UDK / Katana GF66 11UC", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1583EMS1.1", model: "MSI Katana GF66 12UG / Crosshair 15 B12U", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1584EMS1.1", model: "MSI Katana GF66 12UC / 12UD", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "158NIMS1.1", model: "MSI Bravo 15 C7UCX / C7V", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "158PIMS1.1", model: "MSI Bravo 15 B7ED", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17L1EMS1.1", model: "MSI Katana GF76 11UE / Crosshair 17 A11", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17L3EMS1.1", model: "MSI Crosshair 17 B12UGZ / Katana GF76 12UG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17LNIMS1.1", model: "MSI Bravo 17 C7VE", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17KKIMS1.1", model: "MSI Alpha 17 C7VF", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1563EMS1.1", model: "MSI Stealth 15M A11SDK", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "17M1EMS1.1", model: "MSI Stealth GS76 11UG", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: false, rpm_cpu_first: true },
    FirmwareEntry { prefix: "14C4EMS1.1", model: "MSI Prestige 14 A11SCX", ec_gen: EcGeneration::Gen2, has_dgpu_fan: false, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "16S6EMS1.1", model: "MSI Prestige 15 A11SCX", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },
    FirmwareEntry { prefix: "1591EMS1.1", model: "MSI Summit E16 Flip A11UCT", ec_gen: EcGeneration::Gen2, has_dgpu_fan: true, fn_win_invert: true, mono_kbd_bl: true, rpm_cpu_first: true },

    // === Gen 1 (CONF_G1_0..G1_13 — 10th gen o precedenti / Modern 15 A5M / GF75 / GP/GE/GS) ===
    FirmwareEntry { prefix: "155LEMS1.1", model: "MSI Modern 15 A5M", ec_gen: EcGeneration::Gen1, has_dgpu_fan: false, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16U7EMS1.1", model: "MSI GP65 / GL65 Leopard 10S", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: false, rpm_cpu_first: false },
    FirmwareEntry { prefix: "17E7EMS1.1", model: "MSI GL75 Leopard 10SDR / 10SFR", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: false, rpm_cpu_first: false },
    FirmwareEntry { prefix: "17F2EMS1.1", model: "MSI GF75 Thin 9SC", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "17F5EMS1.1", model: "MSI GF75 Thin 10UEK", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16R1EMS1.1", model: "MSI GF63 Thin 8RC / 9SC", ec_gen: EcGeneration::Gen1, has_dgpu_fan: false, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16R4EMS1.1", model: "MSI GF63 Thin 10SCXR", ec_gen: EcGeneration::Gen1, has_dgpu_fan: false, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16W1EMS1.1", model: "MSI GF65 Thin 9SD / 10SDR", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: true, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16Q4EMS1.1", model: "MSI GS65 Stealth 9SD / 9SE", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: false, rpm_cpu_first: false },
    FirmwareEntry { prefix: "16P7EMS1.1", model: "MSI GE63 Raider RGB 9SE", ec_gen: EcGeneration::Gen1, has_dgpu_fan: true, fn_win_invert: false, mono_kbd_bl: false, rpm_cpu_first: false },
];

/// Risolve il modello MSI dalla stringa firmware EC (o tramite euristica se non in elenco).
pub fn resolve_model_spec(
    ec_version: &str,
    backend: &dyn MsiBackend,
    system_model_hint: Option<&str>,
) -> MsiModelSpec {
    let trimmed = ec_version.trim();
    if let Some(entry) = KNOWN_FIRMWARES
        .iter()
        .find(|e| !trimmed.is_empty() && trimmed.starts_with(e.prefix))
    {
        let mut spec = match entry.ec_gen {
            EcGeneration::Gen1 => MsiModelSpec::gen1_default(entry.model, entry.prefix),
            EcGeneration::Gen2 => MsiModelSpec::gen2_default(entry.model, entry.prefix),
        };
        spec.has_dgpu_fan = entry.has_dgpu_fan;
        if let Some(ref mut swap) = spec.fn_win_swap {
            swap.invert = entry.fn_win_invert;
        }
        spec.kbd_backlight_reg = if entry.mono_kbd_bl {
            Some(match entry.ec_gen {
                EcGeneration::Gen1 => 0xF3,
                EcGeneration::Gen2 => 0xD3,
            })
        } else {
            None
        };
        spec.rpm_channels = if entry.has_dgpu_fan {
            if entry.rpm_cpu_first {
                vec![
                    RpmChannel { label: "CPU Fan".into(), reg: 0xC8 },
                    RpmChannel { label: "GPU Fan".into(), reg: 0xCA },
                ]
            } else {
                vec![
                    RpmChannel { label: "CPU Fan".into(), reg: 0xCC },
                    RpmChannel { label: "GPU Fan".into(), reg: 0xCA },
                ]
            }
        } else {
            vec![RpmChannel { label: "CPU Fan".into(), reg: 0xC8 }]
        };
        return spec;
    }

    // Fallback euristico universale per qualsiasi MSI non presente nel DB statico
    let model_label = system_model_hint
        .filter(|s| !s.is_empty())
        .map(|s| format!("{s} (Auto-Detected)"))
        .unwrap_or_else(|| "MSI Laptop (Auto-Detected)".to_string());

    if !backend.is_direct_ec() {
        let mut spec = MsiModelSpec::gen2_default(model_label, trimmed);
        spec.is_auto_detected = true;
        return spec;
    }

    let gen2_fan_mode = backend.read_ec_byte(0xD4).unwrap_or(0);
    let gen2_chg = backend.read_ec_byte(0xD7).unwrap_or(0);
    let gen1_fan_mode = backend.read_ec_byte(0xF4).unwrap_or(0);

    let is_gen2 = matches!(gen2_fan_mode, 0x0D | 0x1D | 0x4D | 0x8D)
        || (gen2_chg & 0x80) == 0x80
        || !matches!(gen1_fan_mode, 0x0D | 0x1D | 0x4D | 0x8D);

    let mut spec = if is_gen2 {
        MsiModelSpec::gen2_default(model_label, trimmed)
    } else {
        MsiModelSpec::gen1_default(model_label, trimmed)
    };
    spec.is_auto_detected = true;

    // Rileva retroilluminazione monocromatica via bit 7
    let kbl_reg = if is_gen2 { 0xD3 } else { 0xF3 };
    if let Ok(v) = backend.read_ec_byte(kbl_reg) {
        spec.kbd_backlight_reg = if (v & 0x80) != 0 { Some(kbl_reg) } else { None };
    }

    // Rileva presenza seconda ventola GPU controllando 0x80/0x8A..0x90/0xCA
    let gpu_up_0 = backend.read_ec_byte(0x82).unwrap_or(0);
    let gpu_spd_1 = backend.read_ec_byte(0x8B).unwrap_or(0);
    spec.has_dgpu_fan = gpu_up_0 > 0 || gpu_spd_1 > 0;
    if !spec.has_dgpu_fan {
        spec.rpm_channels = vec![RpmChannel { label: "CPU Fan".into(), reg: 0xC8 }];
    }

    spec
}
