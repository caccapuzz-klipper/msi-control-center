use crate::backend::{IoPortTransport, MsiBackend};
use crate::error::{MsiError, Result};
use crate::types::BackendKind;
use std::sync::Mutex;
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
/// Dopo un timeout a transazione già iniziata l'EC (condiviso con ACPI.sys/BIOS) è in difficoltà:
/// insistere peggiora le cose. Ogni accesso viene sospeso per questo intervallo.
const EC_FAULT_COOLDOWN: Duration = Duration::from_secs(5);
/// Attesa massima per ogni passo di una transazione. L'EC serve anche ACPI.sys e il BIOS e può
/// rispondere in qualche decina di ms: un limite troppo corto interrompe transazioni sane a metà.
const EC_STATUS_TIMEOUT: Duration = Duration::from_millis(100);
/// Nei primi ms si interroga lo stato senza dormire: su Windows anche `sleep` di pochi µs
/// può durare fino a ~15 ms (risoluzione del timer), più di quanto l'EC impiega di solito.
const EC_STATUS_BUSY_POLL: Duration = Duration::from_millis(20);
const EC_IDLE_TIMEOUT: Duration = Duration::from_millis(80);

/// Wrapper sicuro sopra un trasporto porte I/O (`PawnIO` o `WinRing0`) che implementa
/// il protocollo ACPI EC (cap. 12.2-12.3) sincronizzato tramite mutex globale Windows `Global\Access_EC`.
pub struct AcpiEcBackend {
    transport: Box<dyn IoPortTransport>,
    kind: BackendKind,
    /// Fino a quando gli accessi EC sono sospesi dopo un errore a metà transazione.
    paused_until: Mutex<Option<Instant>>,
    #[cfg(windows)]
    ec_mutex: WinMutex,
}

impl AcpiEcBackend {
    pub fn new(transport: Box<dyn IoPortTransport>, kind: BackendKind) -> Self {
        Self {
            transport,
            kind,
            paused_until: Mutex::new(None),
            #[cfg(windows)]
            ec_mutex: WinMutex::create(),
        }
    }

