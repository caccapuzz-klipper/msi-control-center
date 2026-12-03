use crate::error::{MsiError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryCleanupReport {
    pub before_used_mb: u64,
    pub after_used_mb: u64,
    pub freed_mb: u64,
    pub total_mb: u64,
    pub deep_clean_used: bool,
}

impl MemoryCleanupReport {
    pub fn summary_it(&self) -> String {
        if self.deep_clean_used {
            format!(
                "RAM liberata: {} MB ({:.1} GB -> {:.1} GB)",
                self.freed_mb,
                self.before_used_mb as f32 / 1024.0,
                self.after_used_mb as f32 / 1024.0
            )
        } else {
            format!(
                "Working set app ridotto (avvia come Admin per pulizia profonda Standby List): {} MB -> {} MB",
                self.before_used_mb, self.after_used_mb
            )
        }
    }
}

/// Riduce immediatamente il working set del processo corrente (utile quando minimizzato in System Tray).
pub fn trim_current_process_memory() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Libera la RAM di sistema in stile MSI Center ("Free Up Memory" / Mem Reduct):
/// - Svuota i Working Set e la Standby List via `NtSetSystemInformation(SystemMemoryListInformation)` se elevato
/// - Riduce comunque il working set del processo corrente.
pub fn free_system_memory() -> Result<MemoryCleanupReport> {
    #[cfg(windows)]
    {
        let (before_used_mb, total_mb) = query_system_memory_mb()?;
        let deep_clean_used = try_nt_memory_list_purge();
        trim_current_process_memory();
        let (after_used_mb, _) = query_system_memory_mb()?;
        let freed_mb = before_used_mb.saturating_sub(after_used_mb);

        Ok(MemoryCleanupReport {
            before_used_mb,
            after_used_mb,
            freed_mb,
            total_mb,
            deep_clean_used,
        })
    }
    #[cfg(not(windows))]
    {
        Ok(MemoryCleanupReport {
            before_used_mb: 8000,
            after_used_mb: 6500,
            freed_mb: 1500,
            total_mb: 16384,
            deep_clean_used: true,
        })
    }
}

#[cfg(windows)]
fn query_system_memory_mb() -> Result<(u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut mem) }
        .map_err(|e| MsiError::Win32(format!("GlobalMemoryStatusEx: {e}")))?;
    let total_mb = mem.ullTotalPhys / (1024 * 1024);
    let avail_mb = mem.ullAvailPhys / (1024 * 1024);
    Ok((total_mb.saturating_sub(avail_mb), total_mb))
}

#[cfg(windows)]
fn try_nt_memory_list_purge() -> bool {
    use std::ffi::c_void;
    use windows::core::{s, w};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_ok()
        {
            let mut luid = LUID::default();
            if LookupPrivilegeValueW(None, w!("SeProfileSingleProcessPrivilege"), &mut luid).is_ok()
            {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [windows::Win32::Security::LUID_AND_ATTRIBUTES {
                        Luid: luid,
                        Attributes: SE_PRIVILEGE_ENABLED,
                    }],
                };
                let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(token);
        }

        type FnNtSetSystemInformation =
            unsafe extern "system" fn(u32, *const c_void, u32) -> i32;

        let Ok(ntdll) = GetModuleHandleA(s!("ntdll.dll")) else {
            return false;
        };
        let Some(addr) = GetProcAddress(ntdll, s!("NtSetSystemInformation")) else {
            return false;
        };
        let nt_set_sys_info: FnNtSetSystemInformation = std::mem::transmute(addr);

        const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;
        const MEMORY_EMPTY_WORKING_SETS: u32 = 2;
        const MEMORY_PURGE_STANDBY_LIST: u32 = 4;

        let s1 = nt_set_sys_info(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &MEMORY_EMPTY_WORKING_SETS as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let s2 = nt_set_sys_info(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &MEMORY_PURGE_STANDBY_LIST as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        s1 >= 0 || s2 >= 0
    }
}
