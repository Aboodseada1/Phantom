# Phantom Brand Kit

Official visual identity, color system, typography, logo usage rules, and downloadable open-source media assets for **Phantom**.

<p align="center">
  <img src="assets/brand/color-palette.png" alt="Phantom Visual Identity and Sampled Prism Palette" width="100%" />
</p>

---

## 1. Logo Concept & Meaning

The Phantom emblem fuses two core ideas into a single mark:

1. **The Prismatic Infinity Ribbon (`∞`)**: Continuous, multi-hour autonomous execution with persistent memory and zero artificial step ceilings. The cool-to-warm spectrum (Azure -> Teal -> Mint -> Amber -> Coral -> Indigo) reflects Phantom's full stack: perception, reasoning, motion, native tools, and self-learning.
2. **The Precision Cursor Arrow**: Cutting cleanly through the intersection with deliberate negative-space separation, symbolizing visible, human-smooth control of the real OS cursor across any desktop application.

---

## 2. Official Color Palette

Sampled directly from the official `phantom-logo.png` emblem and paired with obsidian dark and alabaster light surfaces.

### Prism Spectrum (Brand Accents)

| Token | Name | Hex | RGB | Role |
|---|---|---|---|---|
| `--phantom-azure` | **Prism Azure** | `#0C78E4` | `12, 120, 228` | Primary cool accent, Scanning state, links |
| `--phantom-teal` | **Flow Teal** | `#309CA8` | `48, 156, 168` | Verifying QA state, secondary cool accent |
| `--phantom-mint` | **Pulse Mint** | `#3CC06C` | `60, 192, 108` | Success / Done state, vision-ready badge |
| `--phantom-amber` | **Solar Amber** | `#F0A83C` | `240, 168, 60` | Active Doing state, warnings, elevation notice |
| `--phantom-coral` | **Kinetic Coral** | `#F06C54` | `240, 108, 84` | Stop / Abort, bounding boxes, highlights |
| `--phantom-indigo` | **Loop Indigo** | `#5454CC` | `84, 84, 204` | Thinking / neural state, primary buttons |
| `--phantom-ink` | **Cursor Ink** | `#181818` | `24, 24, 24` | Cursor mark on light surfaces |

### Surfaces & Neutrals

| Token | Name | Hex | Role |
|---|---|---|---|
| `--phantom-bg-dark` | **Obsidian Canvas** | `#07090F` | Primary dark banner and desktop app background |
| `--phantom-surface-dark` | **Slate Card** | `#10141D` | Elevated dark cards, panels, modals |
| `--phantom-bg-light` | **Alabaster Canvas** | `#F8FAFC` | Light-mode GitHub banner and documentation surfaces |
| `--phantom-text-dark` | **Pure Ice** | `#F8FAFC` | Primary headings on dark surfaces |
| `--phantom-text-muted` | **Muted Slate** | `#94A3B8` | Captions, metadata, secondary labels |

### Signature Prism Gradient

```css
background: linear-gradient(90deg, #0C78E4, #309CA8, #3CC06C, #F0A83C, #F06C54, #5454CC);
```

Programmatic tokens are available in [design-tokens.json](assets/brand/design-tokens.json) and [design-tokens.css](assets/brand/design-tokens.css).

---

## 3. Typography

- **Display / Wordmark**: `Segoe UI Variable Display`, `Inter`, `system-ui`, Weight `800` (ExtraBold), tracking `-0.035em`, uppercase `PHANTOM`.
- **UI & Body**: `Inter`, `Segoe UI Variable`, `Segoe UI`, `system-ui`, `sans-serif`.
- **Code, Telemetry & Coordinates**: `Cascadia Code`, `JetBrains Mono`, `Consolas`, `monospace`.

---

## 4. Logo Usage Guidelines

### Do
- Use `phantom-logo-dark.png` / `phantom-mark-dark.png` (white cursor) on dark backgrounds (`#07090F` to `#1E293B`).
- Use `phantom-logo.png` / `phantom-mark-light.png` (obsidian `#181818` cursor) on white or light backgrounds (`#F8FAFC` to `#FFFFFF`).
- Maintain minimum clear space equal to **25% of the mark's height** on all four sides.
- Keep minimum rendered icon width at `24 px` (digital) or `12 mm` (print).

