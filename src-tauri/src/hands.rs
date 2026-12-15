//! Native Win32 hands: DPI awareness, smooth ease-in-out cursor gliding, clicking,
//! Unicode typing, hotkeys, scrolling, FAILSAFE, and global Esc kill switch.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use windows::Win32::Foundation::{HANDLE, POINT};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwareness, PROCESS_PER_MONITOR_DPI_AWARE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12,
    VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SetProcessDPIAware, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::capture;

pub const MIN_MOVE_DURATION: f64 = 0.18;
pub const MAX_MOVE_DURATION: f64 = 0.42;

#[derive(Debug, Clone)]
pub enum HandsError {
    Aborted,
    FailSafe,
    BlockedByElevation,
    InvalidKey(String),
}

impl fmt::Display for HandsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HandsError::Aborted => write!(f, "Task aborted by global Esc kill switch."),
            HandsError::FailSafe => write!(f, "FAILSAFE triggered (cursor moved to top-left corner)."),
            HandsError::BlockedByElevation => write!(
                f,
                "Windows UIPI blocked mouse movement because an Administrator window is focused. Click 'Run as Admin' in Phantom's title bar (or switch away from the Admin window)."
            ),
            HandsError::InvalidKey(k) => write!(f, "Unknown key in combo: {k}"),
        }
    }
}

impl std::error::Error for HandsError {}

// ---------------------------------------------------------------------------
// Global state: DPI, Esc Kill Switch, Debug Click Dots
// ---------------------------------------------------------------------------
static DPI_ONCE: Once = Once::new();
static KILLSWITCH_ONCE: Once = Once::new();
static START_INSTANT: Lazy<Instant> = Lazy::new(Instant::now);

static ABORTED: AtomicBool = AtomicBool::new(false);
static SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static DEBUG_MODE: AtomicBool = AtomicBool::new(false);
static FAILSAFE_ENABLED: AtomicBool = AtomicBool::new(true);

/// Return the active display's native refresh rate from the cached DeviceProfile (any Hz: 60, 75, 120, 144, 165, 240...).
pub fn display_refresh_hz() -> u32 {
    crate::device::DeviceProfile::get()
        .primary_refresh_hz
        .clamp(30, 500)
}

struct HighResTimerGuard;
impl HighResTimerGuard {
    fn new() -> Self {
        unsafe {
            let _ = timeBeginPeriod(1);
        }
        Self
    }
}
impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = timeEndPeriod(1);
        }
    }
}

fn now_ms() -> u64 {
    START_INSTANT.elapsed().as_millis() as u64
}

pub fn enable_dpi_awareness() {
    DPI_ONCE.call_once(|| unsafe {
        if SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE).is_err() {
            let _ = SetProcessDPIAware();
        }
    });
}

pub fn screen_size() -> (i32, i32) {
    enable_dpi_awareness();
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

pub fn start_kill_switch() {
    KILLSWITCH_ONCE.call_once(|| {
        let _ = *START_INSTANT;
        unsafe {
            let _ = GetAsyncKeyState(VK_ESCAPE.0 as i32);
        }
        thread::Builder::new()
            .name("phantom-esc-killswitch".into())
            .spawn(|| loop {
                let state = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } as u16;
                if (state & 0x8001) != 0 && now_ms() >= SUPPRESS_UNTIL_MS.load(Ordering::Relaxed) {
                    ABORTED.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(15));
            })
            .ok();
    });
}

pub fn reset_abort() {
    start_kill_switch();
    unsafe {
        let _ = GetAsyncKeyState(VK_ESCAPE.0 as i32);
    }
    ABORTED.store(false, Ordering::SeqCst);
}

pub fn trigger_abort() {
    ABORTED.store(true, Ordering::SeqCst);
}

pub fn is_aborted() -> bool {
    ABORTED.load(Ordering::SeqCst)
}

pub fn set_debug_mode(enabled: bool) {
    DEBUG_MODE.store(enabled, Ordering::SeqCst);
}

pub fn is_debug_mode() -> bool {
    DEBUG_MODE.load(Ordering::SeqCst)
}

fn suppress_esc(ms: u64) {
    let target = now_ms().saturating_add(ms);
    SUPPRESS_UNTIL_MS.fetch_max(target, Ordering::SeqCst);
    unsafe {
        let _ = GetAsyncKeyState(VK_ESCAPE.0 as i32);
    }
}

pub fn get_position() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

