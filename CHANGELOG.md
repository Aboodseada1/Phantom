# Phantom Changelog

Complete step-by-step log of every stage, architectural upgrade, and bug fix built into Phantom.

---

## [v1.0.4] - Always-Visible Taskbar Prompt Section, Start Search Timing & Oscillation Loop Guard
- **Always-Visible `[Taskbar]` Section (`src-tauri/src/brain.rs`)**:
  - Updated `build_user_prompt()` to split active-window elements and `[Taskbar]` elements so heavy windows (e.g. Chrome with 150+ UIA controls) never truncate `Start`, `Google Chrome`, `File Explorer`, or pinned/running taskbar icons out of the LLM prompt (verified by `test_taskbar_never_truncated_in_heavy_window_prompt`).
- **Windows 11 Start / SearchHost Timing (`src-tauri/src/brain.rs`)**:
  - Added abortable settle delays when clicking `Start` / pressing `win` (450 ms), clicking Start's search pill (400 ms, skipping `ctrl+a` inside Start/Search), and after typing in Start/Search (650 ms settle for `press_enter: false`, 850 ms before Enter for `press_enter: true`) so Windows Search populates real app results instead of prematurely launching a default pinned app.
  - Updated `SYSTEM_PROMPT_HUMAN` Rule 2 to type app names directly into Start with `"press_enter": false` and click the visible matching App result with the mouse.
- **2-Step Oscillation Loop Detector (`src-tauri/src/brain.rs`)**:
  - Tracks normalized `(window_title, action_key)` signatures over the last 4 steps so bouncing cycles (e.g. `Search -> XBOX -> Search -> XBOX` with changing OCR element IDs) trigger `OSCILLATION LOOP DETECTED` and immediately engage `planner_model`.

## [v1.0.3] - Default Human GUI Mode (Visible Mouse & Taskbar-First Control) + Hybrid Mode Toggle
- **First-Class Execution Mode (`PHANTOM_EXEC_MODE=human|hybrid` in `brain.rs`, `App.tsx`, `types.ts`, `.env.example`)**:
  - Added **`Human GUI` mode as the default**, stripping and runtime-blocking headless CLI/shell bypass tools (`run_command`, `launch_app`, `fetch_url`, `download_file`, `focus_window`, `list_windows`) so Phantom visibly glides the real cursor to `[Taskbar]` icons, the Windows `Start` button, menus, tabs, and app buttons like a real human.
  - Added a live **`Mode: Human GUI` | `Mode: Hybrid (+Shell)`** selector directly in the Control Center bar for users who explicitly want headless shell/CLI speed on bulk workflows.
  - Updated starter `playbook.md` tips to reinforce taskbar-first / Start-menu clicking and clicking `Close (X)` instead of shell URIs.

## [v1.0.2] - Verified Tool History, Low-Reasoning GPT-5 Accuracy & Explicit GUI-App Execution
- **Fixed Native Tool Self-Gaslighting Loop (`src-tauri/src/brain.rs`)**:
  - Separated deterministic native tools (`write_file`, `run_command`, `read_file`, `list_dir`, `list_windows`, `fetch_url`, `download_file`, `unzip_file`, `create_docx`, `create_pdf`, `create_midi`, `screenshot`, `read_page`) from GUI actions in step history: native tools now record compact inline output snippets (`compact_tool_snippet()`) with `-> VERIFIED OK: ...` instead of `effect UNVERIFIED until you check the next screenshot`, stopping models from staring at an unchanged browser window and endlessly redoing already-completed file/command steps.
- **GPT-5 Low Reasoning & Schema Reliability (`src-tauri/src/brain.rs`, `src-tauri/src/tools.rs`)**:
  - Enabled `"reasoning_effort": "low"` (`max_completion_tokens: 1800`, default temperature) for `gpt-5*` / `o3*` / `o4*` models (verified ~1.05 s, ~23 reasoning tokens on `gpt-5.4-mini`) to eliminate missing-field JSON truncation (`{"action":"run_command"}` / `{"action":"launch_app"}`), plus self-healing HTTP 400 fallback for proxies that reject `reasoning_effort`.
  - Added copy-paste field templates to missing-parameter errors in `tools.rs` and windowed error escalation (`2+` errors in last 4 steps) so `planner_model` catches alternating `ERROR -> OK -> ERROR` loops.
