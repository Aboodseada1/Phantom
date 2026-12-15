//! Native Win32 UI Automation (Layer 1) + Taskbar + Elevation Check + 3-Layer Hybrid Fusion.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use image::RgbImage;
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND, RECT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, TreeScope_Descendants,
    UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
    UIA_ControlTypePropertyId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_HeaderItemControlTypeId, UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId, UIA_TabItemControlTypeId,
    UIA_TextControlTypeId, UIA_TreeItemControlTypeId, UIA_ValueValuePropertyId,
    UIA_CONTROLTYPE_ID,
};
use windows::core::VARIANT;
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetCursorInfo, GetForegroundWindow, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, LoadCursorW, CURSORINFO, CURSOR_SHOWING, IDC_APPSTARTING, IDC_WAIT,
};

use crate::capture::{self, MonitorInfo};
use crate::vision;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIElement {
    pub id: usize,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub value: String,  // Current UIA ValuePattern text for Edit / ComboBox / Slider fields
    pub rect: [i32; 4], // [left, top, right, bottom]
    pub source: String, // "window" | "taskbar" | "vision" | "icon" | "ocr"
}

impl UIElement {
    pub fn center(&self) -> (i32, i32) {
        ((self.rect[0] + self.rect[2]) / 2, (self.rect[1] + self.rect[3]) / 2)
    }

    pub fn format_line(&self) -> String {
        let clean_name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let suffix = match self.source.as_str() {
            "taskbar" => " [Taskbar]",
            "vision" => " [Vision]",
            "icon" => " [Icon]",
            "ocr" => " [OCR]",
            _ => "",
        };
        let val_part = if !self.value.is_empty() && self.value != clean_name {
            format!(" val={:?}", self.value)
        } else {
            String::new()
        };
        format!("{}: {} \"{}\"{}{}", self.id, self.kind, clean_name, val_part, suffix)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationSummary {
    pub window_title: String,
    pub window_rect: [i32; 4],
    pub monitor: MonitorInfo,
    pub elements: Vec<UIElement>,
    pub text_list: String,
    pub image_path: String,
    pub preview_data_url: String,
    pub is_elevated: bool,
    pub needs_elevation: bool,
    pub used_vision: bool,
    pub is_loading: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone)]
pub struct Observation {
    pub summary: ObservationSummary,
    pub annotated_image: RgbImage,
    /// 384x216 grayscale thumbnail of the RAW unannotated screenshot for accurate visual diffing.
    pub raw_thumb: Vec<u8>,
}

/// Fast grayscale thumbnail helper (384x216) for raw pixel change detection across steps.
pub fn compute_grayscale_thumb(img: &RgbImage) -> Vec<u8> {
    if img.width() < 2 || img.height() < 2 {
        return Vec::new();
    }
    image::imageops::resize(img, 384, 216, image::imageops::FilterType::Triangle)
        .pixels()
        .map(|p| ((p[0] as u16 + p[1] as u16 + p[2] as u16) / 3) as u8)
        .collect()
}

/// Fast foreground window title check (used by `batch` to abort if window focus shifts mid-batch).
pub fn active_window_title() -> String {
    let hwnd = unsafe { GetForegroundWindow() };
    get_window_title(hwnd)
}

/// Read the current UIA `ValuePattern` text of the focused input control (typing readback).
pub fn read_focused_value() -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia = unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }
    .ok()?;
    let focused = unsafe { uia.GetFocusedElement() }.ok()?;
    let v = unsafe { focused.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }.ok()?;
    let raw = v.to_string();
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    if clean.chars().count() > 64 {
        let s: String = clean.chars().take(62).collect();
        Some(format!("{s}…"))
    } else {
        Some(clean)
    }
}

impl Observation {
    pub fn get_element(&self, id: usize) -> Option<&UIElement> {
        self.summary.elements.iter().find(|e| e.id == id)
    }
}

// ---------------------------------------------------------------------------
// Elevation & Window Metadata Helpers
// ---------------------------------------------------------------------------
pub fn is_current_process_admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

pub fn is_window_elevated(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let hproc = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(_) => return GetLastError() == ERROR_ACCESS_DENIED,
        };
        let mut htoken = HANDLE::default();
        let token_res = OpenProcessToken(hproc, TOKEN_QUERY, &mut htoken);
        if token_res.is_err() {
            let err = GetLastError();
            let _ = CloseHandle(hproc);
            return err == ERROR_ACCESS_DENIED;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            htoken,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(htoken);
        let _ = CloseHandle(hproc);
        ok && elev.TokenIsElevated != 0
    }
}

