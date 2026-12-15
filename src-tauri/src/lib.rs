//! Phantom - Native Rust + Tauri 2 Windows 11 GUI automation agent.

pub mod brain;
pub mod capture;
pub mod device;
pub mod eyes;
pub mod hands;
pub mod memory;
pub mod playbook;
pub mod tools;
pub mod vision;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use crate::brain::{HudState, LlmClient, ModelInfo, PhantomConfig, StepEvent};
use crate::eyes::ObservationSummary;

static RUNNING: AtomicBool = AtomicBool::new(false);

fn is_cargo_target_dir(dir: &std::path::Path) -> bool {
    // True whenever `dir` sits inside `<crate>/target/...` (verified by sibling `Cargo.toml`),
    // covering `target/debug`, `target/release`, `target/<triple>/release`, `deps`, and `build/.../out`.
    dir.ancestors().take(8).any(|a| {
        a.file_name().and_then(|s| s.to_str()) == Some("target")
            && a.parent().is_some_and(|p| p.join("Cargo.toml").is_file())
    })
}

fn has_project_marker(dir: &std::path::Path) -> bool {
    dir.join(".env").is_file()
        || dir.join(".env.example").is_file()
        || dir.join("rules.md").is_file()
        || dir.join("models").is_dir()
        || dir.join("src-tauri").is_dir()
}

pub fn resolve_project_root_from(
    exe_path: Option<&std::path::Path>,
    cwd: Option<&std::path::Path>,
) -> PathBuf {
    // 1. Portable mode: when `phantom.exe` lives outside a Cargo `target/` directory,
    //    always keep `.env`, `device.json`, `rules.md`, `playbook.md`, `logs/`, `memory/`,
    //    and `models/` right next to the executable (even if launched from a shortcut).
    if let Some(exe_dir) = exe_path.and_then(|p| p.parent()) {
        if !is_cargo_target_dir(exe_dir) {
            return exe_dir.to_path_buf();
        }
        // Running from `src-tauri/target/[triple/]release` inside the repo: walk up to repo root.
        for ancestor in exe_dir.ancestors().skip(1) {
            if has_project_marker(ancestor) {
                return ancestor.to_path_buf();
            }
        }
    }
    // 2. Dev mode (`cargo tauri dev` / `cargo test` from `src-tauri/`).
    if let Some(dir) = cwd {
        if has_project_marker(dir) {
            return dir.to_path_buf();
        }
        if let Some(parent) = dir.parent() {
            if has_project_marker(parent) {
                return parent.to_path_buf();
            }
        }
    }
    // 3. Fallback to executable directory first, then cwd.
    exe_path
        .and_then(|p| p.parent())
        .map(std::path::Path::to_path_buf)
        .or_else(|| cwd.map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolve project root (supports standalone portable zip, `cargo tauri dev`, and `target/release`).
pub fn project_root() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    resolve_project_root_from(exe.as_deref(), cwd.as_deref())
}

// ---------------------------------------------------------------------------
// Click-through, Non-Focus-Stealing, Capture-Excluded HUD Overlay Helpers
// ---------------------------------------------------------------------------
fn configure_hud_win32(hud: &WebviewWindow) {
    // Critical for Tauri 2 + WebView2: propagate click-through to WebView2 child HWNDs too!
    let _ = hud.set_ignore_cursor_events(true);
    let Ok(raw_hwnd) = hud.hwnd() else { return };
    let hwnd = HWND(raw_hwnd.0);
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let new_style = style
            | WS_EX_LAYERED.0
            | WS_EX_TRANSPARENT.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOPMOST.0;
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_style as i32);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    }
}

#[derive(Debug, Clone, Serialize)]
struct CursorPayload {
    x: i32,
    y: i32,
    screen_w: i32,
    screen_h: i32,
}