pub fn check_abort() -> Result<(), HandsError> {
    if now_ms() >= SUPPRESS_UNTIL_MS.load(Ordering::Relaxed) {
        let state = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } as u16;
        if (state & 0x8000) != 0 {
            ABORTED.store(true, Ordering::SeqCst);
        }
    }
    if ABORTED.load(Ordering::SeqCst) {
        return Err(HandsError::Aborted);
    }
    Ok(())
}

pub fn check_failsafe() -> Result<(), HandsError> {
    if FAILSAFE_ENABLED.load(Ordering::Relaxed) {
        let (x, y) = get_position();
        if x <= 1 && y <= 1 {
            return Err(HandsError::FailSafe);
        }
    }
    Ok(())
}

pub fn sleep_abortable(duration: Duration) -> Result<(), HandsError> {
    let end = Instant::now() + duration;
    loop {
        check_abort()?;
        let now = Instant::now();
        if now >= end {
            return Ok(());
        }
        let rem = end.saturating_duration_since(now);
        thread::sleep(rem.min(Duration::from_millis(20)));
    }
}

// ---------------------------------------------------------------------------
// Mouse Actions (Native Display-Hz Cubic Bézier Path + C² Smootherstep Easing)
// ---------------------------------------------------------------------------
/// C²-continuous quintic ease-in-out (zero velocity & zero acceleration at endpoints).
#[inline]
fn bezier_ease_in_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn cubic_bezier_1d(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let u = 1.0 - t;
    u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
}

pub fn adaptive_duration(sx: i32, sy: i32, tx: i32, ty: i32) -> f64 {
    let dx = (tx - sx) as f64;
    let dy = (ty - sy) as f64;
    let dist = (dx * dx + dy * dy).sqrt();
    (dist / 3000.0).clamp(MIN_MOVE_DURATION, MAX_MOVE_DURATION)
}

pub fn move_to(x: i32, y: i32, duration_secs: Option<f64>) -> Result<(), HandsError> {
    enable_dpi_awareness();
    check_abort()?;
    check_failsafe()?;

    let (sx, sy) = get_position();
    let dur = duration_secs.unwrap_or_else(|| adaptive_duration(sx, sy, x, y));

    if dur <= 0.0 || (sx == x && sy == y) {
        unsafe {
            let _ = SetCursorPos(x, y);
        }
        check_abort()?;
        return Ok(());
    }

    // Lock 1ms Windows multimedia timer so 165Hz / 240Hz pacing is silky smooth with zero jitter.
    let _timer_guard = HighResTimerGuard::new();

    let hz = display_refresh_hz().clamp(60, 360) as f64;
    let steps = ((dur * hz).round() as usize).max(8);
    let step_secs = dur / steps as f64;

    // Gentle organic cubic Bézier control points (subtle arc scaled by travel distance).
    let dx = (x - sx) as f64;
    let dy = (y - sy) as f64;
    let dist = (dx * dx + dy * dy).sqrt().max(1.0);
    let perp_x = -dy / dist;
    let perp_y = dx / dist;
    // Slight deterministic arc (never wild, scales 0..22px for long cross-screen moves).
    let sign = if ((sx + sy + x) & 1) == 0 { 1.0 } else { -1.0 };
    let arc = (dist * 0.035).min(22.0) * sign;

    let p0x = sx as f64;
    let p0y = sy as f64;
    let p1x = p0x + dx * 0.28 + perp_x * arc;
    let p1y = p0y + dy * 0.28 + perp_y * arc;
    let p2x = p0x + dx * 0.72 + perp_x * (arc * 0.65);
    let p2y = p0y + dy * 0.72 + perp_y * (arc * 0.65);
    let p3x = x as f64;
    let p3y = y as f64;

    let t0 = Instant::now();
    let mut last_px = (sx, sy);

    for i in 1..=steps {
        check_abort()?;
        check_failsafe()?;

        let linear_t = i as f64 / steps as f64;
        let eased = bezier_ease_in_out(linear_t);
        let nx = cubic_bezier_1d(p0x, p1x, p2x, p3x, eased).round() as i32;
        let ny = cubic_bezier_1d(p0y, p1y, p2y, p3y, eased).round() as i32;

        if (nx, ny) != last_px || i == steps {
            unsafe {
                let _ = SetCursorPos(nx, ny);
            }
            last_px = (nx, ny);
        }

        // Hybrid high-precision frame pacing for 120Hz/165Hz/240Hz monitors.
        let target_elapsed = Duration::from_secs_f64(i as f64 * step_secs);
        loop {
            let elapsed = t0.elapsed();
            if elapsed >= target_elapsed {
                break;
            }
            let rem = target_elapsed - elapsed;
            if rem > Duration::from_millis(2) {
                thread::sleep(rem - Duration::from_millis(1));
            } else {
                std::hint::spin_loop();
            }
        }
    }

    // Detect Windows UIPI silently blocking SetCursorPos when an elevated Admin window is focused.
    let intended_dist = (((x - sx) as f64).powi(2) + ((y - sy) as f64).powi(2)).sqrt();
    if intended_dist > 45.0 {
        let (ex, ey) = get_position();
        let actual_dist = (((ex - sx) as f64).powi(2) + ((ey - sy) as f64).powi(2)).sqrt();
        if actual_dist < 4.0 {
            return Err(HandsError::BlockedByElevation);
        }
    }

    check_abort()?;
    Ok(())
}

