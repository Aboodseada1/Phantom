<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/github-banner-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/github-banner-light.png" />
    <img alt="Phantom - Native Rust Autonomous Desktop Agent" src="assets/brand/github-banner-dark.png" width="100%" />
  </picture>
</p>

<h3 align="center">
  Native Rust + Tauri 2 autonomous desktop agent that sees any app, glides your real cursor at native Hz, and completes multi-hour workflows.
</h3>

<p align="center">
  <a href="https://github.com/Aboodseada1/Phantom/releases/latest"><img src="https://img.shields.io/github/v/release/Aboodseada1/Phantom?style=for-the-badge&color=5454CC&label=Download" alt="Latest Release" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-Native%20Engine-0C78E4?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" /></a>
  <a href="https://v2.tauri.app/"><img src="https://img.shields.io/badge/Tauri-2.0-309CA8?style=for-the-badge&logo=tauri&logoColor=white" alt="Tauri 2" /></a>
  <a href="#roadmap"><img src="https://img.shields.io/badge/Windows%2011-x64%20%26%20ARM64-3CC06C?style=for-the-badge&logo=windows&logoColor=white" alt="Windows 11 x64 and ARM64" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-F0A83C?style=for-the-badge" alt="MIT License" /></a>
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-Welcome-F06C54?style=for-the-badge" alt="PRs Welcome" /></a>
</p>

<p align="center">
  <a href="#highlights">Highlights</a> &nbsp;&bull;&nbsp;
  <a href="#what-can-phantom-do">Examples</a> &nbsp;&bull;&nbsp;
  <a href="#how-it-works">Pipeline</a> &nbsp;&bull;&nbsp;
  <a href="#15-native-rust-tools">Native Tools</a> &nbsp;&bull;&nbsp;
  <a href="#quick-start">Quick Start</a> &nbsp;&bull;&nbsp;
  <a href="#roadmap">Roadmap</a> &nbsp;&bull;&nbsp;
  <a href="BRAND_KIT.md">Brand Kit</a>
</p>

<br />

<p align="center">
  <img src="assets/brand/showcase-ui.png" alt="Phantom Control Center UI, Live 3-Layer Vision, Bezier Trajectory, and Bottom-Right Animated Status Pill" width="100%" />
  <br />
  <sub>
    <b>Phantom Control Center</b> &middot; Live 3-layer grounding (red Win32 UIA + orange WinRT OCR / OmniParser v2), resolution-independent <code>0..1000</code> grid, native-Hz Cubic Bezier glide, and zero-dimming bottom-right animated status pill.
  </sub>
</p>

---

## Highlights

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>3-Layer Vision on Any App</h3>
      Combines native Win32 <b>UIA</b> (~30 ms) with parallel offline <b>WinRT OCR</b> + <b>OmniParser v2 ONNX</b> (~130 ms). Works across browsers, Office, Explorer, Photoshop, After Effects, FL Studio, Blender, VMware, and elevated windows.
    </td>
    <td width="50%" valign="top">
      <h3>Native-Hz Cubic Bezier Hands</h3>
      Auto-profiles your display (<b>60 Hz to 360 Hz</b>) and glides your real cursor along organic C2-continuous Cubic Bezier curves using 1 ms timer precision, hardware <code>SendInput</code> drag, and instant <code>Esc</code> abort.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Any Resolution, Any Monitor</h3>
      Maps every UI element and drag onto a resolution-independent <code>0..1000</code> coordinate grid with subtle edge rulers and Per-Monitor DPI Awareness (<code>DPI=2</code>) for 1:1 physical pixel accuracy on 720p to 4K+ displays.
    </td>
    <td width="50%" valign="top">
      <h3>Real Verification, Not Blind Clicking</h3>
      Enforces structured <code>Observe -> Check -> Plan -> Expected</code> reasoning, 384x216 raw-screenshot pixel diffing, UIA <code>ValuePattern</code> typing readback, a skeptical <b>QA Verifier</b> on <code>done</code>, and a strict blind-proxy guard.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Multi-Hour Memory + ACE Learning</h3>
      No forced step ceilings (<code>PHANTOM_MAX_STEPS=0</code>). Persistent <b>Task Memory</b> tracks plans and progress across long tasks, while the built-in <b>ACE Playbook</b> evolves per-app strategies automatically after each run.
    </td>
    <td width="50%" valign="top">
      <h3>Zero-Dimming Animated HUD</h3>
      Leaves your desktop at 100% full brightness. A click-through, capture-excluded bottom-right status pill animates through <code>Scanning</code>, <code>Thinking</code>, <code>Verifying</code>, and turns ghost-transparent while acting or when the cursor approaches.
    </td>
  </tr>
