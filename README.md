# Phantom

**Phantom** is a native **Rust + Tauri 2** autonomous desktop agent (Windows 11 first, structured for Linux & macOS expansion) that visibly controls your real mouse and keyboard — gliding along smooth Cubic Bézier curves at your monitor's native refresh rate — to execute both quick tasks and multi-hour workflows.

---

## Complete Feature Reference

### 1. Device Profiling (`device.rs` → `device.json`)
- Runs **once on first startup** (and on-demand via **Settings → Re-scan**) and caches specs locally in `device.json` (git-ignored):
  - OS & build number (e.g. `Windows 11 (Build 26300)`), CPU architecture (`x86_64` / `aarch64`), CPU model & thread count, total RAM (GB), discrete/primary GPU name, and **all connected displays** (resolution, virtual desktop offsets, and native refresh rate).
- **Zero hardcoded display specs**: adapts automatically to 60 Hz, 75 Hz, 120 Hz, 144 Hz, 165 Hz, 240 Hz, or 360 Hz displays.
- Injects a 1-line `## Host Device Environment` summary into the LLM prompt so Phantom always knows what OS, resolution, and hardware it is running on.

### 2. Native-Hz Cubic Bézier Hands (`hands.rs`)
- **DPI Awareness**: Calls `SetProcessDpiAwareness(2)` (`PROCESS_PER_MONITOR_DPI_AWARE`) at startup so screen, UIA, GDI, and cursor coordinates are 1:1 physical pixels.
- **High-Precision Frame Pacing**: Reads `primary_refresh_hz` from `DeviceProfile`, temporarily enables 1 ms Win32 multimedia timer resolution (`timeBeginPeriod(1)` via an RAII guard), and uses a hybrid sleep + spin-wait loop for smooth motion on high-refresh monitors.
- **Organic Motion**: Glides along a gentle distance-scaled Cubic Bézier arc (`0..22 px`) with C²-continuous quintic smootherstep easing (`6t⁵ - 15t⁴ + 10t³`) and adaptive duration (`0.18s–0.42s`).
- **Full Human Input Suite**:
  - `click`, `double_click`, `triple_click`, `right_click`, `middle_click` — 55 ms press hold so Chromium/React/Electron never drops synthetic clicks; all support optional `"modifiers": ["ctrl" | "shift" | "alt"]`.
  - `hover` — glides without clicking to reveal hover menus/tooltips.
  - `drag` — smooth glide to start → 75 ms press & hold (`left`/`right`/`middle` + optional modifiers) → native-Hz hardware `SendInput` (`MOUSEEVENTF_MOVE | ABSOLUTE | VIRTUALDESK`) drag across any resolution/multi-monitor virtual desktop (fixes Windows 11 `Snipping Tool Overlay` & DAW/canvas drags) → guaranteed release even if aborted mid-drag.
  - `scroll` — vertical (`clicks`) and horizontal (`h_clicks` via `MOUSEEVENTF_HWHEEL`), automatically clamping scroll position inside the content area (below browser tabs) and settling 240 ms after smooth-scroll.
  - `type_text` — full UTF-16 `SendInput` (`KEYEVENTF_UNICODE`), atomic optional target `id` (click + type + optional `press_enter`), smart single-line auto-`Ctrl+A` (on compact single-line `Edit` inputs `<= 52 px` like Photoshop Width/Height, Address/Search/File Name bars, or `"clear": true` — **never** wipes multi-line editors like Microsoft Word, Notepad, or Notion), and automatic Win32 `CF_UNICODETEXT` clipboard paste (`Ctrl+V`) for long text (>60 chars or `"paste": true`).
  - `press_key` — single keys and combos (`win+r`, `ctrl+t`, `ctrl+w`, `ctrl+alt+1`, etc.) with optional `"repeat": N` (1–20).
- **Safety & Protection**:
  - Global `Esc` kill switch (Win32 `GetAsyncKeyState(VK_ESCAPE)` polling every 15 ms, cancels mid-glide, mid-sleep, and mid-LLM HTTP call via `tokio::select!`; suppresses self-trigger when Phantom intentionally sends `escape`).
  - Top-left `(0, 0)` corner `FAILSAFE`.
  - **UIPI Blocked-Move Detection**: If `SetCursorPos` fails to move the cursor >4 px on a >45 px glide, immediately aborts with `BlockedByElevation` instead of burning tokens.
  - **Resolution-Independent `0..1000` Coordinate System (`capture.rs`, `brain.rs`)**:
  - Works identically on **any display & any resolution** (`720p`, `1080p`, `1440p`, `4K`, ultrawide, and negative-offset multi-monitor setups!).
  - Draws subtle sky-cyan `100..900` dotted gridlines and dark-pill edge rulers onto every annotated screenshot, with box thickness and label font size scaled proportionally to screen dimensions.
  - Annotates every UI element in the prompt with its normalized monitor center `@(nx,ny)` (`0..1000`) and resolves `nx`/`ny` (and `from_nx`/`from_ny` → `to_nx`/`to_ny` for drags) dynamically into exact physical screen pixels using the active monitor's `(left, top, width, height)`.
