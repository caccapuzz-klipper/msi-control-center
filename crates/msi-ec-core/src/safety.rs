use crate::error::{MsiError, Result};
use crate::types::FanProfile;

#[derive(Debug, Clone, Default)]
pub struct CurveValidationReport {
    pub warnings: Vec<String>,
}

/// Valida una curva ventole a 7 punti prima di scriverla sull'EC.
/// Se `allow_risky_cooling` è `false`, blocca curve con 0% sopra 75°C o <50% sopra 90°C.
pub fn validate_fan_profile(
    profile: &FanProfile,
    max_speed: u8,
    allow_risky_cooling: bool,
) -> Result<CurveValidationReport> {
    let mut warnings = Vec::new();
    let t = &profile.thresholds;

    if t[0].speed > max_speed {
        return Err(MsiError::InvalidCurve(format!(
            "Punto 0: velocità {}% supera il massimo ({max_speed}%)",
            t[0].speed
        )));
    }

    for i in 1..7 {
        if t[i].speed > max_speed {
            return Err(MsiError::InvalidCurve(format!(
                "Punto {i}: velocità {}% supera il massimo ({max_speed}%)",
                t[i].speed
            )));
        }
        if t[i].t_up > 100 {
            return Err(MsiError::InvalidCurve(format!(
                "Punto {i}: temperatura Tup={}°C supera 100°C",
                t[i].t_up
            )));
        }
        if t[i].t_up < t[i - 1].t_up {
            return Err(MsiError::InvalidCurve(format!(
                "Punto {i}: Tup ({}°C) non può essere inferiore al punto precedente ({}°C)",
                t[i].t_up,
                t[i - 1].t_up
            )));
        }
        if t[i].t_down > t[i].t_up {
            return Err(MsiError::InvalidCurve(format!(
                "Punto {i}: Tdown ({}°C) non può superare Tup ({}°C)",
                t[i].t_down, t[i].t_up
            )));
        }
        if t[i].t_up >= 75 && t[i].speed == 0 {
            let msg = format!(
                "Attenzione termica: punto {i} ha ventola 0% a {}°C",
                t[i].t_up
            );
            if !allow_risky_cooling {
                return Err(MsiError::InvalidCurve(msg));
            }
            warnings.push(msg);
        }
        if t[i].t_up >= 90 && t[i].speed < 50 {
            let msg = format!(
                "Attenzione termica: punto {i} ha ventola solo al {}% a {}°C",
                t[i].speed, t[i].t_up
            );
            if !allow_risky_cooling {
                return Err(MsiError::InvalidCurve(msg));
            }
            warnings.push(msg);
        }
    }

    Ok(CurveValidationReport { warnings })
}

/// Rileva servizi Windows attivi che possono entrare in conflitto scrivendo sull'EC MSI.
pub fn detect_conflicting_services() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::Services::{
            CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
            SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
            SERVICE_STATUS_PROCESS,
        };

        const CANDIDATES: &[(&str, &str)] = &[
            ("yamdccsvc", "YAMDCC Service (yamdccsvc)"),
            ("MSI_Central_Service", "MSI Central Service"),
            ("MSI_Center_Service", "MSI Center Service"),
            ("MSIFoundationService", "MSI Foundation Service"),
            ("DragonCenterService", "MSI Dragon Center"),
        ];

        let mut running = Vec::new();
        let Ok(scm) = (unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }) else {
            return running;
        };

        for (svc_name, label) in CANDIDATES {
            let wide: Vec<u16> = svc_name.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(svc) = unsafe { OpenServiceW(scm, PCWSTR(wide.as_ptr()), SERVICE_QUERY_STATUS) }
            {
                let mut ssp = SERVICE_STATUS_PROCESS::default();
                let mut needed = 0u32;
                let buf = unsafe {
                    std::slice::from_raw_parts_mut(
                        &mut ssp as *mut SERVICE_STATUS_PROCESS as *mut u8,
                        std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
                    )
                };
                if unsafe { QueryServiceStatusEx(svc, SC_STATUS_PROCESS_INFO, Some(buf), &mut needed) }
                    .is_ok()
                    && ssp.dwCurrentState == SERVICE_RUNNING
                {
                    running.push((*label).to_string());
                }
                unsafe {
                    let _ = CloseServiceHandle(svc);
                }
            }
        }

        unsafe {
            let _ = CloseServiceHandle(scm);
        }
        running
    }

    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Arresta subito il servizio `yamdccsvc` (richiede privilegi di Amministratore).
