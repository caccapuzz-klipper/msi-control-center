use crate::backend::{IoPortTransport, MsiBackend};
use crate::error::{MsiError, Result};
use crate::types::BackendKind;
use std::time::{Duration, Instant};

const PORT_COMMAND: u16 = 0x66; // EC_SC
const PORT_DATA: u16 = 0x62; // EC_DATA

const EC_STATUS_OBF: u8 = 0x01; // Output Buffer Full
const EC_STATUS_IBF: u8 = 0x02; // Input Buffer Full
const EC_STATUS_BURST: u8 = 0x10; // Burst Mode Enabled
const EC_STATUS_SCI_EVT: u8 = 0x20; // SCI Event Pending (ACPI.sys query)
const EC_STATUS_SMI_EVT: u8 = 0x40; // SMI Event Pending
pub const EC_BUSY_MASK: u8 =
    EC_STATUS_OBF | EC_STATUS_IBF | EC_STATUS_BURST | EC_STATUS_SCI_EVT | EC_STATUS_SMI_EVT;

const RW_MAX_RETRIES: usize = 2;
const EC_STATUS_TIMEOUT: Duration = Duration::from_millis(10);
const EC_IDLE_TIMEOUT: Duration = Duration::from_millis(80);

/// Wrapper sicuro sopra un trasporto porte I/O (`PawnIO` o `WinRing0`) che implementa
/// il protocollo ACPI EC (cap. 12.2-12.3) sincronizzato tramite mutex globale Windows `Global\Access_EC`.
pub struct AcpiEcBackend {
    transport: Box<dyn IoPortTransport>,
    kind: BackendKind,
    #[cfg(windows)]
    ec_mutex: WinMutex,
}

impl AcpiEcBackend {
    pub fn new(transport: Box<dyn IoPortTransport>, kind: BackendKind) -> Self {
        Self {
            transport,
            kind,
            #[cfg(windows)]
            ec_mutex: WinMutex::create(),
        }
    }

    fn wait_for_status(&self, mask: u8, expected_set: bool) -> Result<()> {
        let start = Instant::now();
        let mut spins = 0u32;
        while start.elapsed() < EC_STATUS_TIMEOUT {
            let status = self.transport.read_port_u8(PORT_COMMAND)?;
            let is_set = (status & mask) == mask;
            if is_set == expected_set {
                return Ok(());
            }
            if spins < 12 {
                spins += 1;
                std::hint::spin_loop();
            } else {
                std::thread::sleep(Duration::from_micros(50));
            }
        }
        Err(MsiError::EcTimeout {
            port: PORT_COMMAND,
            reason: format!("timeout attesa bit {mask:#04X} == {expected_set}"),
        })
    }

    /// Attende che l'EC sia completamente idle (`EC_BUSY_MASK == 0`) prima di inviare un comando,
    /// lasciando finire eventuali transazioni in corso di `ACPI.sys` senza mai rubare `OBF`.
    fn wait_ec_idle(&self) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < EC_IDLE_TIMEOUT {
            let status = self.transport.read_port_u8(PORT_COMMAND)?;
            if (status & EC_BUSY_MASK) == 0 {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err(MsiError::EcTimeout {
            port: PORT_COMMAND,
            reason: "EC occupato (ACPI.sys/SCI attivo)".into(),
        })
    }

    fn wait_write(&self) -> Result<()> {
        self.wait_for_status(EC_STATUS_IBF, false)
    }

    fn wait_read(&self) -> Result<()> {
        self.wait_for_status(EC_STATUS_OBF, true)
    }

    fn try_read_byte(&self, reg: u8) -> Result<u8> {
        #[cfg(windows)]
        let _guard = self.ec_mutex.lock()?;

        self.wait_ec_idle()?;
        self.wait_write()?;
        self.transport.write_port_u8(PORT_COMMAND, 0x80)?;
        self.wait_write()?;
        self.transport.write_port_u8(PORT_DATA, reg)?;
        self.wait_write()?;
        self.wait_read()?;
        self.transport.read_port_u8(PORT_DATA)
    }

    fn try_write_byte(&self, reg: u8, val: u8) -> Result<()> {
        #[cfg(windows)]
        let _guard = self.ec_mutex.lock()?;

        self.wait_ec_idle()?;
        self.wait_write()?;
        self.transport.write_port_u8(PORT_COMMAND, 0x81)?;
        self.wait_write()?;
        self.transport.write_port_u8(PORT_DATA, reg)?;
        self.wait_write()?;
        self.transport.write_port_u8(PORT_DATA, val)?;
        self.wait_write()
    }
}

impl MsiBackend for AcpiEcBackend {
    fn name(&self) -> &'static str {
        self.transport.transport_name()
    }

    fn kind(&self) -> BackendKind {
        self.kind
    }

    fn is_direct_ec(&self) -> bool {
        true
    }

    fn read_ec_byte(&self, reg: u8) -> Result<u8> {
        let mut last_err = None;
        for attempt in 0..RW_MAX_RETRIES {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(4));
            }
            match self.try_read_byte(reg) {
                Ok(v) => return Ok(v),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| MsiError::EcTimeout {
            port: PORT_DATA,
            reason: "read_ec_byte fallito".into(),
        }))
    }

    fn write_ec_byte(&self, reg: u8, val: u8) -> Result<()> {
        let mut last_err = None;
        for attempt in 0..RW_MAX_RETRIES {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(4));
            }
            match self.try_write_byte(reg, val) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| MsiError::EcTimeout {
            port: PORT_DATA,
            reason: "write_ec_byte fallito".into(),
        }))
    }
}

#[cfg(windows)]
struct WinMutex {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for WinMutex {}
#[cfg(windows)]
unsafe impl Sync for WinMutex {}

#[cfg(windows)]
impl WinMutex {
    fn create() -> Self {
        use windows::core::w;
        use windows::Win32::System::Threading::CreateMutexW;

        let handle = unsafe { CreateMutexW(None, false, w!(r"Global\Access_EC")) }
            .or_else(|_| unsafe { CreateMutexW(None, false, w!(r"Local\Access_EC")) })
            .unwrap_or_default();
        Self { handle }
    }

    fn lock(&self) -> Result<WinMutexGuard<'_>> {
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::WaitForSingleObject;

        if self.handle.is_invalid() {
            return Ok(WinMutexGuard {
                handle: self.handle,
                _marker: std::marker::PhantomData,
            });
        }
        let res = unsafe { WaitForSingleObject(self.handle, 2000) };
        if res == WAIT_OBJECT_0 || res == WAIT_ABANDONED {
            Ok(WinMutexGuard {
                handle: self.handle,
                _marker: std::marker::PhantomData,
            })
        } else {
            Err(MsiError::Mutex(format!("WaitForSingleObject={:?}", res)))
        }
    }
}

#[cfg(windows)]
impl Drop for WinMutex {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(windows)]
struct WinMutexGuard<'a> {
    handle: windows::Win32::Foundation::HANDLE,
    _marker: std::marker::PhantomData<&'a WinMutex>,
}

#[cfg(windows)]
impl<'a> Drop for WinMutexGuard<'a> {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = windows::Win32::System::Threading::ReleaseMutex(self.handle);
            }
        }
    }
}