### Don't
- Do not place the obsidian-cursor light logo on dark backgrounds (the cursor disappears).
- Do not stretch, skew, rotate, or recolor individual segments of the infinity spectrum.
- Do not add heavy drop shadows or busy photo backgrounds directly behind the mark without a subtle dark glass backdrop.

---

## 5. Brand Voice & Messaging

- **Tagline**: *Native Rust autonomous desktop agent that sees any screen, glides your real cursor at native refresh rate, and executes multi-hour workflows.*
- **Tone**: Technical, transparent, engineering-first, grounded in measurable performance (milliseconds, native Hz, real tokens, honest verification).
- **Avoid**: Vague AI hype, inflated claims, or hiding failure modes. Show real benchmarks, real logs, and clear safety boundaries.

---

## 6. Asset Inventory (`assets/brand/`)

| Asset | Dimensions | Format | Usage |
|---|---|---|---|
| [github-banner-dark.png](assets/brand/github-banner-dark.png) | `1280 x 420` | PNG | GitHub README Hero (Dark Mode via `<picture>`) |
| [github-banner-light.png](assets/brand/github-banner-light.png) | `1280 x 420` | PNG | GitHub README Hero (Light Mode via `<picture>`) |
| [social-preview.png](assets/brand/social-preview.png) | `1280 x 640` | PNG | GitHub Repository Social Preview (Settings -> Social preview) & Open Graph shares |
| [github-footer-dark.png](assets/brand/github-footer-dark.png) | `1280 x 140` | PNG | GitHub README Footer (Dark Mode) |
| [github-footer-light.png](assets/brand/github-footer-light.png) | `1280 x 140` | PNG | GitHub README Footer (Light Mode) |
| [showcase-ui.png](assets/brand/showcase-ui.png) | `1280 x 680` | PNG | README Control Center UI, 3-Layer Vision & animated status pill showcase |
| [showcase-pipeline.png](assets/brand/showcase-pipeline.png) | `1280 x 360` | PNG | README 4-stage closed-loop architecture pipeline visual |
| [showcase-tools.png](assets/brand/showcase-tools.png) | `1280 x 420` | PNG | README 6-card Bento showcase of the 15 pure-Rust native tools |
| [color-palette.png](assets/brand/color-palette.png) | `1280 x 440` | PNG | Brand Kit visual identity & color palette specimen |
| [phantom-logo.png](assets/brand/phantom-logo.png) | `1024 x 1024` | PNG (Transparent) | Square primary logo (light surfaces) |
| [phantom-logo-dark.png](assets/brand/phantom-logo-dark.png) | `1024 x 1024` | PNG (Transparent) | Square primary logo (dark surfaces, crisp white cursor) |
| [phantom-mark-light.png](assets/brand/phantom-mark-light.png) | Tight Crop | PNG (Transparent) | Horizontal lockup mark (light surfaces) |
| [phantom-mark-dark.png](assets/brand/phantom-mark-dark.png) | Tight Crop | PNG (Transparent) | Horizontal lockup mark (dark surfaces) |
| [phantom-app-icon-512.png](assets/brand/phantom-app-icon-512.png) | `512 x 512` | PNG (Transparent) | Desktop app squircle icon (synced to `src-tauri/icons/`) |
| [design-tokens.json](assets/brand/design-tokens.json) | - | JSON | Machine-readable color, gradient, and typography tokens |
| [design-tokens.css](assets/brand/design-tokens.css) | - | CSS | Ready-to-import CSS custom properties |

### Setting the GitHub Social Preview

To display [social-preview.png](assets/brand/social-preview.png) whenever someone shares your repository link on X/Twitter, Discord, Slack, or Reddit:
1. Open your repository on GitHub -> **Settings** -> **General** -> **Social preview**.
2. Click **Edit** -> **Upload an image...** and select `assets/brand/social-preview.png`.