fn send_mouse(flags: u32, mouse_data: u32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: mouse_data,
                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn record_debug_click(action: &str) {
    if is_debug_mode() {
        let (tx, ty) = get_position();
        let _ = capture::save_click_debug(tx, ty, action);
    }
}

pub fn click(x: Option<i32>, y: Option<i32>, duration_secs: Option<f64>) -> Result<(), HandsError> {
    click_with_modifiers(x, y, "left", 1, &[], duration_secs)
}

pub fn double_click(
    x: Option<i32>,
    y: Option<i32>,
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    click_with_modifiers(x, y, "left", 2, &[], duration_secs)
}

pub fn triple_click(
    x: Option<i32>,
    y: Option<i32>,
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    click_with_modifiers(x, y, "left", 3, &[], duration_secs)
}

pub fn right_click(
    x: Option<i32>,
    y: Option<i32>,
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    click_with_modifiers(x, y, "right", 1, &[], duration_secs)
}

pub fn middle_click(
    x: Option<i32>,
    y: Option<i32>,
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    click_with_modifiers(x, y, "middle", 1, &[], duration_secs)
}

pub fn hover(x: i32, y: i32, duration_secs: Option<f64>) -> Result<(), HandsError> {
    move_to(x, y, duration_secs)
}

/// Click (1x/2x/3x, left/right/middle) with optional held modifiers (e.g. ["ctrl"], ["shift"], ["alt"]).
pub fn click_with_modifiers(
    x: Option<i32>,
    y: Option<i32>,
    button: &str,
    count: u8,
    modifiers: &[String],
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    check_abort()?;
    if let (Some(tx), Some(ty)) = (x, y) {
        move_to(tx, ty, duration_secs)?;
    }
    check_abort()?;
    check_failsafe()?;

    let (down_flag, up_flag, label) = match button.to_ascii_lowercase().as_str() {
        "right" => (MOUSEEVENTF_RIGHTDOWN.0, MOUSEEVENTF_RIGHTUP.0, "right_click"),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN.0, MOUSEEVENTF_MIDDLEUP.0, "middle_click"),
        _ => (
            MOUSEEVENTF_LEFTDOWN.0,
            MOUSEEVENTF_LEFTUP.0,
            match count {
                2 => "double_click",
                3 => "triple_click",
                _ => "click",
            },
        ),
    };

    let mut mod_vks = Vec::with_capacity(modifiers.len());
    for m in modifiers {
        mod_vks.push(parse_vk(m)?);
    }

    record_debug_click(label);

    for &vk in &mod_vks {
        send_vk(vk, false);
        thread::sleep(Duration::from_millis(18));
    }

    for i in 0..count.max(1) {
        send_mouse(down_flag, 0);
        // 55ms hold ensures Chromium/React/Electron registers every synthetic click reliably.
        thread::sleep(Duration::from_millis(55));
        send_mouse(up_flag, 0);
        if i + 1 < count {
            thread::sleep(Duration::from_millis(60));
        }
    }

    for &vk in mod_vks.iter().rev() {
        thread::sleep(Duration::from_millis(15));
        send_vk(vk, true);
    }
    thread::sleep(Duration::from_millis(35));
    check_abort()
}