pub fn get_window_title(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

pub fn get_window_rect(hwnd: HWND) -> [i32; 4] {
    if hwnd.0.is_null() {
        return [0, 0, 0, 0];
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
        [r.left, r.top, r.right, r.bottom]
    } else {
        [0, 0, 0, 0]
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn get_taskbar_hwnds() -> Vec<HWND> {
    let mut out = Vec::new();
    unsafe {
        let primary_cls = wide_null("Shell_TrayWnd");
        if let Ok(h) = FindWindowW(PCWSTR(primary_cls.as_ptr()), PCWSTR::null()) {
            if !h.0.is_null() {
                out.push(h);
            }
        }
        let sec_cls = wide_null("Shell_SecondaryTrayWnd");
        let mut prev = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), prev, PCWSTR(sec_cls.as_ptr()), PCWSTR::null()) {
                Ok(h) if !h.0.is_null() => {
                    out.push(h);
                    prev = h;
                }
                _ => break,
            }
        }
    }
    out
}

fn control_type_name(id: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    match id {
        x if x == UIA_ButtonControlTypeId => Some("Button"),
        x if x == UIA_EditControlTypeId => Some("Edit"),
        x if x == UIA_MenuItemControlTypeId => Some("MenuItem"),
        x if x == UIA_TabItemControlTypeId => Some("TabItem"),
        x if x == UIA_ListItemControlTypeId => Some("ListItem"),
        x if x == UIA_CheckBoxControlTypeId => Some("CheckBox"),
        x if x == UIA_HyperlinkControlTypeId => Some("Hyperlink"),
        x if x == UIA_ComboBoxControlTypeId => Some("ComboBox"),
        x if x == UIA_DocumentControlTypeId => Some("Document"),
        x if x == UIA_DataItemControlTypeId => Some("DataItem"),
        x if x == UIA_TreeItemControlTypeId => Some("TreeItem"),
        x if x == UIA_SplitButtonControlTypeId => Some("SplitButton"),
        x if x == UIA_RadioButtonControlTypeId => Some("RadioButton"),
        x if x == UIA_HeaderItemControlTypeId => Some("HeaderItem"),
        x if x == UIA_SliderControlTypeId => Some("Slider"),
        _ => None,
    }
}

fn intersects(a: [i32; 4], b: [i32; 4]) -> bool {
    a[2].min(b[2]) > a[0].max(b[0]) && a[3].min(b[3]) > a[1].max(b[1])
}

fn build_clickable_condition(uia: &IUIAutomation) -> Option<IUIAutomationCondition> {
    const TYPES: &[UIA_CONTROLTYPE_ID] = &[
        UIA_ButtonControlTypeId,
        UIA_EditControlTypeId,
        UIA_MenuItemControlTypeId,
        UIA_TabItemControlTypeId,
        UIA_ListItemControlTypeId,
        UIA_CheckBoxControlTypeId,
        UIA_HyperlinkControlTypeId,
        UIA_ComboBoxControlTypeId,
        UIA_DocumentControlTypeId,
        UIA_DataItemControlTypeId,
        UIA_TreeItemControlTypeId,
        UIA_SplitButtonControlTypeId,
        UIA_RadioButtonControlTypeId,
        UIA_HeaderItemControlTypeId,
        UIA_SliderControlTypeId,
    ];
    let mut acc: Option<IUIAutomationCondition> = None;
    for &ct in TYPES {
        let var = VARIANT::from(ct.0);
        let Ok(c) = (unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &var) }) else {
            continue;
        };
        acc = match acc {
            None => Some(c),
            Some(prev) => unsafe { uia.CreateOrCondition(&prev, &c) }.ok().or(Some(prev)),
        };
    }
    acc
}

type RawUiItem = (String, String, String, [i32; 4], String); // (kind, name, value, rect, source)

