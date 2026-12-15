# Phantom Architecture

Technical deep-dive into every module, Win32/WinRT/ONNX pipeline, Tauri IPC command, event stream, and memory management mechanism in Phantom.

---

## System Diagram

```text
┌─────────────────────────────────────────────────────────────────────────┐
│                          Tauri 2 Desktop App                            │
│  ┌──────────────────────────────┐   ┌────────────────────────────────┐  │
│  │  Main Control Center (React) │   │ Fullscreen Spotlight (Hud.tsx) │  │
│  │  - Mission Goal & Presets    │   │ - Full brightness (no dimming) │  │
│  │  - Live Feed & Token Counter │   │ - Bottom-right animated pill   │  │
│  │  - Vision/Controls/Mem/Click │   │ - set_ignore_cursor_events     │  │
│  │  - Settings (Rules/ACE/Dev)  │   │ - WS_EX_TRANSPARENT|NOACTIVATE │  │
│  │                              │   │ - WDA_EXCLUDEFROMCAPTURE       │  │
│  └──────────────┬───────────────┘   └───────────────▲────────────────┘  │
│                 │ Tauri invoke / events              │ Native-Hz IPC    │
│  ┌──────────────▼────────────────────────────────────┴───────────────┐  │
│  │                      Rust Core (src-tauri/src/)                   │  │
│  │                                                                   │  │
│  │  device.rs ──► Probes & caches OS/CPU/RAM/GPU/Displays once       │  │
│  │  brain.rs  ──► OpenAI-compat LLM (retries, backoff, Esc select!)  │  │
│  │     │          + rules.md + DownloadsTracker + RunLogger          │  │
│  │     ├──► playbook.rs (ACE: app-scoped tips + post-run Reflector)  │  │
│  │     ├──► memory.rs   (persistent TaskMemory: plan/notes/progress) │  │
│  │     ├──► tools.rs    (native write/read file, .docx, .pdf, open)  │  │
│  │     ├──► eyes.rs     (L1 UIA + Taskbar + Elev + Loading + Text)   │  │
│  │     │      ├──► capture.rs (Multi-mon GDI BitBlt + ab_glyph)      │  │
│  │     │      └──► vision.rs  (L2 WinRT OCR ∥ L3 OmniParser ONNX)    │  │
│  │     └──► hands.rs    (DPI=2, Native-Hz Bézier, SendInput, UIPI)   │  │
│  └───────────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────────┘
```

---

## Module Breakdown

### 1. `device.rs` - Cross-Platform-Ready Device Profiler
- **First-Run Probe & Cache**: `DeviceProfile::get()` checks in-memory cache → `device.json` (validating OS match & valid fields) → falls back to `DeviceProfile::rescan()`.
- **Windows Probes**:
  - OS & Build: Registry `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber` (≥22000 → Windows 11).
  - CPU: Registry `ProcessorNameString` + `std::thread::available_parallelism()`.
  - RAM: `GlobalMemoryStatusEx`.
  - GPU & Displays: `EnumDisplayDevicesW` (prefers discrete NVIDIA/AMD GPU names when multiple adapters exist) + `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)` for every active monitor's `(left, top, width, height, dmDisplayFrequency)`.
- **Linux / macOS Readiness**: Isolated behind `#[cfg(target_os = "windows")]` / `#[cfg(not(target_os = "windows"))]` so macOS/Linux probes plug straight in without touching downstream modules.

### 2. `hands.rs` - Native-Hz Bézier Input & Safety
- **DPI**: `SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE)` once at startup.
- **Native-Hz Motion**:
  - Reads `DeviceProfile::get().primary_refresh_hz`.
  - RAII `HighResTimerGuard` calls `timeBeginPeriod(1)` on entry and `timeEndPeriod(1)` on drop.
  - Evaluates a Cubic Bézier trajectory with subtle perpendicular arc (`min(22px, dist * 0.035)`) parameterized by C² quintic smootherstep `t³(t(6t - 15) + 10)`.
  - Hybrid frame pacing: sleeps until `rem <= 2ms`, then `spin_loop()` for sub-millisecond accuracy on 120–360 Hz displays.
