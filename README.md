# Phantom

**Phantom** is a native **Rust + Tauri 2** autonomous Windows 11 desktop agent that visibly controls your real mouse and keyboard — gliding smoothly at your monitor's native refresh rate (60–360 Hz) — to complete short or multi-hour tasks end-to-end.

---

## Key Features

- **Native Rust Performance** — Zero Python runtime required. Direct Win32 COM, GDI, WinRT, and ONNX Runtime bindings compiled into a standalone Windows binary.
- **Native-Hz Cubic Bézier Cursor Gliding** — Detects your monitor's exact refresh rate (e.g. `2560×1440 @ 165Hz`) via Win32 `EnumDisplaySettingsW`, locks 1 ms multimedia timer resolution (`timeBeginPeriod(1)`), and glides along an organic Cubic Bézier arc with C² smootherstep ease-in/ease-out.
- **3-Layer Hybrid Vision Engine**:
  1. **Layer 1 — Win32 UI Automation (`IUIAutomation`) + Windows 11 Taskbar**: Fast (~30 ms) semantic inspection of 15 interactive control types plus taskbar buttons (`[Taskbar]`) and `TokenElevation` Admin detection.
  2. **Layer 2 — Windows 11 Native OCR (`WinRT`)**: Offline C++ OS OCR (~65 ms) for custom-drawn UIs, modals, countdowns, and dark-mode text.
  3. **Layer 3 — Microsoft OmniParser v2.0 ONNX (`ort`)**: Local YOLOv8 icon/button detector (~140 ms) running in parallel with WinRT OCR to box unnamed icon buttons (`☰`, `×`, `⋯`, Photoshop/AE/FL Studio tools) and fuse them with OCR labels.
- **Full Human Input Suite** — `click`, `double_click`, `triple_click`, `right_click`, `middle_click` (with optional `Ctrl`/`Shift`/`Alt` modifiers), `hover`, `drag` (left/right/middle + modifiers), vertical & horizontal `scroll`, atomic `type_text` (click + `Ctrl+A` + type/Win32 clipboard paste + optional Enter), `press_key` (with repeat), `read_page` (native UIA text extraction), and `wait`.
- **Fullscreen Cinematic Spotlight Vignette** — Click-through (`WS_EX_TRANSPARENT` + `set_ignore_cursor_events`), non-focus-stealing (`WS_EX_NOACTIVATE`), and capture-excluded (`WDA_EXCLUDEFROMCAPTURE`) fullscreen dark vignette where only the area around the live mouse cursor stays bright.
- **Long-Horizon Task Memory & Resilience** — Persistent structured `TaskMemory` (`memory/latest_memory.json`) tracks plan, completed milestones, gathered research notes, current focus, next step, and progress across unlimited steps with constant-size context and exponential-backoff API retries.
- **Editable Agent Rules (`rules.md`)** — Live-loaded on every run and editable directly inside the UI (e.g. never overwrite user tabs, always open a new tab, clean up temporary tabs).
- **Self-Evolving ACE Playbook (`playbook.md`)** — Inspired by `ace-agent/ace` (`arXiv:2510.04618`): app-scoped learned strategies (`[id] helpful=N harmful=M :: tip`) automatically evolved in the background after runs via a single fast text-only Reflector+Curator pass (0% local CPU impact).
- **Token Saver & Live Telemetry** — `Eco` / `Balanced` / `High` image & prompt pruning modes, live token counters, and full per-run logs (`logs/latest.log`, `logs/latest.json`, `logs/last_run/step_XX.png`).
- **Safety First** — Global `Esc` kill switch (cancels mid-glide, mid-sleep, and mid-LLM HTTP call via `tokio::select!`), top-left `(0, 0)` corner `FAILSAFE`, UIPI elevation detection, and a 1-click **Run as Admin** button.

---

## Project Structure

```text
Phantom/
├── src-tauri/
│   ├── Cargo.toml             # Rust dependencies (tauri 2, windows 0.58, ort, reqwest, image, ab_glyph)
│   ├── tauri.conf.json        # Main desktop window + fullscreen transparent spotlight window
│   ├── capabilities/          # Tauri 2 window & event permissions
│   └── src/
│       ├── lib.rs             # Tauri commands, Win32 spotlight HUD, 1-click Admin elevation
│       ├── main.rs            # Binary entrypoint
│       ├── hands.rs           # Win32 DPI, 165Hz Bézier motion, SendInput mouse/keyboard, Esc kill switch
│       ├── capture.rs         # Win32 GDI BitBlt multi-monitor capture, ab_glyph box annotation, click dots
│       ├── eyes.rs            # Layer 1 UIA + Taskbar + elevation check + loading check + read_page
│       ├── vision.rs          # Layer 2 WinRT Native OCR + Layer 3 OmniParser v2.0 ONNX parallel fusion
│       ├── brain.rs           # OpenAI-compatible LLM client, Downloads tracker, loop guard, run logger
│       └── memory.rs          # Persistent long-horizon TaskMemory (plan, milestones, research notes)
├── src/
│   ├── App.tsx                # Main Phantom desktop control center UI (React + Tailwind v4 + Lucide)
│   ├── Hud.tsx                # Fullscreen dark vignette + live mouse spotlight overlay
│   ├── types.ts               # Shared TypeScript interfaces
│   └── styles.css             # Tailwind v4 theme & scrollbar styling
├── rules.md                   # User-editable high-priority agent rules (loaded every run)
├── .env.example               # Configuration template (copy to .env — never commit .env!)
├── ARCHITECTURE.md            # Deep-dive technical architecture & design notes
└── legacy-py/                 # Archived Stage 1–3 Python prototype (reference only)
```

