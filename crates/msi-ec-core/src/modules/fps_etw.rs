use crate::types::FpsStats;
use std::collections::VecDeque;

/// Finestra mobile dei frametime in millisecondi per il calcolo di FPS, Avg, 1% Low e 0.1% Low.
pub struct FrametimeWindow {
    samples_ms: VecDeque<f32>,
    capacity: usize,
}

impl FrametimeWindow {
    pub fn new(capacity: usize) -> Self {
        Self {
            samples_ms: VecDeque::with_capacity(capacity),
            capacity: capacity.max(10),
        }
    }

    pub fn push(&mut self, frametime_ms: f32) {
        if !(0.05..=2000.0).contains(&frametime_ms) {
            return;
        }
        if self.samples_ms.len() >= self.capacity {
            self.samples_ms.pop_front();
        }
        self.samples_ms.push_back(frametime_ms);
    }

    pub fn clear(&mut self) {
        self.samples_ms.clear();
    }

    pub fn compute_stats(&self, foreground_process: &str, paused_for_anticheat: bool) -> FpsStats {
        if paused_for_anticheat || self.samples_ms.is_empty() {
            return FpsStats {
                foreground_process: foreground_process.to_string(),
                paused_for_anticheat,
                ..Default::default()
            };
        }

        let current_ft = *self.samples_ms.back().unwrap_or(&0.0);
        let sum: f32 = self.samples_ms.iter().sum();
        let avg_ft = sum / self.samples_ms.len() as f32;

        let mut sorted: Vec<f32> = self.samples_ms.iter().copied().collect();
        sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

        let n_1pct = (sorted.len() / 100).max(1);
        let n_01pct = (sorted.len() / 1000).max(1);

        let avg_1pct_ft: f32 = sorted[..n_1pct].iter().sum::<f32>() / n_1pct as f32;
        let avg_01pct_ft: f32 = sorted[..n_01pct].iter().sum::<f32>() / n_01pct as f32;

        FpsStats {
            current_fps: if current_ft > 0.0 { 1000.0 / current_ft } else { 0.0 },
            avg_fps: if avg_ft > 0.0 { 1000.0 / avg_ft } else { 0.0 },
            low_1_pct_fps: if avg_1pct_ft > 0.0 { 1000.0 / avg_1pct_ft } else { 0.0 },
            low_0_1_pct_fps: if avg_01pct_ft > 0.0 { 1000.0 / avg_01pct_ft } else { 0.0 },
            frametime_ms: current_ft,
            foreground_process: foreground_process.to_string(),
            paused_for_anticheat: false,
        }
    }
}

/// Verifica se il processo attivo (o uno dei processi nella blacklist) deve mettere in pausa ETW/Overlay.
pub fn is_anticheat_blocked(foreground_proc: &str, running_procs: &[String], blacklist: &[String]) -> bool {
    let fg_low = foreground_proc.to_ascii_lowercase();
    for entry in blacklist {
        let e = entry.trim().to_ascii_lowercase();
        if e.is_empty() {
            continue;
        }
        if fg_low == e {
            return true;
        }
        if running_procs.iter().any(|p| p.to_ascii_lowercase() == e) {
            return true;
        }
    }
    false
}

/// Rileva `(pid, nome_eseguibile)` della finestra in primo piano su Windows.
pub fn foreground_process_info() -> (u32, String) {
    #[cfg(windows)]
    {
        use sysinfo::{Pid, ProcessesToUpdate, System};
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return (0, String::new());
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return (0, String::new());
        }
        let mut sys = System::new();
        let spid = Pid::from_u32(pid);
        sys.refresh_processes(ProcessesToUpdate::Some(&[spid]), false);
        let name = sys
            .process(spid)
            .map(|p| p.name().to_string_lossy().into_owned())
            .unwrap_or_default();
        (pid, name)
    }
    #[cfg(not(windows))]
    {
        (0, String::new())
    }
}

/// Rileva il nome dell'eseguibile della finestra in primo piano su Windows.
pub fn foreground_process_name() -> String {
    foreground_process_info().1
}