</table>

---

## What Can Phantom Do?

Give Phantom a plain-English mission and watch it combine native speed with visible desktop control:

| You Ask | How Phantom Executes It |
|---|---|
| *"Research the James Webb telescope, write a styled Word report with headings and a table, and open it"* | Fetches sources via headless `fetch_url`, accumulates facts in Task Memory, compiles a native OOXML `.docx` via `create_docx`, launches Word, and verifies visibility. |
| *"Open FL Studio, create a 2-minute dark trap melody at 140 BPM, and import it"* | Generates a 480-TPQN multi-track `.mid` via pure-Rust `create_midi`, splits FL Studio's custom top menu bar via WinRT OCR, and clicks `FILE -> Import -> MIDI file...`. |
| *"Open Photoshop, make a 1080x1080 canvas, and fill the background red"* | Reads existing field values via `ValuePattern`, auto-clears compact inputs cleanly, avoids double-typing width values, and verifies the resulting canvas before completing. |
| *"Take a clean screenshot of the top-right panel and save it to Desktop"* | Captures exact normalized `[nx1, ny1, nx2, ny2]` regions natively via `screenshot` directly to PNG without fighting snipping overlays. |
| *"Switch Windows to dark mode"* | Checks system state first via `run_command` before touching Settings; reports instantly if dark mode is already enabled. |

---

## How It Works

<p align="center">
  <img src="assets/brand/showcase-pipeline.png" alt="Phantom 4-Stage Closed-Loop Architecture Pipeline" width="100%" />
</p>

> [!NOTE]
> Every module runs inside a single compiled Rust binary with zero Python runtime dependency. Read [ARCHITECTURE.md](ARCHITECTURE.md) for the full IPC contract, COM UIA filter internals, and bounded memory guarantees.

---

## 15 Native Rust Tools

Why fight a GUI for 40 steps when native Rust finishes in milliseconds? Phantom uses visual GUI control where apps require it, and switches seamlessly to **15 pure-Rust native tools** whenever direct execution is faster and more reliable:

<p align="center">
  <img src="assets/brand/showcase-tools.png" alt="15 Built-in Pure-Rust Native Tools Bento Grid" width="100%" />
</p>

<details>
<summary><b>Expand complete tool capabilities & safety guardrails</b></summary>

<br />

| Category | Tools | Capabilities & Guardrails |
|---|---|---|
| **OS, Windows & Capture** | `screenshot`, `list_windows`, `focus_window`, `launch_app` | Full or cropped `0..1000` PNG capture; native-app-first window focus (prefers `Notion.exe` over a Chrome tab); `shell:AppsFolder\<AppID>` launching; persistent `owned_windows` cleanup tracking |
| **Safe Shell** | `run_command` | Hidden PowerShell (`CREATE_NO_WINDOW`) / `sh`, 2-120 s timeout, instant `Esc` abort, 6,000-char stdout/stderr capture, destructive-command blocklist |
| **Web & Downloads** | `fetch_url`, `download_file` | Headless HTML-to-clean-text extraction (`< 1 s`) and verified HTTP(S) downloads straight to disk |
| **Files & Archives** | `list_dir`, `unzip_file`, `write_file`, `read_file`, `open_file` | UTF-8 create/append with live word & page telemetry, Zip Slip-safe extraction, home-folder shortcuts (`Desktop`, `Downloads`, `Documents`, `Pictures`, `%USERPROFILE%`, `~`) |
| **Office Publishing** | `create_docx`, `create_pdf` | Pure-Rust OOXML `.docx` builder (cover page, `Heading 1-4`, styled tables, callouts, code blocks, chapter breaks, `source_md` compilation) & headless Edge/Chrome PDF print |
| **Studio Music / DAW** | `create_midi` | Pure-Rust SMF Format 1 (480 TPQN) multi-track `.mid` generator with note names (`"C2"`, `"F#1"`), GM drum channel 9, and `loop_beats`/`total_beats` auto-tiling |