fn collect_uia_controls(
    uia: &IUIAutomation,
    hwnd: HWND,
    source: &str,
    bounds: [i32; 4],
    seen: &mut HashSet<(String, String, [i32; 4])>,
    out: &mut Vec<RawUiItem>,
) {
    let Ok(root) = (unsafe { uia.ElementFromHandle(hwnd) }) else {
        return;
    };
    // Filter by clickable control types INSIDE native C++ UIA so huge Word/Chrome documents
    // with thousands of Text runs scan in <150ms instead of 19+ seconds!
    let cond = match build_clickable_condition(uia) {
        Some(c) => c,
        None => match unsafe { uia.CreateTrueCondition() } {
            Ok(c) => c,
            Err(_) => return,
        },
    };
    let Ok(arr) = (unsafe { root.FindAll(TreeScope_Descendants, &cond) }) else {
        return;
    };
    let Ok(len) = (unsafe { arr.Length() }) else {
        return;
    };

    for i in 0..len.min(800) {
        let Ok(el) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        let Ok(ct) = (unsafe { el.CurrentControlType() }) else {
            continue;
        };
        let Some(kind) = control_type_name(ct) else {
            continue;
        };
        let enabled = unsafe { el.CurrentIsEnabled() }.map(|b| b.as_bool()).unwrap_or(false);
        if !enabled {
            continue;
        }
        let offscreen = unsafe { el.CurrentIsOffscreen() }.map(|b| b.as_bool()).unwrap_or(true);
        if offscreen {
            continue;
        }
        let Ok(br) = (unsafe { el.CurrentBoundingRectangle() }) else {
            continue;
        };
        let rect = [br.left, br.top, br.right, br.bottom];
        if (rect[2] - rect[0]) < 2 || (rect[3] - rect[1]) < 2 {
            continue;
        }
        if !intersects(rect, bounds) {
            continue;
        }

        let name = unsafe { el.CurrentName() }
            .map(|b| b.to_string().trim().to_string())
            .unwrap_or_default();

        // Read existing input value for Edit / ComboBox / Slider so Phantom sees e.g. val="1080"
        // BEFORE clicking or overwriting!
        let value = if matches!(kind, "Edit" | "ComboBox" | "Slider") {
            unsafe { el.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }
                .ok()
                .map(|v| {
                    let clean = v.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
                    if clean.chars().count() > 48 {
                        let s: String = clean.chars().take(46).collect();
                        format!("{s}…")
                    } else {
                        clean
                    }
                })
                .unwrap_or_default()
        } else {
            String::new()
        };

        let key = (kind.to_string(), name.clone(), rect);
        if seen.insert(key) {
            out.push((kind.to_string(), name, value, rect, source.to_string()));
        }
    }
}

/// Detect if the Windows cursor is currently a wait/loading spinner (IDC_WAIT or IDC_APPSTARTING).
pub fn is_cursor_busy() -> bool {
    unsafe {
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if GetCursorInfo(&mut ci).is_err() || (ci.flags.0 & CURSOR_SHOWING.0) == 0 {
            return false;
        }
        let wait_cur = LoadCursorW(None, IDC_WAIT).ok();
        let app_cur = LoadCursorW(None, IDC_APPSTARTING).ok();
        Some(ci.hCursor) == wait_cur || Some(ci.hCursor) == app_cur
    }
}

/// Fast check if the active window looks like it is still loading (browser "Stop" button or busy cursor).
pub fn is_window_loading_now() -> bool {
    if is_cursor_busy() {
        return true;
    }
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let title = get_window_title(hwnd).to_ascii_lowercase();
    let is_browser = title.contains("chrome")
        || title.contains("edge")
        || title.contains("firefox")
        || title.contains("brave")
        || title.contains("opera");
    if !is_browser {
        return false;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(uia) = (unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }) else {
        return false;
    };
    let Ok(root) = (unsafe { uia.ElementFromHandle(hwnd) }) else {
        return false;
    };
    let Ok(cond) = (unsafe { uia.CreateTrueCondition() }) else {
        return false;
    };
    let Ok(arr) = (unsafe { root.FindAll(TreeScope_Descendants, &cond) }) else {
        return false;
    };
    let Ok(len) = (unsafe { arr.Length() }) else {
        return false;
    };

    // Only inspect the first ~80 elements (browser toolbar is always near the top of the UIA tree).
    for i in 0..len.min(80) {
        let Ok(el) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        if let Ok(ct) = unsafe { el.CurrentControlType() } {
            if ct != UIA_ButtonControlTypeId {
                continue;
            }
        }
        if let Ok(name) = unsafe { el.CurrentName() } {
            let n = name.to_string().trim().to_ascii_lowercase();
            if n == "stop" || n == "stop loading this page" || n == "stop loading" {
                let offscreen = unsafe { el.CurrentIsOffscreen() }
                    .map(|b| b.as_bool())
                    .unwrap_or(true);
                if !offscreen {
                    return true;
                }
            }
        }
    }
    false
}