- **Explicit GUI-App Fidelity (`src-tauri/src/brain.rs`)**:
  - Updated `SYSTEM_PROMPT` Rule 3 so whenever a user explicitly requests an application or GUI workflow (Settings, File Explorer, Calculator, Notepad, Chrome, Word), Phantom visibly opens and interacts with that real application via mouse and keyboard instead of silently bypassing it with `run_command`.

## [v1.0.1] - OpenAI GPT-5 / o-Series Compatibility & Multi-Provider Vision Detection
- **GPT-5 & o-Series Parameter Support (`src-tauri/src/brain.rs`)**:
  - Added `build_chat_payload()` to automatically send `max_completion_tokens` (1600) for `gpt-5*` (`gpt-5.4-mini`, `gpt-5.4`, `gpt-5.4-nano`, `gpt-5.2`, `gpt-5.1`, `gpt-5`) and `o1*`/`o3*`/`o4*` models while preserving `max_tokens` (950) for classic OpenAI-compatible endpoints (`gpt-4.1-mini`, Qwen, Groq, Ollama, vLLM), and omitting `temperature: 0.0` for fixed-temperature o-series reasoning models.
  - Added self-healing HTTP 400 adaptation inside `LlmClient::chat_with_model()` that automatically swaps `max_tokens` -> `max_completion_tokens` or drops unsupported `temperature` parameters on future models without aborting the run.
- **Broad Vision Model Detection & Settings Picker Ordering (`src-tauri/src/brain.rs`)**:
  - Added `is_vision_model_id()` covering OpenAI (`gpt-5*`, `gpt-4.1*`, `gpt-4o*`, `o1*`, `o3*`, `o4-mini*` while excluding audio/realtime/tts/embedding/moderation models), Anthropic (`claude-3*`/`claude-4*`), Google (`gemini-*`), and open vision models, and sorted `VISION` models to the top of the Settings **Fetch Models** dropdown.
  - Added unit test `test_openai_gpt5_payload_and_vision_detection` (7/7 passing).

## [v1.0.0] - Official Brand Kit, App Icons & Open-Source Community Launch
- **Official Brand Kit (`BRAND_KIT.md`, `assets/brand/`)**:
  - Studied `phantom-logo.png` (prismatic 3D infinity ribbon + precision cursor arrow) and sampled its exact 7-color prism palette (`#0C78E4`, `#309CA8`, `#3CC06C`, `#F0A83C`, `#F06C54`, `#5454CC`, `#181818`).
  - Generated halo-free transparent light & dark logos (`phantom-logo.png`, `phantom-logo-dark.png`, `phantom-mark-light.png`, `phantom-mark-dark.png`), a 4x-supersampled squircle app icon (`phantom-app-icon-512.png`), synced desktop app icons (`src-tauri/icons/*`), and embedded the official mark inside the React title bar (`src/App.tsx`).
  - Rendered 2x-DPI GitHub brand visuals: auto-switching dark/light hero banners (`github-banner-dark.png`, `github-banner-light.png`, `1280x420`), Open Graph Social Preview card (`social-preview.png`, `1280x640`), dark/light README footers (`github-footer-dark.png`, `github-footer-light.png`, `1280x140`), visual palette specimen (`color-palette.png`, `1280x440`), and three README product visuals (`showcase-ui.png`, `showcase-pipeline.png`, `showcase-tools.png`).
  - Published machine-readable design tokens (`assets/brand/design-tokens.json`, `assets/brand/design-tokens.css`) and full usage guidelines (`BRAND_KIT.md`).
- **Portable Windows Releases (x64 & ARM64)**:
  - Hardened `project_root()` in `src-tauri/src/lib.rs` with `resolve_project_root_from()` so portable `phantom.exe` builds always anchor `.env`, `device.json`, `rules.md`, `playbook.md`, `logs/`, `memory/`, and `models/` beside the executable (even when launched from an unrelated working directory or shortcut), verified by `test_portable_and_dev_project_root`.
  - Updated `DeviceProfile` in `src-tauri/src/device.rs` to validate architecture parity (`x86_64` vs `aarch64`) on cache load and detect Qualcomm Adreno and Intel Arc GPUs.
  - Added `scripts/package-portable.ps1` (verifies PE machine header `0x8664`/`0xAA64`, bundles matching-architecture app-local MSVC CRT DLLs, writes POSIX-path portable zips, and checks SHA-256) and `.github/workflows/release.yml` for native `windows-latest` (x64) and `windows-11-arm` (ARM64) test, build, and GitHub Release publishing.
