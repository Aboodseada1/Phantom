<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/github-banner-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/github-banner-light.png" />
    <img alt="Phantom - Native Rust Autonomous Desktop Agent" src="assets/brand/github-banner-dark.png" width="100%" />
  </picture>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-Native%20Engine-0C78E4?style=flat-square&logo=rust&logoColor=white" alt="Rust" /></a>
  <a href="https://v2.tauri.app/"><img src="https://img.shields.io/badge/Tauri-2.0-309CA8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2" /></a>
  <a href="#roadmap"><img src="https://img.shields.io/badge/Windows%2011-Native-3CC06C?style=flat-square&logo=windows&logoColor=white" alt="Windows 11" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-F0A83C?style=flat-square" alt="MIT License" /></a>
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-Welcome-F06C54?style=flat-square" alt="PRs Welcome" /></a>
  <a href="BRAND_KIT.md"><img src="https://img.shields.io/badge/Brand%20Kit-Included-5454CC?style=flat-square" alt="Brand Kit" /></a>
</p>

<p align="center">
  <a href="#why-phantom">Why Phantom</a> &nbsp;&bull;&nbsp;
  <a href="#complete-feature-reference">Features</a> &nbsp;&bull;&nbsp;
  <a href="#native-power-tools-suite">15 Native Tools</a> &nbsp;&bull;&nbsp;
  <a href="#quick-start">Quick Start</a> &nbsp;&bull;&nbsp;
  <a href="ARCHITECTURE.md">Architecture</a> &nbsp;&bull;&nbsp;
  <a href="BRAND_KIT.md">Brand Kit</a> &nbsp;&bull;&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Why Phantom

**Phantom** is an open-source, native **Rust + Tauri 2** autonomous desktop agent (Windows 11 first, architected for Linux & macOS ports) that sees any application on your screen, glides your real cursor along organic Cubic Bezier curves at your monitor's native refresh rate, and pairs visible GUI automation with **15 pure-Rust native tools** so it can finish both quick tasks and multi-hour research/creative workflows reliably.

- **Works on ANY app**: Browsers, Office, File Explorer, Settings, Photoshop, After Effects, FL Studio, Blender, VMware, and elevated apps via 3-layer hybrid vision (`UIA` + `WinRT OCR` + `OmniParser v2 ONNX`).
- **Works on ANY display & resolution**: Cached hardware profiling adapts automatically to 60 Hz-360 Hz refresh rates, 720p/1080p/1440p/4K/ultrawide screens, DPI scaling, and multi-monitor virtual desktop offsets using a resolution-independent `0..1000` coordinate system.
- **Built for real verification, not blind clicking**: Structured `observe -> check -> plan -> expected` reasoning, raw-screenshot pixel diffing, UIA input value readback, skeptical QA verification on `done`, strict blind-model proxy guard, and persistent Task Memory + ACE self-learning playbook.
- **Bring your own LLM**: Works with any OpenAI-compatible vision endpoint (and supports an optional stronger `planner_model` for Step 1 and stuck recovery).

---

## Complete Feature Reference

### 1. Cross-Platform Device Profiler (`device.rs` -> `device.json`)
- Runs **once on first startup** (and on-demand via **Settings -> Re-scan**) and caches specs locally in `device.json` (git-ignored):
  - OS & build number (e.g. `Windows 11 (Build 26300)`), CPU architecture (`x86_64` / `aarch64`), CPU model & thread count, total RAM (GB), primary/discrete GPU name, and **all connected displays** (resolution, virtual desktop offsets, and native refresh rate).
- **Zero hardcoded display specs**: adapts automatically to 60 Hz, 75 Hz, 120 Hz, 144 Hz, 165 Hz, 240 Hz, or 360 Hz monitors.
- Injects a 1-line `## Host Device Environment` summary into the LLM prompt so Phantom always knows what hardware it is controlling.

