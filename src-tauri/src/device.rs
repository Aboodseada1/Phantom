//! Cross-platform-ready Device Profiler (`device.json`).
//!
//! Probes hardware & OS specs once (OS + version, architecture, CPU model & thread count,
//! total RAM, primary GPU, and every connected display's resolution + native refresh rate),
//! caches them in `device.json`, and reuses them across Phantom (cursor pacing, spotlight Hz,
//! LLM system context, and UI status) without hardcoding any machine-specific values.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICE_PRIMARY_DEVICE, ENUM_CURRENT_SETTINGS,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

static CACHED_PROFILE: Lazy<Mutex<Option<DeviceProfile>>> = Lazy::new(|| Mutex::new(None));

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplaySpec {
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub refresh_hz: u32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceProfile {
    pub os: String,              // "windows" | "macos" | "linux"
    pub os_version: String,      // e.g. "Windows 11 (Build 26100)"
    pub arch: String,            // "x86_64" | "aarch64"
    pub cpu_name: String,        // e.g. "12th Gen Intel(R) Core(TM) i7-12700H"
    pub cpu_threads: usize,
    pub total_ram_gb: f64,
    pub gpu_name: String,
    pub displays: Vec<DisplaySpec>,
    pub primary_width: i32,
    pub primary_height: i32,
    pub primary_refresh_hz: u32,
}

impl DeviceProfile {
    pub fn cache_path() -> PathBuf {
        crate::project_root().join("device.json")
    }

    /// Return cached DeviceProfile (loading `device.json` if present, or probing once and saving).
    pub fn get() -> Self {
        if let Ok(guard) = CACHED_PROFILE.lock() {
            if let Some(profile) = guard.as_ref() {
                return profile.clone();
            }
        }

        let path = Self::cache_path();
        if let Ok(txt) = fs::read_to_string(&path) {
            if let Ok(loaded) = serde_json::from_str::<DeviceProfile>(&txt) {
                // Validate basic fields and ensure OS + architecture match current binary.
                if loaded.os == std::env::consts::OS
                    && loaded.arch == std::env::consts::ARCH
                    && loaded.primary_width > 0
                    && loaded.primary_refresh_hz >= 30
                {
                    if let Ok(mut guard) = CACHED_PROFILE.lock() {
                        *guard = Some(loaded.clone());
                    }
                    return loaded;
                }
            }
        }

        Self::rescan()
    }

    /// Force a fresh hardware probe, persist to `device.json`, and update the in-memory cache.
    pub fn rescan() -> Self {
        let profile = probe_device();
        if let Ok(pretty) = serde_json::to_string_pretty(&profile) {
            let _ = fs::write(Self::cache_path(), pretty);
        }
        if let Ok(mut guard) = CACHED_PROFILE.lock() {
            *guard = Some(profile.clone());
        }
        profile
    }

    /// Compact single-line hardware/OS context for the LLM prompt.
    pub fn prompt_summary(&self) -> String {
        format!(
            "OS: {} ({}) | CPU: {} ({} threads) | RAM: {:.0} GB | GPU: {} | Primary Display: {}x{} @ {}Hz ({} display(s))",
            self.os_version,
            self.arch,
            self.cpu_name,
            self.cpu_threads,
            self.total_ram_gb,
            self.gpu_name,
            self.primary_width,
            self.primary_height,
            self.primary_refresh_hz,
            self.displays.len().max(1),
        )
    }
}

// ---------------------------------------------------------------------------
// Platform Probes (Windows implemented; Linux/macOS scaffolding ready)
// ---------------------------------------------------------------------------
#[cfg(target_os = "windows")]
fn read_reg_sz(subkey: &str, value_name: &str) -> Option<String> {
    let sub_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val_w: Vec<u16> = value_name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 256];
    let mut byte_len = (buf.len() * std::mem::size_of::<u16>()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut byte_len),
        )
    };
    if status.is_err() || byte_len < 2 {
        return None;
    }
    let u16_len = (byte_len as usize / 2).saturating_sub(1);
    let s = String::from_utf16_lossy(&buf[..u16_len]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

#[cfg(target_os = "windows")]
fn utf16_cstr(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end]).trim().to_string()
}

