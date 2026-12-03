use eframe::egui::Color32;
use msi_ec_core::config::HudLayout;
use msi_ec_core::{AppConfig, TelemetrySnapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq)]
struct HudRenderKey {
    visible: bool,
    click_through: bool,
    layout: HudLayout,
    opacity_q: u8,
    pos_x: i32,
    pos_y: i32,
    items: Vec<(String, [u8; 3])>,
}

#[derive(Clone, PartialEq)]
struct CrosshairRenderKey {
    enabled: bool,
    size: i32,
    thickness: i32,
    gap: i32,
    color_rgba: [u8; 4],
    show_center_dot: bool,
}

#[derive(Default)]
struct OverlaySharedState {
    hud: Option<HudRenderKey>,
    crosshair: Option<CrosshairRenderKey>,
    dragged_pos: Option<(f32, f32)>,
}

/// Gestore nativo Win32 (`UpdateLayeredWindow` + DIBSection 32-bit BGRA premoltiplicato):
/// zero lag, zero context-switch OpenGL/VSync e opacità hardware DWM reale 10%–100%.
pub struct NativeOverlayManager {
    state: Arc<Mutex<OverlaySharedState>>,
    last_hud: Option<HudRenderKey>,
    last_crosshair: Option<CrosshairRenderKey>,
    #[cfg(windows)]
    hud_hwnd_raw: Arc<std::sync::atomic::AtomicIsize>,
    #[cfg(windows)]
    thread_id: Arc<std::sync::atomic::AtomicU32>,
    shutdown_flag: Arc<AtomicBool>,
}

impl NativeOverlayManager {
    pub fn spawn() -> Self {
        let state = Arc::new(Mutex::new(OverlaySharedState::default()));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let hud_hwnd_raw = Arc::new(std::sync::atomic::AtomicIsize::new(0));
        #[cfg(windows)]
        let thread_id = Arc::new(std::sync::atomic::AtomicU32::new(0));

        #[cfg(windows)]
        {
            let st_c = Arc::clone(&state);
            let hwnd_c = Arc::clone(&hud_hwnd_raw);
            let tid_c = Arc::clone(&thread_id);
            let shut_c = Arc::clone(&shutdown_flag);
            let _ = std::thread::Builder::new()
                .name("native-win32-overlay".into())
                .spawn(move || {
                    win32_overlay_thread(st_c, hwnd_c, tid_c, shut_c);
                });
        }

        Self {
            state,
            last_hud: None,
            last_crosshair: None,
            #[cfg(windows)]
            hud_hwnd_raw,
            #[cfg(windows)]
            thread_id,
            shutdown_flag,
        }
    }