- **Click & Drag Reliability**:
  - `55 ms` mouse press hold prevents Chromium/React/Electron input coalescing.
  - `drag()` uses hardware-level `SendInput(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)` over `SM_XVIRTUALSCREEN..SM_CYVIRTUALSCREEN` (any resolution / multi-monitor setup) with 75 ms press/release holds so Windows 11 UWP overlays (`Snipping Tool Overlay`), Photoshop, and DAWs receive authentic pointer drag deltas, and guarantees releasing held buttons/modifiers even if `Esc` or `FAILSAFE` aborts mid-drag.
  - `paste_text()` writes UTF-16 to Win32 clipboard (`CF_UNICODETEXT`) and fires `Ctrl+V` for long text (>60 chars or `paste: true`).
- **Safety**:
  - Dedicated `phantom-esc-killswitch` thread polls `GetAsyncKeyState(VK_ESCAPE)` every 15 ms; synthetic `press_key("escape")` sets a suppression window (450 ms before + 250 ms after release).
  - `check_failsafe()` aborts if cursor enters `(0..=1, 0..=1)`.
  - Post-glide UIPI check returns `HandsError::BlockedByElevation` if cursor moved `<4 px` on a `>45 px` target move.

### 3. `capture.rs` - Multi-Monitor Capture & Rendering
- `EnumDisplayMonitors` + `GetMonitorInfoW` enumerates all monitors with negative/positive virtual desktop offsets.
- `BitBlt` + top-down 32-bit `GetDIBits` captures 2560×1440 in ~12 ms and strictly cleans up `SelectObject` / `DeleteObject` / `DeleteDC` / `ReleaseDC`.
- `ab_glyph` renders anti-aliased Segoe UI Bold labels onto vivid red (UIA/Taskbar) and orange-red (Vision/OCR/Icon) bounding boxes whose stroke thickness (`1..3 px`) and font size scale proportionally to display resolution.
- Draws subtle 14%-alpha `100..900` normalized coordinate dotted gridlines and dark-pill top/left edge rulers onto every annotated screenshot (`debug/annotated.png`) so VLMs can pinpoint unboxed areas accurately on any display size (720p, 1080p, 1440p, 4K, ultrawide, and negative-offset multi-monitor setups).

### 4. `eyes.rs` & `vision.rs` - 3-Layer Hybrid Vision
- **Layer 1 (`eyes.rs`)**: COM `IUIAutomation` uses a native C++ `CreatePropertyCondition(UIA_ControlTypePropertyId, VARIANT)` + `CreateOrCondition` tree filter across 15 clickable control types (capped at 800 elements) on the foreground window + `Shell_TrayWnd`/`Shell_SecondaryTrayWnd`. Reads `UIA_ValueValuePropertyId` (`val="..."`) on `Edit`/`ComboBox`/`Slider` controls (plus `read_focused_value()` after `type_text`), checks `TokenElevation`, busy cursor, browser `"Stop"` loading button, computes a 384×216 raw grayscale thumbnail (`raw_thumb`) for visual diffing, and implements `extract_active_page_text()` (`read_page`).
- **Layer 2 (`vision.rs`)**: Windows 11 Native WinRT `OcrEngine` (~50–65 ms offline). Explicitly calls `sbmp.Close()` after recognition, and splits horizontal top-14% app menu bars into individual clickable `MenuItem` word boxes (protected from OmniParser container re-merging) so clicking `FILE`/`EDIT`/`VIEW` in custom-drawn apps (FL Studio, Photoshop, After Effects) hits dead-center on any resolution.
- **Layer 3 (`vision.rs`)**: `ort` (`2.0.0-rc.10`) runs `models/omniparser_v2_icon_detect.onnx` (640×640 letterbox YOLOv8, 6 intra-op threads, NumPy-style NMS, ~130 ms) **in parallel** with WinRT OCR via `std::thread::scope`.
- **Auto Trigger**: Activates Layers 2+3 when `needs_elevation`, `< 10` UIA elements, `< 4%` interior UIA coverage, or `< 5` UIA controls below `win_top + 165px` (catching empty browser viewports/modals/countdowns).

