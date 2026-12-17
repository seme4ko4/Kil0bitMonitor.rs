#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod overlay;
mod telemetry;

use config::{hex_to_color, AppConfig};
use overlay::{notify_existing_instance, spawn_overlay, SharedState};
use slint::{CloseRequestResponse, ComponentHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use telemetry::{TelemetryCollector, TelemetryData};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Memory::{
    SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};

const RUN_REG_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_REG_VALUE: &str = "Kil0bitSystemMonitorRust";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn sync_startup_registry(enable: bool) {
    let subkey = to_wide(RUN_REG_SUBKEY);
    let valname = to_wide(RUN_REG_VALUE);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.display());
                    let wide = to_wide(&cmd);
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * std::mem::size_of::<u16>(),
                    );
                    let _ = RegSetValueExW(
                        hkey,
                        PCWSTR(valname.as_ptr()),
                        0,
                        REG_SZ,
                        Some(bytes),
                    );
                }
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(valname.as_ptr()));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

slint::include_modules!();

fn apply_config_to_ui(ui: &MainWindow, cfg: &AppConfig) {
    ui.set_show_overlay(cfg.show_overlay);
    ui.set_lock_position(cfg.lock_position);
    ui.set_launch_on_startup(cfg.launch_on_startup);
    ui.set_hide_on_fullscreen(cfg.hide_on_fullscreen);
    ui.set_stick_to_taskbar(cfg.stick_to_taskbar);
    ui.set_overlay_always_on_top(cfg.always_on_top);

    ui.set_refresh_rate_index(match cfg.update_interval {
        500 => 0,
        2000 => 2,
        5000 => 3,
        _ => 1,
    });
    ui.set_ui_lang_index(if cfg.language == "en" { 1 } else { 0 });
    ui.set_overlay_lang_index(if cfg.overlay_language == "en" { 1 } else { 0 });

    ui.set_show_cpu(cfg.show_cpu);
    ui.set_show_ram(cfg.show_ram);
    ui.set_show_gpu(cfg.show_gpu);
    ui.set_show_temp(cfg.show_temp);
    ui.set_show_net_up(cfg.show_net_up);
    ui.set_show_net_down(cfg.show_net_down);
    ui.set_show_disk(cfg.show_disk);
    ui.set_show_disk_speed(cfg.show_disk_speed);

    ui.set_font_index(match cfg.font_family.as_str() {
        "Segoe UI Variable" | "Segoe UI Variable Display" => 1,
        "Inter" => 2,
        "Roboto" => 3,
        "Consolas" => 4,
        _ => 0,
    });
    ui.set_display_mode_index(if cfg.display_style == "Compact" { 1 } else { 0 });
    ui.set_is_bold(cfg.is_text_bold);
    ui.set_scale_factor(cfg.scale_factor);
    ui.set_column_spacing(cfg.column_spacing);
    ui.set_show_pods(cfg.show_pods);
    ui.set_show_background(cfg.show_background);

    ui.set_label_color(hex_to_color(
        &cfg.label_color_hex,
        slint::Color::from_rgb_u8(0, 204, 255),
    ));
    ui.set_accent_color(hex_to_color(
        &cfg.accent_color_hex,
        slint::Color::from_rgb_u8(255, 255, 255),
    ));
    ui.set_pod_color(hex_to_color(
        &cfg.pod_color_hex,
        slint::Color::from_argb_u8(0x1A, 255, 255, 255),
    ));
    ui.set_plate_color(hex_to_color(
        &cfg.background_color_hex,
        slint::Color::from_argb_u8(0xB4, 20, 20, 20),
    ));
}

fn read_config_from_ui(ui: &MainWindow, cfg: &mut AppConfig) {
    cfg.show_overlay = ui.get_show_overlay();
    cfg.lock_position = ui.get_lock_position();
    cfg.launch_on_startup = ui.get_launch_on_startup();
    cfg.hide_on_fullscreen = ui.get_hide_on_fullscreen();
    cfg.stick_to_taskbar = ui.get_stick_to_taskbar();
    cfg.always_on_top = ui.get_overlay_always_on_top();

    cfg.update_interval = match ui.get_refresh_rate_index() {
        0 => 500,
        2 => 2000,
        3 => 5000,
        _ => 1000,
    };
    cfg.language = if ui.get_ui_lang_index() == 1 {
        "en".into()
    } else {
        "ru".into()
    };
    cfg.overlay_language = if ui.get_overlay_lang_index() == 1 {
        "en".into()
    } else {
        "ru".into()
    };

    cfg.show_cpu = ui.get_show_cpu();
    cfg.show_ram = ui.get_show_ram();
    cfg.show_gpu = ui.get_show_gpu();
    cfg.show_temp = ui.get_show_temp();
    cfg.show_net_up = ui.get_show_net_up();
    cfg.show_net_down = ui.get_show_net_down();
    cfg.show_disk = ui.get_show_disk();
    cfg.show_disk_speed = ui.get_show_disk_speed();

    cfg.font_family = match ui.get_font_index() {
        1 => "Segoe UI Variable".into(),
        2 => "Inter".into(),
        3 => "Roboto".into(),
        4 => "Consolas".into(),
        _ => "Segoe UI".into(),
    };
    cfg.display_style = if ui.get_display_mode_index() == 1 {
        "Compact".into()
    } else {
        "Text".into()
    };
    cfg.is_text_bold = ui.get_is_bold();
    cfg.scale_factor = ui.get_scale_factor();
    cfg.column_spacing = ui.get_column_spacing();
    cfg.show_pods = ui.get_show_pods();
    cfg.show_background = ui.get_show_background();

    cfg.label_color_hex = color_to_hex(ui.get_label_color());
    cfg.accent_color_hex = color_to_hex(ui.get_accent_color());
    cfg.pod_color_hex = color_to_hex(ui.get_pod_color());
    cfg.background_color_hex = color_to_hex(ui.get_plate_color());
}