- **Open-Source Community Suite**:
  - Added `LICENSE` (MIT), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, and `.github/` bug report, feature request, and pull request templates.
  - Upgraded `README.md` with theme-aware `<picture>` hero & footer banners, `for-the-badge` Shields.io badges, full-width product UI, 4-stage pipeline, and 15-tool Bento showcase graphics, scannable feature cards, real-world workflow examples, collapsible technical deep-dives, and cross-platform contributor roadmap.

## [v0.9.2] - Fixed Vision Ceiling Downgrade Loop, Nested Action Unwrapping & Zero Screen Dimming
- **Fixed 100% Blind-Proxy Loop (`brain.rs`)**:
  - Diagnosed why `aaseada.com` routed every step of long prompts to blind `openai/gpt-oss-120b`: `qwen/qwen3.8-27b` on that proxy has a ~6,000-token per-request vision ceiling; crossing it caused HTTP 400 `"content must be a string"`, which previously triggered `self.vision_supported = false` permanently for the entire run!
  - Compressed `SYSTEM_PROMPT` (~60% fewer tokens, zero lost rules/tools), tuned `image_budget()` (`balanced`: 1152 px JPEG + 75 elements, `eco`: 960 px + 50, `high`: 1440 px + 120), capped `last_read_text` injection at 2,400 chars, and set `max_tokens: 950` - keeping every turn safely at ~3.4K–4.5K tokens with full vision (~45% token savings!).
  - Hardened `"content must be a string"` handling when `expecting_vision == true`: never silently kills `vision_supported`; instead trims user text (`shrink_user_text_in_payload`) and retries WITH the screenshot intact.
- **Auto-Unwrap Nested Action JSON (`brain.rs`)**:
  - Added `normalize_action_json()` in `extract_json()` so models emitting nested `{"observe":"...", "action":{"action":"run_command",...}}` flatten cleanly instead of failing with `Unknown action type: ""` (verified by unit test `test_nested_action_json_unwrapping`).
- **Removed Screen Dimming (`src/Hud.tsx`)**:
  - Removed the dark radial vignette overlay so the desktop stays at 100% full brightness at all times, keeping only a subtle 16 px perimeter aura and the compact bottom-right auto-transparent animated status pill.

## [v0.9.1] - Bottom-Right Animated Status Pill (Auto-Transparent Execution & State Animations)
- **Bottom-Right Glassmorphic Status Pill (`src/Hud.tsx`, `src/styles.css`, `src-tauri/src/brain.rs`, `src-tauri/src/lib.rs`)**:
  - Added a sleek, compact floating status pill anchored in the bottom-right corner above the taskbar (`bottom-16 right-5`, click-through, non-focus-stealing, capture-excluded via `WDA_EXCLUDEFROMCAPTURE`).
  - **Auto-Transparent When Executing**: Fades smoothly to ghost-transparent (`opacity: 0.34`, `scale(0.96)`) while actively executing an action (`Doing`), fades further to `opacity: 0.12` whenever Phantom's cursor glides within 240 px of the pill (DPI-aware across any display resolution), and snaps cleanly to `opacity: 0.95` for 1.05 s on `Done` / `Failed` / `Stopped`.
  - **Distinct GPU-Composited Animations**: Cyan radar sweep (`Scanning`), dual counter-rotating violet/cyan neural orbit rings + 3-dot pulse + micro equalizer (`Thinking`), teal shield pulse (`Verifying` QA check), fast amber kinetic ring + ripple + lightning bolt + equalizer (`Doing`), plus subtle animated shimmer sweep across active states.

## [v0.9] - Reasoning & Verification Loop Overhaul (`Observe→Check→Plan→Expected`, Raw Visual Diff, QA Verifier, Window Ownership, `ValuePattern` Readback & `screenshot`)
- **Patch 1 - Structured Reasoning Schema (`brain.rs`)**:
  - Upgraded the LLM JSON contract to `observe → check → plan → expected → action` (backwards-compatible with `thought`), forcing verification of the previous step before acting.
  - Added explicit rules: check system/app state cheaply first before touching GUI, installed desktop apps first (`Get-StartApps` → `shell:AppsFolder\<AppID>`), one-shot Calculator expressions, one-line-at-a-time rich editor typing (Notion/Docs), and tool priority (native tool/CLI > universal shortcuts > mouse menus, never guessing obscure hotkeys).