### 5. `tools.rs` - Native Power Tools Engine (15 Built-In Tools)
- **OS Window, Screenshot & App Control**: `screenshot` (full screen or normalized `0..1000` region PNG), `list_windows` (`EnumWindows` + `QueryFullProcessImageNameW`), `focus_window` (prioritizes native desktop `.exe`/window matches over browser tabs, then `SW_RESTORE` + `AttachThreadInput` + `SetForegroundWindow`), `launch_app` (`ShellExecuteW`). Also expands `%USERPROFILE%` and resolves `Desktop`, `Downloads`, `Documents`, `Pictures`, `Music`, `Videos` cleanly in `resolve_path`.
- **Safe Shell Runner**: `run_command` executes PowerShell (Windows) / `sh` (Unix) with `CREATE_NO_WINDOW`, live `Esc` abort polling, timeout (2–120 s), 6,000-char stdout/stderr capture, and destructive-command blocklist.
- **Headless Web & Downloads**: `fetch_url` (HTML-to-clean-text extractor via `reqwest`, up to 16,000 chars) and `download_file` (direct verified HTTP(S) download into `Downloads` or custom path).
- **Filesystem & Archives**: `list_dir` (sorted directory listing with human-readable sizes) and `unzip_file` (Zip Slip-safe `.zip` extractor).
- **Documents & Publishing**: Shared Markdown AST powering pure-Rust OOXML `create_docx` (`zip` deflate, cover page, styles, tables, chapter page breaks, `source_md` compilation) and headless Edge/Chrome `create_pdf`, plus `write_file`, `read_file`, and `open_file`.
- **Studio MIDI (`create_midi`)**: Pure-Rust SMF Format 1 (480 TPQN) binary MIDI encoder with tempo/time-sig track, multi-channel tracks, note-name parsing (`"C2"`, `"F#1"`), GM drum channel 9, and `loop_beats`/`total_beats` auto-tiling for exact-duration tracks.

### 6. `brain.rs`, `memory.rs`, `playbook.rs` - Agent Brain & Learning
- **Zero Artificial Delays**: Only a 60 ms OS input flush after normal actions (240 ms after `scroll` so smooth-scroll finishes before UIA capture). The LLM's own thinking time + explicit `wait` actions drive pacing.
- **Resolution-Independent `0..1000` Coordinates**: Every element in the prompt carries `@(nx,ny)`, and `resolve_point_fields()` dynamically projects `nx`/`ny` (and `from_nx`/`from_ny` → `to_nx`/`to_ny`) onto `obs.summary.monitor` `(left, top, width, height)`.
- **`batch` Multi-Action Macros**: Runs up to **8** sub-actions in one LLM turn with 45 ms inter-step pacing, instant `Esc`/`FAILSAFE` abort checks, and automatic mid-batch abort if `eyes::active_window_title()` changes.
- **Verification Loop (`observe/check/plan/expected`, Honest History, Raw Pixel Diff & QA Verifier)**:
  - Structured JSON output puts `observe`, `check`, `plan`, and `expected` ahead of `action`.
  - History records `executed (effect UNVERIFIED); expected: ...` so Phantom never confuses OS input delivery with task success.
  - Diffs `obs.raw_thumb` (384×216 raw grayscale) + `kind:name:value` element set across steps, tracking `idle_streak` (exempting non-GUI tools).
  - Skeptical QA Verifier intercepts `done` (max 2 rejections, skipped on `dry_run`), checking screenshot + UI elements + recent tool outcomes + Downloads status + `owned_windows`.
  - `launch_app` diffs `list_windows()` before/after an `Esc`-abortable 1.5 s settle and persists newly opened windows in `owned_windows`.
  - Optional `planner_model` (`chat_with_model` override) engages automatically on Step 1, `idle_streak >= 2`, or `consecutive_errors >= 2`.
- **Strict Blind-Model Proxy-Fallback Guard & Vision Token Ceiling Protection**: Compact `SYSTEM_PROMPT` + lean element budgets (`eco`: 50, `balanced`: 75 @ 1152 px, `high`: 120 @ 1440 px) keep vision prompts safely under ~5.5K tokens so proxies never drop vision to text-only fallbacks. If a proxy still returns `"content must be a string"` or a known text-only model (`openai/gpt-oss-120b`, `gpt-oss-20b`), `LlmClient::chat_with_model()` never disables `vision_supported` - it shrinks text (`shrink_user_text_in_payload`), retries up to 5× with abortable backoff, and refuses blind actions. `extract_json()` also automatically unwraps nested `"action": {"action": "...", ...}` objects.
- **Safe Multi-Line Typing**: `type_text` auto-selects-all (`Ctrl+A`) ONLY on single-line inputs (`height < 80 px`) matching address/search/file-name bars or ComboBoxes (or when `"clear": true` is explicitly passed) - never wiping multi-line Word/Notepad documents.
- **Incremental Write Loop Exemption**: Consecutive `write_file` calls include a content length + prefix fingerprint in the repeat-action signature so writing sequential book chapters never trips a false `LOOP WARNING`.
- **Resilient API Client**: `reqwest` with `rustls-tls`, automatic fallback when a model rejects `image_url` arrays or `response_format=json_object`, up to 4 exponential-backoff retries on 429/5xx/network errors, and `tokio::select!` for instant `Esc` abort mid-request.
- **TaskMemory (`memory.rs`)**: Piggybacks optional `"memory"` updates in action JSON and writes `memory/latest_memory.json` + `memory/task_<id>.json`.
- **ACE Playbook (`playbook.rs`)**: App-scoped retrieval injects only `GENERAL` + active app section (max 12 bullets ranked by `helpful - harmful`). After runs with ≥2 steps, spawns a non-blocking background Reflector+Curator pass (text-only `openai/gpt-oss-120b` on `aaseada.com`) to update bullet scores and apply deduplicated `ADD`/`UPDATE`/`DELETE` deltas to `playbook.md`.
- **DownloadsTracker (`brain.rs`)**: Snapshots `%USERPROFILE%\Downloads` at start of run and diffs every step for `.crdownload`/`.part`/growing/new files.