- **Multi-Action `batch` Macros (`brain.rs`)**:
  - Executes up to **8** rapid clicks, keystrokes, drags, types, or waits in a single LLM turn (with 45 ms pacing, instant `Esc` / `FAILSAFE` abort, and automatic mid-batch abort if the foreground window changes).
- **Structured `Observe → Check → Plan → Expected` Reasoning & Visual Diff (`brain.rs`, `eyes.rs`)**:
  - Every turn outputs `observe`, `check` (did the last action's expected outcome actually happen?), `plan`, `expected`, and `action`.
  - History marks every action as `executed (effect UNVERIFIED); expected: ...` so Phantom never assumes a click worked before verifying the next frame.
  - Compares a 384×216 grayscale thumbnail of the **raw unannotated screenshot** + UI element `kind:name:value` set between steps, injecting `SINCE YOUR LAST ACTION` pixel-change %, added/removed controls, and `idle_streak` warnings (exempting non-GUI tools).
- **Skeptical QA Verifier on `done` (`brain.rs`)**:
  - Before accepting `done`, runs a strict QA verification check (max 2 rejections, skipped on dry run) given the current screenshot, element list, recent step outcomes, Downloads status, and owned windows.
- **Window Ownership Tracking (`brain.rs`)**:
  - Diffs `list_windows()` before/after `launch_app` (with `Esc`-abortable 1.5 s settle) and tracks Phantom-launched windows persistently in `owned_windows` so Phantom closes what it opened without touching user windows.
- **Optional Dual-Model Planner (`PHANTOM_PLANNER_MODEL`)**:
  - Optional stronger planner model in Settings / `.env` automatically engaged on Step 1, when `idle_streak >= 2`, or after 2 consecutive errors (`chat_with_model` override).
- **Strict Blind-Model Proxy-Fallback Guard & Lean Vision Prompt (`brain.rs`)**:
  - Keeps prompts lean (~3.4K–4.5K total tokens in `balanced` mode: `1152 px` JPEG + 75 elements + compact `SYSTEM_PROMPT`, cutting token burn ~45% and staying safely under ~6K per-request vision ceilings on free/rate-limited proxies).
  - If a proxy still rejects an image payload (`"content must be a string"`) or routes to a blind text-only model (`openai/gpt-oss-120b` / `gpt-oss-20b`), Phantom **never silently disables vision** — it auto-trims text, retries up to 5× with abortable backoff, and refuses blind execution if vision does not recover.
  - Automatically flattens nested `"action": {"action": "...", ...}` JSON payloads inside `extract_json()`.

### 3. 3-Layer Hybrid Vision (`capture.rs`, `eyes.rs`, `vision.rs`)
1. **Layer 1 — Win32 UIA (`IUIAutomation`) + Windows 11 Taskbar (~30 ms)**:
   - Uses a native COM `CreatePropertyCondition` + `CreateOrCondition` filter across 15 clickable control types (`Button`, `Edit`, `MenuItem`, `TabItem`, `ListItem`, `CheckBox`, `Hyperlink`, `ComboBox`, `Document`, `DataItem`, `TreeItem`, `SplitButton`, `RadioButton`, `HeaderItem`, `Slider`) with an 800-element traversal cap so heavy multi-page Word/Office documents scan in milliseconds instead of tens of seconds.
   - Always includes taskbar buttons (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`), tagged `[Taskbar]`.
   - Checks `TokenElevation` (`is_window_elevated`), reads current UIA `ValuePattern` text (`val="..."`) on `Edit`/`ComboBox`/`Slider` controls (plus post-typing focused-field readback!), detects active browser loading states (`IDC_WAIT`/`IDC_APPSTARTING` or visible `"Stop"` button), and computes a 384×216 raw grayscale thumbnail for pixel-accurate visual diffing.
   - Provides native `read_page` text extraction (`extract_active_page_text`, up to 3,500 chars) without touching the clipboard.
2. **Layer 2 — Windows 11 Native OCR (`WinRT`, ~50–65 ms offline)**:
   - Uses OS-native `Windows::Media::Ocr::OcrEngine` with explicit `sbmp.Close()` buffer cleanup.
   - Automatically detects horizontal app menu bars in the top 14% of custom-drawn windows (FL Studio, Photoshop, After Effects, Blender, etc.) and splits them into individual clickable `MenuItem` word boxes (`FILE`, `EDIT`, `ADD`, `VIEW`, ...) instead of one merged bar.
3. **Layer 3 — Microsoft OmniParser v2.0 ONNX (`ort`, ~130 ms offline)**:
   - Runs YOLOv8 ONNX (`models/omniparser_v2_icon_detect.onnx`) **in parallel** with WinRT OCR via `std::thread::scope`.
   - Fuses OCR text onto OmniParser button boxes (`[Vision]`), preserves unnamed icon buttons (`[Icon]`), keeps non-numeric unmatched OCR text (`[OCR]`), and deduplicates against UIA via IoU & center-containment.
   - Auto-triggers when active window is elevated, has `< 10` UIA controls, `< 4%` interior area coverage, or `< 5` UIA controls in the content viewport below a 165 px browser toolbar.

### 4. Zero-Dimming Overlay & Bottom-Right Animated Status Pill (`Hud.tsx`, `styles.css`, `lib.rs`)
- **Zero Screen Dimming**: Leaves your desktop at 100% full native brightness (removed the dark vignette), displaying only a razor-thin perimeter edge glow (`16 px`) plus the compact bottom-right animated status pill.
- **Compact Bottom-Right Animated Status Pill** (`bottom-16 right-5`, sitting cleanly above the taskbar on any display/DPI):
  - **Auto-Transparent Execution**: Smoothly fades down to ghost-transparent (`opacity: 0.34`, `scale(0.96)`) while Phantom is actively executing actions (`Doing`), drops to ultra-transparent (`opacity: 0.12`) whenever the cursor moves within 240 px of the pill, and snaps crisp (`opacity: 0.95`) on `Done` / `Failed` / `Stopped` for 1.05 s before hiding.
  - **State-Specific GPU-Composited Animations**:
    - **Scanning (`observing`, cyan)**: Radar sweep arc + expanding ripple ring + glass shimmer sweep.
    - **Thinking (`thinking`, violet)**: Dual counter-rotating neural orbit rings + bouncing 3-dot pulse + live micro equalizer bars.
    - **Verifying (`verifying`, teal)**: QA shield pulse + spinning verification ring + equalizer bars.
    - **Doing (`acting`, amber)**: Fast kinetic energy ring + ripple + lightning glyph + micro equalizer bars.
    - **Done / Failed / Stopped**: Crisp checkmark / cross badge.
- Tracked at your display's native refresh rate (`1000 / primary_refresh_hz` ms).
- 100% click-through (`hud.set_ignore_cursor_events(true)` + `WS_EX_TRANSPARENT`), non-focus-stealing (`WS_EX_NOACTIVATE`), capture-excluded (`WDA_EXCLUDEFROMCAPTURE` — invisible to `BitBlt` screenshots).
- Shrinks to `1×1` when hidden to free the GPU compositor surface, and exits cleanly when the main window closes.

### 5. Native Power Tools Suite (`tools.rs`)
Instead of fighting GUIs for tasks a computer can execute in milliseconds, Phantom ships with **15 pure-Rust native tools** (default output folder `%USERPROFILE%\Desktop\PhantomOutput\`, supporting absolute paths, `%USERPROFILE%`, `~/...`, `Desktop`, `Documents`, `Downloads`, `Pictures`, `Music`, and `Videos`):
- **OS Window, Screenshot & App Control**:
  - `screenshot(path, region)` — captures full screen or any resolution-independent `0..1000` normalized crop `[nx1, ny1, nx2, ny2]` directly to PNG (default `Pictures/Screenshots/phantom_<ts>.png`).
  - `list_windows` — lists all visible top-level windows with titles, process names, and `[ACTIVE]`/`[MINIMIZED]` state.
  - `focus_window(query)` — instantly restores and focuses any open window by title or `.exe` name (using `AttachThreadInput` + `SetForegroundWindow`).
  - `launch_app(target, args)` — launches any installed app, URL, or file via the OS shell.
- **Safe Shell Runner**:
  - `run_command(command, cwd, timeout_secs)` — runs PowerShell (Windows) / `sh` (Unix) with `CREATE_NO_WINDOW`, `Esc` abort, timeout (2–120 s), captured stdout/stderr (up to 6,000 chars), and a destructive-command safety blocklist.
- **Instant Web & Downloads**:
  - `fetch_url(url, max_chars)` — headless HTTP(S) webpage reader that strips scripts/styles/HTML into clean readable text in `< 1 s` (up to 16,000 chars).
  - `download_file(url, path)` — direct HTTP(S) download into `Downloads` (or explicit path) with verified file size.
- **Filesystem & Archives**:
  - `list_dir(path, max_entries)` — lists folders & files with human-readable sizes.
  - `unzip_file(zip_path, dest_dir)` — extracts `.zip` archives natively with Zip Slip path protection.
- **Documents & Publishing**:
  - `write_file(path, content, append)` — creates or appends UTF-8 files (`.md`, `.txt`, `.html`, `.csv`, `.json`, etc.) returning exact byte size, word count, and estimated page count (~350 words/page).
  - `read_file(path, max_chars)` — reads local drafts/files back into the next prompt step (one-shot context, up to 20,000 chars).
  - `create_docx(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` — pure-Rust OOXML `.docx` ZIP builder (cover page, `Heading 1–4`, chapter page breaks, bold/italic/code, lists, callout quotes, styled tables; compiles multi-chapter `.md` files via `source_md`).
  - `create_pdf(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` — publication HTML5 + `@page` print CSS rendered to verified `%PDF-` via headless Edge/Chrome.
  - `open_file(path)` — opens any generated file in its default OS application.
- **Studio Music & DAW Production**:
  - `create_midi(path, bpm, tracks, open_after)` — pure-Rust Standard MIDI File (SMF Format 1, 480 TPQN) multi-track encoder! Supports note names (`"C2"`, `"F#1"`, `"A#4"`) or GM drum MIDI numbers (channel 9), `loop_beats` + `total_beats` auto-tiling for exact durations (e.g. a full 30-second 140 BPM 808 trap beat in 1 step ready to import into FL Studio via `Ctrl+Shift+M` / File → Import → MIDI).

### 6. Long-Horizon Memory, ACE Playbook, Rules & Resilience (`brain.rs`, `memory.rs`, `playbook.rs`)
- **Unlimited Steps by Default (`PHANTOM_MAX_STEPS=0`)**: Runs until the goal is achieved (`"Done in N steps — <summary>"`) or `Esc` is pressed.
- **Persistent Task Memory (`memory.rs` → `memory/latest_memory.json`)**: Piggybacks optional `"memory"` deltas inside normal action JSON (zero extra API calls) tracking `plan`, `completed` milestones, `notes` (research facts), `current_focus`, `next_up`, and `progress` with constant-size context across hundreds/thousands of steps.
- **Self-Evolving ACE Playbook (`playbook.rs` → `playbook.md`)**: Inspired by `ace-agent/ace` (`arXiv:2510.04618`). Injects only `GENERAL` + active app section (~150–250 tokens). After runs with ≥2 steps, a single non-blocking text-only Reflector+Curator call scores `[id]` bullets (`helpful`/`harmful`), applies `ADD`/`UPDATE`/`DELETE` deltas with near-duplicate filtering, and prunes harmful tips.
- **User Rules (`rules.md`)**: Highest-priority user rules loaded fresh on every run and editable in **Settings** (never interfere with user tabs, stay in YOUR newly opened `Ctrl+T` tab even if a similar site is already open in another tab, clean up temporary tabs with `Ctrl+W`, etc.).
- **Downloads Verification (`DownloadsTracker`)**: Snapshots `%USERPROFILE%\Downloads` at run start and reports active `.crdownload`/`.part`/growing or newly completed files every step so Phantom never claims a download succeeded prematurely.
- **Token Saver (`PHANTOM_TOKEN_MODE`)**: `eco` (960 px q65, 85 elements), `balanced` (1280 px q72, 120 elements), `high` (1600 px q82, 180 elements), plus automatic pruning of noisy system tray items & empty containers, live token counter in UI, and exponential-backoff API retries (4 attempts on 429/5xx/network hiccups).
- **Zero-Leak Memory Bounds**: Strips heavy base64 preview images from React feed history (cap 150 items), keeps a rolling window of 30 step PNGs in `logs/last_run/`, compacts old step element samples after 10 steps, and cleanly terminates the process on window close.

---

## Project Structure

```text
Phantom/
├── src-tauri/
│   ├── Cargo.toml             # Rust deps (tauri 2, windows 0.58, ort, reqwest, image, ab_glyph, zip)
│   ├── tauri.conf.json        # Main desktop window + fullscreen transparent spotlight window
│   ├── capabilities/          # Tauri 2 window & event permissions
│   └── src/
│       ├── lib.rs             # Tauri commands, Win32 spotlight HUD, clean exit, Run as Admin
│       ├── main.rs            # Binary entrypoint
│       ├── device.rs          # Cached cross-platform DeviceProfile (OS, CPU, RAM, GPU, displays)
│       ├── hands.rs           # DPI=2, native-Hz Bézier motion, SendInput, UIPI check, Esc switch
│       ├── capture.rs         # Multi-monitor GDI BitBlt capture, ab_glyph boxes, click dots
│       ├── eyes.rs            # Layer 1 UIA (native COM filter) + Taskbar + elevation + loading + read_page
│       ├── vision.rs          # Layer 2 WinRT OCR ∥ Layer 3 OmniParser v2.0 ONNX fusion
│       ├── tools.rs           # Native file, Markdown, Word (.docx OOXML), PDF (headless Edge), & open_file tools
│       ├── brain.rs           # LLM client (retries), DownloadsTracker, loop guard, RunLogger
│       ├── memory.rs          # Persistent long-horizon TaskMemory
│       └── playbook.rs        # Native Rust ACE Playbook (app-scoped retrieval + post-run Reflector)
├── src/
│   ├── App.tsx                # Control center UI (Goal, Live Feed, Vision/Controls/Memory/Click, Settings)
│   ├── Hud.tsx                # Fullscreen dark vignette + live native-Hz mouse spotlight
│   ├── types.ts               # Shared TypeScript interfaces
│   └── styles.css             # Tailwind v4 theme & scrollbar styling
├── rules.md                   # User-editable permanent agent rules
├── playbook.md                # Self-evolving ACE learned playbook
├── .env.example               # Configuration template (copy to .env — never commit .env!)
├── README.md                  # Full user & developer documentation
├── ARCHITECTURE.md            # Technical architecture, IPC commands, events & data flows
├── CHANGELOG.md               # Complete step-by-step history of every feature & fix
└── legacy-py/                 # Archived Stage 1–3 Python prototype (reference only)
```

---

## Configuration (`.env`)

Copy `.env.example` to `.env` (or configure in **Phantom → Settings**):

| Variable | Default | Description |
|---|---|---|
| `PHANTOM_API_BASE` | `https://aaseada.com/api/v1` | OpenAI-compatible API base URL |
| `PHANTOM_API_KEY` | *(required)* | Bearer API key (never committed to Git) |
| `PHANTOM_MODEL` | `qwen/qwen3.8-27b` | Primary VLM/LLM model ID |
| `PHANTOM_PLANNER_MODEL` | *(empty)* | Optional stronger model used on Step 1, `idle_streak >= 2`, or 2+ errors |
| `PHANTOM_VISION` | `auto` | `auto` \| `on` \| `off` (send annotated screenshots to LLM) |
| `PHANTOM_DETECT` | `auto` | `auto` (3-layer fallback) \| `always` (UIA+OCR+Icons) \| `off` (UIA only) |
| `PHANTOM_TOKEN_MODE` | `balanced` | `eco` (960 px) \| `balanced` (1280 px) \| `high` (1600 px) |
| `PHANTOM_MAX_STEPS` | `0` | `0` = Unlimited until goal completes, or `1..10000` |
| `PHANTOM_ACE` | `true` | Enable background post-run ACE Playbook self-learning |

---

## Running & Building

```powershell
# Install frontend dependencies
npm install

# Development mode (hot-reload UI + Rust backend)
npm run tauri dev

# Build standalone release executable (embeds dist/ inside phantom.exe)
npx tauri build --no-bundle

# Run standalone app
.\src-tauri\target\release\phantom.exe

# Run Rust verification suite
Set-Location src-tauri; cargo test -- --nocapture
```

---

## Runtime Folders & Files (Git-Ignored)

- `.env` — Local API credentials & settings.
- `device.json` — Cached host OS, CPU, RAM, GPU, and display specs.
- `logs/` — `latest.log`, `latest.json`, `run_<id>.json`, and rolling last 30 screenshots in `last_run/`.
- `memory/` — `latest_memory.json` and `task_<id>.json`.
- `debug/` — `annotated.png`, `last_click.png`, `click_###.png`.
- `models/` — `omniparser_v2_icon_detect.onnx` (optional Layer 3 icon model).