/// Consumer ETW reale sul provider `Microsoft-Windows-DXGI` (`Present_Start` / `PresentMPO`)
/// per misurare FPS, frametime e 1% Low autentici senza injection né overlay hook invasivi.
pub struct DxgiEtwTracker {
    #[cfg(windows)]
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    target_pid: std::sync::Arc<std::sync::atomic::AtomicU32>,
    #[cfg(windows)]
    state: std::sync::Arc<std::sync::Mutex<EtwSharedWindow>>,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
struct EtwSharedWindow {
    window: FrametimeWindow,
    last_qpc: i64,
    last_pid: u32,
    last_frame_at: Option<std::time::Instant>,
    qpc_freq: f64,
}

#[cfg(windows)]
static GLOBAL_ETW_STATE: std::sync::OnceLock<(
    std::sync::Arc<std::sync::atomic::AtomicU32>,
    std::sync::Arc<std::sync::Mutex<EtwSharedWindow>>,
)> = std::sync::OnceLock::new();

impl DxgiEtwTracker {
    pub fn start() -> Self {
        #[cfg(windows)]
        {
            use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
            use std::sync::{Arc, Mutex};
            use windows::core::{GUID, PCWSTR};
            use windows::Win32::Foundation::ERROR_SUCCESS;
            use windows::Win32::System::Diagnostics::Etw::{
                CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW,
                CONTROLTRACE_HANDLE, ENABLE_TRACE_PARAMETERS, EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW,
                EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, PROCESSTRACE_HANDLE,
                PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME,
                TRACE_LEVEL_INFORMATION, WNODE_FLAG_TRACED_GUID,
            };
            use windows::Win32::System::Performance::QueryPerformanceFrequency;

            const SESSION_NAME: &str = "MSIControlFpsEtw";
            // Microsoft-Windows-DXGI {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
            const DXGI_PROVIDER: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);

            #[repr(C)]
            struct TracePropsBuf {
                props: EVENT_TRACE_PROPERTIES,
                logger_name: [u16; 64],
            }

            fn make_props() -> TracePropsBuf {
                let mut buf = TracePropsBuf {
                    props: EVENT_TRACE_PROPERTIES::default(),
                    logger_name: [0u16; 64],
                };
                let name_utf16: Vec<u16> = SESSION_NAME.encode_utf16().chain(Some(0)).collect();
                let copy_len = name_utf16.len().min(64);
                buf.logger_name[..copy_len].copy_from_slice(&name_utf16[..copy_len]);
                buf.props.Wnode.BufferSize = std::mem::size_of::<TracePropsBuf>() as u32;
                buf.props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
                buf.props.Wnode.ClientContext = 1; // QPC clock
                buf.props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
                buf.props.LoggerNameOffset =
                    std::mem::offset_of!(TracePropsBuf, logger_name) as u32;
                buf
            }

            let mut freq = 10_000_000i64;
            unsafe {
                let _ = QueryPerformanceFrequency(&mut freq);
            }
            let (target_pid, state) = GLOBAL_ETW_STATE.get_or_init(|| {
                (
                    Arc::new(AtomicU32::new(0)),
                    Arc::new(Mutex::new(EtwSharedWindow {
                        window: FrametimeWindow::new(240),
                        last_qpc: 0,
                        last_pid: 0,
                        last_frame_at: None,
                        qpc_freq: freq.max(1) as f64,
                    })),
                )
            });

            if let Ok(mut st) = state.lock() {
                st.window.clear();
                st.last_qpc = 0;
                st.last_frame_at = None;
                st.qpc_freq = freq.max(1) as f64;
            }

            let running = Arc::new(AtomicBool::new(true));
            let run_flag = Arc::clone(&running);

            unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
                if record.is_null() {
                    return;
                }
                let rec = unsafe { &*record };
                let ev_id = rec.EventHeader.EventDescriptor.Id;
                // DXGI Present_Start (42) / PresentMultiplaneOverlay_Start (59)
                if ev_id != 42 && ev_id != 59 {
                    return;
                }
                let Some((tpid, st_lock)) = GLOBAL_ETW_STATE.get() else {
                    return;
                };
                let wanted = tpid.load(Ordering::Relaxed);
                let pid = rec.EventHeader.ProcessId;
                if wanted != 0 && pid != wanted {
                    return;
                }
                let qpc = rec.EventHeader.TimeStamp;
                if let Ok(mut st) = st_lock.try_lock() {
                    if st.last_pid == pid && st.last_qpc > 0 && qpc > st.last_qpc {
                        let dt_ms = ((qpc - st.last_qpc) as f64 / st.qpc_freq * 1000.0) as f32;
                        st.window.push(dt_ms);
                    }
                    st.last_pid = pid;
                    st.last_qpc = qpc;
                    st.last_frame_at = Some(std::time::Instant::now());
                }
            }