fn detect_loading_from_elements(items: &[RawUiItem], win_rect: [i32; 4]) -> bool {
    if is_cursor_busy() {
        return true;
    }
    let top_band = win_rect[1] + 180;
    items.iter().any(|(kind, name, _, rect, source)| {
        source == "window"
            && kind == "Button"
            && rect[1] <= top_band
            && matches!(
                name.trim().to_ascii_lowercase().as_str(),
                "stop" | "stop loading this page" | "stop loading"
            )
    })
}

fn should_run_vision(
    win_items: &[RawUiItem],
    win_rect: [i32; 4],
    needs_elevation: bool,
    detect_mode: &str,
) -> Option<[i32; 4]> {
    let win_w = (win_rect[2] - win_rect[0]).max(1);
    let win_h = (win_rect[3] - win_rect[1]).max(1);

    match detect_mode.trim().to_ascii_lowercase().as_str() {
        "off" | "uia" | "none" => return None,
        "always" | "hybrid" | "on" => return Some(win_rect),
        _ => {}
    }

    if needs_elevation || win_items.len() < 10 {
        return Some(win_rect);
    }

    let win_area = (win_w as f64) * (win_h as f64);
    let small_area: f64 = win_items
        .iter()
        .filter(|(k, _, _, r, _)| {
            k != "Document"
                && ((r[2] - r[0]).max(0) as f64 * (r[3] - r[1]).max(0) as f64) < win_area * 0.4
        })
        .map(|(_, _, _, r, _)| (r[2] - r[0]).max(0) as f64 * (r[3] - r[1]).max(0) as f64)
        .sum();
    if (small_area / win_area) < 0.04 {
        return Some(win_rect);
    }

    // Content-area check: in browsers/Electron apps, the top 160px toolbar can have 60+ UIA controls
    // while the main content viewport below has almost none (e.g., canvas, JS modal, countdown, custom app).
    if win_h >= 400 {
        let content_top = win_rect[1] + 165;
        let content_rect = [win_rect[0], content_top, win_rect[2], win_rect[3]];
        let content_controls = win_items
            .iter()
            .filter(|(k, _, _, r, _)| {
                k != "Document"
                    && r[1] >= content_top
                    && ((r[2] - r[0]).max(0) as f64 * (r[3] - r[1]).max(0) as f64) < win_area * 0.35
            })
            .count();
        if content_controls < 5 {
            return Some(content_rect);
        }
    }

    None
}

/// Extract readable text from the active window's content area via native Win32 UIA
/// (lets Phantom read full articles/webpages cleanly without touching the clipboard).
pub fn extract_active_page_text(max_chars: usize) -> String {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return String::new();
    }
    let win_rect = get_window_rect(hwnd);
    let content_top = win_rect[1] + 145;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(uia) = (unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }) else {
        return String::new();
    };
    let Ok(root) = (unsafe { uia.ElementFromHandle(hwnd) }) else {
        return String::new();
    };
    let Ok(cond) = (unsafe { uia.CreateTrueCondition() }) else {
        return String::new();
    };
    let Ok(arr) = (unsafe { root.FindAll(TreeScope_Descendants, &cond) }) else {
        return String::new();
    };
    let Ok(len) = (unsafe { arr.Length() }) else {
        return String::new();
    };

    let mut out = String::new();
    let mut seen: HashSet<String> = HashSet::new();

    for i in 0..len.min(1800) {
        let Ok(el) = (unsafe { arr.GetElement(i) }) else { continue };
        let Ok(ct) = (unsafe { el.CurrentControlType() }) else { continue };
        let is_readable = ct == UIA_TextControlTypeId
            || ct == UIA_HyperlinkControlTypeId
            || ct == UIA_ListItemControlTypeId
            || ct == UIA_DataItemControlTypeId;
        if !is_readable {
            continue;
        }
        let offscreen = unsafe { el.CurrentIsOffscreen() }
            .map(|b| b.as_bool())
            .unwrap_or(true);
        if offscreen {
            continue;
        }
        if let Ok(br) = unsafe { el.CurrentBoundingRectangle() } {
            if br.bottom < content_top {
                continue;
            }
        }
        let Ok(name_bstr) = (unsafe { el.CurrentName() }) else { continue };
        let text = name_bstr
            .to_string()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.chars().count() < 2 || !seen.insert(text.clone()) {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&text);
        if out.len() >= max_chars {
            break;
        }
    }

    if out.len() > max_chars {
        let truncated: String = out.chars().take(max_chars).collect();
        format!("{truncated}…")
    } else {
        out
    }
}