/// Move mouse via hardware-level SendInput (`MOUSEEVENTF_MOVE | ABSOLUTE | VIRTUALDESK`)
/// so Windows 11 UWP/XAML overlays (like Snipping Tool Overlay) and DAWs receive authentic drag deltas
/// across any resolution and multi-monitor virtual desktop layout.
fn send_mouse_move_abs(x: i32, y: i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let norm_x = (((x - vx) as f64 * 65535.0) / (vw - 1).max(1) as f64)
            .round()
            .clamp(0.0, 65535.0) as i32;
        let norm_y = (((y - vy) as f64 * 65535.0) / (vh - 1).max(1) as f64)
            .round()
            .clamp(0.0, 65535.0) as i32;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: norm_x,
                    dy: norm_y,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Smooth human drag-and-drop: glide to start -> press button -> hardware SendInput glide -> release.
pub fn drag(
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
    button: &str,
    modifiers: &[String],
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    check_abort()?;
    move_to(from_x, from_y, None)?;
    check_abort()?;
    check_failsafe()?;

    let (down_flag, up_flag) = match button.to_ascii_lowercase().as_str() {
        "right" => (MOUSEEVENTF_RIGHTDOWN.0, MOUSEEVENTF_RIGHTUP.0),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN.0, MOUSEEVENTF_MIDDLEUP.0),
        _ => (MOUSEEVENTF_LEFTDOWN.0, MOUSEEVENTF_LEFTUP.0),
    };

    let mut mod_vks = Vec::with_capacity(modifiers.len());
    for m in modifiers {
        mod_vks.push(parse_vk(m)?);
    }

    record_debug_click("drag_start");

    for &vk in &mod_vks {
        send_vk(vk, false);
        thread::sleep(Duration::from_millis(18));
    }
    send_mouse(down_flag, 0);
    thread::sleep(Duration::from_millis(75));

    // Hardware-level SendInput glide while button is held so Windows 11 Snipping Tool Overlay,
    // Photoshop canvases, and DAW sliders reliably register drag pointer deltas on any display.
    let drag_dur = duration_secs.unwrap_or_else(|| {
        (adaptive_duration(from_x, from_y, to_x, to_y) * 1.25).clamp(0.28, 0.70)
    });
    let move_res = (|| -> Result<(), HandsError> {
        let _timer = HighResTimerGuard::new();
        let refresh_hz = display_refresh_hz() as f64;
        let steps = ((drag_dur * refresh_hz).round() as usize).clamp(24, 240);
        let step_dur = Duration::from_secs_f64(drag_dur / steps as f64);
        let start_time = Instant::now();
        for i in 1..=steps {
            check_abort()?;
            check_failsafe()?;
            let t = i as f64 / steps as f64;
            let eased = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
            let cx = (from_x as f64 + (to_x - from_x) as f64 * eased).round() as i32;
            let cy = (from_y as f64 + (to_y - from_y) as f64 * eased).round() as i32;
            send_mouse_move_abs(cx, cy);
            let target = start_time + step_dur.mul_f64(i as f64);
            while let Some(rem) = target.checked_duration_since(Instant::now()) {
                check_abort()?;
                if rem > Duration::from_millis(2) {
                    thread::sleep(rem - Duration::from_millis(1));
                } else {
                    std::hint::spin_loop();
                }
            }
        }
        send_mouse_move_abs(to_x, to_y);
        Ok(())
    })();

    // ALWAYS release mouse & modifiers even if Esc/FAILSAFE aborted mid-drag!
    thread::sleep(Duration::from_millis(75));
    send_mouse(up_flag, 0);
    for &vk in mod_vks.iter().rev() {
        thread::sleep(Duration::from_millis(15));
        send_vk(vk, true);
    }
    thread::sleep(Duration::from_millis(35));

    move_res?;
    check_abort()
}

pub fn scroll(
    clicks: i32,
    h_clicks: i32,
    x: Option<i32>,
    y: Option<i32>,
    duration_secs: Option<f64>,
) -> Result<(), HandsError> {
    check_abort()?;
    if let (Some(tx), Some(ty)) = (x, y) {
        move_to(tx, ty, duration_secs)?;
    }
    check_abort()?;
    check_failsafe()?;

    if clicks != 0 {
        let delta = if clicks.abs() <= 20 { clicks * 120 } else { clicks };
        send_mouse(MOUSEEVENTF_WHEEL.0, delta as u32);
    }
    if h_clicks != 0 {
        let h_delta = if h_clicks.abs() <= 20 { h_clicks * 120 } else { h_clicks };
        send_mouse(MOUSEEVENTF_HWHEEL.0, h_delta as u32);
    }
    thread::sleep(Duration::from_millis(45));
    check_abort()
}

