pub mod acpi_ec;
pub mod mock;
pub mod pawnio;
pub mod winring0;
pub mod wmi2;

use crate::error::{MsiError, Result};
use crate::types::{BackendKind, EcFirmwareInfo, FanMode, FanProfile, PerfMode};

/// Trasporto di basso livello per porte I/O x86 (usato su porte EC 0x62 / 0x66).
pub trait IoPortTransport: Send + Sync {
    fn transport_name(&self) -> &'static str;
    fn read_port_u8(&self, port: u16) -> Result<u8>;
    fn write_port_u8(&self, port: u16, val: u8) -> Result<()>;
}

/// Astrazione unificata di accesso all'Embedded Controller MSI.
pub trait MsiBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn kind(&self) -> BackendKind;
    fn is_direct_ec(&self) -> bool;

    fn read_ec_byte(&self, reg: u8) -> Result<u8>;
    fn write_ec_byte(&self, reg: u8, val: u8) -> Result<()>;

    fn read_ec_word_be(&self, reg: u8) -> Result<u16> {
        let msb = self.read_ec_byte(reg)? as u16;
        let lsb = self.read_ec_byte(reg.wrapping_add(1))? as u16;
        Ok((msb << 8) | lsb)
    }

    fn read_ec_string(&self, start_reg: u8, len: usize) -> Result<String> {
        let mut bytes = Vec::with_capacity(len);
        for i in 0..len {
            let b = self.read_ec_byte(start_reg.wrapping_add(i as u8))?;
            if b == 0 {
                break;
            }
            if (32..=126).contains(&b) {
                bytes.push(b);
            } else {
                bytes.push(b'?');
            }
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn dump_all_256(&self) -> Result<[u8; 256]> {
        let mut buf = [0u8; 256];
        for (i, slot) in buf.iter_mut().enumerate() {
            *slot = self.read_ec_byte(i as u8)?;
        }
        Ok(buf)
    }

    /// Metodi opzionali ad alto livello (usati dal backend WMI2 che non espone byte arbitrari).
    fn wmi_get_ec_info(&self) -> Result<EcFirmwareInfo> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_fan_profile(&self, _gpu: bool, _offset_dt: bool) -> Result<FanProfile> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_set_fan_profile(&self, _prof: &FanProfile, _gpu: bool, _offset_dt: bool) -> Result<()> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_perf_mode(&self) -> Result<PerfMode> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_set_perf_mode(&self, _mode: PerfMode) -> Result<()> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_fan_mode(&self) -> Result<FanMode> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_set_fan_mode(&self, _mode: FanMode) -> Result<()> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_charge_limit(&self) -> Result<u8> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_set_charge_limit(&self, _pct: u8) -> Result<()> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_full_blast(&self) -> Result<bool> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_set_full_blast(&self, _enabled: bool) -> Result<()> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_temp(&self, _gpu: bool) -> Result<u8> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_fan_speed(&self, _gpu: bool) -> Result<u8> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }
    fn wmi_get_fan_rpms(&self) -> Result<Vec<i32>> {
        Err(MsiError::Unsupported {
            backend: self.name().to_string(),
            detail: "Use direct EC".into(),
        })
    }

    /// Tick opzionale (usato dal simulatore Mock per aggiornare temperature/RPM).
    fn tick_simulation(&self) {}
}

/// Crea il backend richiesto. In modalità `Auto` prova nell'ordine:
/// PawnIO (sicuro/HVCI) -> WinRing0 (compatibilità YAMDCC) -> WMI2 -> Mock (fallback sicuro).
pub fn create_backend(kind: BackendKind) -> Result<Box<dyn MsiBackend>> {
    match kind {
        BackendKind::PawnIo => Ok(Box::new(acpi_ec::AcpiEcBackend::new(
            Box::new(pawnio::PawnIoTransport::open()?),
            BackendKind::PawnIo,
        ))),
        BackendKind::WinRing0 => Ok(Box::new(acpi_ec::AcpiEcBackend::new(
            Box::new(winring0::WinRing0Transport::open()?),
            BackendKind::WinRing0,
        ))),
        BackendKind::Wmi2 => Ok(Box::new(wmi2::Wmi2Backend::open()?)),
        BackendKind::Mock => Ok(Box::new(mock::MockEcBackend::new_pulse17())),
        BackendKind::Auto => {
            if let Ok(t) = pawnio::PawnIoTransport::open() {
                tracing::info!("Backend selezionato automaticamente: PawnIO (LpcACPIEC)");
                return Ok(Box::new(acpi_ec::AcpiEcBackend::new(
                    Box::new(t),
                    BackendKind::PawnIo,
                )));
            }
            if let Ok(t) = winring0::WinRing0Transport::open() {
                tracing::info!("Backend selezionato automaticamente: WinRing0_1_2_0");
                return Ok(Box::new(acpi_ec::AcpiEcBackend::new(
                    Box::new(t),
                    BackendKind::WinRing0,
                )));
            }
            if let Ok(w) = wmi2::Wmi2Backend::open() {
                tracing::info!("Backend selezionato automaticamente: MSI_ACPI WMI2");
                return Ok(Box::new(w));
            }
            tracing::warn!(
                "Nessun driver EC/WMI2 disponibile (PawnIO non installato / permessi mancanti); avvio in modalità Simulazione (Mock)."
            );
            Ok(Box::new(mock::MockEcBackend::new_pulse17()))
        }
    }
}