    fn wait_for_status(&self, mask: u8, expected_set: bool) -> Result<()> {
        let start = Instant::now();
        loop {
            let status = self.transport.read_port_u8(PORT_COMMAND)?;
            let is_set = (status & mask) == mask;
            if is_set == expected_set {
                return Ok(());
            }
            let elapsed = start.elapsed();
            if elapsed >= EC_STATUS_TIMEOUT {
                break;
            }
            if elapsed < EC_STATUS_BUSY_POLL {
                // Ogni lettura di stato è già una chiamata al driver: basta cedere la CPU.
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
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

    /// Errore restituito mentre gli accessi sono sospesi, o `None` se si può procedere.
    fn paused_error(&self) -> Option<MsiError> {
        let mut paused = self.paused_until.lock().ok()?;
        match *paused {
            Some(until) if Instant::now() < until => Some(MsiError::EcTimeout {
                port: PORT_COMMAND,
                reason: format!(
                    "accesso EC sospeso per sicurezza dopo un timeout (ancora {}s)",
                    until.saturating_duration_since(Instant::now()).as_secs() + 1
                ),
            }),
            Some(_) => {
                *paused = None;
                None
            }
            None => None,
        }
    }

    fn pause_after_fault(&self) {
        if let Ok(mut paused) = self.paused_until.lock() {
            *paused = Some(Instant::now() + EC_FAULT_COOLDOWN);
        }
        tracing::warn!(
            "Timeout EC a transazione iniziata: accessi sospesi per {}s",
            EC_FAULT_COOLDOWN.as_secs()
        );
    }

    /// Esegue una transazione EC completa. `Ok(Err(e))` = fallita prima di inviare il comando
    /// (EC occupato, nessun effetto: si può riprovare); `Err(e)` = fallita a metà transazione.
    fn transaction<T>(&self, body: impl FnOnce() -> Result<T>) -> std::result::Result<Result<T>, MsiError> {
        #[cfg(windows)]
        let _guard = match self.ec_mutex.lock() {
            Ok(g) => g,
            Err(e) => return Ok(Err(e)),
        };
        if let Err(e) = self.wait_ec_idle().and_then(|_| self.wait_write()) {
            return Ok(Err(e));
        }
        // La transazione è fatta di più accessi alle porte: alzare la priorità riduce il rischio
        // che il thread venga sospeso a metà, lasciando l'EC in attesa mentre ACPI.sys lo usa.
        #[cfg(windows)]
        let _prio = PriorityBoost::new();
        let r = body();
        if r.is_err() {
            self.drain_output();
        }
        r.map(Ok)
    }

    /// Dopo una transazione interrotta l'EC può depositare la risposta in ritardo: va letta e scartata
    /// prima di lasciare l'EC, altrimenti ACPI.sys la scambierebbe per la risposta a un suo comando.
    fn drain_output(&self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            match self.transport.read_port_u8(PORT_COMMAND) {
                Ok(status) if status & EC_STATUS_OBF != 0 => {
                    let _ = self.transport.read_port_u8(PORT_DATA);
                }
                Ok(status) if status & EC_STATUS_IBF == 0 => return,
                Ok(_) => std::thread::yield_now(),
                Err(_) => return,
            }
        }
    }

    fn try_read_byte(&self, reg: u8) -> std::result::Result<Result<u8>, MsiError> {
        self.transaction(|| {
            self.transport.write_port_u8(PORT_COMMAND, 0x80)?;
            self.wait_write()?;
            self.transport.write_port_u8(PORT_DATA, reg)?;
            self.wait_write()?;
            self.wait_read()?;
            self.transport.read_port_u8(PORT_DATA)
        })
    }

    fn try_write_byte(&self, reg: u8, val: u8) -> std::result::Result<Result<()>, MsiError> {
        self.transaction(|| {
            self.transport.write_port_u8(PORT_COMMAND, 0x81)?;
            self.wait_write()?;
            self.transport.write_port_u8(PORT_DATA, reg)?;
            self.wait_write()?;
            self.transport.write_port_u8(PORT_DATA, val)?;
            self.wait_write()
        })
    }

    /// Riprova solo se l'EC era occupato prima di iniziare; un errore a metà transazione sospende
    /// gli accessi invece di insistere.
    fn run_with_retry<T>(
        &self,
        what: &str,
        op: impl Fn() -> std::result::Result<Result<T>, MsiError>,
    ) -> Result<T> {
        if let Some(e) = self.paused_error() {
            return Err(e);
        }
        let mut last_err = None;
        for attempt in 0..RW_MAX_RETRIES {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(4));
            }
            match op() {
                Ok(Ok(v)) => return Ok(v),
                Ok(Err(busy)) => last_err = Some(busy),
                Err(fault) => {
                    self.pause_after_fault();
                    return Err(fault);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| MsiError::EcTimeout {
            port: PORT_DATA,
            reason: format!("{what} fallito"),
        }))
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
        self.run_with_retry("read_ec_byte", || self.try_read_byte(reg))
    }

    fn write_ec_byte(&self, reg: u8, val: u8) -> Result<()> {
        self.run_with_retry("write_ec_byte", || self.try_write_byte(reg, val))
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

/// Alza la priorità del thread corrente per la durata di una transazione EC e poi la ripristina.
#[cfg(windows)]
struct PriorityBoost {
    previous: i32,
}

#[cfg(windows)]
impl PriorityBoost {
    fn new() -> Self {
        use windows::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        unsafe {
            let previous = GetThreadPriority(GetCurrentThread());
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            Self { previous }
        }
    }
}

#[cfg(windows)]
impl Drop for PriorityBoost {
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.previous));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// EC finto: inattivo finché non riceve un comando, poi resta bloccato con IBF acceso.
    struct StuckAfterCommand {
        stuck: AtomicBool,
        writes: AtomicUsize,
    }

    impl IoPortTransport for StuckAfterCommand {
        fn transport_name(&self) -> &'static str {
            "test"
        }
        fn read_port_u8(&self, _port: u16) -> Result<u8> {
            Ok(if self.stuck.load(Ordering::SeqCst) { EC_STATUS_IBF } else { 0 })
        }
        fn write_port_u8(&self, port: u16, _val: u8) -> Result<()> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            if port == PORT_COMMAND {
                self.stuck.store(true, Ordering::SeqCst);
            }
            Ok(())
        }
    }

    #[test]
    fn mid_transaction_timeout_pauses_ec_access() {
        let t = std::sync::Arc::new(StuckAfterCommand {
            stuck: AtomicBool::new(false),
            writes: AtomicUsize::new(0),
        });
        struct Shared(std::sync::Arc<StuckAfterCommand>);
        impl IoPortTransport for Shared {
            fn transport_name(&self) -> &'static str {
                "test"
            }
            fn read_port_u8(&self, port: u16) -> Result<u8> {
                self.0.read_port_u8(port)
            }
            fn write_port_u8(&self, port: u16, val: u8) -> Result<()> {
                self.0.write_port_u8(port, val)
            }
        }
        let ec = AcpiEcBackend::new(Box::new(Shared(t.clone())), BackendKind::PawnIo);

        assert!(ec.read_ec_byte(0x68).is_err());
        // Nessun nuovo tentativo dopo l'errore a metà transazione: un solo comando inviato.
        assert_eq!(t.writes.load(Ordering::SeqCst), 1);

        // Anche se l'EC torna libero, gli accessi restano sospesi senza toccare le porte.
        t.stuck.store(false, Ordering::SeqCst);
        assert!(ec.write_ec_byte(0x98, 0x80).is_err());
        assert_eq!(t.writes.load(Ordering::SeqCst), 1);
    }
}
