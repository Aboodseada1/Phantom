# Contributing to Phantom

First off, thank you for considering contributing to **Phantom**! Whether you are fixing a Win32 edge case, adding a new native tool, improving vision accuracy, or porting Phantom's OS layer to **Linux** or **macOS**, pull requests and forks are warmly welcomed.

---

## Development Setup

### Prerequisites
- **Rust** (stable toolchain, 1.80+): [rustup.rs](https://rustup.rs)
- **Node.js** (20+ LTS) & npm
- **Windows 11** (MSVC Build Tools + WebView2 Runtime, pre-installed on Windows 11)
- *(Optional)* Layer 3 OmniParser v2.0 ONNX icon detector placed at `models/omniparser_v2_icon_detect.onnx`

### Clone & Run Locally

```powershell
git clone https://github.com/Aboodseada1/Phantom.git
cd Phantom

# 1. Configure your OpenAI-compatible vision API
Copy-Item .env.example .env
# Edit .env with your API base URL, API key, and vision model

# 2. Install frontend dependencies
npm install

# 3. Run in hot-reload dev mode
npm run tauri dev

# 4. Run full Rust unit & integration test suite
Set-Location src-tauri
cargo test -- --nocapture
Set-Location ..

# 5. Build standalone release executable
npx tauri build --no-bundle
```

---

## High-Impact Areas for Contributors

1. **Cross-Platform Ports (Linux & macOS)**
   - Phantom isolates OS-specific code cleanly across `device.rs`, `hands.rs`, `capture.rs`, `eyes.rs`, `vision.rs`, and `tools.rs`.
   - **macOS**: CoreGraphics (`CGEvent` mouse/keyboard, `CGWindowListCreateImage`), Accessibility (`AXUIElement`), Apple Vision OCR.
   - **Linux (X11 / Wayland)**: `evdev`/`uinput`/`xdotool` input, PipeWire/XShm capture, AT-SPI2 accessibility tree, Tesseract/PaddleOCR fallback.
2. **New Native Tools (`src-tauri/src/tools.rs`)**
   - Ideas: `create_xlsx` (Excel), `create_pptx` (PowerPoint), `image_edit` (resize/crop/convert), `ffmpeg` media wrappers, git helpers.
   - To add a tool:
     1. Implement the pure-Rust function in `src-tauri/src/tools.rs` with unit tests.
     2. Register it in `SYSTEM_PROMPT`, `describe_action`, and `execute_action` / `run_agent_loop` in `src-tauri/src/brain.rs`.
     3. Document it in `README.md`, `ARCHITECTURE.md`, and `CHANGELOG.md`.
3. **Vision & Grounding Improvements (`src-tauri/src/eyes.rs`, `vision.rs`)**
   - Better OCR grouping for DAWs (FL Studio, Ableton), creative suites (Photoshop, After Effects, Blender), and multi-DPI setups.
4. **Desktop UI & Overlay Polish (`src/App.tsx`, `src/Hud.tsx`)**
   - Follow [BRAND_KIT.md](BRAND_KIT.md) and [design-tokens.css](assets/brand/design-tokens.css) for visual consistency.

---

## Pull Request Checklist

- [ ] `npm run build` compiles with zero TypeScript errors.
- [ ] `Set-Location src-tauri; cargo test` passes with zero warnings and zero failures.
- [ ] No secrets (`.env`, API keys, tokens, `device.json`, personal `logs/`) are committed.
- [ ] Any new feature or behavior change is documented in `README.md`, `ARCHITECTURE.md`, and `CHANGELOG.md`.
- [ ] Commit messages are clear and concise.