- **Patch 2 - Honest Action History (`brain.rs`)**:
  - Replaced `-> ok` with `-> executed (effect UNVERIFIED); expected: ...` so the model verifies outcomes visually on the next frame instead of assuming clicks succeeded.
- **Patch 3 - Raw-Screenshot Visual Diff + UI Element Diff (`eyes.rs`, `brain.rs`)**:
  - Added 384×216 raw unannotated grayscale thumbnail (`raw_thumb`) diffing + `kind:name:value` element-set diffing + `idle_streak` counter injected as `SINCE YOUR LAST ACTION` (exempting non-GUI tools from false idle warnings).
- **Patch 4 - Skeptical QA Verifier on `done` (`brain.rs`)**:
  - Intercepts `done` claims (max 2 rejections, skipped on `dry_run`) with a strict QA verification check using the live screenshot, element list, recent step outcomes, Downloads status, and owned windows.
- **Patch 5 - Persistent Window Ownership on `launch_app` (`brain.rs`)**:
  - Diffs `list_windows()` before/after an `Esc`-abortable 1.5 s settle on `launch_app` and maintains a persistent `owned_windows` list shown every step so Phantom closes windows it opened and never closes user windows.
- **Native `screenshot` Tool (`tools.rs`, `brain.rs`)**:
  - Captures full screen or any resolution-independent `0..1000` normalized crop `[nx1, ny1, nx2, ny2]` directly to PNG (`Pictures/Screenshots/phantom_<ts>.png` by default).
- **Batch Safety Guard (`brain.rs`)**:
  - Capped `batch` at 8 sub-actions and added an automatic mid-batch abort whenever `eyes::active_window_title()` changes.
- **UIA `ValuePattern` Field Readback (`eyes.rs`, `brain.rs`, `types.ts`)**:
  - Reads existing values (`val="..."`) on `Edit`/`ComboBox`/`Slider` controls directly into the element list, plus `read_focused_value()` readback after `type_text` so Phantom immediately sees what landed in an input field.
- **Optional Dual-Model Planner (`brain.rs`, `App.tsx`, `types.ts`, `.env.example`)**:
  - Added `PHANTOM_PLANNER_MODEL` (`planner_model`) and `LlmClient::chat_with_model()`, automatically engaging on Step 1, `idle_streak >= 2`, or 2+ consecutive errors when configured.

## [v0.8.2] - Benchmark Hardening: Strict Vision Guard, Hardware SendInput Drag, Native App Focus & Smart Field Clearing
- **Strict Vision Guard - Zero Blind Actions (`brain.rs`)**:
  - Upgraded the silent proxy-fallback detector from 2 short retries (which still executed blind `openai/gpt-oss-120b`/`gpt-oss-20b` actions!) to **5 exponential-backoff retries (~13.5 s, instant `Esc` abort)** and **hard refusal** if the proxy still returns a text-only model when vision is enabled - eliminating blind typing/clicking spirals.
- **Hardware-Level `SendInput` Drag (`hands.rs`)**:
  - Upgraded `hands::drag()` to move using Win32 `SendInput(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)` mapped over `SM_XVIRTUALSCREEN..SM_CYVIRTUALSCREEN` (any resolution, any multi-monitor layout) with 75 ms press/release holds instead of `SetCursorPos`, fixing Windows 11 `Snipping Tool Overlay` (`Win+Shift+S`), Photoshop canvases, and DAW drags.
- **Native-App-First Window Focusing (`tools.rs`)**:
  - Updated `focus_window()` to prioritize native desktop `.exe` / window matches (e.g. `Notion.exe`, `Photoshop.exe`) over browser tabs (`chrome.exe` whose page title happens to contain `"Notion"`).
- **Fixed User Folder Path Resolution (`tools.rs`)**:
  - Updated `resolve_path()` to expand `%USERPROFILE%` and resolve exact `"Desktop"`, `"Downloads"`, `"Documents"`, `"Pictures"`, `"Music"`, `"Videos"` (with or without trailing slash) under the user's home folder instead of under `Desktop\PhantomOutput\`.