---

## Tauri IPC Contract (`lib.rs`)

### Commands (`invoke`)
| Command | Arguments | Returns | Purpose |
|---|---|---|---|
| `get_system_status` | *(none)* | `SystemStatus` | Device profile, admin flag, OmniParser presence, running state, last click preview |
| `rescan_device` | *(none)* | `DeviceProfile` | Re-probe OS/CPU/RAM/GPU/displays and rewrite `device.json` |
| `get_config` / `save_config` | `PhantomConfig` | `PhantomConfig` / `()` | Read/write `.env` |
| `get_rules` / `save_rules` | `content: String` | `String` / `()` | Read/write `rules.md` |
| `get_playbook` / `save_playbook` | `content: String` | `String` / `()` | Read/write `playbook.md` |
| `quit_app` | *(none)* | `()` | Destroy all WebView2 windows (`main` + `hud`) and exit cleanly with 350 ms failsafe |
| `fetch_models` | `config?` | `Vec<ModelInfo>` | Query `GET /models` from configured endpoint |
| `observe_once` | `delay_ms, detect_mode, hide_self` | `ObservationSummary` | One-shot capture & 3-layer inspection |
| `start_goal` | `goal, dry_run, config` | `()` | Launch async agent loop + fullscreen spotlight |
| `stop_goal` | *(none)* | `()` | Trigger global `Esc` kill switch & hide spotlight |
| `restart_as_admin` | *(none)* | `()` | Relaunch `phantom.exe` elevated via UAC (`runas`) |
| `test_hands_notepad` | `debug_clicks` | `String` | Stage 1 visible glide & Notepad test |

### Events (`listen`)
- `phantom://event` (`StepEvent`) - Live lifecycle/step feed (`started`, `observing`, `thinking`, `acting`, `finished`, `aborted`, `error`) + token counts + latest observation & memory.
- `phantom://hud` (`HudState`) - Updates fullscreen spotlight perimeter aura state.
- `phantom://cursor` (`CursorPayload`) - Streams physical `(x, y)` at native display Hz to the spotlight overlay.
- `phantom://ace` (`AceUpdateSummary`) - Notifies UI when background ACE reflection evolves `playbook.md`.

---

## Lifecycle & Memory Guarantees
- **Clean Exit (`shutdown_cleanly`)**: Clicking `×` (`quit_app`), pressing `Alt+F4`, or calling `restart_as_admin` triggers `hands::trigger_abort()`, explicitly destroys every WebView2 window (`main` + `hud`) so child `msedgewebview2.exe` processes terminate immediately, calls `app.exit(0)`, and arms a 350 ms failsafe `std::process::exit(0)` so WebView2 COM / ONNX Runtime teardown can never leave a ghost `phantom.exe` in Task Manager.
- **Idle VRAM/RAM**: Hidden `"hud"` window shrinks to `1×1` so WebView2 drops its fullscreen GPU swapchain.
- **Bounded Multi-Hour Runs**:
  - React feed strips `observation`/`memory` payloads from past items and caps at 150 entries.
  - `RunLogger` keeps a rolling window of 30 PNGs in `logs/last_run/`, clears `elements_sample` after 10 steps, and caps in-memory log entries at 250.
  - `TaskMemory` caps `completed` (30), `notes` (40), and `plan` (20) items.
  - `Playbook` auto-prunes harmful bullets (`harmful >= 3 && harmful > helpful`) and caps total bullets at 60.