#[cfg(target_os = "windows")]
fn probe_device() -> DeviceProfile {
    crate::hands::enable_dpi_awareness();

    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    let cpu_name = read_reg_sz(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .unwrap_or_else(|| "Unknown CPU".into());

    let build_str = read_reg_sz(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .unwrap_or_default();
    let build_num: u32 = build_str.parse().unwrap_or(0);
    let win_name = if build_num >= 22000 {
        "Windows 11"
    } else if build_num > 0 {
        "Windows 10"
    } else {
        "Windows"
    };
    let os_version = if !build_str.is_empty() {
        format!("{win_name} (Build {build_str})")
    } else {
        win_name.to_string()
    };

    let total_ram_gb = unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            (mem.ullTotalPhys as f64) / (1024.0 * 1024.0 * 1024.0)
        } else {
            0.0
        }
    };

    // Enumerate every active display + capture GPU adapter name
    let mut displays: Vec<DisplaySpec> = Vec::new();
    let mut gpu_name = String::new();

    unsafe {
        let mut idx: u32 = 0;
        loop {
            let mut dd = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(PCWSTR::null(), idx, &mut dd, 0).as_bool() {
                break;
            }
            idx += 1;

            let adapter_str = utf16_cstr(&dd.DeviceString);
            if gpu_name.is_empty() && !adapter_str.is_empty() {
                gpu_name = adapter_str.clone();
            }
            // Prefer discrete NVIDIA/AMD/Intel Arc/Qualcomm Adreno GPU string if present across adapters
            let lower_ad = adapter_str.to_ascii_lowercase();
            if lower_ad.contains("nvidia")
                || lower_ad.contains("radeon")
                || lower_ad.contains("rtx")
                || lower_ad.contains("adreno")
                || lower_ad.contains("intel(r) arc")
            {
                gpu_name = adapter_str;
            }

            if (dd.StateFlags & DISPLAY_DEVICE_ACTIVE) == 0 {
                continue;
            }

            let dev_name = utf16_cstr(&dd.DeviceName);
            let dev_w: Vec<u16> = dev_name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut dm = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            if EnumDisplaySettingsW(PCWSTR(dev_w.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            {
                let pos = dm.Anonymous1.Anonymous2.dmPosition;
                let hz = if dm.dmDisplayFrequency >= 30 && dm.dmDisplayFrequency <= 500 {
                    dm.dmDisplayFrequency
                } else {
                    60
                };
                displays.push(DisplaySpec {
                    name: dev_name,
                    left: pos.x,
                    top: pos.y,
                    width: dm.dmPelsWidth as i32,
                    height: dm.dmPelsHeight as i32,
                    refresh_hz: hz,
                    is_primary: (dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) != 0,
                });
            }
        }
    }

    if gpu_name.is_empty() {
        gpu_name = "Unknown GPU".into();
    }

    let primary = displays
        .iter()
        .find(|d| d.is_primary)
        .or_else(|| displays.first());

    let (primary_width, primary_height, primary_refresh_hz) = match primary {
        Some(p) => (p.width, p.height, p.refresh_hz),
        None => {
            let (w, h) = crate::hands::screen_size();
            (w, h, 60)
        }
    };

    DeviceProfile {
        os: std::env::consts::OS.to_string(),
        os_version,
        arch: std::env::consts::ARCH.to_string(),
        cpu_name,
        cpu_threads,
        total_ram_gb: (total_ram_gb * 10.0).round() / 10.0,
        gpu_name,
        displays,
        primary_width,
        primary_height,
        primary_refresh_hz,
    }
}

#[cfg(not(target_os = "windows"))]
fn probe_device() -> DeviceProfile {
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    DeviceProfile {
        os: std::env::consts::OS.to_string(),
        os_version: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu_name: "Generic CPU".into(),
        cpu_threads,
        total_ram_gb: 0.0,
        gpu_name: "Generic GPU".into(),
        displays: vec![DisplaySpec {
            name: "primary".into(),
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
            refresh_hz: 60,
            is_primary: true,
        }],
        primary_width: 1920,
        primary_height: 1080,
        primary_refresh_hz: 60,
    }
}