- **Smart Compact-Input Auto-Clear (`brain.rs`)**:
  - Updated `type_text` to auto-select-all (`Ctrl+A`) on compact single-line `Edit` inputs (`height <= 52 px`, e.g. Photoshop Width/Height boxes) unless `"clear": false` is explicitly passed, preventing `1080` → `10801080` (`300000` px) while still never wiping multi-line Word/Notepad/Notion editors.
- **Think-Before-Acting Prompt Rules (`brain.rs`)**:
  - Added explicit verify-before-acting checks (check if Dark Mode / `1080×1080` / saved file is already done before modifying, prefer native installed apps over web versions, wait for overlays/dialogs like `Snipping Tool Overlay` before acting, restrict `batch` away from rich dynamic editors like Notion).

## [v0.8.1] - Mouse-First Rule & Individual Menu-Bar OCR Word Splitting
- **Mouse-First UI Rule (`rules.md`, `brain.rs`, `playbook.md`)**:
  - Prioritizes clicking visible UI menus, buttons, and icons with the mouse over guessing app-specific keyboard shortcuts; restricts `press_key` to universal shortcuts (`ctrl+t`, `ctrl+w`, `ctrl+c`, `ctrl+v`, `enter`, `escape`, `space`).
  - Removed the incorrect FL Studio `shift+ctrl+m` hint (which triggers Export/Save As MIDI in FL Studio!) and replaced it with mouse-clicking `FILE` → `Import` → `MIDI file...`.
- **Resolution-Independent Menu-Bar OCR Splitting (`vision.rs`)**:
  - When WinRT OCR detects a horizontal app menu bar in the top 14% of a window (e.g. `FILE EDIT ADD PATTERNS VIEW OPTIONS TOOLS HELP` in FL Studio, Photoshop, After Effects, Premiere, Blender), splits it into individual clickable `MenuItem` word boxes and prevents OmniParser fusion from re-merging them into a single wide container - so clicking `FILE` hits `FILE` dead-center on any screen resolution.

## [v0.8] - Resolution-Independent `0..1000` Grounding, `batch` Macros, Blind-Fallback Guard & 9 Power Tools
- **Resolution-Independent `0..1000` Coordinate System (`capture.rs`, `brain.rs`)**:
  - Works identically on **any display, resolution, DPI, or multi-monitor offset** (`720p`, `1080p`, `1440p`, `4K`, ultrawide, negative-offset secondary monitors).
  - Draws subtle 14%-alpha sky-cyan `100..900` dotted gridlines and top/left dark-pill edge rulers on every annotated screenshot, and scales box stroke thickness & label font sizes proportionally to screen dimensions.
  - Emits normalized center coordinates `@(nx,ny)` on every UI element in the prompt and resolves `nx`/`ny` (and `from_nx`/`from_ny` → `to_nx`/`to_ny` for drags) dynamically into exact physical pixels using `obs.summary.monitor`.
- **`batch` Multi-Action Macro Tool (`brain.rs`)**:
  - Executes up to 25 chained GUI actions (clicks, keys, drags, types, waits) in a single LLM call with 45 ms pacing and instant `Esc` / `FAILSAFE` checks between sub-steps.
- **Blind-Model Silent Proxy-Fallback Guard (`brain.rs`)**:
  - Detects when a load-balanced API proxy silently routes a vision request to a known text-only model (e.g. `openai/gpt-oss-120b`) and retries up to 2× to regain the vision pool; bumped `max_tokens` from `640` to `1400` for rich tool JSON payloads.
- **9 New Native Power Tools (`tools.rs`, `brain.rs`)**:
  - **OS Window & App Control**: `list_windows`, `focus_window` (`SW_RESTORE` + `AttachThreadInput` + `SetForegroundWindow`), `launch_app`.
  - **Safe Shell Runner**: `run_command` (PowerShell/sh with `CREATE_NO_WINDOW`, `Esc` abort, 2–120 s timeout, 6,000-char stdout/stderr capture, destructive-command blocklist).
  - **Instant Web & Downloads**: `fetch_url` (headless HTML→clean-text reader) and `download_file` (direct verified HTTP(S) download).
  - **Filesystem & Archives**: `list_dir` and Zip Slip-safe `unzip_file`.
  - **Studio MIDI Generator**: `create_midi` - pure-Rust SMF Format 1 (480 TPQN) multi-track `.mid` generator supporting note names (`"C2"`, `"F#1"`), GM drum channel 9, and `loop_beats`/`total_beats` auto-tiling for exact-duration DAW projects (e.g. 30-second hard 808 trap beats for FL Studio in 1 step).
