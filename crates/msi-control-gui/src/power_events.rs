use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Avvia un listener Windows nascosto per `WM_POWERBROADCAST` (risveglio da Sleep/Hibernate).
/// Quando il PC si risveglia, imposta `wake_flag = true`.
pub fn spawn_wake_listener(wake_flag: Arc<AtomicBool>) {
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("power-wake-listener".into())
        .spawn(move || {
            use std::time::Instant;
            use windows::core::w;
            use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
                TranslateMessage, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_POWERBROADCAST, WNDCLASSW,
            };

            thread_local! {
                static WAKE_STATE: std::cell::RefCell<Option<(Arc<AtomicBool>, Instant)>> = const { std::cell::RefCell::new(None) };
            }

            WAKE_STATE.with(|s| {
                *s.borrow_mut() = Some((wake_flag, Instant::now() - std::time::Duration::from_secs(10)));
            });

            unsafe extern "system" fn wnd_proc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if msg == WM_POWERBROADCAST
                    && (wparam.0 as u32 == PBT_APMRESUMESUSPEND
                        || wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC)
                {
                    WAKE_STATE.with(|s| {
                        if let Some((ref flag, ref mut last)) = *s.borrow_mut() {
                            if last.elapsed().as_secs() >= 2 {
                                *last = Instant::now();
                                flag.store(true, Ordering::SeqCst);
                            }
                        }
                    });
                }
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }

            unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let class_name = w!("MSIControlPowerListener");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinst.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let _hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class_name,
                    w!(""),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    hinst,
                    None,
                );
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).into() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .ok();

    #[cfg(not(windows))]
    {
        let _ = wake_flag;
    }
}