fn show_hud(app: &AppHandle, state: &HudState) {
    if let Some(hud) = app.get_webview_window("hud") {
        let (screen_w, screen_h) = hands::screen_size();
        let _ = hud.set_position(PhysicalPosition::new(0, 0));
        let _ = hud.set_size(PhysicalSize::new(screen_w.max(1) as u32, screen_h.max(1) as u32));
        configure_hud_win32(&hud);

        let (cx, cy) = hands::get_position();
        let _ = hud.emit(
            "phantom://cursor",
            CursorPayload {
                x: cx,
                y: cy,
                screen_w,
                screen_h,
            },
        );
        let _ = hud.emit("phantom://hud", state);
        if let Ok(raw_hwnd) = hud.hwnd() {
            let hwnd = HWND(raw_hwnd.0);
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

fn spawn_cursor_spotlight_tracker(app: AppHandle) {
    let hz = hands::display_refresh_hz().clamp(60, 240);
    let frame_ms = (1000 / hz).max(4) as u64;
    tauri::async_runtime::spawn(async move {
        let mut last = (-9999, -9999);
        let (sw, sh) = hands::screen_size();
        while RUNNING.load(Ordering::SeqCst) {
            let (cx, cy) = hands::get_position();
            if (cx, cy) != last {
                last = (cx, cy);
                if let Some(hud) = app.get_webview_window("hud") {
                    let _ = hud.emit(
                        "phantom://cursor",
                        CursorPayload {
                            x: cx,
                            y: cy,
                            screen_w: sw,
                            screen_h: sh,
                        },
                    );
                }
            }
            tokio::time::sleep(Duration::from_millis(frame_ms)).await;
        }
    });
}

fn hide_hud(app: &AppHandle) {
    if let Some(hud) = app.get_webview_window("hud") {
        if let Ok(raw_hwnd) = hud.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(raw_hwnd.0), SW_HIDE);
            }
        }
        // Shrink hidden WebView2 window to 1x1 so it releases the 2560x1440 GPU compositor buffer while idle.
        let _ = hud.set_size(PhysicalSize::new(1, 1));
    }
}

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStatus {
    pub screen_width: i32,
    pub screen_height: i32,
    pub refresh_hz: u32,
    pub cpu_cores: usize,
    pub device: device::DeviceProfile,
    pub is_admin: bool,
    pub has_omniparser: bool,
    pub is_running: bool,
    pub last_click_preview: Option<String>,
}

#[tauri::command]
fn get_system_status() -> SystemStatus {
    let dev = device::DeviceProfile::get();
    let last_click_path = project_root().join("debug").join("last_click.png");
    let last_click_preview = if last_click_path.is_file() {
        image::open(&last_click_path)
            .ok()
            .and_then(|img| capture::encode_jpeg_data_url(&img.to_rgb8(), 1280, 78).ok())
    } else {
        None
    };

    SystemStatus {
        screen_width: dev.primary_width,
        screen_height: dev.primary_height,
        refresh_hz: dev.primary_refresh_hz,
        cpu_cores: dev.cpu_threads,
        device: dev,
        is_admin: eyes::is_current_process_admin(),
        has_omniparser: vision::has_omniparser_model(),
        is_running: RUNNING.load(Ordering::SeqCst),
        last_click_preview,
    }
}

#[tauri::command]
fn rescan_device() -> device::DeviceProfile {
    device::DeviceProfile::rescan()
}

#[tauri::command]
fn get_config() -> PhantomConfig {
    PhantomConfig::load()
}

#[tauri::command]
fn save_config(config: PhantomConfig) -> Result<(), String> {
    config.save()
}

#[tauri::command]
fn get_rules() -> String {
    brain::load_user_rules()
}

fn shutdown_cleanly(app: &AppHandle) {
    hands::trigger_abort();
    RUNNING.store(false, Ordering::SeqCst);
    // Destroy every WebView2 window explicitly so their child msedgewebview2.exe processes exit immediately.
    for (_, win) in app.webview_windows() {
        let _ = win.destroy();
    }
    app.exit(0);
    // Failsafe watchdog: if ONNX Runtime / WebView2 COM teardown hangs >350ms, terminate process cleanly.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(350));
        std::process::exit(0);
    });
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    shutdown_cleanly(&app);
}

