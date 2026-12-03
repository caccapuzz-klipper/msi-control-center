use crate::error::{MsiError, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuTurboMode {
    Disabled = 0,
    Enabled = 1,
    Aggressive = 2,
    EfficientAggressive = 4,
}

impl CpuTurboMode {
    pub fn from_powercfg_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Disabled),
            1 => Some(Self::Enabled),
            2 => Some(Self::Aggressive),
            4 => Some(Self::EfficientAggressive),
            _ => None,
        }
    }

    pub fn label_it(self) -> &'static str {
        match self {
            Self::Disabled => "Disabilitato (Max risparmio / -15°C)",
            Self::Enabled => "Abilitato",
            Self::Aggressive => "Aggressivo (Default)",
            Self::EfficientAggressive => "Efficient Aggressive (Consigliato)",
        }
    }
}

/// Imposta la modalità Turbo Boost CPU sul piano energetico Windows attivo tramite `powercfg`.
pub fn set_cpu_turbo_mode(mode: CpuTurboMode) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let val = (mode as u32).to_string();
        for flag in ["-setacvalueindex", "-setdcvalueindex"] {
            let status = Command::new("powercfg")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    flag,
                    "SCHEME_CURRENT",
                    "54533251-82be-4824-96c1-47b60b740d00",
                    "be337238-0d82-4146-a960-4f3749d470c7",
                    &val,
                ])
                .status()?;
            if !status.success() {
                return Err(MsiError::Win32(format!(
                    "powercfg {flag} fallito con codice {:?}",
                    status.code()
                )));
            }
        }
        let _ = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-setactive", "SCHEME_CURRENT"])
            .status();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Ok(())
    }
}

/// Imposta priorità alta su un processo di gioco rilevato da Smart Scenario.
pub fn set_process_high_priority(pid: u32) -> Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, SetPriorityClass, HIGH_PRIORITY_CLASS, PROCESS_SET_INFORMATION,
        };
        let handle = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }
            .map_err(|e| MsiError::Win32(format!("OpenProcess({pid}): {e}")))?;
        let res = unsafe { SetPriorityClass(handle, HIGH_PRIORITY_CLASS) };
        unsafe {
            let _ = CloseHandle(handle);
        }
        res.map_err(|e| MsiError::Win32(format!("SetPriorityClass({pid}): {e}")))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Ok(())
    }
}

const TASK_NAME: &str = "MSIControlCenterAutostart";

/// Abilita o disabilita l'avvio automatico con privilegi elevati (Task Scheduler, senza prompt UAC).
pub fn set_autostart_task(enabled: bool, start_minimized: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if !enabled {
            let _ = Command::new("schtasks")
                .creation_flags(CREATE_NO_WINDOW)
                .args(["/Delete", "/TN", TASK_NAME, "/F"])
                .status();
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        let args = if start_minimized {
            format!("\"{}\" --minimized", exe.display())
        } else {
            format!("\"{}\"", exe.display())
        };
        let out = Command::new("schtasks")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &args,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(MsiError::Win32(format!(
                "schtasks /Create fallito: {}",
                String::from_utf8_lossy(&out.stderr)
            )))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (enabled, start_minimized);
        Ok(())
    }
}

pub fn is_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        Command::new("schtasks")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/Query", "/TN", TASK_NAME])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Blocco temporaneo dei tasti Windows (`VK_LWIN` / `VK_RWIN`) tramite hook `WH_KEYBOARD_LL` durante il Gaming Boost.
pub struct WinKeyBlocker {
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    handle: Option<std::thread::JoinHandle<()>>,
}

impl WinKeyBlocker {
    pub fn start() -> Self {
        #[cfg(windows)]
        {
            use std::sync::mpsc;
            use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
            use windows::Win32::System::Threading::GetCurrentThreadId;
            use windows::Win32::UI::WindowsAndMessaging::{
                CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
                UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
            };

            unsafe extern "system" fn ll_kbd_proc(
                code: i32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if code >= 0 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
                    let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
                    if kb.vkCode == 0x5B || kb.vkCode == 0x5C {
                        return LRESULT(1);
                    }
                }
                unsafe { CallNextHookEx(None, code, wparam, lparam) }
            }

            let (tid_tx, tid_rx) = mpsc::sync_channel::<u32>(1);
            let handle = std::thread::Builder::new()
                .name("win-key-blocker".into())
                .spawn(move || unsafe {
                    let tid = GetCurrentThreadId();
                    let _ = tid_tx.send(tid);
                    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd_proc), None, 0).ok();
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).into() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if let Some(h) = hook {
                        let _ = UnhookWindowsHookEx(h);
                    }
                })
                .ok();
            let thread_id = tid_rx
                .recv_timeout(std::time::Duration::from_millis(500))
                .unwrap_or(0);
            Self { thread_id, handle }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }

    pub fn stop(mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for WinKeyBlocker {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}
