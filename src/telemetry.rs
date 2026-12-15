use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::Nvml;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone)]
pub struct TelemetryData {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub gpu_percent: Option<u32>,
    pub gpu_temp_c: Option<u32>,
    pub net_up_kbps: f64,
    pub net_down_kbps: f64,
    pub disk_c_used_percent: u32,
}

impl Default for TelemetryData {
    fn default() -> Self {
        Self {
            cpu_percent: 0.0,
            ram_percent: 0.0,
            gpu_percent: None,
            gpu_temp_c: None,
            net_up_kbps: 0.0,
            net_down_kbps: 0.0,
            disk_c_used_percent: 0,
        }
    }
}

pub struct TelemetryCollector {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_rx_bytes: u64,
    prev_tx_bytes: u64,
    prev_net_time: Instant,
    nvml: Option<Nvml>,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let (idle, kernel, user) = read_system_times();
        let (rx, tx) = read_net_bytes();
        let nvml = Nvml::init().ok();

        Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            prev_rx_bytes: rx,
            prev_tx_bytes: tx,
            prev_net_time: Instant::now(),
            nvml,
        }
    }

    pub fn sample(&mut self) -> TelemetryData {
        // CPU
        let (idle, kernel, user) = read_system_times();
        let idle_diff = idle.saturating_sub(self.prev_idle);
        let kernel_diff = kernel.saturating_sub(self.prev_kernel);
        let user_diff = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        let total = kernel_diff.saturating_add(user_diff);
        let cpu_percent = if total > 0 {
            let busy = total.saturating_sub(idle_diff);
            ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };

        // RAM
        let ram_percent = read_ram_percent();

        // NVIDIA GPU (через NVML, если доступна видеокарта NVIDIA)
        let (gpu_percent, gpu_temp_c) = self.read_nvidia_gpu();

        // Сеть
        let now = Instant::now();
        let elapsed = now.duration_since(self.prev_net_time).as_secs_f64().max(0.1);
        let (rx, tx) = read_net_bytes();
        let rx_diff = rx.saturating_sub(self.prev_rx_bytes);
        let tx_diff = tx.saturating_sub(self.prev_tx_bytes);
        self.prev_rx_bytes = rx;
        self.prev_tx_bytes = tx;
        self.prev_net_time = now;

        let net_down_kbps = (rx_diff as f64 / 1024.0) / elapsed;
        let net_up_kbps = (tx_diff as f64 / 1024.0) / elapsed;

        // Диск C:
        let disk_c_used_percent = read_disk_used_percent("C:\\");

        TelemetryData {
            cpu_percent,
            ram_percent,
            gpu_percent,
            gpu_temp_c,
            net_up_kbps,
            net_down_kbps,
            disk_c_used_percent,
        }
    }

    fn read_nvidia_gpu(&self) -> (Option<u32>, Option<u32>) {
        let Some(nvml) = &self.nvml else {
            return (None, None);
        };
        let Ok(dev) = nvml.device_by_index(0) else {
            return (None, None);
        };
        let util = dev.utilization_rates().ok().map(|u| u.gpu);
        let temp = dev.temperature(TemperatureSensor::Gpu).ok();
        (util, temp)
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            return (
                filetime_to_u64(idle),
                filetime_to_u64(kernel),
                filetime_to_u64(user),
            );
        }
    }
    (0, 0, 0)
}

fn read_ram_percent() -> f32 {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            return mem.dwMemoryLoad as f32;
        }
    }
    0.0
}

fn read_net_bytes() -> (u64, u64) {
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut total_rx = 0u64;
    let mut total_tx = 0u64;

    unsafe {
        if GetIfTable2(&mut table_ptr).is_ok() && !table_ptr.is_null() {
            let count = (*table_ptr).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                // Пропускаем loopback (24) и неактивные интерфейсы
                if row.OperStatus == IfOperStatusUp
                    && row.Type != 24
                    && row.InterfaceAndOperStatusFlags._bitfield & 0x01 != 0
                {
                    total_rx = total_rx.saturating_add(row.InOctets);
                    total_tx = total_tx.saturating_add(row.OutOctets);
                }
            }
            FreeMibTable(table_ptr as *const _);
        }
    }
    (total_rx, total_tx)
}

fn read_disk_used_percent(drive: &str) -> u32 {
    let wide: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
    let mut free_avail = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    unsafe {
        if GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total),
            Some(&mut total_free),
        )
        .is_ok()
            && total > 0
        {
            let used = total.saturating_sub(total_free);
            return ((used as f64 / total as f64) * 100.0).round() as u32;
        }
    }
    0
}

pub fn format_speed(kbps: f64, is_ru: bool) -> String {
    if kbps >= 1024.0 * 1024.0 {
        let val = kbps / (1024.0 * 1024.0);
        if is_ru {
            format!("{val:.1} ГБ/с")
        } else {
            format!("{val:.1} GB/s")
        }
    } else if kbps >= 1024.0 {
        let val = kbps / 1024.0;
        if is_ru {
            format!("{val:.1} МБ/с")
        } else {
            format!("{val:.1} MB/s")
        }
    } else if is_ru {
        format!("{kbps:.1} КБ/с")
    } else {
        format!("{kbps:.1} KB/s")
    }
}