pub fn observe(detect_mode: &str, include_taskbar: bool) -> Result<Observation, String> {
    crate::hands::enable_dpi_awareness();
    let t0 = Instant::now();

    let hwnd = unsafe { GetForegroundWindow() };
    let window_title = get_window_title(hwnd);
    let window_rect = get_window_rect(hwnd);
    let is_elevated = is_window_elevated(hwnd);
    let needs_elevation = is_elevated && !is_current_process_admin();

    let monitor = capture::select_monitor_for_rect(window_rect);
    let mon_bounds = monitor.rect();
    let screenshot = capture::capture_monitor(&monitor)?;
    let raw_thumb = compute_grayscale_thumb(&screenshot);

    let mut raw_items: Vec<RawUiItem> = Vec::new();
    let mut seen: HashSet<(String, String, [i32; 4])> = HashSet::new();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let taskbar_hwnds = if include_taskbar {
        get_taskbar_hwnds()
    } else {
        Vec::new()
    };

    if let Ok(uia) = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
        let active_is_tb = taskbar_hwnds.iter().any(|h| h.0 == hwnd.0);
        if !hwnd.0.is_null() {
            collect_uia_controls(
                &uia,
                hwnd,
                if active_is_tb { "taskbar" } else { "window" },
                mon_bounds,
                &mut seen,
                &mut raw_items,
            );
        }
        for tb in &taskbar_hwnds {
            if tb.0 == hwnd.0 {
                continue;
            }
            collect_uia_controls(&uia, *tb, "taskbar", mon_bounds, &mut seen, &mut raw_items);
        }
    }

    let win_only: Vec<_> = raw_items
        .iter()
        .filter(|x| x.4 == "window")
        .cloned()
        .collect();

    let is_loading = detect_loading_from_elements(&raw_items, window_rect);

    let mut used_vision = false;
    if let Some(vision_region) = should_run_vision(&win_only, window_rect, needs_elevation, detect_mode) {
        let img_w = screenshot.width() as i32;
        let img_h = screenshot.height() as i32;
        let crop_rect = [
            (vision_region[0] - monitor.left).clamp(0, img_w),
            (vision_region[1] - monitor.top).clamp(0, img_h),
            (vision_region[2] - monitor.left).clamp(0, img_w),
            (vision_region[3] - monitor.top).clamp(0, img_h),
        ];

        let visual_boxes =
            vision::detect_visual_elements(&screenshot, crop_rect, monitor.left, monitor.top);

        if !visual_boxes.is_empty() {
            let non_container_uia: Vec<[i32; 4]> = raw_items
                .iter()
                .filter(|(k, _, _, r, _)| {
                    k != "Document" && ((r[2] - r[0]) as i64 * (r[3] - r[1]) as i64) < 400_000
                })
                .map(|(_, _, _, r, _)| *r)
                .collect();

            for vb in visual_boxes {
                let vcx = (vb.rect[0] + vb.rect[2]) as f32 * 0.5;
                let vcy = (vb.rect[1] + vb.rect[3]) as f32 * 0.5;
                let dup = non_container_uia.iter().any(|ur| {
                    vision::box_iou(vb.rect, *ur) >= 0.35
                        || (vcx >= ur[0] as f32
                            && vcx <= ur[2] as f32
                            && vcy >= ur[1] as f32
                            && vcy <= ur[3] as f32)
                });
                if !dup {
                    raw_items.push((vb.kind, vb.name, String::new(), vb.rect, vb.source));
                }
            }
            used_vision = true;
        }
    }

    // Visual reading order: top-to-bottom bands, left-to-right
    raw_items.sort_by_key(|item| (item.3[1] / 12, item.3[0]));

    let elements: Vec<UIElement> = raw_items
        .into_iter()
        .enumerate()
        .map(|(idx, (kind, name, value, rect, source))| UIElement {
            id: idx + 1,
            kind,
            name,
            value,
            rect,
            source,
        })
        .collect();

    let text_list = elements
        .iter()
        .map(UIElement::format_line)
        .collect::<Vec<_>>()
        .join("\n");

    let out_path: PathBuf = crate::project_root().join("debug").join("annotated.png");
    let (annotated_image, saved_path) =
        capture::annotate_image(&screenshot, &elements, &monitor, &out_path)?;
    let preview_data_url = capture::encode_jpeg_data_url(&annotated_image, 1280, 78)?;

    Ok(Observation {
        summary: ObservationSummary {
            window_title,
            window_rect,
            monitor,
            elements,
            text_list,
            image_path: saved_path.to_string_lossy().to_string(),
            preview_data_url,
            is_elevated,
            needs_elevation,
            used_vision,
            is_loading,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        },
        annotated_image,
        raw_thumb,
    })
}