- **Verification**: Added unit tests verifying normalized `0..1000` coordinate mapping across 1080p/1440p/4K/negative-offset multi-monitors, blind-model detection, `create_midi` exact 30.0s multi-track SMF output, `unzip_file`, `list_dir`, `list_windows`, and `run_command` + safety blocklist (4/4 tests passing, 0 warnings).

## [v0.7] - Native Document Tools (`.docx` / `.pdf` / `.md`), Word Typing Fix, Faster UIA & Tab Isolation
- **Native Document & File Publishing Tools (`src-tauri/src/tools.rs`, `brain.rs`, `lib.rs`)**:
  - Added 5 built-in native Rust tools callable directly by the agent:
    - `write_file(path, content, append)` - creates or appends UTF-8 files (`.md`, `.txt`, `.html`, `.csv`, `.json`, etc.) into `%USERPROFILE%\Desktop\PhantomOutput\` (or explicit path) and reports exact byte size, word count, and estimated page count (~350 words/page).
    - `read_file(path, max_chars)` - reads local drafts/files back into the next prompt step (one-shot context, like `read_page`).
    - `create_docx(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` - pure-Rust OOXML `.docx` generator (`zip` deflate) producing a styled cover page, `Heading 1–4`, bold/italic/inline-code, bullet & numbered lists, indigo callout blockquotes, code blocks, styled tables (dark header + zebra rows), and chapter page breaks; compiles long multi-chapter `.md` manuscripts (`source_md`) into a formatted Word document in milliseconds.
    - `create_pdf(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` - renders Markdown or `source_md` into publication-styled HTML5 + `@page` print CSS and exports a verified `%PDF-` via headless Microsoft Edge (`--headless=new --print-to-pdf`, Chrome fallback, zero console flash).
    - `open_file(path)` - opens any generated document in its default Windows app via `ShellExecuteW("open")`.
  - Updated `SYSTEM_PROMPT` to instruct Phantom to research in Chrome, author long books/reports incrementally via `write_file(append: true)`, and compile cleanly via `create_docx` / `create_pdf` (`open_after: true`).
  - Fingerprinted `write_file` content length + prefix in the loop detector so sequential chapter appends never trigger a false `LOOP WARNING`.
- **Fixed Word Multi-Page Text-Wiping Bug (`brain.rs`)**:
  - Restricted `type_text` auto-`Ctrl+A` strictly to **single-line inputs** (`height < 80 px`) matching address/search/file-name bars or ComboBoxes (or explicit `"clear": true`). Multi-line editors like Microsoft Word (`"Page N content"`), Notepad, and code editors are never auto-wiped when pasting or typing.
- **Fixed 19.4 s UIA Slowdown on Multi-Page Word Docs (`eyes.rs`, `Cargo.toml`)**:
  - Replaced `CreateTrueCondition()` with a native COM `CreatePropertyCondition(UIA_ControlTypePropertyId, VARIANT)` + `CreateOrCondition` tree filter across all 15 clickable control types and capped traversal at 800 elements.
- **Browser Tab Isolation (`rules.md`, `brain.rs`)**:
  - Added an explicit rule forbidding Phantom from abandoning its newly created `Ctrl+T` tab or switching into any of the user's pre-existing tabs - even if the same website is already open in another tab.
- **Bulletproof Zero-Ghost Shutdown (`lib.rs`, `App.tsx`)**:
  - Added `shutdown_cleanly()` + `quit_app` command called directly by the `×` close button, `Alt+F4`, and `restart_as_admin`. Explicitly calls `win.destroy()` on all WebView2 windows (`main` + hidden `hud`), invokes `app.exit(0)`, and arms a 350 ms `std::process::exit(0)` failsafe so WebView2 COM or ONNX Runtime DLL teardown can never leave `phantom.exe` lingering in Task Manager.
- **Verification**: Added `tools::tests::test_native_file_docx_and_pdf_tools` validating `write_file` (create + append), `read_file`, valid OOXML `.docx` ZIP contents, and valid `%PDF-` output via headless Edge.

## [v0.6] - Device Profiler, ACE Playbook, Clean Exit & Zero-Leak Hardening
- **Cached Cross-Platform Device Profiler (`device.rs` → `device.json`)**:
  - Probes OS & Windows build, CPU model & thread count, total RAM, GPU name, and all connected displays' resolutions & refresh rates once on startup and caches to `device.json`.
  - Removed all hardcoded display assumptions - cursor glide and spotlight overlay dynamically match any display's native refresh rate (60–360 Hz).
  - Injected `## Host Device Environment` into the LLM system prompt and added a **Detected Device Profile** panel with **Re-scan** button in Settings.
- **Native Rust ACE Self-Learning Playbook (`playbook.rs` → `playbook.md`)**:
  - Implemented Agentic Context Engineering (`arXiv:2510.04618`) natively in Rust with per-app sections (`GENERAL`, `CHROME`, `WORD`, `PHOTOSHOP`, `AFTER_EFFECTS`, `FL_STUDIO`, `NOTEPAD`, `EXPLORER`, `DEV`) and `[id] helpful=N harmful=M :: tip` tracking.
  - App-scoped injection sends only `GENERAL` + active window section (~150–250 tokens).
  - Non-blocking post-run Reflector + Curator runs 1 fast text-only call on `logs/latest.log` to tag helpful/harmful bullets, apply deduplicated `ADD`/`UPDATE`/`DELETE` deltas, and prune harmful tips.
  - Added **Auto-Learn** toggle and live `playbook.md` editor in Settings.
- **Zombie Process & Memory Leak Fixes**:
  - Fixed Tauri 2 hidden `"hud"` window keeping `phantom.exe` alive in background after closing `"main"` - closing `"main"` now aborts cleanly and exits the process immediately (`app.exit(0)`).
  - Shrunk hidden `"hud"` WebView2 window to `1×1` when idle to release the fullscreen GPU swapchain.
  - Added explicit `sbmp.Close()` on WinRT `SoftwareBitmap` in `vision.rs`.
  - Stripped duplicate base64 preview images from React feed history (cap 150 items), added rolling 30-screenshot retention in `logs/last_run/`, and compacted older `elements_sample` in `RunLogger`.
- **`.env` Cleanup**: Removed duplicate keys and synced `.env.example` with all 8 configuration variables (`PHANTOM_ACE`, `PHANTOM_TOKEN_MODE`, `PHANTOM_MAX_STEPS=0`, etc.).

## [v0.5] - Native-Hz Bézier Cursor, Click Reliability, Unlimited Steps & `read_page`
- **Native-Hz Cubic Bézier Motion (`hands.rs`)**:
  - Added `timeBeginPeriod(1)` RAII guard + hybrid sleep/spin-wait pacing synced to native display Hz.
  - Upgraded cursor trajectory to an organic Cubic Bézier arc with C² quintic smootherstep easing.
- **Click & Scroll Reliability (`lib.rs`, `hands.rs`, `brain.rs`)**:
  - Added `hud.set_ignore_cursor_events(true)` so WebView2 child HWNDs never intercept clicks on the fullscreen transparent overlay.
  - Increased mouse press hold from 16 ms to 55 ms so Chromium/React/Electron never drops synthetic clicks.
  - Added 240 ms post-scroll settle and content-area scroll clamping (prevents scrolling on browser tabs).
- **Fullscreen Spotlight Polish (`Hud.tsx`)**:
  - Removed cursor outline circle; kept pure dark vignette + soft bright mouse spotlight + subtle perimeter state aura.
- **Unlimited Steps & `read_page` (`eyes.rs`, `brain.rs`)**:
  - Changed default `PHANTOM_MAX_STEPS` to `0` (Unlimited), reporting `"Done in N steps - <summary>"` upon completion.
  - Added `read_page` action (`eyes::extract_active_page_text`) to extract up to 3,500 chars of clean UIA page text without touching the clipboard.

## [v0.4] - Long-Horizon Memory, Spotlight Vignette, Full Human Actions & Token Saver
- **Persistent Long-Horizon Task Memory (`memory.rs`)**:
  - Saves `plan`, `completed` milestones, research `notes`, `current_focus`, `next_up`, and `progress` to `memory/latest_memory.json` via piggybacked `"memory"` JSON deltas (zero extra API calls) + live **Memory** tab in UI.
- **Multi-Hour API Resilience (`brain.rs`)**:
  - Exponential-backoff retries (4 attempts) on HTTP 429, 5xx, and transient network drops with instant `Esc` abort via `tokio::select!`.
- **Fullscreen Spotlight Vignette (`Hud.tsx`, `lib.rs`)**:
  - Replaced top HUD bar with a fullscreen click-through, capture-excluded (`WDA_EXCLUDEFROMCAPTURE`) dark vignette + live cursor spotlight.
- **UIPI Elevation Fix (`hands.rs`, `lib.rs`, `App.tsx`)**:
  - Added `HandsError::BlockedByElevation` detection when Windows UIPI blocks `SetCursorPos`.
  - Added 1-click **Run as Admin** button (`ShellExecuteW("runas")`) in the title bar.
  - Extended synthetic `Esc` suppression so agent-sent `escape` doesn't trip the kill switch.
- **Removed Artificial Action Delays**: Stripped forced 700 ms–4.2 s post-action sleep loops in favor of natural LLM thinking latency + explicit `wait` actions.
- **Editable Agent Rules (`rules.md`)**: Auto-loaded every run + editable in Settings (never overwrite user tabs, open new tab `Ctrl+T`, clean up temporary tabs `Ctrl+W`).
- **Full Human Input Suite**: Added `triple_click`, `middle_click`, `hover`, `drag`, horizontal `scroll` (`MOUSEEVENTF_HWHEEL`), modifier-held clicks (`ctrl`/`shift`/`alt`), `press_key` repeat, and Win32 clipboard paste (`CF_UNICODETEXT`).
- **Token Saver & Telemetry**: Added `eco`/`balanced`/`high` modes, noisy system tray pruning, live UI token counter, and `logs/latest.log` token reporting.

## [v0.3] - Run Logging, Loop Protection, Downloads Verification & Smart Loading
- **Persistent Run Logger (`logs/latest.log`, `logs/latest.json`, `logs/last_run/`)**: Logs every step's window, control count, latency, raw LLM response, thought, action, outcome, and annotated PNG.
- **Loop Prevention**: Enriched step history with semantic element names, added atomic `type_text` with target `id` (`Ctrl+A` + type + Enter), and added a back-to-back repeat-action `LOOP WARNING`.
- **Downloads Folder Tracker**: Snapshots `%USERPROFILE%\Downloads` at run start and tracks `.crdownload`/`.part`/growing/new files to prevent premature `"done"` on downloads.
- **Loading Detection & Content-Area Vision Fallback**: Detects busy cursors and browser `"Stop"` buttons; triggers Layer 2+3 OCR+Icons when a browser viewport below 165 px has `< 5` UIA controls.
- **Fixed Stop Button Race & Embedded Release Build**: Cleared `RUNNING` via RAII guard before emitting terminal events; enabled Tauri `custom-protocol` feature for standalone `phantom.exe`.

## [v0.2] - Full Rust + Tauri 2 Rewrite & Professional Desktop UI
- Archived Python prototype into `legacy-py/`.
- Rebuilt entire engine in native Rust (`hands.rs`, `capture.rs`, `eyes.rs`, `vision.rs`, `brain.rs`, `lib.rs`) using `windows 0.58`, `ort`, `reqwest`, `image`, `ab_glyph`, and `tauri 2`.
- Built modern frameless Windows 11 React + TypeScript + Tailwind v4 + Lucide desktop UI (`App.tsx`, `Hud.tsx`).

## [v0.1] - Initial Python Prototype (Archived in `legacy-py/`)
- Built Stage 1 (`hands.py`: DPI=2, `pyautogui` easeInOutQuad glide, global `Esc` kill switch, `FAILSAFE`), Stage 2 (`eyes.py`: `pywinauto` UIA + taskbar + `mss` + `PIL` red boxes + click target debug dots + WinRT OCR & OmniParser v2.0 hybrid), Stage 3 (`brain.py`: OpenAI-compatible VLM loop), and `overlay.py`.
