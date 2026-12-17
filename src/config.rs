use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Конфигурация приложения, совместимая по структуре с Kil0bitSystemMonitor.WinUI
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppConfig {
    pub show_overlay: bool,
    pub lock_position: bool,
    pub launch_on_startup: bool,
    pub hide_on_fullscreen: bool,
    pub stick_to_taskbar: bool,
    pub always_on_top: bool,

    pub show_cpu: bool,
    pub show_ram: bool,
    pub show_gpu: bool,
    pub show_temp: bool,
    pub show_disk: bool,
    pub show_disk_speed: bool,
    pub show_net_up: bool,
    pub show_net_down: bool,

    pub network_adapter: String,
    pub gpu_adapter: String,
    pub selected_disks: String,

    pub display_style: String,
    pub font_family: String,
    pub is_text_bold: bool,
    pub scale_factor: f32,
    pub column_spacing: i32,
    pub show_pods: bool,
    pub show_background: bool,

    pub accent_color_hex: String,
    pub label_color_hex: String,
    pub pod_color_hex: String,
    pub background_color_hex: String,

    pub net_label_color_hex: Option<String>,
    pub cpu_ram_label_color_hex: Option<String>,
    pub gpu_label_color_hex: Option<String>,
    pub disk_label_color_hex: Option<String>,

    pub net_accent_color_hex: Option<String>,
    pub cpu_ram_accent_color_hex: Option<String>,
    pub gpu_accent_color_hex: Option<String>,
    pub disk_accent_color_hex: Option<String>,

    pub update_interval: i32,
    pub language: String,
    pub overlay_language: String,
    pub x: i32,
    pub y: i32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            show_overlay: true,
            lock_position: false,
            launch_on_startup: false,
            hide_on_fullscreen: true,
            stick_to_taskbar: true,
            always_on_top: true,

            show_cpu: true,
            show_ram: true,
            show_gpu: true,
            show_temp: true,
            show_disk: true,
            show_disk_speed: true,
            show_net_up: true,
            show_net_down: true,

            network_adapter: "Default".into(),
            gpu_adapter: "Default".into(),
            selected_disks: "All".into(),

            display_style: "Text".into(),
            font_family: "Segoe UI".into(),
            is_text_bold: true,
            scale_factor: 1.0,
            column_spacing: 6,
            show_pods: true,
            show_background: false,

            accent_color_hex: "#FFFFFF".into(),
            label_color_hex: "#00CCFF".into(),
            pod_color_hex: "#1AFFFFFF".into(),
            background_color_hex: "#B4141414".into(),

            net_label_color_hex: None,
            cpu_ram_label_color_hex: None,
            gpu_label_color_hex: None,
            disk_label_color_hex: None,

            net_accent_color_hex: None,
            cpu_ram_accent_color_hex: None,
            gpu_accent_color_hex: None,
            disk_accent_color_hex: None,

            update_interval: 1000,
            language: "ru".into(),
            overlay_language: "ru".into(),
            x: -1,
            y: -1,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("config.json");
                if portable.exists() {
                    return portable;
                }
            }
        }
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base)
            .join("kil0bit-system-monitor-rust")
            .join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, json)
    }

    pub fn reset_appearance(&mut self) {
        let def = Self::default();
        self.display_style = def.display_style;
        self.font_family = def.font_family;
        self.is_text_bold = def.is_text_bold;
        self.scale_factor = def.scale_factor;
        self.column_spacing = def.column_spacing;
        self.show_pods = def.show_pods;
        self.show_background = def.show_background;
        self.accent_color_hex = def.accent_color_hex;
        self.label_color_hex = def.label_color_hex;
        self.pod_color_hex = def.pod_color_hex;
        self.background_color_hex = def.background_color_hex;
        self.net_label_color_hex = None;
        self.cpu_ram_label_color_hex = None;
        self.gpu_label_color_hex = None;
        self.disk_label_color_hex = None;
        self.net_accent_color_hex = None;
        self.cpu_ram_accent_color_hex = None;
        self.gpu_accent_color_hex = None;
        self.disk_accent_color_hex = None;
    }
}

/// Парсинг HEX-цвета (#RRGGBB или #AARRGGBB) в slint::Color
pub fn hex_to_color(hex: &str, fallback: slint::Color) -> slint::Color {
    let s = hex.trim().trim_start_matches('#');
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16);
            let g = u8::from_str_radix(&s[2..4], 16);
            let b = u8::from_str_radix(&s[4..6], 16);
            if let (Ok(r), Ok(g), Ok(b)) = (r, g, b) {
                return slint::Color::from_rgb_u8(r, g, b);
            }
        }
        8 => {
            let a = u8::from_str_radix(&s[0..2], 16);
            let r = u8::from_str_radix(&s[2..4], 16);
            let g = u8::from_str_radix(&s[4..6], 16);
            let b = u8::from_str_radix(&s[6..8], 16);
            if let (Ok(a), Ok(r), Ok(g), Ok(b)) = (a, r, g, b) {
                return slint::Color::from_argb_u8(a, r, g, b);
            }
        }
        _ => {}
    }
    fallback
}