### 2. Native-Hz Cubic Bezier Hands (`hands.rs`)
- **Per-Monitor DPI Awareness**: Calls `SetProcessDpiAwareness(2)` (`PROCESS_PER_MONITOR_DPI_AWARE`) at startup so GDI capture, UIA bounds, and cursor coordinates are 1:1 physical pixels.
- **Native-Hz Frame Pacing**: Reads `primary_refresh_hz` from `DeviceProfile`, enables 1 ms Win32 multimedia timer resolution (`timeBeginPeriod(1)` via RAII guard), and paces frames with a hybrid sleep + spin-wait loop.
- **Organic Motion**: Glides along a distance-scaled Cubic Bezier arc (`0..22 px`) with C2-continuous quintic smootherstep easing (`6t^5 - 15t^4 + 10t^3`) and adaptive duration (`0.18s-0.42s`).
- **Full Human Input Suite**:
  - `click`, `double_click`, `triple_click`, `right_click`, `middle_click`: 55 ms press hold so Chromium/React/Electron never drops synthetic clicks; all support optional `"modifiers": ["ctrl" | "shift" | "alt"]`.
  - `hover`: glides without clicking to reveal menus/tooltips.
  - `drag`: 75 ms press & hold -> native-Hz hardware `SendInput` (`MOUSEEVENTF_MOVE | ABSOLUTE | VIRTUALDESK`) across any resolution/multi-monitor virtual desktop (works on Windows 11 `Snipping Tool Overlay`, Photoshop canvases, and DAW sliders) -> guaranteed release even on mid-drag abort.
  - `scroll`: vertical (`clicks`) and horizontal (`h_clicks` via `MOUSEEVENTF_HWHEEL`), clamping scroll position inside content areas with 240 ms smooth-scroll settle.
  - `type_text`: full UTF-16 `SendInput` (`KEYEVENTF_UNICODE`), atomic target `id` (click + type + optional `press_enter`), smart single-line auto-`Ctrl+A` (on compact single-line `Edit` inputs `<= 52 px` like Photoshop Width/Height or Address/Search/File Name bars, while **never** wiping multi-line editors like Word, Notepad, or Notion), Win32 `CF_UNICODETEXT` clipboard paste for long text, and instant post-typing UIA `ValuePattern` readback.
  - `press_key`: single keys and combos (`ctrl+t`, `ctrl+w`, `ctrl+s`, etc.) with optional `"repeat": N` (1-20).
- **Safety & Protection**:
  - Global `Esc` kill switch (Win32 `GetAsyncKeyState(VK_ESCAPE)` polling every 15 ms; aborts mid-glide, mid-drag, mid-command, and mid-HTTP call via `tokio::select!`).
  - Top-left `(0, 0)` corner `FAILSAFE`.
  - **UIPI Blocked-Move Detection**: Immediately aborts with `BlockedByElevation` if an elevated Admin window blocks cursor input, with a 1-click **Run as Admin** relaunch (`ShellExecuteW("runas")`) in the title bar.