fn color_to_hex(c: slint::Color) -> String {
    if c.alpha() == 255 {
        format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue())
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            c.alpha(),
            c.red(),
            c.green(),
            c.blue()
        )
    }
}

fn main() -> Result<(), slint::PlatformError> {
    // Защита от повторного запуска: если программа уже работает, просто открываем её настройки
    let mutex_name = to_wide("Local\\Kil0bitSystemMonitorRustSingleInstance");
    let _single_instance_mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        notify_existing_instance();
        return Ok(());
    }

    let ui = MainWindow::new()?;
    let shared = Arc::new(Mutex::new(SharedState {
        config: AppConfig::load(),
        metrics: TelemetryData::default(),
    }));

    if let Ok(guard) = shared.lock() {
        apply_config_to_ui(&ui, &guard.config);
        sync_startup_registry(guard.config.launch_on_startup);
    }

    // Запускаем нативный Win32-оверлей поверх панели задач
    let ui_weak_for_overlay = ui.as_weak();
    let overlay_handle = spawn_overlay(Arc::clone(&shared), move || {
        let weak = ui_weak_for_overlay.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(win) = weak.upgrade() {
                let _ = win.show();
            }
        });
    });

    // Запускаем фоновый поток сбора телеметрии
    let running = Arc::new(AtomicBool::new(true));
    {
        let running_flag = Arc::clone(&running);
        let shared_tel = Arc::clone(&shared);
        let overlay_tel = overlay_handle.clone();
        std::thread::spawn(move || {
            let mut collector = TelemetryCollector::new();
            while running_flag.load(Ordering::SeqCst) {
                let sample = collector.sample();
                let interval_ms = if let Ok(mut guard) = shared_tel.lock() {
                    guard.metrics = sample;
                    guard.config.update_interval.clamp(250, 10_000) as u64
                } else {
                    1000
                };
                overlay_tel.update();
                std::thread::sleep(Duration::from_millis(interval_ms));
            }
        });
    }

    // Автосохранение и мгновенное обновление оверлея при изменении настроек
    {
        let ui_weak = ui.as_weak();
        let shared_cb = Arc::clone(&shared);
        let ovl = overlay_handle.clone();
        ui.on_config_changed(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let mut autostart = None;
                if let Ok(mut guard) = shared_cb.lock() {
                    read_config_from_ui(&ui, &mut guard.config);
                    let _ = guard.config.save();
                    autostart = Some(guard.config.launch_on_startup);
                }
                if let Some(enable) = autostart {
                    sync_startup_registry(enable);
                }
                ovl.update();
                ui.set_status_text("Сохранено".into());
            }
        });
    }

    // Сброс оформления
    {
        let ui_weak = ui.as_weak();
        let shared_cb = Arc::clone(&shared);
        let ovl = overlay_handle.clone();
        ui.on_reset_appearance(move || {
            if let Some(ui) = ui_weak.upgrade() {
                if let Ok(mut guard) = shared_cb.lock() {
                    guard.config.reset_appearance();
                    let _ = guard.config.save();
                    apply_config_to_ui(&ui, &guard.config);
                }
                ovl.update();
                ui.set_status_text("Оформление сброшено".into());
            }
        });
    }

    // Полный сброс
    {
        let ui_weak = ui.as_weak();
        let shared_cb = Arc::clone(&shared);
        let ovl = overlay_handle.clone();
        ui.on_reset_all(move || {
            if let Some(ui) = ui_weak.upgrade() {
                if let Ok(mut guard) = shared_cb.lock() {
                    guard.config = AppConfig::default();
                    let _ = guard.config.save();
                    apply_config_to_ui(&ui, &guard.config);
                }
                sync_startup_registry(false);
                ovl.update();
                ui.set_status_text("Все настройки сброшены".into());
            }
        });
    }

    // «Сохранить и закрыть» — скрывает окно настроек, оставляя оверлей работать
    {
        let ui_weak = ui.as_weak();
        let shared_cb = Arc::clone(&shared);
        let ovl = overlay_handle.clone();
        ui.on_save_and_close(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let mut autostart = None;
                if let Ok(mut guard) = shared_cb.lock() {
                    read_config_from_ui(&ui, &mut guard.config);
                    let _ = guard.config.save();
                    autostart = Some(guard.config.launch_on_startup);
                }
                if let Some(enable) = autostart {
                    sync_startup_registry(enable);
                }
                ovl.update();
                let _ = ui.hide();
                trim_working_set();
            }
        });
    }

    // Закрытие окна настроек крестиком просто прячет его (оверлей продолжает работать)
    {
        ui.window().on_close_requested(move || {
            trim_working_set();
            CloseRequestResponse::HideWindow
        });
    }

    // «Выход из программы» — полностью завершает оверлей, телеметрию и приложение
    {
        let running_quit = Arc::clone(&running);
        let ovl = overlay_handle.clone();
        ui.on_quit_app(move || {
            running_quit.store(false, Ordering::SeqCst);
            ovl.close();
            let _ = slint::quit_event_loop();
        });
    }

    // Запускаем только оверлей без окна настроек (окно открывается по ПКМ на оверлее
    // или при запуске с флагом --settings)
    if std::env::args().any(|a| a == "--settings") {
        ui.show()?;
    } else {
        trim_working_set();
    }

    slint::run_event_loop_until_quit()?;
    running.store(false, Ordering::SeqCst);
    overlay_handle.close();
    Ok(())
}