            let thread = std::thread::Builder::new()
                .name("dxgi-etw-fps".into())
                .spawn(move || unsafe {
                    let mut name_w: Vec<u16> = SESSION_NAME.encode_utf16().chain(Some(0)).collect();
                    let mut stop_props = make_props();
                    let _ = ControlTraceW(
                        CONTROLTRACE_HANDLE::default(),
                        PCWSTR(name_w.as_ptr()),
                        &mut stop_props.props,
                        EVENT_TRACE_CONTROL_STOP,
                    );

                    let mut session_handle = CONTROLTRACE_HANDLE::default();
                    let mut props = make_props();
                    if StartTraceW(
                        &mut session_handle,
                        PCWSTR(name_w.as_ptr()),
                        &mut props.props,
                    ) != ERROR_SUCCESS
                    {
                        run_flag.store(false, Ordering::SeqCst);
                        return;
                    }

                    let params = ENABLE_TRACE_PARAMETERS {
                        Version: 2,
                        ..Default::default()
                    };
                    let _ = EnableTraceEx2(
                        session_handle,
                        &DXGI_PROVIDER,
                        EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                        TRACE_LEVEL_INFORMATION as u8,
                        0xFFFF_FFFF,
                        0,
                        0,
                        Some(&params),
                    );

                    let mut logfile = EVENT_TRACE_LOGFILEW::default();
                    logfile.LoggerName = windows::core::PWSTR(name_w.as_mut_ptr());
                    logfile.Anonymous1.ProcessTraceMode =
                        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
                    logfile.Anonymous2.EventRecordCallback = Some(on_event);

                    let trace_handle: PROCESSTRACE_HANDLE = OpenTraceW(&mut logfile);
                    if trace_handle.Value != u64::MAX {
                        let handles = [trace_handle];
                        let _ = ProcessTrace(&handles, None, None);
                        let _ = CloseTrace(trace_handle);
                    }

                    let mut end_props = make_props();
                    let _ = ControlTraceW(
                        session_handle,
                        PCWSTR(name_w.as_ptr()),
                        &mut end_props.props,
                        EVENT_TRACE_CONTROL_STOP,
                    );
                    run_flag.store(false, Ordering::SeqCst);
                })
                .ok();

            Self {
                running,
                target_pid: Arc::clone(target_pid),
                state: Arc::clone(state),
                thread,
            }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }

    pub fn set_foreground_pid(&self, pid: u32) {
        #[cfg(windows)]
        {
            self.target_pid.store(pid, std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
        }
    }

    pub fn compute_stats(&self, foreground_process: &str, paused_for_anticheat: bool) -> FpsStats {
        #[cfg(windows)]
        {
            if paused_for_anticheat {
                return FpsStats {
                    foreground_process: foreground_process.to_string(),
                    paused_for_anticheat: true,
                    ..Default::default()
                };
            }
            if let Ok(mut st) = self.state.lock() {
                let stale = st
                    .last_frame_at
                    .map(|t| t.elapsed() > std::time::Duration::from_secs(2))
                    .unwrap_or(true);
                if stale {
                    st.window.clear();
                    return FpsStats {
                        foreground_process: foreground_process.to_string(),
                        paused_for_anticheat: false,
                        ..Default::default()
                    };
                }
                return st.window.compute_stats(foreground_process, false);
            }
            FpsStats {
                foreground_process: foreground_process.to_string(),
                paused_for_anticheat,
                ..Default::default()
            }
        }
        #[cfg(not(windows))]
        {
            FpsStats {
                foreground_process: foreground_process.to_string(),
                paused_for_anticheat,
                ..Default::default()
            }
        }
    }

    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        #[cfg(windows)]
        {
            use windows::core::PCWSTR;
            use windows::Win32::System::Diagnostics::Etw::{
                ControlTraceW, CONTROLTRACE_HANDLE, EVENT_TRACE_CONTROL_STOP,
                EVENT_TRACE_PROPERTIES, WNODE_FLAG_TRACED_GUID,
            };
            if self.running.swap(false, std::sync::atomic::Ordering::SeqCst) {
                #[repr(C)]
                struct TracePropsBuf {
                    props: EVENT_TRACE_PROPERTIES,
                    logger_name: [u16; 64],
                }
                let mut buf = TracePropsBuf {
                    props: EVENT_TRACE_PROPERTIES::default(),
                    logger_name: [0u16; 64],
                };
                buf.props.Wnode.BufferSize = std::mem::size_of::<TracePropsBuf>() as u32;
                buf.props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
                buf.props.LoggerNameOffset =
                    std::mem::offset_of!(TracePropsBuf, logger_name) as u32;
                let name_w: Vec<u16> = "MSIControlFpsEtw".encode_utf16().chain(Some(0)).collect();
                unsafe {
                    let _ = ControlTraceW(
                        CONTROLTRACE_HANDLE::default(),
                        PCWSTR(name_w.as_ptr()),
                        &mut buf.props,
                        EVENT_TRACE_CONTROL_STOP,
                    );
                }
            }
            let _ = self.thread.take();
        }
    }
}

impl Drop for DxgiEtwTracker {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frametime_window_computes_fps_and_anticheat_pause() {
        let mut win = FrametimeWindow::new(100);
        for _ in 0..99 {
            win.push(10.0); // 100 FPS
        }
        win.push(20.0); // 1% low = 50 FPS
        let st = win.compute_stats("game.exe", false);
        assert!((st.avg_fps - 99.0).abs() < 1.5);
        assert!((st.low_1_pct_fps - 50.0).abs() < 0.5);
        assert!(!st.paused_for_anticheat);

        let paused = win.compute_stats("VALORANT-Win64-Shipping.exe", true);
        assert!(paused.paused_for_anticheat);
        assert_eq!(paused.current_fps, 0.0);
    }
}