    pub fn sync(&mut self, cfg: &mut AppConfig, snap: &TelemetrySnapshot) {
        if self.shutdown_flag.load(Ordering::Relaxed) {
            return;
        }

        if let Ok(mut st) = self.state.lock()
            && let Some((dx, dy)) = st.dragged_pos.take()
        {
            cfg.hud.pos_x = dx;
            cfg.hud.pos_y = dy;
            if let Some(ref mut h) = self.last_hud {
                h.pos_x = dx.round() as i32;
                h.pos_y = dy.round() as i32;
            }
        }

        let hud_visible = cfg.modules.hud_overlay && cfg.hud.visible;
        let items = if hud_visible {
            collect_hud_items(cfg, snap)
        } else {
            Vec::new()
        };

        let hud_key = HudRenderKey {
            visible: hud_visible,
            click_through: cfg.hud.click_through,
            layout: cfg.hud.layout,
            opacity_q: (cfg.hud.opacity.clamp(0.10, 1.0) * 100.0).round() as u8,
            pos_x: cfg.hud.pos_x.round() as i32,
            pos_y: cfg.hud.pos_y.round() as i32,
            items,
        };

        let ch_key = CrosshairRenderKey {
            enabled: cfg.modules.crosshair && cfg.crosshair.enabled,
            size: (cfg.crosshair.size * 2.0).round() as i32,
            thickness: (cfg.crosshair.thickness * 2.0).round() as i32,
            gap: (cfg.crosshair.gap * 2.0).round() as i32,
            color_rgba: cfg.crosshair.color_rgba,
            show_center_dot: cfg.crosshair.show_center_dot,
        };

        let hud_changed = self.last_hud.as_ref() != Some(&hud_key);
        let ch_changed = self.last_crosshair.as_ref() != Some(&ch_key);

        if hud_changed || ch_changed {
            if let Ok(mut st) = self.state.lock() {
                if hud_changed {
                    st.hud = Some(hud_key.clone());
                    self.last_hud = Some(hud_key);
                }
                if ch_changed {
                    st.crosshair = Some(ch_key.clone());
                    self.last_crosshair = Some(ch_key);
                }
            }
            #[cfg(windows)]
            {
                let raw = self.hud_hwnd_raw.load(Ordering::Acquire);
                if raw != 0 {
                    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
                    unsafe {
                        let _ = PostMessageW(
                            HWND(raw as *mut std::ffi::c_void),
                            WM_APP + 1,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        }
    }

    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::SeqCst);
        #[cfg(windows)]
        {
            let tid = self.thread_id.load(Ordering::Acquire);
            if tid != 0 {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

impl Drop for NativeOverlayManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn collect_hud_items(cfg: &AppConfig, snap: &TelemetrySnapshot) -> Vec<(String, [u8; 3])> {
    let mut items: Vec<(String, [u8; 3])> = Vec::new();
    if let Some(fps) = &snap.fps {
        if fps.paused_for_anticheat {
            items.push(("FPS PAUSA (AC)".into(), [245, 158, 11]));
        } else {
            if cfg.hud.show_fps {
                items.push((format!("FPS {:.0}", fps.current_fps), [34, 197, 94]));
            }
            if cfg.hud.show_frametime {
                items.push((format!("{:.1} ms", fps.frametime_ms), [56, 189, 248]));
            }
            if cfg.hud.show_1pct_low {
                items.push((format!("1% {:.0}", fps.low_1_pct_fps), [245, 158, 11]));
            }
        }
    }
    if cfg.hud.show_cpu_temp {
        items.push((
            format!("CPU {}°C", snap.cpu_temp_c),
            hud_temp_rgb(snap.cpu_temp_c),
        ));
    }
    if cfg.hud.show_cpu_load {
        items.push((format!("{:.0}%", snap.cpu_usage_pct), [214, 222, 235]));
    }
    if cfg.hud.show_gpu_temp {
        let gt = if snap.gpu_temp_c > 0 {
            snap.gpu_temp_c
        } else {
            snap.gpu_extra.as_ref().map(|g| g.temp_c as u8).unwrap_or(0)
        };
        items.push((format!("GPU {gt}°C"), hud_temp_rgb(gt)));
    }
    if cfg.hud.show_gpu_load_watt
        && let Some(g) = &snap.gpu_extra
    {
        items.push((
            format!("{}% · {:.0}W", g.utilization_pct, g.power_watts),
            [56, 189, 248],
        ));
    }
    if cfg.hud.show_fan_rpms {
        let r0 = snap.fan_rpms.first().copied().unwrap_or(0);
        let r1 = snap.fan_rpms.get(1).copied().unwrap_or(0);
        items.push((format!("FAN {r0}/{r1}"), [203, 213, 225]));
    }
    if cfg.hud.show_ram {
        items.push((format!("RAM {:.1}G", snap.ram_used_gb), [214, 222, 235]));
    }
    if cfg.hud.show_battery
        && let Some(b) = &snap.battery
    {
        items.push((format!("BAT {}%", b.charge_pct), [34, 197, 94]));
    }
    if items.is_empty() {
        items.push(("MSI HUD".into(), [229, 36, 59]));
    }
    items
}

fn hud_temp_rgb(t: u8) -> [u8; 3] {
    if t < 55 {
        [56, 189, 248]
    } else if t < 75 {
        [34, 197, 94]
    } else if t < 85 {
        [245, 158, 11]
    } else {
        [229, 36, 59]
    }
}

#[allow(dead_code)]
fn _keep_color32_import(_: Color32) {}

#[cfg(windows)]
fn win32_overlay_thread(
    shared: Arc<Mutex<OverlaySharedState>>,
    hud_hwnd_out: Arc<std::sync::atomic::AtomicIsize>,
    tid_out: Arc<std::sync::atomic::AtomicU32>,
    shutdown_flag: Arc<AtomicBool>,
) {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT, DT_LEFT, DT_SINGLELINE,
        DT_VCENTER, FF_DONTCARE, HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetSystemMetrics, GetWindowLongW, GetWindowRect, RegisterClassW, SendMessageW,
        SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage, GWL_EXSTYLE, HTCAPTION,
        HWND_TOPMOST, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA,
        UpdateLayeredWindow, WM_APP, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_NCLBUTTONDOWN,
        WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    const WM_APP_UPDATE: u32 = WM_APP + 1;

    struct ThreadCtx {
        shared: Arc<Mutex<OverlaySharedState>>,
        hud_hwnd: HWND,
        ch_hwnd: HWND,
        font: HFONT,
        last_hud: Option<HudRenderKey>,
        last_ch: Option<CrosshairRenderKey>,
    }

    thread_local! {
        static CTX: RefCell<Option<ThreadCtx>> = const { RefCell::new(None) };
    }

    unsafe fn alloc_dib(
        hdc_mem: HDC,
        w: i32,
        h: i32,
    ) -> Option<(HBITMAP, *mut u8)> {
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = unsafe { CreateDIBSection(hdc_mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        if bits.is_null() {
            unsafe { let _ = DeleteObject(hbmp); }
            return None;
        }
        unsafe { std::ptr::write_bytes(bits as *mut u8, 0, (w * h * 4) as usize); }
        Some((hbmp, bits as *mut u8))
    }

    fn premul_pixel(dst: &mut [u8], r: u8, g: u8, b: u8, a: u8) {
        let a_u16 = a as u16;
        let inv = 255u16 - a_u16;
        let sr = (r as u16 * a_u16) / 255;
        let sg = (g as u16 * a_u16) / 255;
        let sb = (b as u16 * a_u16) / 255;

        let nb = (sb + (dst[0] as u16 * inv) / 255).min(255) as u8;
        let ng = (sg + (dst[1] as u16 * inv) / 255).min(255) as u8;
        let nr = (sr + (dst[2] as u16 * inv) / 255).min(255) as u8;
        let na = (a_u16 + (dst[3] as u16 * inv) / 255).min(255) as u8;
        dst[0] = nb.min(na);
        dst[1] = ng.min(na);
        dst[2] = nr.min(na);
        dst[3] = na;
    }

    fn draw_rounded_card_bg(bits: *mut u8, w: i32, h: i32, bg_alpha: u8, border_alpha: u8) {
        let radius = 9.0_f32;
        let wf = w as f32;
        let hf = h as f32;
        let slice = unsafe { std::slice::from_raw_parts_mut(bits, (w * h * 4) as usize) };

        for y in 0..h {
            let py = y as f32 + 0.5;
            for x in 0..w {
                let px = x as f32 + 0.5;
                let dx = (px - radius).min(wf - radius - px).min(0.0);
                let dy = (py - radius).min(hf - radius - py).min(0.0);
                let dist = if dx < 0.0 && dy < 0.0 {
                    (dx * dx + dy * dy).sqrt() - radius
                } else {
                    let edge_x = px.min(wf - px);
                    let edge_y = py.min(hf - py);
                    -edge_x.min(edge_y)
                };

                // dist <= 0 è dentro il rettangolo arrotondato
                let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
                if outer_cov <= 0.0 {
                    continue;
                }

                let idx = ((y * w + x) * 4) as usize;
                let ba = (bg_alpha as f32 * outer_cov).round() as u8;
                premul_pixel(&mut slice[idx..idx + 4], 10, 14, 22, ba);

                // Bordo MSI crimson ~1.2px sul perimetro interno
                if dist >= -1.6 && dist <= 0.3 {
                    let ring_cov = (1.0 - ((dist + 0.65).abs() / 0.95)).clamp(0.0, 1.0) * outer_cov;
                    let ra = (border_alpha as f32 * ring_cov).round() as u8;
                    if ra > 0 {
                        premul_pixel(&mut slice[idx..idx + 4], 229, 36, 59, ra);
                    }
                }
            }
        }
    }

    unsafe fn measure_text(hdc: HDC, text: &str) -> (i32, i32) {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT::default();
        unsafe {
            DrawTextW(
                hdc,
                &mut wide,
                &mut rc,
                DT_CALCRECT | DT_SINGLELINE,
            );
        }
        ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(16))
    }

    unsafe fn draw_aa_text(
        main_bits: *mut u8,
        main_w: i32,
        main_h: i32,
        scratch_hdc: HDC,
        scratch_bits: *mut u8,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: &str,
        rgb: [u8; 3],
    ) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w + 2).min(main_w);
        let y1 = (y + h + 2).min(main_h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        let main_slice = unsafe { std::slice::from_raw_parts_mut(main_bits, (main_w * main_h * 4) as usize) };
        let scr_slice = unsafe { std::slice::from_raw_parts_mut(scratch_bits, (main_w * main_h * 4) as usize) };

        for py in y0..y1 {
            let row_start = ((py * main_w + x0) * 4) as usize;
            let row_len = ((x1 - x0) * 4) as usize;
            scr_slice[row_start..row_start + row_len].fill(0);
        }

        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT {
            left: x,
            top: y,
            right: x + w + 2,
            bottom: y + h + 2,
        };
        unsafe {
            SetBkMode(scratch_hdc, TRANSPARENT);
            SetTextColor(scratch_hdc, COLORREF(0x00FF_FFFF));
            DrawTextW(
                scratch_hdc,
                &mut wide,
                &mut rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        for py in y0..y1 {
            for px in x0..x1 {
                let idx = ((py * main_w + px) * 4) as usize;
                let cov = scr_slice[idx].max(scr_slice[idx + 1]).max(scr_slice[idx + 2]);
                if cov > 0 {
                    premul_pixel(&mut main_slice[idx..idx + 4], rgb[0], rgb[1], rgb[2], cov);
                }
            }
        }
    }

    unsafe fn render_hud(ctx: &ThreadCtx, key: &HudRenderKey) {
        if !key.visible {
            unsafe { let _ = ShowWindow(ctx.hud_hwnd, SW_HIDE); }
            return;
        }

        // Aggiorna click-through dinamico
        unsafe {
            let ex = GetWindowLongW(ctx.hud_hwnd, GWL_EXSTYLE) as u32;
            let want = if key.click_through {
                ex | WS_EX_TRANSPARENT.0
            } else {
                ex & !WS_EX_TRANSPARENT.0
            };
            if want != ex {
                SetWindowLongW(ctx.hud_hwnd, GWL_EXSTYLE, want as i32);
                let _ = SetWindowPos(
                    ctx.hud_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }

        let screen_dc = unsafe { GetDC(None) };
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        let scr_dc = unsafe { CreateCompatibleDC(screen_dc) };
        let old_scr_font = unsafe { SelectObject(scr_dc, ctx.font) };

        let mut measured: Vec<(&str, [u8; 3], i32, i32)> = Vec::with_capacity(key.items.len());
        for (txt, col) in &key.items {
            let (tw, th) = unsafe { measure_text(scr_dc, txt) };
            measured.push((txt.as_str(), *col, tw, th));
        }

        let pad_x = 12i32;
        let pad_y = 8i32;
        let sep_w = 14i32;
        let (win_w, win_h) = match key.layout {
            HudLayout::CompactBar => {
                let sum_w: i32 = measured.iter().map(|m| m.2).sum();
                let seps = (measured.len().saturating_sub(1) as i32) * sep_w;
                let max_h = measured.iter().map(|m| m.3).max().unwrap_or(18);
                ((pad_x * 2 + sum_w + seps).max(120), (pad_y * 2 + max_h).max(32))
            }
            HudLayout::VerticalPanel => {
                let (hdr_w, hdr_h) = unsafe { measure_text(scr_dc, "MSI HUD") };
                let max_w = measured.iter().map(|m| m.2).max().unwrap_or(80).max(hdr_w);
                let sum_h: i32 = measured.iter().map(|m| m.3 + 4).sum();
                ((pad_x * 2 + max_w + 8).max(150), (pad_y * 2 + hdr_h + 8 + sum_h).max(70))
            }
        };

        if let (Some((hbmp, bits)), Some((sbmp, sbits))) =
            (unsafe { alloc_dib(mem_dc, win_w, win_h) }, unsafe { alloc_dib(scr_dc, win_w, win_h) })
        {
            let old_mbmp = unsafe { SelectObject(mem_dc, hbmp) };
            let old_sbmp = unsafe { SelectObject(scr_dc, sbmp) };

            let op = (key.opacity_q as f32 / 100.0).clamp(0.10, 1.0);
            let bg_alpha = (op * 242.0).round() as u8;
            let border_alpha = ((op * 0.85 + 0.15) * 185.0).round() as u8;
            draw_rounded_card_bg(bits, win_w, win_h, bg_alpha, border_alpha);

            match key.layout {
                HudLayout::CompactBar => {
                    let mut cx = pad_x;
                    for (i, (txt, col, tw, th)) in measured.iter().enumerate() {
                        if i > 0 {
                            let sx = cx + sep_w / 2;
                            let sy0 = pad_y + 2;
                            let sy1 = win_h - pad_y - 2;
                            let slice = unsafe {
                                std::slice::from_raw_parts_mut(bits, (win_w * win_h * 4) as usize)
                            };
                            for sy in sy0..sy1 {
                                let idx = ((sy * win_w + sx) * 4) as usize;
                                premul_pixel(&mut slice[idx..idx + 4], 90, 102, 126, 150);
                            }
                            cx += sep_w;
                        }
                        let ty = (win_h - th) / 2;
                        unsafe {
                            draw_aa_text(bits, win_w, win_h, scr_dc, sbits, cx, ty, *tw, *th, txt, *col);
                        }
                        cx += tw;
                    }
                }
                HudLayout::VerticalPanel => {
                    let (hdr_w, hdr_h) = unsafe { measure_text(scr_dc, "MSI HUD") };
                    unsafe {
                        draw_aa_text(
                            bits,
                            win_w,
                            win_h,
                            scr_dc,
                            sbits,
                            pad_x,
                            pad_y,
                            hdr_w,
                            hdr_h,
                            "MSI HUD",
                            [229, 36, 59],
                        );
                    }
                    let mut cy = pad_y + hdr_h + 6;
                    for (txt, col, tw, th) in measured {
                        unsafe {
                            draw_aa_text(bits, win_w, win_h, scr_dc, sbits, pad_x, cy, tw, th, txt, col);
                        }
                        cy += th + 4;
                    }
                }
            }

            let pt_dst = POINT { x: key.pos_x, y: key.pos_y };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: win_w, cy: win_h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            unsafe {
                let _ = UpdateLayeredWindow(
                    ctx.hud_hwnd,
                    screen_dc,
                    Some(&pt_dst),
                    Some(&sz),
                    mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = SetWindowPos(
                    ctx.hud_hwnd,
                    HWND_TOPMOST,
                    key.pos_x,
                    key.pos_y,
                    win_w,
                    win_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                SelectObject(mem_dc, old_mbmp);
                SelectObject(scr_dc, old_sbmp);
                let _ = DeleteObject(hbmp);
                let _ = DeleteObject(sbmp);
            }
        }

        unsafe {
            SelectObject(scr_dc, old_scr_font);
            let _ = DeleteDC(mem_dc);
            let _ = DeleteDC(scr_dc);
            ReleaseDC(None, screen_dc);
        }
    }

    unsafe fn render_crosshair(ctx: &ThreadCtx, key: &CrosshairRenderKey) {
        if !key.enabled {
            unsafe { let _ = ShowWindow(ctx.ch_hwnd, SW_HIDE); }
            return;
        }
        let len = (key.size as f32 / 2.0).clamp(4.0, 24.0);
        let gap = (key.gap as f32 / 2.0).clamp(0.0, 16.0);
        let thick = (key.thickness as f32 / 2.0).clamp(1.0, 4.0);
        let side = ((len + gap) * 2.0 + 18.0).ceil() as i32;
        let side = side.clamp(48, 128);

        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let pos_x = (screen_w - side) / 2;
        let pos_y = (screen_h - side) / 2;

        let screen_dc = unsafe { GetDC(None) };
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if let Some((hbmp, bits)) = unsafe { alloc_dib(mem_dc, side, side) } {
            let old_mbmp = unsafe { SelectObject(mem_dc, hbmp) };
            let slice = unsafe { std::slice::from_raw_parts_mut(bits, (side * side * 4) as usize) };
            let c = side as f32 * 0.5;
            let [r, g, b, a] = key.color_rgba;
            let half_t = thick * 0.5;

            let paint_rect = |slice: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 4]| {
                let ix0 = (x0.floor() as i32).max(0);
                let iy0 = (y0.floor() as i32).max(0);
                let ix1 = (x1.ceil() as i32).min(side);
                let iy1 = (y1.ceil() as i32).min(side);
                for py in iy0..iy1 {
                    for px in ix0..ix1 {
                        let idx = ((py * side + px) * 4) as usize;
                        premul_pixel(&mut slice[idx..idx + 4], col[0], col[1], col[2], col[3]);
                    }
                }
            };

            let outline = [0, 0, 0, (a as f32 * 0.65) as u8];
            let fg = [r, g, b, a];
            // 4 bracci con contorno sottile scuro + tratto principale
            for (x0, y0, x1, y1) in [
                (c - gap - len, c - half_t, c - gap, c + half_t),
                (c + gap, c - half_t, c + gap + len, c + half_t),
                (c - half_t, c - gap - len, c + half_t, c - gap),
                (c - half_t, c + gap, c + half_t, c + gap + len),
            ] {
                paint_rect(slice, x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0, outline);
                paint_rect(slice, x0, y0, x1, y1, fg);
            }

            if key.show_center_dot {
                let dr = (thick * 0.85).max(1.5);
                paint_rect(slice, c - dr - 0.8, c - dr - 0.8, c + dr + 0.8, c + dr + 0.8, outline);
                paint_rect(slice, c - dr, c - dr, c + dr, c + dr, fg);
            }

            let pt_dst = POINT { x: pos_x, y: pos_y };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: side, cy: side };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            unsafe {
                let _ = UpdateLayeredWindow(
                    ctx.ch_hwnd,
                    screen_dc,
                    Some(&pt_dst),
                    Some(&sz),
                    mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = SetWindowPos(
                    ctx.ch_hwnd,
                    HWND_TOPMOST,
                    pos_x,
                    pos_y,
                    side,
                    side,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                SelectObject(mem_dc, old_mbmp);
                let _ = DeleteObject(hbmp);
            }
        }
        unsafe {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_APP_UPDATE {
            CTX.with(|cell| {
                if let Some(ref mut c) = *cell.borrow_mut() {
                    let (new_hud, new_ch) = if let Ok(mut st) = c.shared.lock() {
                        (st.hud.take(), st.crosshair.take())
                    } else {
                        (None, None)
                    };
                    if let Some(h) = new_hud {
                        unsafe { render_hud(c, &h); }
                        c.last_hud = Some(h);
                    }
                    if let Some(ch) = new_ch {
                        unsafe { render_crosshair(c, &ch); }
                        c.last_ch = Some(ch);
                    }
                }
            });
            return LRESULT(0);
        }

        if msg == WM_LBUTTONDOWN {
            unsafe {
                let _ = ReleaseCapture();
                let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
            return LRESULT(0);
        }

        if msg == WM_EXITSIZEMOVE {
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                CTX.with(|cell| {
                    if let Some(ref c) = *cell.borrow()
                        && let Ok(mut st) = c.shared.lock()
                    {
                        st.dragged_pos = Some((rc.left as f32, rc.top as f32));
                    }
                });
            }
            return LRESULT(0);
        }

        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe {
        let tid = GetCurrentThreadId();
        tid_out.store(tid, Ordering::Release);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("MSIControlNativeOverlayClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hud_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class_name,
            w!("MSIControlNativeHud"),
            WS_POPUP,
            24,
            24,
            200,
            36,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

        let ch_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class_name,
            w!("MSIControlNativeCrosshair"),
            WS_POPUP,
            0,
            0,
            64,
            64,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default();

        let font = CreateFontW(
            -15,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            ANTIALIASED_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Segoe UI"),
        );

        CTX.with(|cell| {
            *cell.borrow_mut() = Some(ThreadCtx {
                shared,
                hud_hwnd,
                ch_hwnd,
                font,
                last_hud: None,
                last_ch: None,
            });
        });

        hud_hwnd_out.store(hud_hwnd.0 as isize, Ordering::Release);

        let mut msg = MSG::default();
        while !shutdown_flag.load(Ordering::Relaxed) && GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        CTX.with(|cell| {
            *cell.borrow_mut() = None;
        });
        let _ = DeleteObject(font);
        let _ = DestroyWindow(hud_hwnd);
        let _ = DestroyWindow(ch_hwnd);
    }
}
