# Phantom Changelog

Complete step-by-step log of every stage, architectural upgrade, and bug fix built into Phantom.

---

## [v0.7] — Native Document Tools (`.docx` / `.pdf` / `.md`), Word Typing Fix, Faster UIA & Tab Isolation
- **Native Document & File Publishing Tools (`src-tauri/src/tools.rs`, `brain.rs`, `lib.rs`)**:
  - Added 5 built-in native Rust tools callable directly by the agent:
    - `write_file(path, content, append)` — creates or appends UTF-8 files (`.md`, `.txt`, `.html`, `.csv`, `.json`, etc.) into `%USERPROFILE%\Desktop\PhantomOutput\` (or explicit path) and reports exact byte size, word count, and estimated page count (~350 words/page).
    - `read_file(path, max_chars)` — reads local drafts/files back into the next prompt step (one-shot context, like `read_page`).
    - `create_docx(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` — pure-Rust OOXML `.docx` generator (`zip` deflate) producing a styled cover page, `Heading 1–4`, bold/italic/inline-code, bullet & numbered lists, indigo callout blockquotes, code blocks, styled tables (dark header + zebra rows), and chapter page breaks; compiles long multi-chapter `.md` manuscripts (`source_md`) into a formatted Word document in milliseconds.
    - `create_pdf(path, title, subtitle, author, markdown, source_md, chapter_page_breaks, open_after)` — renders Markdown or `source_md` into publication-styled HTML5 + `@page` print CSS and exports a verified `%PDF-` via headless Microsoft Edge (`--headless=new --print-to-pdf`, Chrome fallback, zero console flash).
    - `open_file(path)` — opens any generated document in its default Windows app via `ShellExecuteW("open")`.
  - Updated `SYSTEM_PROMPT` to instruct Phantom to research in Chrome, author long books/reports incrementally via `write_file(append: true)`, and compile cleanly via `create_docx` / `create_pdf` (`open_after: true`).
  - Fingerprinted `write_file` content length + prefix in the loop detector so sequential chapter appends never trigger a false `LOOP WARNING`.
- **Fixed Word Multi-Page Text-Wiping Bug (`brain.rs`)**:
  - Restricted `type_text` auto-`Ctrl+A` strictly to **single-line inputs** (`height < 80 px`) matching address/search/file-name bars or ComboBoxes (or explicit `"clear": true`). Multi-line editors like Microsoft Word (`"Page N content"`), Notepad, and code editors are never auto-wiped when pasting or typing.
- **Fixed 19.4 s UIA Slowdown on Multi-Page Word Docs (`eyes.rs`, `Cargo.toml`)**:
  - Replaced `CreateTrueCondition()` with a native COM `CreatePropertyCondition(UIA_ControlTypePropertyId, VARIANT)` + `CreateOrCondition` tree filter across all 15 clickable control types and capped traversal at 800 elements.
- **Browser Tab Isolation (`rules.md`, `brain.rs`)**:
  - Added an explicit rule forbidding Phantom from abandoning its newly created `Ctrl+T` tab or switching into any of the user's pre-existing tabs — even if the same website is already open in another tab.
- **Bulletproof Zero-Ghost Shutdown (`lib.rs`, `App.tsx`)**:
  - Added `shutdown_cleanly()` + `quit_app` command called directly by the `×` close button, `Alt+F4`, and `restart_as_admin`. Explicitly calls `win.destroy()` on all WebView2 windows (`main` + hidden `hud`), invokes `app.exit(0)`, and arms a 350 ms `std::process::exit(0)` failsafe so WebView2 COM or ONNX Runtime DLL teardown can never leave `phantom.exe` lingering in Task Manager.
- **Verification**: Added `tools::tests::test_native_file_docx_and_pdf_tools` validating `write_file` (create + append), `read_file`, valid OOXML `.docx` ZIP contents, and valid `%PDF-` output via headless Edge.

## [v0.6] — Device Profiler, ACE Playbook, Clean Exit & Zero-Leak Hardening
- **Cached Cross-Platform Device Profiler (`device.rs` → `device.json`)**:
  - Probes OS & Windows build, CPU model & thread count, total RAM, GPU name, and all connected displays' resolutions & refresh rates once on startup and caches to `device.json`.
  - Removed all hardcoded display assumptions — cursor glide and spotlight overlay dynamically match any display's native refresh rate (60–360 Hz).
  - Injected `## Host Device Environment` into the LLM system prompt and added a **Detected Device Profile** panel with **Re-scan** button in Settings.
- **Native Rust ACE Self-Learning Playbook (`playbook.rs` → `playbook.md`)**:
  - Implemented Agentic Context Engineering (`arXiv:2510.04618`) natively in Rust with per-app sections (`GENERAL`, `CHROME`, `WORD`, `PHOTOSHOP`, `AFTER_EFFECTS`, `FL_STUDIO`, `NOTEPAD`, `EXPLORER`, `DEV`) and `[id] helpful=N harmful=M :: tip` tracking.
  - App-scoped injection sends only `GENERAL` + active window section (~150–250 tokens).
  - Non-blocking post-run Reflector + Curator runs 1 fast text-only call on `logs/latest.log` to tag helpful/harmful bullets, apply deduplicated `ADD`/`UPDATE`/`DELETE` deltas, and prune harmful tips.
  - Added **Auto-Learn** toggle and live `playbook.md` editor in Settings.
- **Zombie Process & Memory Leak Fixes**:
  - Fixed Tauri 2 hidden `"hud"` window keeping `phantom.exe` alive in background after closing `"main"` — closing `"main"` now aborts cleanly and exits the process immediately (`app.exit(0)`).
  - Shrunk hidden `"hud"` WebView2 window to `1×1` when idle to release the fullscreen GPU swapchain.
  - Added explicit `sbmp.Close()` on WinRT `SoftwareBitmap` in `vision.rs`.
  - Stripped duplicate base64 preview images from React feed history (cap 150 items), added rolling 30-screenshot retention in `logs/last_run/`, and compacted older `elements_sample` in `RunLogger`.
- **`.env` Cleanup**: Removed duplicate keys and synced `.env.example` with all 8 configuration variables (`PHANTOM_ACE`, `PHANTOM_TOKEN_MODE`, `PHANTOM_MAX_STEPS=0`, etc.).

## [v0.5] — Native-Hz Bézier Cursor, Click Reliability, Unlimited Steps & `read_page`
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
  - Changed default `PHANTOM_MAX_STEPS` to `0` (Unlimited), reporting `"Done in N steps — <summary>"` upon completion.
  - Added `read_page` action (`eyes::extract_active_page_text`) to extract up to 3,500 chars of clean UIA page text without touching the clipboard.

## [v0.4] — Long-Horizon Memory, Spotlight Vignette, Full Human Actions & Token Saver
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

## [v0.3] — Run Logging, Loop Protection, Downloads Verification & Smart Loading
- **Persistent Run Logger (`logs/latest.log`, `logs/latest.json`, `logs/last_run/`)**: Logs every step's window, control count, latency, raw LLM response, thought, action, outcome, and annotated PNG.
- **Loop Prevention**: Enriched step history with semantic element names, added atomic `type_text` with target `id` (`Ctrl+A` + type + Enter), and added a back-to-back repeat-action `LOOP WARNING`.
- **Downloads Folder Tracker**: Snapshots `%USERPROFILE%\Downloads` at run start and tracks `.crdownload`/`.part`/growing/new files to prevent premature `"done"` on downloads.
- **Loading Detection & Content-Area Vision Fallback**: Detects busy cursors and browser `"Stop"` buttons; triggers Layer 2+3 OCR+Icons when a browser viewport below 165 px has `< 5` UIA controls.
- **Fixed Stop Button Race & Embedded Release Build**: Cleared `RUNNING` via RAII guard before emitting terminal events; enabled Tauri `custom-protocol` feature for standalone `phantom.exe`.

## [v0.2] — Full Rust + Tauri 2 Rewrite & Professional Desktop UI
- Archived Python prototype into `legacy-py/`.
- Rebuilt entire engine in native Rust (`hands.rs`, `capture.rs`, `eyes.rs`, `vision.rs`, `brain.rs`, `lib.rs`) using `windows 0.58`, `ort`, `reqwest`, `image`, `ab_glyph`, and `tauri 2`.
- Built modern frameless Windows 11 React + TypeScript + Tailwind v4 + Lucide desktop UI (`App.tsx`, `Hud.tsx`).

## [v0.1] — Initial Python Prototype (Archived in `legacy-py/`)
- Built Stage 1 (`hands.py`: DPI=2, `pyautogui` easeInOutQuad glide, global `Esc` kill switch, `FAILSAFE`), Stage 2 (`eyes.py`: `pywinauto` UIA + taskbar + `mss` + `PIL` red boxes + click target debug dots + WinRT OCR & OmniParser v2.0 hybrid), Stage 3 (`brain.py`: OpenAI-compatible VLM loop), and `overlay.py`.