#[tauri::command]
fn restart_as_admin(app: AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed getting exe path: {e}"))?;
    let exe_w: Vec<u16> = exe
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let verb_w: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();
    let cwd_w: Vec<u16> = project_root()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(exe_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR(cwd_w.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err("UAC elevation was cancelled or failed.".into());
    }
    shutdown_cleanly(&app);
    Ok(())
}

#[tauri::command]
fn save_rules(content: String) -> Result<(), String> {
    brain::save_user_rules(&content)
}

#[tauri::command]
fn get_playbook() -> String {
    playbook::load_raw()
}

#[tauri::command]
fn save_playbook(content: String) -> Result<(), String> {
    playbook::save_raw(&content)
}

#[tauri::command]
async fn fetch_models(config: Option<PhantomConfig>) -> Result<Vec<ModelInfo>, String> {
    let cfg = config.unwrap_or_else(PhantomConfig::load);
    let client = LlmClient::new(cfg)?;
    client.list_models().await
}

#[tauri::command]
async fn observe_once(
    app: AppHandle,
    delay_ms: u64,
    detect_mode: String,
    hide_self: bool,
) -> Result<ObservationSummary, String> {
    let main_win = app.get_webview_window("main");
    if hide_self {
        if let Some(w) = &main_win {
            let _ = w.minimize();
        }
    }
    if delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }

    let obs = tokio::task::spawn_blocking(move || eyes::observe(&detect_mode, true))
        .await
        .map_err(|e| format!("Observe thread failed: {e}"))??;

    if hide_self {
        if let Some(w) = &main_win {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }

    Ok(obs.summary)
}

#[tauri::command]
async fn start_goal(
    app: AppHandle,
    goal: String,
    dry_run: bool,
    config: PhantomConfig,
) -> Result<(), String> {
    let goal = goal.trim().to_string();
    if goal.is_empty() {
        return Err("Please enter a goal for Phantom.".into());
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("Phantom is already running a goal. Press Esc or Stop first.".into());
    }

    let _ = config.save();
    let app_clone = app.clone();
    let should_minimize = config.auto_minimize && !dry_run;
    let show_overlay = config.show_overlay;
    let ace_enabled = config.ace_learning && !dry_run;
    let ace_config = config.clone();
    let ace_goal = goal.clone();

    if should_minimize {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.minimize();
        }
    }

    if show_overlay && !dry_run {
        spawn_cursor_spotlight_tracker(app.clone());
    }

    tauri::async_runtime::spawn(async move {
        struct RunningGuard;
        impl Drop for RunningGuard {
            fn drop(&mut self) {
                RUNNING.store(false, Ordering::SeqCst);
            }
        }
        let guard = RunningGuard;

        let app_ev = app_clone.clone();
        let app_hud = app_clone.clone();

        let res = brain::run_agent_loop(
            goal.clone(),
            config,
            dry_run,
            move |ev: StepEvent| {
                // Mark not-running BEFORE emitting terminal events so UI status refresh never races.
                if matches!(ev.kind.as_str(), "finished" | "aborted") {
                    RUNNING.store(false, Ordering::SeqCst);
                }
                let _ = app_ev.emit("phantom://event", &ev);
            },
            move |hud_state: HudState| {
                if show_overlay {
                    show_hud(&app_hud, &hud_state);
                }
            },
        )
        .await;

        // Release running state immediately before HUD linger delay.
        drop(guard);

        if let Err(err_msg) = res {
            if show_overlay {
                show_hud(
                    &app_clone,
                    &HudState {
                        visible: true,
                        goal,
                        step: 0,
                        max_steps: 1,
                        status: format!("Error: {err_msg}"),
                        state: "failed".into(),
                    },
                );
            }
            let _ = app_clone.emit(
                "phantom://event",
                &StepEvent {
                    kind: "error".into(),
                    max_steps: 1,
                    message: err_msg,
                    success: Some(false),
                    ..Default::default()
                },
            );
        }

        if should_minimize {
            if let Some(w) = app_clone.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }

        if show_overlay {
            tokio::time::sleep(Duration::from_millis(1050)).await;
            if !RUNNING.load(Ordering::SeqCst) {
                hide_hud(&app_clone);
            }
        }

        // Non-blocking post-run ACE Reflector+Curator pass (1 fast text-only call, 0% CPU impact).
        if ace_enabled {
            let app_ace = app_clone.clone();
            tauri::async_runtime::spawn(async move {
                let log_path = project_root().join("logs").join("latest.log");
                let Ok(log_txt) = std::fs::read_to_string(&log_path) else {
                    return;
                };
                // Only reflect on runs with >= 2 steps.
                if log_txt.matches("[Step ").count() < 2 {
                    return;
                }
                let trace: String = log_txt.chars().take(6000).collect();
                let status_line = log_txt
                    .lines()
                    .find(|l| l.starts_with("Status :"))
                    .unwrap_or("finished");
                if let Ok(summary) =
                    playbook::evolve_from_trace(&ace_config, &ace_goal, status_line, &trace).await
                {
                    if summary.added > 0
                        || summary.updated > 0
                        || summary.deleted > 0
                        || summary.tagged > 0
                    {
                        let _ = app_ace.emit("phantom://ace", &summary);
                    }
                }
            });
        }
    });

    Ok(())
}

