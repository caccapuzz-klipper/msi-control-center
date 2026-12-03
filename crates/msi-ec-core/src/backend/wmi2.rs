use crate::backend::MsiBackend;
use crate::error::{MsiError, Result};
use crate::types::BackendKind;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Mutex;
    use windows::core::{w, BSTR};
    use windows::Win32::System::Com::{
        CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket, CoCreateInstance,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator,
    };

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    pub struct Wmi2Backend {
        services: Mutex<IWbemServices>,
    }

    unsafe impl Send for Wmi2Backend {}
    unsafe impl Sync for Wmi2Backend {}

    impl Wmi2Backend {
        pub fn open() -> Result<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let _ = CoInitializeSecurity(
                    None,
                    -1,
                    None,
                    None,
                    RPC_C_AUTHN_LEVEL_DEFAULT,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                    None,
                );

                let locator: IWbemLocator =
                    CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| MsiError::Win32(format!("WbemLocator: {e}")))?;

                let services = locator
                    .ConnectServer(
                        &BSTR::from(r"root\WMI"),
                        &BSTR::new(),
                        &BSTR::new(),
                        &BSTR::new(),
                        0,
                        &BSTR::new(),
                        None,
                    )
                    .map_err(|e| MsiError::Win32(format!("ConnectServer(root\\WMI): {e}")))?;

                let _ = CoSetProxyBlanket(
                    &services,
                    RPC_C_AUTHN_WINNT,
                    RPC_C_AUTHZ_NONE,
                    None,
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                );

                // Verifica presenza istanza MSI_ACPI
                let mut obj: Option<IWbemClassObject> = None;
                services
                    .GetObject(
                        &BSTR::from(r"MSI_ACPI.InstanceName='ACPI\PNP0C14\0_0'"),
                        Default::default(),
                        None,
                        Some(&mut obj),
                        None,
                    )
                    .map_err(|e| {
                        MsiError::Driver(format!(
                            "Classe WMI2 MSI_ACPI non trovata su questo sistema: {e}"
                        ))
                    })?;

                let _ = w!("MSI_ACPI");
                Ok(Self {
                    services: Mutex::new(services),
                })
            }
        }
    }

    impl MsiBackend for Wmi2Backend {
        fn name(&self) -> &'static str {
            "MSI_ACPI (WMI2)"
        }

        fn kind(&self) -> BackendKind {
            BackendKind::Wmi2
        }

        fn is_direct_ec(&self) -> bool {
            false
        }

        fn read_ec_byte(&self, _reg: u8) -> Result<u8> {
            let _lock = self.services.lock().map_err(|e| MsiError::Win32(e.to_string()))?;
            Err(MsiError::Unsupported {
                backend: "WMI2".into(),
                detail: "Il backend WMI2 non supporta letture EC arbitrarie".into(),
            })
        }

        fn write_ec_byte(&self, _reg: u8, _val: u8) -> Result<()> {
            Err(MsiError::Unsupported {
                backend: "WMI2".into(),
                detail: "Il backend WMI2 non supporta scritture EC arbitrarie".into(),
            })
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct Wmi2Backend;
    impl Wmi2Backend {
        pub fn open() -> Result<Self> {
            Err(MsiError::Unsupported {
                backend: "WMI2".into(),
                detail: "Solo Windows".into(),
            })
        }
    }
    impl MsiBackend for Wmi2Backend {
        fn name(&self) -> &'static str {
            "WMI2"
        }
        fn kind(&self) -> BackendKind {
            BackendKind::Wmi2
        }
        fn is_direct_ec(&self) -> bool {
            false
        }
        fn read_ec_byte(&self, _reg: u8) -> Result<u8> {
            unreachable!()
        }
        fn write_ec_byte(&self, _reg: u8, _val: u8) -> Result<()> {
            unreachable!()
        }
    }
}

pub use imp::Wmi2Backend;