</details>

---

## Quick Start

### Option 1: Portable Zip (No Build Required)

Download the latest zero-installer portable archive from **[GitHub Releases](https://github.com/Aboodseada1/Phantom/releases/latest)**:

- **`Phantom-<version>-windows-x64-portable.zip`** for standard 64-bit Intel & AMD Windows 11 PCs (`x86_64`)
- **`Phantom-<version>-windows-arm64-portable.zip`** for Snapdragon X / Windows on ARM64 PCs (`aarch64`)

Extract the entire folder anywhere, double-click `phantom.exe`, open **Settings** to enter your API key, and click **Save**. Every config, log, and memory file stays right inside the extracted folder.

### Option 2: Build From Source

**Prerequisites:** Windows 11 (`x86_64` or `aarch64`), Rust stable (`rustup`), Node.js 20+, and any OpenAI-compatible Vision LLM API key.

```powershell
# 1. Clone and configure your Vision LLM endpoint
git clone https://github.com/Aboodseada1/Phantom.git
cd Phantom
Copy-Item .env.example .env

# 2. Install frontend dependencies & launch in dev mode
npm install
npm run tauri dev
```

<details>
<summary><b>Build standalone release binary, portable zip & run Rust tests</b></summary>

```powershell
# Compile standalone executable (embeds React frontend inside phantom.exe)
npx tauri build --no-bundle

# Package verified portable zip (with PE arch check + matching MSVC CRT DLLs)
.\scripts\package-portable.ps1 -Arch x64 -Version v1.0.0 -BinaryPath .\src-tauri\target\release\phantom.exe

# Run full Rust unit & integration test suite
Set-Location src-tauri
cargo test -- --nocapture
```

</details>

> [!TIP]
> **Bring Your Own Model**: Point `PHANTOM_API_BASE` at any OpenAI-compatible vision endpoint (OpenRouter, Gemini, OpenAI, Groq, vLLM, or local Ollama). Optionally set `PHANTOM_PLANNER_MODEL` to engage a stronger reasoning model automatically on Step 1 or whenever Phantom gets stuck.

---

## Technical Reference

<details>
<summary><b>Deep-Dive: Subsystems (Device Profiler, Hands, Vision, HUD, Brain & Safety)</b></summary>

<br />

- **Cross-Platform Device Profiler (`device.rs` -> `device.json`)**: Runs once on startup (or via **Settings -> Re-scan**) to cache OS build, CPU architecture/model/threads, total RAM, GPU, and every connected monitor's resolution, virtual desktop offset, and native refresh rate (`60 Hz-360 Hz`). Injects a 1-line `## Host Device Environment` summary into every LLM run.
- **Full Human Input Suite (`hands.rs`)**: `click`, `double_click`, `triple_click`, `right_click`, `middle_click` (55 ms press hold + optional `ctrl`/`shift`/`alt` modifiers), `hover`, hardware `SendInput(MOUSEEVENTF_MOVE | ABSOLUTE | VIRTUALDESK)` `drag` across multi-monitor virtual desktops, vertical & horizontal `scroll`, full UTF-16 `type_text` with smart single-line compact `Edit` (`<= 52 px`) auto-clear, and `press_key` with repeat counts.
- **Safety & Elevation Protection**: 15 ms global `Esc` kill switch (`GetAsyncKeyState(VK_ESCAPE)`) aborting mid-glide, mid-drag, mid-command, and mid-HTTP call via `tokio::select!`; top-left `(0, 0)` corner `FAILSAFE`; UIPI blocked-move detection with a 1-click **Run as Admin** relaunch (`ShellExecuteW("runas")`); zero-ghost process teardown (`shutdown_cleanly` + 350 ms exit failsafe).
- **3-Layer Hybrid Vision (`capture.rs`, `eyes.rs`, `vision.rs`)**:
  1. **Layer 1 - Win32 UIA + Taskbar**: Native COM `CreatePropertyCondition` / `CreateOrCondition` tree filter across 15 control types (800-element cap), always inspects taskbar buttons (`[Taskbar]`), reads `ValuePattern` (`val="..."`), extracts clipboard-free `read_page` text, and computes a 384x216 raw grayscale diff thumbnail.
  2. **Layer 2 - Windows 11 WinRT OCR**: Offline OS OCR (`~50-65 ms`) with automatic top-14% horizontal menu-bar word splitting for custom-drawn creative apps (`FILE`, `EDIT`, `ADD`, `VIEW`, ...).
  3. **Layer 3 - Microsoft OmniParser v2.0 ONNX**: Runs YOLOv8 ONNX (`models/omniparser_v2_icon_detect.onnx`) in parallel with WinRT OCR via `std::thread::scope`, fusing text onto icon boxes and deduplicating against UIA.
- **Verification & Self-Learning (`brain.rs`, `memory.rs`, `playbook.rs`)**: Honest `executed (effect UNVERIFIED)` step history, raw pixel diff + UI diff + `idle_streak` alerts, auto-flattening of nested action JSON, 8-step `batch` cap with foreground-window-change abort, skeptical QA Verifier on `done`, lean ~3.4K-4.5K token vision budget, live-editable `rules.md`, permanent `logs/run_<id>.json`, and post-run ACE Playbook learning (`playbook.md`).

</details>

<details>
<summary><b>Configuration Reference (.env & Settings UI)</b></summary>

<br />

Copy [.env.example](.env.example) to `.env` or edit live inside **Phantom -> Settings** (`.env` is git-ignored):

| Variable | Default | Description |
|---|---|---|
| `PHANTOM_API_BASE` | `https://aaseada.com/api/v1` | Any OpenAI-compatible API base URL |
| `PHANTOM_API_KEY` | *(required)* | Bearer API key |
| `PHANTOM_MODEL` | `qwen/qwen3.8-27b` | Primary vision-capable model ID |
| `PHANTOM_PLANNER_MODEL` | *(empty)* | Optional stronger model for Step 1, `idle_streak >= 2`, or 2+ errors |
| `PHANTOM_VISION` | `auto` | `auto` \| `on` \| `off` (attach annotated screenshots) |
| `PHANTOM_DETECT` | `auto` | `auto` (3-layer fallback) \| `always` (UIA+OCR+Icons) \| `off` (UIA only) |
| `PHANTOM_TOKEN_MODE` | `balanced` | `eco` (960 px, 50 elems) \| `balanced` (1152 px, 75 elems) \| `high` (1440 px, 120 elems) |
| `PHANTOM_EXEC_MODE` | `human` | `human` (visible mouse/taskbar/Start GUI control) \| `hybrid` (enables shell/CLI & headless web tools) |
| `PHANTOM_MAX_STEPS` | `0` | `0` = Unlimited until goal completes, or `1..10000` |
| `PHANTOM_ACE` | `true` | Enable non-blocking post-run ACE Playbook learning |

</details>

<details>
<summary><b>Project Structure & Git-Ignored Runtime Folders</b></summary>

```text
Phantom/
├── assets/brand/              # Official logos, banners (dark/light), showcase graphics, design tokens
├── .github/                   # Bug report, feature request, and PR templates
├── src-tauri/
│   ├── Cargo.toml             # Rust deps (tauri 2, windows 0.58, ort, reqwest, image, ab_glyph, zip)
│   ├── tauri.conf.json        # Main desktop window + click-through capture-excluded HUD window
│   ├── icons/                 # Multi-size Windows .ico & PNG icons
│   └── src/
│       ├── lib.rs             # Tauri commands, Win32 HUD lifecycle, zero-ghost shutdown, Run as Admin
│       ├── device.rs          # Cross-platform cached DeviceProfile (OS, CPU, RAM, GPU, displays)
│       ├── hands.rs           # DPI=2, native-Hz Bezier motion, hardware SendInput drag, Esc switch
│       ├── capture.rs         # Multi-monitor GDI BitBlt, 0..1000 ruler grid, ab_glyph boxes, click dots
│       ├── eyes.rs            # Layer 1 UIA (native COM filter + ValuePattern), Taskbar, raw_thumb
│       ├── vision.rs          # Layer 2 WinRT OCR (menu-bar word splitting) || Layer 3 OmniParser ONNX
│       ├── tools.rs           # 15 pure-Rust native tools (OS, shell, web, zip, .docx, .pdf, .mid, screenshot)
│       ├── brain.rs           # LLM client, strict vision guard, QA verifier, visual diff, RunLogger
│       ├── memory.rs          # Persistent long-horizon TaskMemory
│       └── playbook.rs        # Native Rust ACE Playbook (app-scoped retrieval + post-run Reflector)
├── src/
│   ├── App.tsx                # Control Center UI (Goal, Live Feed, Vision/Controls/Memory/Click, Settings)
│   ├── Hud.tsx                # Zero-dimming perimeter aura + bottom-right auto-transparent animated pill
│   ├── types.ts               # Shared TypeScript interfaces
│   └── styles.css             # Tailwind v4 theme + GPU-composited HUD animations
├── rules.md                   # Editable user rules loaded fresh on every run
├── playbook.md                # Self-evolving ACE learned playbook
├── ARCHITECTURE.md            # Deep technical architecture & IPC contract
├── BRAND_KIT.md               # Official visual identity, palette & logo usage rules
├── CHANGELOG.md               # Complete release history
├── CONTRIBUTING.md            # Contributor guide & macOS/Linux porting roadmap
├── SECURITY.md                # Safety controls & vulnerability disclosure
└── LICENSE                    # MIT License
```

**Runtime folders (git-ignored):** `.env` (API credentials), `device.json` (cached hardware profile), `logs/` (`run_<id>.json`, `latest.log`, rolling 30 PNGs in `last_run/`), `memory/` (`latest_memory.json`, `task_<id>.json`), `debug/` (`annotated.png`, `last_click.png`), `models/` (optional `omniparser_v2_icon_detect.onnx`).

</details>

---

## Roadmap

Phantom is built to be forked, extended, and ported across operating systems. Contributions are welcome across the stack:

| Milestone | Status | Details |
|---|---|---|
| Windows 11 Native Engine (Rust + Tauri 2) | **Shipped** | DPI=2, native-Hz Bezier hands, hardware `SendInput` drag, zero-ghost exit |
| 3-Layer Hybrid Vision (UIA + WinRT OCR + OmniParser v2) | **Shipped** | Native COM filter, menu-bar word splitting, `0..1000` grid |
| 15 Pure-Rust Native Tools | **Shipped** | `.docx`, `.pdf`, `.mid`, shell, web, zip, screenshot, window ownership |
| Closed-Loop Verification + ACE Self-Learning | **Shipped** | Raw visual diff, `ValuePattern` readback, QA Verifier, dual-model planner |
| **macOS Backend** (`CGEvent`, `AXUIElement`, Apple Vision) | **Help Wanted** | Isolated OS traits ready in `device.rs`, `hands.rs`, `eyes.rs` |
| **Linux Backend** (Wayland/X11, `AT-SPI2`, PipeWire) | **Help Wanted** | Isolated OS traits ready in `device.rs`, `hands.rs`, `eyes.rs` |
| Office & Media Tools (`create_xlsx`, `create_pptx`, `ffmpeg`) | **Planned** | Great first PRs inside `src-tauri/src/tools.rs` |
| Plugin / MCP External Tool Registry | **Planned** | Community-contributed native & external tool packs |

Read [CONTRIBUTING.md](CONTRIBUTING.md) to pick up an issue, explore [BRAND_KIT.md](BRAND_KIT.md) for logos and tokens, or check [CHANGELOG.md](CHANGELOG.md) for the full engineering log.

---

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/github-footer-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/github-footer-light.png" />
    <img alt="Phantom Open-Source Footer" src="assets/brand/github-footer-dark.png" width="100%" />
  </picture>
</p>