#[tauri::command]
fn stop_goal(app: AppHandle) {
    hands::trigger_abort();
    if !RUNNING.load(Ordering::SeqCst) {
        hide_hud(&app);
        let _ = app.emit(
            "phantom://event",
            &StepEvent {
                kind: "aborted".into(),
                message: "Stopped.".into(),
                success: Some(false),
                ..Default::default()
            },
        );
    }
}

#[tauri::command]
async fn test_hands_notepad(app: AppHandle, debug_clicks: bool) -> Result<String, String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("Phantom is already busy.".into());
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.minimize();
    }

    let app_clone = app.clone();
    let result = tokio::task::spawn_blocking(move || {
        hands::reset_abort();
        hands::set_debug_mode(debug_clicks);
        hands::sleep_abortable(Duration::from_millis(700))?;
        hands::press_key("win+r")?;
        hands::sleep_abortable(Duration::from_millis(650))?;
        hands::type_text("notepad", 30)?;
        hands::press_key("enter")?;
        hands::sleep_abortable(Duration::from_millis(1200))?;
        let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let r = eyes::get_window_rect(hwnd);
        if r[2] > r[0] && r[3] > r[1] {
            hands::click(Some((r[0] + r[2]) / 2), Some((r[1] + r[3]) / 2), None)?;
            hands::sleep_abortable(Duration::from_millis(150))?;
        }
        hands::type_text("hello from Rust Phantom!", 35)?;
        Ok::<String, hands::HandsError>("Opened Notepad and typed 'hello from Rust Phantom!'".into())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?;

    RUNNING.store(false, Ordering::SeqCst);
    if let Some(w) = app_clone.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }

    result.map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    hands::enable_dpi_awareness();
    hands::start_kill_switch();
    // Gather & cache device specs once on startup (`device.json`).
    let _ = device::DeviceProfile::get();

    tauri::Builder::default()
        .setup(|app| {
            if let Some(hud) = app.get_webview_window("hud") {
                configure_hud_win32(&hud);
                let _ = hud.set_size(PhysicalSize::new(1, 1));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Exit the entire process cleanly when the main window closes so neither the hidden HUD
            // window nor WebView2/ONNX teardown can ever leave a ghost phantom.exe in Task Manager.
            if window.label() == "main" {
                if matches!(
                    event,
                    tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
                ) {
                    shutdown_cleanly(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_system_status,
            rescan_device,
            get_config,
            save_config,
            get_rules,
            save_rules,
            get_playbook,
            save_playbook,
            quit_app,
            restart_as_admin,
            fetch_models,
            observe_once,
            start_goal,
            stop_goal,
            test_hands_notepad,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Phantom");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_portable_and_dev_project_root() {
        // Portable folder launched from an unrelated working directory (e.g. Desktop shortcut)
        let portable_exe = PathBuf::from(r"D:\PortableApps\Phantom\phantom.exe");
        let sys_cwd = PathBuf::from(r"C:\Windows\System32");
        assert_eq!(
            resolve_project_root_from(Some(&portable_exe), Some(&sys_cwd)),
            PathBuf::from(r"D:\PortableApps\Phantom")
        );

        // Portable folder casually named `release` (no `target/` ancestor) still stays portable
        let named_release = PathBuf::from(r"C:\Users\Demo\Downloads\release\phantom.exe");
        assert_eq!(
            resolve_project_root_from(Some(&named_release), Some(&sys_cwd)),
            PathBuf::from(r"C:\Users\Demo\Downloads\release")
        );

        // Cargo build outputs inside this repo resolve to the repo root
        let repo_root = project_root();
        let target_x64 = repo_root
            .join("src-tauri")
            .join("target")
            .join("x86_64-pc-windows-msvc")
            .join("release")
            .join("phantom.exe");
        assert_eq!(
            resolve_project_root_from(Some(&target_x64), Some(&sys_cwd)),
            repo_root
        );
        let target_arm64 = repo_root
            .join("src-tauri")
            .join("target")
            .join("aarch64-pc-windows-msvc")
            .join("release")
            .join("phantom.exe");
        assert_eq!(
            resolve_project_root_from(Some(&target_arm64), Some(&sys_cwd)),
            repo_root
        );
        let cargo_nested_out = repo_root
            .join("src-tauri")
            .join("target")
            .join("aarch64-pc-windows-msvc")
            .join("debug")
            .join("build")
            .join("phantom")
            .join("hash123")
            .join("out")
            .join("phantom_lib.exe");
        assert_eq!(
            resolve_project_root_from(Some(&cargo_nested_out), Some(&sys_cwd)),
            repo_root
        );
    }

    #[test]
    fn verify_rust_phantom_core() {
        let is_ci = std::env::var("CI").is_ok();
        hands::enable_dpi_awareness();
        let (w, h) = hands::screen_size();
        println!("Rust DPI screen size: {w}x{h}");
        assert!(w >= 640 && h >= 480);

        // Device profile (OS, CPU, RAM, GPU, all displays + native Hz)
        let dev = device::DeviceProfile::rescan();
        println!("DeviceProfile: {}", dev.prompt_summary());
        assert!(dev.primary_width >= 640 && dev.primary_refresh_hz >= 30);
        assert_eq!(dev.arch, std::env::consts::ARCH);
        assert!(device::DeviceProfile::cache_path().is_file());

        // Adaptive glide speed bounds
        assert!((hands::adaptive_duration(0, 0, 100, 0) - 0.18).abs() < 1e-6);
        assert!((hands::adaptive_duration(0, 0, 2560, 1440) - 0.42).abs() < 1e-6);

        // Global kill switch
        hands::trigger_abort();
        assert!(hands::check_abort().is_err());
        hands::reset_abort();
        assert!(hands::check_abort().is_ok());

        // .env config
        let cfg = PhantomConfig::load();
        assert!(!cfg.api_base.is_empty());
        assert!(!cfg.model.is_empty());

        // Live 3-layer Rust observation (UIA + Taskbar + WinRT OCR + OmniParser v2 ONNX)
        match eyes::observe("always", true) {
            Ok(obs) => {
                println!(
                    "Rust 3-Layer Observe: window={:?} | elements={} | used_vision={} | elevated={} | {}ms",
                    obs.summary.window_title,
                    obs.summary.elements.len(),
                    obs.summary.used_vision,
                    obs.summary.is_elevated,
                    obs.summary.elapsed_ms
                );
                assert!(std::path::Path::new(&obs.summary.image_path).is_file());
                if !is_ci {
                    assert!(obs.summary.elements.len() > 0);
                }
            }
            Err(e) if is_ci => {
                println!("Skipping interactive desktop observe assertion on headless CI runner: {e}");
            }
            Err(e) => panic!("eyes::observe failed: {e}"),
        }
    }
}