---

## Prerequisites

- **Windows 11** (64-bit, WebView2 Runtime included with Windows 11)
- **Rust** (stable `x86_64-pc-windows-msvc`) + Visual Studio 2022 C++ Build Tools
- **Node.js 20+** & `npm`

---

## Setup & Configuration

1. **Install frontend dependencies**:
   ```powershell
   npm install
   ```

2. **Create `.env` from `.env.example`**:
   ```powershell
   Copy-Item .env.example .env
   ```
   Edit `.env` with your OpenAI-compatible API endpoint and key (or configure inside **Phantom → Settings**):
   ```dotenv
   PHANTOM_API_BASE=https://your-endpoint/api/v1
   PHANTOM_API_KEY=your_api_key_here
   PHANTOM_MODEL=qwen/qwen3.8-27b
   PHANTOM_VISION=auto
   PHANTOM_DETECT=auto
   PHANTOM_TOKEN_MODE=balanced
   PHANTOM_MAX_STEPS=0
   ```

3. **Optional Layer 3 Icon Model (OmniParser v2.0 ONNX)**:
   Place `omniparser_v2_icon_detect.onnx` (from `onnx-community/OmniParser-v2.0_icon_detect`) in `models/omniparser_v2_icon_detect.onnx`. Without it, Phantom still runs Layer 1 (UIA + Taskbar) and Layer 2 (Windows 11 Native WinRT OCR) seamlessly.

---

## Running & Building

```powershell
# Development mode (hot-reload React UI + Rust backend)
npm run tauri dev

# Build standalone release executable (embeds frontend into phantom.exe)
npx tauri build --no-bundle

# Launch the built standalone app
.\src-tauri\target\release\phantom.exe
```

> **Elevated Apps (Task Manager, installers, Regedit, Admin terminals):** Windows UIPI blocks input from standard processes into elevated windows. Click **Run as Admin** in Phantom's title bar to relaunch elevated whenever needed.

---

## Agent Action Schema

Each LLM turn returns a single JSON object. Any action can also include an optional `"memory"` object to update Phantom's persistent long-horizon memory at zero extra API cost.

| Action | Fields | Description |
|---|---|---|
| `click` | `id` or `x, y`, optional `modifiers` | Left-click target (supports `ctrl`/`shift`/`alt`) |
| `double_click` / `triple_click` | `id` or `x, y`, optional `modifiers` | 2× or 3× left-click |
| `right_click` / `middle_click` | `id` or `x, y`, optional `modifiers` | Context menu or middle-click |
| `hover` | `id` or `x, y` | Glide cursor without clicking |
| `drag` | `from_id`/`from_x,from_y`, `to_id`/`to_x,to_y`, optional `button`, `modifiers` | Smooth press-drag-release |
| `type_text` | `text`, optional `id`/`x,y`, `press_enter`, `clear`, `paste` | Atomic click → select → type/paste → optional Enter |
| `press_key` | `combo`, optional `repeat` | Single key or hotkey (e.g. `ctrl+t`, `win+r`, `ctrl+w`) |
| `scroll` | `clicks` (vertical), `h_clicks` (horizontal), optional `id`/`x,y` | Smooth scroll inside content area |
| `read_page` | *(none)* | Extracts up to 3,500 chars of visible UIA page text |
| `wait` | `seconds` (0.1–10.0) | Explicit wait for loaders/countdowns/dialogs |
| `done` / `fail` | `summary` / `reason` | Complete or terminate the task |

---

## Runtime Folders (Git-Ignored)

- `logs/` — Automatic per-run logs (`latest.log`, `latest.json`, `run_<id>.json`, and `last_run/step_XX.png`).
- `memory/` — Persistent task memory (`latest_memory.json`, `task_<id>.json`).
- `debug/` — Latest annotated vision capture (`annotated.png`) and optional pre-click crosshair targets (`click_###.png`, `last_click.png`).
- `models/` — Local ONNX model weights (`omniparser_v2_icon_detect.onnx`).
