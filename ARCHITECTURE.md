# Phantom Architecture

This document explains how Phantom's Rust backend, 3-layer vision system, high-refresh input engine, spotlight overlay, and long-horizon memory fit together.

---

## System Overview

```text
┌─────────────────────────────────────────────────────────────────────────┐
│                          Tauri 2 Desktop App                            │
│  ┌──────────────────────────────┐   ┌────────────────────────────────┐  │
│  │  Main Control Center (React) │   │ Fullscreen Spotlight (Hud.tsx) │  │
│  │  - Mission Goal & Presets    │   │ - Dark vignette + bright mouse │  │
│  │  - Live Agent Feed & Tokens  │   │ - WS_EX_TRANSPARENT            │  │
│  │  - Vision / Controls / Mem   │   │ - WS_EX_NOACTIVATE             │  │
│  │  - Settings & rules.md       │   │ - WDA_EXCLUDEFROMCAPTURE       │  │
│  └──────────────┬───────────────┘   └───────────────▲────────────────┘  │
│                 │ Tauri invoke / events              │ 165Hz cursor IPC │
│  ┌──────────────▼────────────────────────────────────┴───────────────┐  │
│  │                      Rust Core (src-tauri/src/)                   │  │
│  │                                                                   │  │
│  │  brain.rs ──► OpenAI-compatible LLM (reqwest + backoff retries)   │  │
│  │     │         + rules.md + DownloadsTracker + RunLogger           │  │
│  │     ├──► memory.rs  (persistent TaskMemory: plan, notes, progress)│  │
│  │     ├──► eyes.rs    (Layer 1 UIA + Taskbar + Elevation + Loading) │  │
│  │     │      ├──► capture.rs (Win32 GDI BitBlt + ab_glyph boxes)    │  │
│  │     │      └──► vision.rs  (Layer 2 WinRT OCR ∥ Layer 3 ONNX)     │  │
│  │     └──► hands.rs   (DPI=2, Native-Hz Bézier, SendInput, Esc)     │  │
│  └───────────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────────┘
```

---

## 1. DPI-Aware Native-Hz Input (`hands.rs`)

- **Per-Monitor DPI Awareness**: Calls `SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE)` (`2`) once at startup so all screen coordinates, UIA bounding boxes, GDI captures, and `SetCursorPos` targets share identical physical pixel coordinates (e.g. `2560×1440` even under 125%–200% Windows scaling).
- **Native Refresh Rate Pacing**: Queries `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)` for `dmDisplayFrequency` (e.g. `165 Hz`). During glides, `timeBeginPeriod(1)` raises Windows timer granularity from 15.6 ms to 1 ms, paired with a hybrid sleep + spin-wait loop for jitter-free frame pacing.
- **Organic Cubic Bézier Gliding**: Computes a subtle distance-scaled perpendicular arc (`0..22 px`) with C²-continuous quintic smootherstep easing (`6t⁵ - 15t⁴ + 10t³`), checking `Esc` and top-left `FAILSAFE` every frame.
- **Reliable Input Delivery**:
  - `55 ms` mouse press hold so Chromium/React/Electron frames never coalesce/drop synthetic clicks.
  - Full UTF-16 `SendInput` (`KEYEVENTF_UNICODE`) for character typing + Win32 `CF_UNICODETEXT` clipboard paste for strings >60 characters.
  - Safe `drag` always releases held mouse buttons and modifier keys even if `Esc` aborts mid-drag.
  - **UIPI Blocked-Move Detection**: If `SetCursorPos` fails to move the cursor >4 px on a >45 px glide, returns `HandsError::BlockedByElevation` immediately instead of looping silently on an Admin window.

---

## 2. 3-Layer Hybrid Vision (`capture.rs`, `eyes.rs`, `vision.rs`)

1. **Capture (`capture.rs`)**:
   - Multi-monitor enumeration via `EnumDisplayMonitors`, picking the physical monitor with largest overlap with the active window (handles negative/positive monitor offsets).
   - Win32 GDI `BitBlt` + top-down 32-bit `GetDIBits` (~12 ms at `2560×1440`).
   - `ab_glyph` draws crisp anti-aliased numbered boxes (`Segoe UI Bold`): vivid red for UIA/Taskbar, orange-red for Vision/OCR/Icon detections.
2. **Layer 1 (`eyes.rs`)**:
   - Native COM `IUIAutomation` scans the foreground window (15 clickable control types) plus `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` (`[Taskbar]`).
   - Detects elevated foreground processes via `OpenProcessToken` + `TokenElevation` (`ERROR_ACCESS_DENIED` from non-admin indicates elevation).
   - Detects browser loading states (`IDC_WAIT`/`IDC_APPSTARTING` cursor or visible `"Stop"` toolbar button).
   - Provides `extract_active_page_text()` for the `read_page` action.
3. **Layers 2 & 3 (`vision.rs`)**:
   - Triggered automatically in `auto` mode whenever the active window is elevated, has `< 10` UIA controls, has `< 4%` interior UIA coverage, or has `< 5` controls in the content viewport below a 165 px browser toolbar.
   - Runs **Windows 11 Native WinRT OCR** (`Windows::Media::Ocr::OcrEngine`, ~50–65 ms) and **Microsoft OmniParser v2.0 YOLOv8 ONNX** (`ort`, ~130 ms) **in parallel** via `std::thread::scope`.
   - Fuses OCR text onto OmniParser button boxes (`[Vision]`), retains unnamed icon buttons (`[Icon]`) and non-numeric unmatched text labels (`[OCR]`), and deduplicates against UIA via IoU & center-containment checks.

---

## 3. Fullscreen Spotlight Overlay (`lib.rs`, `Hud.tsx`)

- The secondary Tauri window (`label: "hud"`) spans the entire primary monitor at `(0, 0)` with:
  - `hud.set_ignore_cursor_events(true)` (propagates click-through through WebView2's child HWNDs).
  - `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`.
  - `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` — visible to the user, completely invisible to GDI `BitBlt` screen captures.
- A Rust cursor tracker streams physical cursor coordinates at the monitor's native refresh rate; `Hud.tsx` divides by `window.devicePixelRatio` to lock the bright radial spotlight dead-center over the real cursor.

---

## 4. Agent Loop, Memory & Token Efficiency (`brain.rs`, `memory.rs`)

- **Rules (`rules.md`)**: Reloaded from disk at the start of every run and appended as highest-priority rules in the system prompt.
- **Persistent Memory (`memory.rs`)**: Piggybacks optional `"memory"` deltas inside every action JSON (zero extra LLM calls) and persists to `memory/latest_memory.json`. Rolling raw step history is capped at 6 recent steps while structured `TaskMemory` preserves plans, completed milestones, research notes, and progress indefinitely for multi-hour runs.
- **Token Budget (`PHANTOM_TOKEN_MODE`)**:
  - `eco`: 960 px JPEG (q65), max 85 pruned elements
  - `balanced` *(default)*: 1280 px JPEG (q72), max 120 pruned elements
  - `high`: 1600 px JPEG (q82), max 180 pruned elements
  - Automatically strips noisy system tray items (clock, battery, network, volume) unless mentioned in the goal and truncates overly long labels.
- **Resilience**: Exponential backoff (up to 4 retries) on HTTP 429 / 5xx / transient network errors, with immediate `Esc` cancellation via `tokio::select!`.