pub fn stop_yamdcc_service() -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let out = std::process::Command::new("sc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["stop", "yamdccsvc"])
            .output()?;
        if out.status.success() {
            return Ok(());
        }
        let msg = String::from_utf8_lossy(&out.stdout).to_string()
            + &String::from_utf8_lossy(&out.stderr);
        if msg.contains("1062") {
            return Ok(()); // già fermo
        }
        Err(MsiError::Win32(format!(
            "Impossibile fermare yamdccsvc (esegui l'app come Amministratore): {}",
            msg.trim()
        )))
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Arresta e disabilita `yamdccsvc` all'avvio di Windows.
pub fn disable_yamdcc_service() -> Result<()> {
    let _ = stop_yamdcc_service();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let out = std::process::Command::new("sc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["config", "yamdccsvc", "start=", "disabled"])
            .output()?;
        if out.status.success() {
            return Ok(());
        }
        let msg = String::from_utf8_lossy(&out.stdout).to_string()
            + &String::from_utf8_lossy(&out.stderr);
        Err(MsiError::Win32(format!(
            "Impossibile disabilitare yamdccsvc (esegui come Amministratore): {}",
            msg.trim()
        )))
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Verifica se il processo corrente ha privilegi di Amministratore.
pub fn is_process_elevated() -> bool {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut elev = TOKEN_ELEVATION::default();
            let mut ret_len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elev as *mut TOKEN_ELEVATION as *mut c_void),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
            .is_ok();
            let _ = CloseHandle(token);
            ok && elev.TokenIsElevated != 0
        }
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Riavvia l'eseguibile corrente richiedendo il prompt UAC Amministratore nativo (`ShellExecuteW`) con `--replace`.
/// Restituisce `Err` se l'utente annulla il prompt UAC, così la finestra corrente NON viene chiusa per errore.
pub fn relaunch_as_admin() -> Result<()> {
    #[cfg(windows)]
    {
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe = std::env::current_exe()?;
        let exe_wide: Vec<u16> = exe
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let hinst = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                PCWSTR(exe_wide.as_ptr()),
                w!("--replace"),
                None,
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) <= 32 {
            return Err(MsiError::Win32(
                "Elevazione UAC annullata o rifiutata".into(),
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Guardia Single-Instance Windows con eventi per mostrare l'istanza esistente o sostituirla (`--replace`).
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    mutex: windows::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    show_event: windows::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    quit_event: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for SingleInstanceGuard {}
#[cfg(windows)]
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    pub fn acquire(replace_existing: bool) -> Option<Self> {
        #[cfg(windows)]
        {
            use std::ffi::c_void;
            use windows::core::w;
            use windows::Win32::Foundation::{
                CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE,
            };
            use windows::Win32::Security::{
                InitializeSecurityDescriptor, SetSecurityDescriptorDacl, PSECURITY_DESCRIPTOR,
                SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
            };
            use windows::Win32::System::Threading::{
                CreateEventW, CreateMutexW, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
            };
            const SECURITY_DESCRIPTOR_REVISION: u32 = 1;

            let mutex_name = w!(r"Local\MSIControlCenter_SingleInstance");
            let show_name = w!(r"Local\MSIControlCenter_Show");
            let quit_name = w!(r"Local\MSIControlCenter_Quit");

            // NULL DACL consente a un doppio click standard (non-Admin) di inviare `Show`
            // anche quando l'istanza attiva gira già come Amministratore!
            let mut sd = SECURITY_DESCRIPTOR::default();
            let p_sd = PSECURITY_DESCRIPTOR(&mut sd as *mut SECURITY_DESCRIPTOR as *mut c_void);
            let sa_opt = unsafe {
                if InitializeSecurityDescriptor(p_sd, SECURITY_DESCRIPTOR_REVISION).is_ok()
                    && SetSecurityDescriptorDacl(p_sd, true, None, false).is_ok()
                {
                    Some(SECURITY_ATTRIBUTES {
                        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                        lpSecurityDescriptor: p_sd.0,
                        bInheritHandle: false.into(),
                    })
                } else {
                    None
                }
            };
            let sa_ptr = sa_opt.as_ref().map(|s| s as *const SECURITY_ATTRIBUTES);

            if replace_existing {
                if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, quit_name) } {
                    unsafe {
                        let _ = SetEvent(ev);
                        let _ = CloseHandle(ev);
                    }
                }
                for _ in 0..40 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    if let Ok(m) = unsafe { CreateMutexW(sa_ptr, true, mutex_name) } {
                        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
                        if !exists {
                            let show_event = unsafe { CreateEventW(sa_ptr, false, false, show_name) }
                                .unwrap_or(HANDLE::default());
                            let quit_event = unsafe { CreateEventW(sa_ptr, false, false, quit_name) }
                                .unwrap_or(HANDLE::default());
                            return Some(Self {
                                mutex: m,
                                show_event,
                                quit_event,
                            });
                        }
                        unsafe {
                            let _ = CloseHandle(m);
                        }
                    }
                }
            }

            let mutex = unsafe { CreateMutexW(sa_ptr, true, mutex_name) }.ok()?;
            if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                if !replace_existing {
                    if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, show_name) } {
                        unsafe {
                            let _ = SetEvent(ev);
                            let _ = CloseHandle(ev);
                        }
                    }
                    unsafe {
                        let _ = CloseHandle(mutex);
                    }
                    return None;
                }
            }

            let show_event =
                unsafe { CreateEventW(sa_ptr, false, false, show_name) }.unwrap_or(HANDLE::default());
            let quit_event =
                unsafe { CreateEventW(sa_ptr, false, false, quit_name) }.unwrap_or(HANDLE::default());

            Some(Self {
                mutex,
                show_event,
                quit_event,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = replace_existing;
            Some(Self {})
        }
    }

    pub fn poll_show_requested(&self) -> bool {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::WAIT_OBJECT_0;
            use windows::Win32::System::Threading::WaitForSingleObject;
            if self.show_event.is_invalid() {
                return false;
            }
            unsafe { WaitForSingleObject(self.show_event, 0) == WAIT_OBJECT_0 }
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn poll_quit_requested(&self) -> bool {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::WAIT_OBJECT_0;
            use windows::Win32::System::Threading::WaitForSingleObject;
            if self.quit_event.is_invalid() {
                return false;
            }
            unsafe { WaitForSingleObject(self.quit_event, 0) == WAIT_OBJECT_0 }
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::ReleaseMutex;
        unsafe {
            if !self.mutex.is_invalid() {
                let _ = ReleaseMutex(self.mutex);
                let _ = CloseHandle(self.mutex);
            }
            if !self.show_event.is_invalid() {
                let _ = CloseHandle(self.show_event);
            }
            if !self.quit_event.is_invalid() {
                let _ = CloseHandle(self.quit_event);
            }
        }
    }
}
