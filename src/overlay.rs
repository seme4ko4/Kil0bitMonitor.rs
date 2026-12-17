use crate::config::AppConfig;
use crate::telemetry::{format_speed, TelemetryData};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsWindow, IsWindowVisible,
    KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, SetParent, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow, GWL_STYLE,
    HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, MSG, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCRBUTTONUP,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_UPDATE: u32 = WM_APP + 1;
pub const WM_APP_OPEN_SETTINGS: u32 = WM_APP + 2;
const TIMER_ZORDER: usize = 1;

/// Ищет уже запущенный оверлей (как top-level или как WS_CHILD внутри Shell_TrayWnd)
/// и просит его открыть окно настроек.
pub fn notify_existing_instance() {
    unsafe {
        let class_name: Vec<u16> = "Kil0bitRustOverlayClass\0".encode_utf16().collect();
        let existing = FindWindowW(PCWSTR(class_name.as_ptr()), None).ok().or_else(|| {
            let tray_class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
            let tray = FindWindowW(PCWSTR(tray_class.as_ptr()), None).ok()?;
            FindWindowExW(tray, None, PCWSTR(class_name.as_ptr()), None).ok()
        });
        if let Some(hwnd) = existing {
            let _ = PostMessageW(hwnd, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
        }
    }
}

pub struct SharedState {
    pub config: AppConfig,
    pub metrics: TelemetryData,
}

#[derive(Clone)]
pub struct OverlayHandle {
    hwnd: Arc<AtomicIsize>,
}

impl OverlayHandle {
    pub fn update(&self) {
        let raw = self.hwnd.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn close(&self) {
        let raw = self.hwnd.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct OverlayContext {
    state: Arc<Mutex<SharedState>>,
    on_open_settings: Box<dyn Fn() + Send + Sync>,
    font_regular: Option<FontVec>,
    font_bold: Option<FontVec>,
    font_mono_regular: Option<FontVec>,
    font_mono_bold: Option<FontVec>,
    width: i32,
    height: i32,
    attached_tray: Option<HWND>,
    last_tray_rect: RECT,
    dragging: bool,
    drag_start_cursor: (i32, i32),
    drag_start_pos: (i32, i32),
}

// Храним указатель на контекст в глобальном AtomicIsize (в приложении ровно один оверлей)
static OVERLAY_CTX: AtomicIsize = AtomicIsize::new(0);

pub fn spawn_overlay(
    state: Arc<Mutex<SharedState>>,
    on_open_settings: impl Fn() + Send + Sync + 'static,
) -> OverlayHandle {
    let hwnd_slot = Arc::new(AtomicIsize::new(0));
    let hwnd_slot_thread = Arc::clone(&hwnd_slot);

    std::thread::spawn(move || {
        let ctx = Box::new(OverlayContext {
            state,
            on_open_settings: Box::new(on_open_settings),
            font_regular: load_font(&[
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "C:\\Windows\\Fonts\\arial.ttf",
            ]),
            font_bold: load_font(&[
                "C:\\Windows\\Fonts\\segoeuib.ttf",
                "C:\\Windows\\Fonts\\arialbd.ttf",
            ]),
            font_mono_regular: load_font(&[
                "C:\\Windows\\Fonts\\consola.ttf",
                "C:\\Windows\\Fonts\\segoeui.ttf",
            ]),
            font_mono_bold: load_font(&[
                "C:\\Windows\\Fonts\\consolab.ttf",
                "C:\\Windows\\Fonts\\segoeuib.ttf",
            ]),
            width: 320,
            height: 36,
            attached_tray: None,
            last_tray_rect: RECT::default(),
            dragging: false,
            drag_start_cursor: (0, 0),
            drag_start_pos: (0, 0),
        });
        let ctx_ptr = Box::into_raw(ctx);
        OVERLAY_CTX.store(ctx_ptr as isize, Ordering::SeqCst);

        unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_name: Vec<u16> = "Kil0bitRustOverlayClass\0".encode_utf16().collect();

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let title: Vec<u16> = "Kil0bit System Monitor Overlay\0".encode_utf16().collect();
            let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                100,
                100,
                320,
                36,
                None,
                None,
                hinstance,
                None,
            );

            if let Ok(hwnd) = hwnd {
                hwnd_slot_thread.store(hwnd.0 as isize, Ordering::SeqCst);

                // Первичный рендер, встраивание в панель задач и запуск таймера поддержания Z-order
                render_overlay(hwnd, &mut *ctx_ptr, true);
                let _ = SetTimer(hwnd, TIMER_ZORDER, 250, None);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).into() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            hwnd_slot_thread.store(0, Ordering::SeqCst);
            OVERLAY_CTX.store(0, Ordering::SeqCst);
            let _ = Box::from_raw(ctx_ptr);
        }
    });

    OverlayHandle { hwnd: hwnd_slot }
}

unsafe fn find_ready_taskbar() -> Option<(HWND, RECT)> {
    let tray_class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    let tray = FindWindowW(PCWSTR(tray_class.as_ptr()), None).ok()?;
    if !IsWindow(tray).as_bool() || !IsWindowVisible(tray).as_bool() {
        return None;
    }
    let mut rect = RECT::default();
    if GetWindowRect(tray, &mut rect).is_err() {
        return None;
    }
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    // Панель задач при самом старте Windows может кратковременно иметь нулевой размер
    if w < 100 || h < 20 {
        return None;
    }
    Some((tray, rect))
}

/// Переключает родителя окна между Shell_TrayWnd (WS_CHILD, живёт в Z-band панели задач)
/// и рабочим столом (WS_POPUP, свободное плавание по экрану).
/// Возвращает true, если родитель или геометрия панели задач изменились и нужен перерендер.
unsafe fn sync_taskbar_parent(hwnd: HWND, ctx: &mut OverlayContext, stick_to_taskbar: bool) -> bool {
    if stick_to_taskbar {
        let Some((tray, tray_rect)) = find_ready_taskbar() else {
            return false;
        };

        let same_tray = ctx
            .attached_tray
            .map(|t| t == tray && IsWindow(t).as_bool())
            .unwrap_or(false);

        if !same_tray {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            let _ = SetParent(hwnd, tray);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING,
            );
            ctx.attached_tray = Some(tray);
            ctx.last_tray_rect = tray_rect;
            return true;
        }

        if ctx.last_tray_rect != tray_rect {
            ctx.last_tray_rect = tray_rect;
            return true;
        }
        false
    } else if ctx.attached_tray.is_some() {
        let _ = SetParent(hwnd, None);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let new_style = (style & !(WS_CHILD.0 as isize)) | (WS_POPUP.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING,
        );
        ctx.attached_tray = None;
        ctx.last_tray_rect = RECT::default();
        true
    } else {
        false
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ctx_raw = OVERLAY_CTX.load(Ordering::SeqCst);

    match msg {
        WM_APP_UPDATE => {
            if ctx_raw != 0 {
                render_overlay(hwnd, &mut *(ctx_raw as *mut OverlayContext), false);
            }
            LRESULT(0)
        }
        WM_APP_OPEN_SETTINGS => {
            if ctx_raw != 0 {
                let ctx = &*(ctx_raw as *const OverlayContext);
                (ctx.on_open_settings)();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ZORDER && ctx_raw != 0 {
                let ctx = &mut *(ctx_raw as *mut OverlayContext);
                let (show, on_top, stick) = ctx
                    .state
                    .lock()
                    .map(|g| {
                        (
                            g.config.show_overlay,
                            g.config.always_on_top,
                            g.config.stick_to_taskbar,
                        )
                    })
                    .unwrap_or((false, false, true));

                if show {
                    let layout_changed = sync_taskbar_parent(hwnd, ctx, stick);
                    if layout_changed {
                        render_overlay(hwnd, ctx, false);
                    } else if ctx.attached_tray.is_some() {
                        // Держим оверлей поверх XAML-слоя внутри самой панели задач
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                        );
                    } else if !stick && on_top {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if ctx_raw != 0 {
                let ctx = &mut *(ctx_raw as *mut OverlayContext);
                let (locked, cur_x, cur_y) = ctx
                    .state
                    .lock()
                    .map(|g| (g.config.lock_position, g.config.x, g.config.y))
                    .unwrap_or((true, 0, 0));

                if !locked {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        ctx.dragging = true;
                        ctx.drag_start_cursor = (pt.x, pt.y);
                        ctx.drag_start_pos = (cur_x, cur_y);
                        let _ = SetCapture(hwnd);
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if ctx_raw != 0 {
                let ctx = &mut *(ctx_raw as *mut OverlayContext);
                if ctx.dragging {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        let dx = pt.x - ctx.drag_start_cursor.0;
                        let dy = pt.y - ctx.drag_start_cursor.1;
                        let new_x = ctx.drag_start_pos.0 + dx;
                        let new_y = ctx.drag_start_pos.1 + dy;

                        let stick = ctx
                            .state
                            .lock()
                            .map(|g| g.config.stick_to_taskbar)
                            .unwrap_or(true);

                        let (final_x, final_y) = if stick {
                            clamp_to_taskbar(new_x, new_y, ctx.width, ctx.height)
                        } else {
                            (new_x, new_y)
                        };

                        if let Ok(mut guard) = ctx.state.lock() {
                            guard.config.x = final_x;
                            guard.config.y = final_y;
                        }

                        // Мгновенно двигаем окно (в локальных координатах таскбара или экранных)
                        let (win_x, win_y) = screen_to_window_pos(ctx.attached_tray, final_x, final_y);
                        let z = if ctx.attached_tray.is_some() {
                            HWND_TOP
                        } else {
                            HWND_TOPMOST
                        };
                        let _ = SetWindowPos(
                            hwnd,
                            z,
                            win_x,
                            win_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if ctx_raw != 0 {
                let ctx = &mut *(ctx_raw as *mut OverlayContext);
                if ctx.dragging {
                    ctx.dragging = false;
                    let _ = ReleaseCapture();
                    if let Ok(guard) = ctx.state.lock() {
                        let _ = guard.config.save();
                    }
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            if ctx_raw != 0 {
                let ctx = &*(ctx_raw as *const OverlayContext);
                (ctx.on_open_settings)();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_ZORDER);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn screen_to_window_pos(attached_tray: Option<HWND>, screen_x: i32, screen_y: i32) -> (i32, i32) {
    if let Some(tray) = attached_tray {
        let mut rect = RECT::default();
        if GetWindowRect(tray, &mut rect).is_ok() {
            return (screen_x - rect.left, screen_y - rect.top);
        }
    }
    (screen_x, screen_y)
}

struct Capsule {
    lines: Vec<(String, String)>,
}

fn build_capsules(cfg: &AppConfig, m: &TelemetryData) -> Vec<Capsule> {
    let is_ru = cfg.overlay_language != "en";
    let compact = cfg.display_style == "Compact";
    let mut caps = Vec::new();

    // 1. Сеть
    let mut net_lines = Vec::new();
    if cfg.show_net_up {
        let lbl = match (is_ru, compact) {
            (true, true) => "И",
            (true, false) => "Исх",
            (false, true) => "U",
            (false, false) => "UP",
        };
        net_lines.push((lbl.into(), format_speed(m.net_up_kbps, is_ru)));
    }
    if cfg.show_net_down {
        let lbl = match (is_ru, compact) {
            (true, true) => "В",
            (true, false) => "Вх",
            (false, true) => "D",
            (false, false) => "DN",
        };
        net_lines.push((lbl.into(), format_speed(m.net_down_kbps, is_ru)));
    }
    if !net_lines.is_empty() {
        caps.push(Capsule { lines: net_lines });
    }

    // 2. CPU / RAM
    let mut cpu_lines = Vec::new();
    if cfg.show_cpu {
        let lbl = match (is_ru, compact) {
            (true, true) => "Ц",
            (true, false) => "ЦП",
            (false, true) => "C",
            (false, false) => "CPU",
        };
        cpu_lines.push((lbl.into(), format!("{:.0}%", m.cpu_percent)));
    }
    if cfg.show_ram {
        let lbl = match (is_ru, compact) {
            (true, true) => "О",
            (true, false) => "ОЗУ",
            (false, true) => "R",
            (false, false) => "RAM",
        };
        cpu_lines.push((lbl.into(), format!("{:.0}%", m.ram_percent)));
    }
    if !cpu_lines.is_empty() {
        caps.push(Capsule { lines: cpu_lines });
    }

    // 3. GPU / TMP
    let mut gpu_lines = Vec::new();
    if cfg.show_gpu {
        let lbl = match (is_ru, compact) {
            (true, true) => "Г",
            (true, false) => "ГП",
            (false, true) => "G",
            (false, false) => "GPU",
        };
        let val = m
            .gpu_percent
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| if is_ru { "н/д".into() } else { "N/A".into() });
        gpu_lines.push((lbl.into(), val));
    }
    if cfg.show_temp {
        let lbl = match (is_ru, compact) {
            (true, true) => "Т",
            (true, false) => "ТЕМП",
            (false, true) => "T",
            (false, false) => "TMP",
        };
        let val = m
            .gpu_temp_c
            .map(|v| format!("{v}°"))
            .unwrap_or_else(|| if is_ru { "н/д".into() } else { "N/A".into() });
        gpu_lines.push((lbl.into(), val));
    }
    if !gpu_lines.is_empty() {
        caps.push(Capsule { lines: gpu_lines });
    }

    // 4. Диск
    let mut disk_lines = Vec::new();
    if cfg.show_disk {
        let lbl = if is_ru { "C:" } else { "CDK" };
        disk_lines.push((lbl.into(), format!("{}%", m.disk_c_used_percent)));
    }
    if cfg.show_disk_speed {
        let lbl = match (is_ru, compact) {
            (true, true) => "С",
            (true, false) => "СКР",
            (false, true) => "S",
            (false, false) => "SPD",
        };
        disk_lines.push((lbl.into(), "0%".into()));
    }
    if !disk_lines.is_empty() {
        caps.push(Capsule { lines: disk_lines });
    }

    caps
}

unsafe fn render_overlay(hwnd: HWND, ctx: &mut OverlayContext, initial_position: bool) {
    let (cfg, metrics) = {
        let Ok(guard) = ctx.state.lock() else {
            return;
        };
        (guard.config.clone(), guard.metrics.clone())
    };

    if !cfg.show_overlay {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return;
    }

    let _ = sync_taskbar_parent(hwnd, ctx, cfg.stick_to_taskbar);

    // Если включена привязка к панели задач, но при старте Windows Shell_TrayWnd ещё не готова —
    // не показываем оверлей в случайном месте вверху экрана, дождёмся готовности по WM_TIMER
    if cfg.stick_to_taskbar && ctx.attached_tray.is_none() {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return;
    }

    let dpi = GetDpiForWindow(hwnd);
    let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
    let scale = (cfg.scale_factor.clamp(0.7, 1.8)) * dpi_scale;

    let is_mono = cfg.font_family == "Consolas";
    let font_opt = match (is_mono, cfg.is_text_bold) {
        (true, true) => ctx.font_mono_bold.as_ref().or(ctx.font_bold.as_ref()),
        (true, false) => ctx.font_mono_regular.as_ref().or(ctx.font_regular.as_ref()),
        (false, true) => ctx.font_bold.as_ref().or(ctx.font_regular.as_ref()),
        (false, false) => ctx.font_regular.as_ref(),
    };
    let Some(font) = font_opt else {
        return;
    };

    let capsules = build_capsules(&cfg, &metrics);
    if capsules.is_empty() {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return;
    }

    let font_px = 13.0 * scale;
    let px_scale = PxScale::from(font_px);
    let scaled_font = font.as_scaled(px_scale);

    let outer_pad = if cfg.show_background {
        5.0 * scale
    } else {
        2.0 * scale
    };
    let pod_pad_x = 7.0 * scale;
    let pod_pad_y = 3.0 * scale;
    let col_gap = (cfg.column_spacing as f32).max(0.0) * scale;
    let label_val_gap = 5.0 * scale;
    let line_height = (font_px * 1.15).ceil();

    // Измеряем ширину каждой капсулы
    let mut cap_widths: Vec<f32> = Vec::with_capacity(capsules.len());
    let mut max_lines = 1usize;

    for cap in &capsules {
        max_lines = max_lines.max(cap.lines.len());
        let mut max_lbl = 0.0f32;
        let mut max_val = 0.0f32;
        for (lbl, val) in &cap.lines {
            max_lbl = max_lbl.max(measure_text(&scaled_font, lbl));
            max_val = max_val.max(measure_text(&scaled_font, val));
        }
        let w = pod_pad_x * 2.0 + max_lbl + label_val_gap + max_val;
        cap_widths.push(w.ceil());
    }

    let total_w = (outer_pad * 2.0
        + cap_widths.iter().sum::<f32>()
        + col_gap * (capsules.len().saturating_sub(1) as f32))
    .ceil()
    .max(32.0) as u32;

    let pod_h = (pod_pad_y * 2.0 + line_height * (max_lines as f32)).ceil();
    let total_h = (outer_pad * 2.0 + pod_h).ceil().max(24.0) as u32;

    ctx.width = total_w as i32;
    ctx.height = total_h as i32;

    let Some(mut pixmap) = Pixmap::new(total_w, total_h) else {
        return;
    };

    // Общая фоновая подложка (если включена)
    if cfg.show_background {
        let plate_col = parse_hex_rgba(&cfg.background_color_hex, (20, 20, 20, 180));
        fill_rounded_rect(
            &mut pixmap,
            0.0,
            0.0,
            total_w as f32,
            total_h as f32,
            6.0 * scale,
            plate_col,
            None,
        );
    }

    let label_col = parse_hex_rgba(&cfg.label_color_hex, (0, 204, 255, 255));
    let val_col = parse_hex_rgba(&cfg.accent_color_hex, (255, 255, 255, 255));
    let pod_col = parse_hex_rgba(&cfg.pod_color_hex, (255, 255, 255, 26));
    let pod_border = (255, 255, 255, 36);

    let mut cursor_x = outer_pad;
    let ascent = scaled_font.ascent();

    for (cap, &cap_w) in capsules.iter().zip(cap_widths.iter()) {
        if cfg.show_pods {
            fill_rounded_rect(
                &mut pixmap,
                cursor_x,
                outer_pad,
                cap_w,
                pod_h,
                5.0 * scale,
                pod_col,
                Some(pod_border),
            );
        }

        let mut max_lbl = 0.0f32;
        for (lbl, _) in &cap.lines {
            max_lbl = max_lbl.max(measure_text(&scaled_font, lbl));
        }

        let start_y = outer_pad
            + pod_pad_y
            + (pod_h - pod_pad_y * 2.0 - line_height * cap.lines.len() as f32) * 0.5;
        for (idx, (lbl, val)) in cap.lines.iter().enumerate() {
            let baseline_y = start_y + (idx as f32) * line_height + ascent * 0.92;
            draw_text(
                &mut pixmap,
                &scaled_font,
                lbl,
                cursor_x + pod_pad_x,
                baseline_y,
                label_col,
            );
            draw_text(
                &mut pixmap,
                &scaled_font,
                val,
                cursor_x + pod_pad_x + max_lbl + label_val_gap,
                baseline_y,
                val_col,
            );
        }

        cursor_x += cap_w + col_gap;
    }

    // Позиционирование окна в экранных координатах
    let (mut pos_x, mut pos_y) = if initial_position && (cfg.x < 0 || cfg.y < 0) {
        default_taskbar_position(total_w as i32, total_h as i32)
    } else if cfg.x >= 0 && cfg.y >= 0 {
        (cfg.x, cfg.y)
    } else {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            (r.left, r.top)
        } else {
            default_taskbar_position(total_w as i32, total_h as i32)
        }
    };

    if cfg.stick_to_taskbar {
        (pos_x, pos_y) = clamp_to_taskbar(pos_x, pos_y, total_w as i32, total_h as i32);
    }

    if (initial_position && (cfg.x < 0 || cfg.y < 0))
        || (cfg.stick_to_taskbar && (cfg.x != pos_x || cfg.y != pos_y))
    {
        if let Ok(mut guard) = ctx.state.lock() {
            guard.config.x = pos_x;
            guard.config.y = pos_y;
        }
    }

    // Для WS_CHILD окна внутри Shell_TrayWnd переводим координаты в клиентские координаты таскбара
    let (win_x, win_y) = screen_to_window_pos(ctx.attached_tray, pos_x, pos_y);
    present_pixmap_to_layered_window(hwnd, &pixmap, win_x, win_y);

    let z_order = if ctx.attached_tray.is_some() {
        HWND_TOP
    } else if cfg.always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let _ = SetWindowPos(
        hwnd,
        z_order,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
    );
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
}

unsafe fn clamp_to_taskbar(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    if let Some((_, rect)) = find_ready_taskbar() {
        let tray_w = rect.right - rect.left;
        let tray_h = rect.bottom - rect.top;
        if tray_w >= tray_h {
            let clamped_x = x.clamp(rect.left + 4, (rect.right - w - 4).max(rect.left + 4));
            let centered_y = rect.top + (tray_h - h) / 2;
            return (clamped_x, centered_y);
        } else {
            let centered_x = rect.left + (tray_w - w) / 2;
            let clamped_y = y.clamp(rect.top + 4, (rect.bottom - h - 4).max(rect.top + 4));
            return (centered_x, clamped_y);
        }
    }
    (x, y)
}

unsafe fn default_taskbar_position(w: i32, h: i32) -> (i32, i32) {
    if let Some((_, rect)) = find_ready_taskbar() {
        let tray_h = rect.bottom - rect.top;
        let y = rect.top + (tray_h - h) / 2;
        let x = (rect.right - w - 260).max(rect.left + 16);
        return (x, y);
    }
    (120, 120)
}

unsafe fn present_pixmap_to_layered_window(hwnd: HWND, pixmap: &Pixmap, x: i32, y: i32) {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;

    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    if let Ok(hbitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
        if !bits_ptr.is_null() {
            let src = pixmap.data();
            let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, src.len());
            // tiny-skia хранит premultiplied RGBA; Windows GDI ждёт premultiplied BGRA
            for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }

            let old = SelectObject(mem_dc, hbitmap);
            let dst_pt = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&size),
                mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            SelectObject(mem_dc, old);
        }
        let _ = DeleteObject(hbitmap);
    }

    let _ = DeleteDC(mem_dc);
    ReleaseDC(None, screen_dc);
}

fn load_font(paths: &[&str]) -> Option<FontVec> {
    for p in paths {
        if let Ok(bytes) = std::fs::read(p) {
            if let Ok(font) = FontVec::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    None
}

fn measure_text<F: Font>(font: &ab_glyph::PxScaleFont<&F>, text: &str) -> f32 {
    let mut width = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            width += font.kern(p, id);
        }
        width += font.h_advance(id);
        prev = Some(id);
    }
    width
}

fn draw_text<F: Font>(
    pixmap: &mut Pixmap,
    font: &ab_glyph::PxScaleFont<&F>,
    text: &str,
    start_x: f32,
    baseline_y: f32,
    rgba: (u8, u8, u8, u8),
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    let mut x = start_x;
    let mut prev = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            x += font.kern(p, id);
        }
        let glyph = id.with_scale_and_position(font.scale(), ab_glyph::point(x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let alpha = (cov * (rgba.3 as f32 / 255.0)).clamp(0.0, 1.0);
                if alpha <= 0.004 {
                    return;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let inv = 1.0 - alpha;

                let sr = (rgba.0 as f32) * alpha;
                let sg = (rgba.1 as f32) * alpha;
                let sb = (rgba.2 as f32) * alpha;
                let sa = 255.0 * alpha;

                data[idx] = (sr + data[idx] as f32 * inv).min(255.0) as u8;
                data[idx + 1] = (sg + data[idx + 1] as f32 * inv).min(255.0) as u8;
                data[idx + 2] = (sb + data[idx + 2] as f32 * inv).min(255.0) as u8;
                data[idx + 3] = (sa + data[idx + 3] as f32 * inv).min(255.0) as u8;
            });
        }
        x += font.h_advance(id);
        prev = Some(id);
    }
}

fn fill_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    fill: (u8, u8, u8, u8),
    border: Option<(u8, u8, u8, u8)>,
) {
    let r = r.min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();

    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(fill.0, fill.1, fill.2, fill.3));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

        if let Some(b) = border {
            let mut bpaint = Paint::default();
            bpaint.set_color(Color::from_rgba8(b.0, b.1, b.2, b.3));
            bpaint.anti_alias = true;
            let stroke = Stroke {
                width: 1.0,
                ..Default::default()
            };
            pixmap.stroke_path(&path, &bpaint, &stroke, Transform::identity(), None);
        }
    }
}

fn parse_hex_rgba(hex: &str, fallback: (u8, u8, u8, u8)) -> (u8, u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    match s.len() {
        6 => {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&s[0..2], 16),
                u8::from_str_radix(&s[2..4], 16),
                u8::from_str_radix(&s[4..6], 16),
            ) {
                return (r, g, b, 255);
            }
        }
        8 => {
            if let (Ok(a), Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&s[0..2], 16),
                u8::from_str_radix(&s[2..4], 16),
                u8::from_str_radix(&s[4..6], 16),
                u8::from_str_radix(&s[6..8], 16),
            ) {
                return (r, g, b, a);
            }
        }
        _ => {}
    }
    fallback
}