### 3. 3-Layer Hybrid Vision & `0..1000` Grounding (`capture.rs`, `eyes.rs`, `vision.rs`)
1. **Layer 1 - Win32 UIA (`IUIAutomation`) + Windows 11 Taskbar (~30 ms)**:
   - Native COM `CreatePropertyCondition` + `CreateOrCondition` tree filter across 15 clickable control types (capped at 800 elements) so heavy Word/Office documents scan in milliseconds.
   - Always includes taskbar buttons (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`), tagged `[Taskbar]`.
   - Reads existing UIA `ValuePattern` text (`val="..."`) on `Edit`/`ComboBox`/`Slider` controls, checks `TokenElevation`, detects active browser loading states, provides clipboard-free `read_page` text extraction, and computes a 384x216 raw grayscale thumbnail for pixel-accurate visual diffing.
2. **Layer 2 - Windows 11 Native OCR (`WinRT`, ~50-65 ms offline)**:
   - Uses OS-native `Windows::Media::Ocr::OcrEngine` with explicit `sbmp.Close()` cleanup.
   - Automatically detects horizontal app menu bars in the top 14% of custom-drawn windows (FL Studio, Photoshop, After Effects, Blender) and splits them into individual clickable `MenuItem` word boxes (`FILE`, `EDIT`, `ADD`, `VIEW`, ...).
3. **Layer 3 - Microsoft OmniParser v2.0 ONNX (`ort`, ~130 ms offline)**:
   - Runs YOLOv8 ONNX (`models/omniparser_v2_icon_detect.onnx`) **in parallel** with WinRT OCR via `std::thread::scope`, fusing text onto boxes (`[Vision]`), keeping unnamed icons (`[Icon]`) and OCR labels (`[OCR]`), and deduplicating against UIA.
   - Auto-triggers on elevated windows, `< 10` UIA controls, `< 4%` interior UIA coverage, or `< 5` controls below a 165 px toolbar.
4. **Resolution-Independent `0..1000` Coordinates**:
   - Draws subtle 14%-alpha `100..900` dotted gridlines and dark-pill edge rulers onto annotated screenshots (scaling stroke width & label font size to display resolution), annotates every element with `@(nx,ny)`, and dynamically maps `nx`/`ny` onto the active monitor's `(left, top, width, height)`.

### 4. Zero-Dimming Overlay & Bottom-Right Animated Status Pill (`Hud.tsx`, `styles.css`, `lib.rs`)
- **Zero Screen Dimming**: Leaves your desktop at 100% native brightness, displaying only a subtle 16 px perimeter edge glow plus a compact bottom-right floating status pill (`bottom-16 right-5`).
- **Auto-Transparent Execution**: Smoothly fades ghost-transparent (`opacity: 0.34`, `scale(0.96)`) while actively executing (`Doing`), drops to `opacity: 0.12` whenever the cursor moves within 240 px, and snaps crisp (`opacity: 0.95`) on `Done` / `Failed` / `Stopped` for 1.05 s before hiding.
- **State-Specific GPU-Composited Animations**: Cyan radar sweep (`Scanning`), dual counter-rotating neural rings + 3-dot pulse + equalizer (`Thinking`), teal shield pulse (`Verifying`), amber kinetic ring + ripple + lightning bolt (`Doing`), emerald check / rose cross (`Done` / `Failed`).
- **100% Non-Intrusive**: Click-through (`set_ignore_cursor_events(true)` + `WS_EX_TRANSPARENT`), non-focus-stealing (`WS_EX_NOACTIVATE`), capture-excluded (`WDA_EXCLUDEFROMCAPTURE`), shrinks to `1x1` when idle, and exits cleanly with zero ghost processes (`shutdown_cleanly` + 350 ms teardown failsafe).

### 5. Native Power Tools Suite (`tools.rs`)
Instead of fighting GUIs for tasks a computer can finish in milliseconds, Phantom includes **15 pure-Rust native tools** (default output folder `%USERPROFILE%\Desktop\PhantomOutput\`, supporting absolute paths, `%USERPROFILE%`, `~/...`, `Desktop`, `Documents`, `Downloads`, `Pictures`, `Music`, and `Videos`):

| Category | Tools | Capabilities |
|---|---|---|
| **OS, Windows & Capture** | `screenshot`, `list_windows`, `focus_window`, `launch_app` | Full/cropped `0..1000` PNG screenshots, native-app-first window focusing, `shell:AppsFolder\<AppID>` launching, persistent ownership tracking |
| **Safe Shell** | `run_command` | PowerShell (Windows) / `sh` (Unix) with `CREATE_NO_WINDOW`, `Esc` abort, 2-120 s timeout, 6,000-char output capture, destructive-command blocklist |
| **Web & Downloads** | `fetch_url`, `download_file` | Headless HTML-to-clean-text reader (`< 1 s`) and direct verified HTTP(S) downloads |
| **Files & Archives** | `list_dir`, `unzip_file`, `write_file`, `read_file`, `open_file` | Directory listings, Zip Slip-safe extraction, UTF-8 create/append with word & page telemetry, file readback, default-app launcher |
| **Office Publishing** | `create_docx`, `create_pdf` | Pure-Rust OOXML Word `.docx` builder (cover page, `Heading 1-4`, styled tables, callouts, code blocks, chapter page breaks, `source_md` compilation) & headless Edge/Chrome print PDF |
| **Studio Music / DAW** | `create_midi` | Pure-Rust SMF Format 1 (480 TPQN) multi-track `.mid` generator with note names (`"C2"`, `"F#1"`), GM drum channel 9, and `loop_beats`/`total_beats` auto-tiling for exact-duration tracks |

### 6. Reasoning, Verification, Long-Horizon Memory & ACE Playbook (`brain.rs`, `memory.rs`, `playbook.rs`)
- **Structured `Observe -> Check -> Plan -> Expected -> Action` Loop**: Verifies the previous step's expected outcome before acting, records honest `executed (effect UNVERIFIED)` history, automatically flattens nested `"action": {...}` JSON, and pairs with raw-screenshot pixel diffing + `kind:name:value` element diffing + `idle_streak` warnings.
- **Skeptical QA Verifier**: Intercepts `done` claims (max 2 rejections, skipped on dry run) and audits them against the live screenshot, element list, recent tool outcomes, Downloads status, and owned windows.
- **Multi-Action `batch` Guard**: Capped at 8 actions and auto-aborts mid-batch if the foreground window title changes.
- **Strict Blind-Model Proxy Guard & Lean Vision Budget**: Keeps prompts lean (~3.4K-4.5K tokens in `balanced` mode), never silently kills vision on `"content must be a string"`, auto-trims and retries up to 5x, and refuses blind execution if a proxy stays stuck on a text-only fallback.
- **Unlimited Steps (`PHANTOM_MAX_STEPS=0`) + Persistent Task Memory (`memory.rs`)**: Piggybacks `plan`, `completed`, `notes`, `current_focus`, `next_up`, and `progress` deltas on normal action JSON (zero extra API calls).
- **Self-Evolving ACE Playbook (`playbook.rs` -> `playbook.md`)**: App-scoped retrieval (`GENERAL` + active app section) plus non-blocking post-run Reflector + Curator learning.
- **Optional Dual-Model Planner (`PHANTOM_PLANNER_MODEL`)**: Automatically engages a stronger planner model on Step 1, `idle_streak >= 2`, or 2+ consecutive errors when configured.
- **Editable User Rules (`rules.md`) & Permanent Run Logs (`logs/run_<id>.json`)**: Live-editable rules in Settings, plus full per-run JSON logs and rolling 30-PNG trace captures.

---

## Quick Start

```powershell
# 1. Clone the repository
git clone https://github.com/Aboodseada1/Phantom.git
cd Phantom

# 2. Configure your OpenAI-compatible Vision LLM API
Copy-Item .env.example .env
# Edit .env (or configure inside Phantom -> Settings)

# 3. Install frontend dependencies
npm install

# 4. Run in development mode (hot-reload UI + Rust backend)
npm run tauri dev

# 5. Build standalone release executable (embeds dist/ inside phantom.exe)
npx tauri build --no-bundle

# 6. Launch standalone app
.\src-tauri\target\release\phantom.exe

# 7. Run Rust unit & integration test suite
Set-Location src-tauri
cargo test -- --nocapture
```

---

## Configuration (`.env`)

Copy [.env.example](.env.example) to `.env` (or configure directly in **Phantom -> Settings**). `.env` is git-ignored and never committed.

| Variable | Default | Description |
|---|---|---|
| `PHANTOM_API_BASE` | `https://aaseada.com/api/v1` | Any OpenAI-compatible API base URL (OpenRouter, Groq, OpenAI, local Ollama/vLLM, etc.) |
| `PHANTOM_API_KEY` | *(required)* | Bearer API key |
| `PHANTOM_MODEL` | `qwen/qwen3.8-27b` | Primary vision-capable model ID |
| `PHANTOM_PLANNER_MODEL` | *(empty)* | Optional stronger model for Step 1, `idle_streak >= 2`, or 2+ errors |
| `PHANTOM_VISION` | `auto` | `auto` \| `on` \| `off` (attach annotated screenshots) |
| `PHANTOM_DETECT` | `auto` | `auto` (3-layer fallback) \| `always` (UIA+OCR+Icons) \| `off` (UIA only) |
| `PHANTOM_TOKEN_MODE` | `balanced` | `eco` (960 px, 50 elems) \| `balanced` (1152 px, 75 elems) \| `high` (1440 px, 120 elems) |
| `PHANTOM_MAX_STEPS` | `0` | `0` = Unlimited until goal completes, or `1..10000` |
| `PHANTOM_ACE` | `true` | Enable non-blocking post-run ACE Playbook learning |

---

## Project Structure

```text
Phantom/
├── assets/brand/              # Official logos, GitHub banners (dark/light), social card, footers, design tokens
├── .github/                   # Bug report, feature request, and PR templates
├── src-tauri/
│   ├── Cargo.toml             # Rust deps (tauri 2, windows 0.58, ort, reqwest, image, ab_glyph, zip)
│   ├── tauri.conf.json        # Main desktop window + click-through capture-excluded HUD window
│   ├── icons/                 # Multi-size Windows .ico & PNG icons built from official Phantom mark
│   └── src/
│       ├── lib.rs             # Tauri commands, Win32 HUD lifecycle, zero-ghost shutdown, Run as Admin
│       ├── main.rs            # Binary entrypoint
│       ├── device.rs          # Cross-platform cached DeviceProfile (OS, CPU, RAM, GPU, displays)
│       ├── hands.rs           # DPI=2, native-Hz Bezier motion, hardware SendInput drag, Esc switch
│       ├── capture.rs         # Multi-monitor GDI BitBlt, 0..1000 ruler grid, ab_glyph boxes, click dots
│       ├── eyes.rs            # Layer 1 UIA (native COM filter + ValuePattern), Taskbar, raw_thumb, read_page
│       ├── vision.rs          # Layer 2 WinRT OCR (menu-bar word splitting) || Layer 3 OmniParser ONNX
│       ├── tools.rs           # 15 native tools (OS windows, shell, web, zip, .docx, .pdf, .mid, screenshot)
│       ├── brain.rs           # LLM client, strict vision guard, QA verifier, visual diff, RunLogger
│       ├── memory.rs          # Persistent long-horizon TaskMemory
│       └── playbook.rs        # Native Rust ACE Playbook (app-scoped retrieval + post-run Reflector)
├── src/
│   ├── App.tsx                # Control Center UI (Goal, Live Feed, Vision/Controls/Memory/Click, Settings)
│   ├── Hud.tsx                # Zero-dimming perimeter aura + bottom-right auto-transparent animated status pill
│   ├── types.ts               # Shared TypeScript interfaces
│   └── styles.css             # Tailwind v4 theme + GPU-composited HUD animations
├── rules.md                   # Editable user rules loaded fresh on every run
├── playbook.md                # Self-evolving ACE learned playbook
├── ARCHITECTURE.md            # Deep technical architecture, IPC contract, and memory bounds
├── BRAND_KIT.md               # Official visual identity, palette, logo usage, and asset specs
├── CHANGELOG.md               # Complete step-by-step release history
├── CONTRIBUTING.md            # Contributor guide & cross-platform porting roadmap
├── SECURITY.md                # Safety controls & vulnerability disclosure
└── LICENSE                    # MIT License
```

---

## Roadmap (Community & Forks Welcome!)

| Milestone | Status | Notes |
|---|---|---|
| Native Rust + Tauri 2 Windows 11 Engine | **Shipped** | DPI=2, native-Hz Bezier hands, hardware `SendInput` drag, zero-ghost exit |
| 3-Layer Vision (UIA + WinRT OCR + OmniParser v2) | **Shipped** | Native COM filter, menu-bar word splitting, `0..1000` grid |
| 15 Native Tools (`.docx`, `.pdf`, `.mid`, shell, web, zip, screenshot) | **Shipped** | Pure Rust with safety guardrails and unit tests |
| Verification Loop (`observe/check`, Visual Diff, QA Verifier, ACE) | **Shipped** | Plus strict blind-model guard and optional `planner_model` |
| macOS Native Backend (`CGEvent`, `AXUIElement`, Apple Vision) | **Help Wanted** | Isolated OS traits ready in `device.rs` / `hands.rs` / `eyes.rs` |
| Linux Native Backend (Wayland/X11, `AT-SPI2`, PipeWire) | **Help Wanted** | Isolated OS traits ready in `device.rs` / `hands.rs` / `eyes.rs` |
| Office Expansion (`create_xlsx`, `create_pptx`) & Media (`ffmpeg`) | **Planned** | Great first PRs inside `src-tauri/src/tools.rs` |
| Plugin / MCP Tool Registry | **Planned** | Community-contributed native & external tool packs |

See [CONTRIBUTING.md](CONTRIBUTING.md) to get started, or open a fork and build your own custom workflows!

---

## Runtime Folders & Files (Git-Ignored)

- `.env` - Local API credentials & settings.
- `device.json` - Cached host OS, CPU, RAM, GPU, and display specs.
- `logs/` - Permanent `run_<id>.json` traces, `latest.log`, `latest.json`, and rolling 30 screenshots in `last_run/`.
- `memory/` - `latest_memory.json` and per-run `task_<id>.json`.
- `debug/` - `annotated.png`, `last_click.png`, `click_###.png`.
- `models/` - Optional Layer 3 `omniparser_v2_icon_detect.onnx`.

---

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/github-footer-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/github-footer-light.png" />
    <img alt="Phantom Open-Source Footer" src="assets/brand/github-footer-dark.png" width="100%" />
  </picture>
</p>