/// Fast clipboard paste via Win32 CF_UNICODETEXT + Ctrl+V (great for long strings/URLs).
pub fn paste_text(text: &str) -> Result<(), HandsError> {
    check_abort()?;
    check_failsafe()?;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    let copied = unsafe {
        if OpenClipboard(None).is_err() {
            false
        } else {
            let _ = EmptyClipboard();
            let ok = if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
                let ptr = GlobalLock(hmem) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(hmem);
                    // CF_UNICODETEXT = 13
                    SetClipboardData(13, HANDLE(hmem.0)).is_ok()
                } else {
                    let _ = GlobalUnlock(hmem);
                    false
                }
            } else {
                false
            };
            let _ = CloseClipboard();
            ok
        }
    };

    if copied {
        press_key("ctrl+v")
    } else {
        type_text(text, 12)
    }
}

// ---------------------------------------------------------------------------
// Keyboard Actions (Unicode SendInput + Virtual Key Combos)
// ---------------------------------------------------------------------------
fn send_vk(vk: VIRTUAL_KEY, key_up: bool) {
    let flags = if key_up {
        KEYEVENTF_KEYUP
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn send_unicode_char(ch: char) {
    let mut buf = [0u16; 2];
    let encoded = ch.encode_utf16(&mut buf);
    let mut inputs = Vec::with_capacity(encoded.len() * 2);
    for &unit in encoded.iter() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn type_text(text: &str, interval_ms: u64) -> Result<(), HandsError> {
    check_abort()?;
    check_failsafe()?;
    for ch in text.chars() {
        check_abort()?;
        check_failsafe()?;
        match ch {
            '\n' => {
                send_vk(VK_RETURN, false);
                thread::sleep(Duration::from_millis(12));
                send_vk(VK_RETURN, true);
            }
            '\t' => {
                send_vk(VK_TAB, false);
                thread::sleep(Duration::from_millis(12));
                send_vk(VK_TAB, true);
            }
            '\r' => continue,
            other => send_unicode_char(other),
        }
        if interval_ms > 0 {
            sleep_abortable(Duration::from_millis(interval_ms))?;
        }
    }
    check_abort()
}

fn parse_vk(token: &str) -> Result<VIRTUAL_KEY, HandsError> {
    let k = token.trim().to_ascii_lowercase();
    let vk = match k.as_str() {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" | "menu" => VK_MENU,
        "win" | "windows" | "super" | "meta" | "cmd" => VK_LWIN,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "space" | " " => VK_SPACE,
        "esc" | "escape" => VK_ESCAPE,
        "backspace" | "bs" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" | "ins" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" => VK_PRIOR,
        "pagedown" | "pgdn" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "f1" => VK_F1,
        "f2" => VK_F2,
        "f3" => VK_F3,
        "f4" => VK_F4,
        "f5" => VK_F5,
        "f6" => VK_F6,
        "f7" => VK_F7,
        "f8" => VK_F8,
        "f9" => VK_F9,
        "f10" => VK_F10,
        "f11" => VK_F11,
        "f12" => VK_F12,
        "+" | "plus" => VIRTUAL_KEY(0xBB),
        "-" | "minus" => VIRTUAL_KEY(0xBD),
        "/" | "slash" => VIRTUAL_KEY(0xBF),
        "." | "period" => VIRTUAL_KEY(0xBE),
        "," | "comma" => VIRTUAL_KEY(0xBC),
        "`" | "grave" | "backtick" => VIRTUAL_KEY(0xC0),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0].to_ascii_uppercase();
            if b.is_ascii_alphanumeric() {
                VIRTUAL_KEY(b as u16)
            } else {
                return Err(HandsError::InvalidKey(token.to_string()));
            }
        }
        _ => return Err(HandsError::InvalidKey(token.to_string())),
    };
    Ok(vk)
}

pub fn press_key(combo: &str) -> Result<(), HandsError> {
    check_abort()?;
    check_failsafe()?;

    let raw = combo.trim();
    if raw.is_empty() {
        return Ok(());
    }

    let parts: Vec<&str> = if raw == "+" {
        vec!["+"]
    } else {
        raw.split('+').map(str::trim).filter(|s| !s.is_empty()).collect()
    };

    let mut vks = Vec::with_capacity(parts.len());
    let mut has_esc = false;
    for part in parts {
        let vk = parse_vk(part)?;
        if vk == VK_ESCAPE {
            has_esc = true;
        }
        vks.push(vk);
    }

    if has_esc {
        suppress_esc(450);
    }

    for &vk in &vks {
        send_vk(vk, false);
        thread::sleep(Duration::from_millis(28));
    }
    thread::sleep(Duration::from_millis(24));
    for &vk in vks.iter().rev() {
        send_vk(vk, true);
        thread::sleep(Duration::from_millis(20));
    }
    if has_esc {
        suppress_esc(250);
    }
    thread::sleep(Duration::from_millis(30));
    check_abort()
}
