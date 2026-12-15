//! Local hybrid vision engine in pure Rust:
//! - Layer 2: Windows 11 Native WinRT OCR (~50-65ms offline)
//! - Layer 3: Microsoft OmniParser v2.0 ONNX Icon Detector via `ort` (~130ms offline)
//! Both run in parallel on the active window crop and fuse cleanly.

use std::path::PathBuf;
use std::sync::Mutex;

use image::{imageops::FilterType, Rgb, RgbImage};
use once_cell::sync::Lazy;
use ort::session::Session;
use ort::value::Tensor;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

const OMNIPARSER_FILENAME: &str = "omniparser_v2_icon_detect.onnx";

static ICON_SESSION: Lazy<Mutex<Option<Session>>> = Lazy::new(|| Mutex::new(None));

#[derive(Debug, Clone)]
pub struct VisualBox {
    pub kind: String,   // "Control" | "Icon" | "Text"
    pub name: String,
    pub rect: [i32; 4], // [left, top, right, bottom] global physical coords
    pub source: String, // "vision" | "icon" | "ocr"
    pub score: f32,
}

// ---------------------------------------------------------------------------
// Geometry Helpers
// ---------------------------------------------------------------------------
#[inline]
fn area(r: [i32; 4]) -> f32 {
    ((r[2] - r[0]).max(0) as f32) * ((r[3] - r[1]).max(0) as f32)
}

#[inline]
fn inter_area(a: [i32; 4], b: [i32; 4]) -> f32 {
    let ix1 = a[0].max(b[0]);
    let iy1 = a[1].max(b[1]);
    let ix2 = a[2].min(b[2]);
    let iy2 = a[3].min(b[3]);
    if ix2 <= ix1 || iy2 <= iy1 {
        0.0
    } else {
        (ix2 - ix1) as f32 * (iy2 - iy1) as f32
    }
}

pub fn box_iou(a: [i32; 4], b: [i32; 4]) -> f32 {
    let inter = inter_area(a, b);
    if inter <= 0.0 {
        return 0.0;
    }
    let union = area(a) + area(b) - inter;
    if union > 0.0 {
        inter / union
    } else {
        0.0
    }
}

fn containment(inner: [i32; 4], outer: [i32; 4]) -> f32 {
    let a = area(inner);
    if a <= 0.0 {
        0.0
    } else {
        inter_area(inner, outer) / a
    }
}

fn center_in(inner: [i32; 4], outer: [i32; 4]) -> bool {
    let cx = (inner[0] + inner[2]) as f32 * 0.5;
    let cy = (inner[1] + inner[3]) as f32 * 0.5;
    cx >= outer[0] as f32
        && cx <= outer[2] as f32
        && cy >= outer[1] as f32
        && cy <= outer[3] as f32
}

fn is_stat_noise(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower
        .trim_end_matches("mb/s")
        .trim_end_matches("kb/s")
        .trim_end_matches("mbps")
        .trim_end_matches("kbps")
        .trim_end_matches("ghz")
        .trim_end_matches("mhz")
        .trim_end_matches("mb")
        .trim_end_matches("gb")
        .trim_end_matches("kb")
        .trim_end_matches("ms")
        .trim_end_matches('%')
        .trim_end_matches('b')
        .trim();
    !stripped.is_empty()
        && stripped
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ':' | '/' | '+' | '-' | ' '))
}

pub fn omniparser_model_path() -> PathBuf {
    crate::project_root().join("models").join(OMNIPARSER_FILENAME)
}

pub fn has_omniparser_model() -> bool {
    let p = omniparser_model_path();
    p.is_file() && p.metadata().map(|m| m.len() > 1_000_000).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Layer 2: Windows 11 Native WinRT OCR (~50-65ms offline)
// ---------------------------------------------------------------------------
fn run_winrt_ocr(crop: &RgbImage) -> Vec<(String, [i32; 4], bool)> {
    let (w, h) = crop.dimensions();
    if w < 8 || h < 8 {
        return Vec::new();
    }

    let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for px in crop.pixels() {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(255u8);
    }

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().or_else(|_| {
        let lang = Language::CreateLanguage(&HSTRING::from("en-US"))?;
        OcrEngine::TryCreateFromLanguage(&lang)
    });
    let Ok(engine) = engine else {
        return Vec::new();
    };

    let writer = match DataWriter::new() {
        Ok(w) => w,
        Err(_) => return Vec::new(),
    };
    if writer.WriteBytes(&bgra).is_err() {
        return Vec::new();
    }
    let Ok(ibuf) = writer.DetachBuffer() else {
        return Vec::new();
    };

    let Ok(sbmp) = SoftwareBitmap::CreateCopyFromBuffer(
        &ibuf,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
    ) else {
        return Vec::new();
    };
    let _ = BitmapAlphaMode::Premultiplied;

    let Ok(op) = engine.RecognizeAsync(&sbmp) else {
        let _ = sbmp.Close();
        return Vec::new();
    };
    let result = op.get();
    // Explicitly release native WinRT SoftwareBitmap buffer immediately.
    let _ = sbmp.Close();
    let Ok(result) = result else {
        return Vec::new();
    };
    let Ok(lines) = result.Lines() else {
        return Vec::new();
    };

    const MENU_BAR_KEYWORDS: &[&str] = &[
        "file", "edit", "view", "add", "insert", "options", "tools", "help", "window",
        "patterns", "layer", "image", "filter", "select", "format", "project", "track",
        "clip", "mix", "render", "effect", "composition", "plugins", "audio", "midi",
    ];
    let top_menu_band = ((h as f32) * 0.14).max(110.0) as i32;

    let mut out = Vec::new();
    for line in lines {
        let Ok(words) = line.Words() else { continue };
        let mut word_items: Vec<(String, [i32; 4])> = Vec::new();
        let mut x1 = i32::MAX;
        let mut y1 = i32::MAX;
        let mut x2 = i32::MIN;
        let mut y2 = i32::MIN;

        for word in words {
            let txt = word
                .Text()
                .map(|t| t.to_string().trim().to_string())
                .unwrap_or_default();
            if txt.is_empty() {
                continue;
            }
            if let Ok(br) = word.BoundingRect() {
                let wx1 = br.X.floor() as i32;
                let wy1 = br.Y.floor() as i32;
                let wx2 = (br.X + br.Width).ceil() as i32;
                let wy2 = (br.Y + br.Height).ceil() as i32;
                x1 = x1.min(wx1);
                y1 = y1.min(wy1);
                x2 = x2.max(wx2);
                y2 = y2.max(wy2);
                if wx2 > wx1 + 3 && wy2 > wy1 + 3 {
                    word_items.push((txt, [wx1, wy1, wx2, wy2]));
                }
            }
        }

        if word_items.is_empty() || x2 <= x1 + 3 || y2 <= y1 + 3 {
            continue;
        }

        // If this OCR line is a horizontal app menu bar near the top of the window
        // (e.g. "FILE EDIT ADD PATTERNS VIEW OPTIONS TOOLS HELP" in FL Studio / Photoshop / AE),
        // split it into individual clickable word boxes so clicking "FILE" hits FILE dead-center!
        let menu_hits = word_items
            .iter()
            .filter(|(w, _)| {
                let lw = w.to_ascii_lowercase();
                MENU_BAR_KEYWORDS.contains(&lw.as_str())
            })
            .count();
        let is_menu_bar = y1 <= top_menu_band && word_items.len() >= 3 && menu_hits >= 2;

        if is_menu_bar {
            for (wt, wr) in word_items {
                out.push((wt, wr, true));
            }
        } else {
            let text = word_items
                .iter()
                .map(|(w, _)| w.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            out.push((text, [x1, y1, x2, y2], false));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Layer 3: Microsoft OmniParser v2.0 ONNX Icon Detector (~130ms)
// ---------------------------------------------------------------------------
fn run_icon_detector(crop: &RgbImage, conf_threshold: f32, iou_threshold: f32) -> Vec<(f32, [i32; 4])> {
    let (cw, ch) = crop.dimensions();
    if cw < 16 || ch < 16 {
        return Vec::new();
    }

    let model_path = omniparser_model_path();
    if !model_path.is_file() {
        return Vec::new();
    }

    let mut guard = match ICON_SESSION.lock() {
        Ok(g) => g,
        Err(_) => return Vec::new(),
    };

    if guard.is_none() {
        let loaded = Session::builder()
            .and_then(|b| b.with_intra_threads(6))
            .and_then(|b| b.commit_from_file(&model_path));
        match loaded {
            Ok(sess) => *guard = Some(sess),
            Err(_) => return Vec::new(),
        }
    }
    let Some(session) = guard.as_mut() else {
        return Vec::new();
    };

    // Letterbox to 640x640
    let size: u32 = 640;
    let scale = (size as f32 / cw as f32).min(size as f32 / ch as f32);
    let nw = ((cw as f32 * scale).round() as u32).max(1);
    let nh = ((ch as f32 * scale).round() as u32).max(1);
    let pad_x = (size - nw) / 2;
    let pad_y = (size - nh) / 2;

    let resized = image::imageops::resize(crop, nw, nh, FilterType::Triangle);
    let mut canvas = RgbImage::from_pixel(size, size, Rgb([114, 114, 114]));
    image::imageops::overlay(&mut canvas, &resized, pad_x as i64, pad_y as i64);

    let plane = (size * size) as usize;
    let mut tensor_data = vec![0.0f32; 3 * plane];
    for (idx, px) in canvas.pixels().enumerate() {
        tensor_data[idx] = px[0] as f32 * (1.0 / 255.0);
        tensor_data[plane + idx] = px[1] as f32 * (1.0 / 255.0);
        tensor_data[2 * plane + idx] = px[2] as f32 * (1.0 / 255.0);
    }

    let Ok(input_tensor) = Tensor::from_array(([1usize, 3, size as usize, size as usize], tensor_data)) else {
        return Vec::new();
    };

    let Ok(outputs) = session.run(ort::inputs!["images" => input_tensor]) else {
        return Vec::new();
    };

    let Ok((shape, data)) = outputs[0].try_extract_tensor::<f32>() else {
        return Vec::new();
    };
    if shape.len() != 3 || shape[1] < 5 {
        return Vec::new();
    }
    let n = shape[2] as usize;

    // Output layout: [1, 5, 8400] -> row 0=cx, 1=cy, 2=bw, 3=bh, 4=conf
    let mut candidates: Vec<(f32, [i32; 4])> = Vec::new();
    let max_area = (cw as f32) * (ch as f32) * 0.45;

    for i in 0..n {
        let conf = data[4 * n + i];
        if conf < conf_threshold {
            continue;
        }
        let cx = data[i];
        let cy = data[n + i];
        let bw = data[2 * n + i];
        let bh = data[3 * n + i];

        let x1 = (((cx - bw * 0.5) - pad_x as f32) / scale).clamp(0.0, (cw - 1) as f32) as i32;
        let y1 = (((cy - bh * 0.5) - pad_y as f32) / scale).clamp(0.0, (ch - 1) as f32) as i32;
        let x2 = (((cx + bw * 0.5) - pad_x as f32) / scale).clamp(0.0, (cw - 1) as f32) as i32;
        let y2 = (((cy + bh * 0.5) - pad_y as f32) / scale).clamp(0.0, (ch - 1) as f32) as i32;

        let rw = x2 - x1;
        let rh = y2 - y1;
        if rw >= 8 && rh >= 8 && (rw as f32 * rh as f32) <= max_area {
            candidates.push((conf, [x1, y1, x2, y2]));
        }
    }

    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut kept: Vec<(f32, [i32; 4])> = Vec::new();
    for cand in candidates {
        if kept.iter().all(|k| box_iou(cand.1, k.1) < iou_threshold) {
            kept.push(cand);
        }
    }
    kept
}

// ---------------------------------------------------------------------------
// Parallel Fusion: WinRT OCR + OmniParser v2 Icons
// ---------------------------------------------------------------------------
pub fn detect_visual_elements(
    full_img: &RgbImage,
    crop_rect: [i32; 4],
    mon_left: i32,
    mon_top: i32,
) -> Vec<VisualBox> {
    let cx1 = crop_rect[0].clamp(0, full_img.width() as i32) as u32;
    let cy1 = crop_rect[1].clamp(0, full_img.height() as i32) as u32;
    let cx2 = crop_rect[2].clamp(0, full_img.width() as i32) as u32;
    let cy2 = crop_rect[3].clamp(0, full_img.height() as i32) as u32;

    if cx2 <= cx1 + 16 || cy2 <= cy1 + 16 {
        return Vec::new();
    }

    let crop = image::imageops::crop_imm(full_img, cx1, cy1, cx2 - cx1, cy2 - cy1).to_image();
    let ox = mon_left + cx1 as i32;
    let oy = mon_top + cy1 as i32;

    let (ocr_raw, icon_raw) = std::thread::scope(|s| {
        let h_ocr = s.spawn(|| run_winrt_ocr(&crop));
        let h_icon = s.spawn(|| run_icon_detector(&crop, 0.22, 0.45));
        (
            h_ocr.join().unwrap_or_default(),
            h_icon.join().unwrap_or_default(),
        )
    });

    let ocr_items: Vec<(String, [i32; 4], bool)> = ocr_raw
        .into_iter()
        .map(|(t, r, is_menu)| (t, [r[0] + ox, r[1] + oy, r[2] + ox, r[3] + oy], is_menu))
        .collect();
    let icon_items: Vec<(f32, [i32; 4])> = icon_raw
        .into_iter()
        .map(|(c, r)| (c, [r[0] + ox, r[1] + oy, r[2] + ox, r[3] + oy]))
        .collect();

    let mut fused: Vec<VisualBox> = Vec::new();
    let mut used_ocr = vec![false; ocr_items.len()];

    // 1. Attach OCR text to OmniParser v2 boxes (but NEVER re-merge split top-menu-bar words!)
    for &(conf, irect) in &icon_items {
        let mut matched: Vec<(usize, i32, i32, &str, bool)> = Vec::new();
        for (idx, (txt, orect, is_menu)) in ocr_items.iter().enumerate() {
            if center_in(*orect, irect) || containment(*orect, irect) >= 0.5 {
                matched.push((idx, orect[1] / 10, orect[0], txt.as_str(), *is_menu));
            }
        }
        let menu_word_count = matched.iter().filter(|m| m.4).count();
        if menu_word_count >= 2 {
            // Skip this wide menu-bar container box so each individual menu word ("FILE", "EDIT", ...)
            // stays its own exact clickable MenuItem box!
            continue;
        }
        if !matched.is_empty() {
            for m in &matched {
                used_ocr[m.0] = true;
            }
            matched.sort_by_key(|m| (m.1, m.2));
            let label = matched
                .into_iter()
                .map(|m| m.3)
                .collect::<Vec<_>>()
                .join(" ");
            fused.push(VisualBox {
                kind: "Control".into(),
                name: label,
                rect: irect,
                source: "vision".into(),
                score: conf,
            });
        } else {
            fused.push(VisualBox {
                kind: "Icon".into(),
                name: String::new(),
                rect: irect,
                source: "icon".into(),
                score: conf,
            });
        }
    }

    // 2. Keep unmatched meaningful OCR text labels (including split menu-bar items)
    let has_icons = !icon_items.is_empty();
    for (idx, (txt, orect, is_menu)) in ocr_items.iter().enumerate() {
        if used_ocr[idx] {
            continue;
        }
        if *is_menu {
            fused.push(VisualBox {
                kind: "MenuItem".into(),
                name: txt.clone(),
                rect: *orect,
                source: "ocr".into(),
                score: 0.92,
            });
            continue;
        }
        let clean = txt.trim();
        if clean.chars().count() < 2 {
            continue;
        }
        if has_icons && is_stat_noise(clean) {
            continue;
        }
        let padded = [orect[0] - 3, orect[1] - 2, orect[2] + 3, orect[3] + 2];
        fused.push(VisualBox {
            kind: "Text".into(),
            name: clean.to_string(),
            rect: padded,
            source: "ocr".into(),
            score: 0.9,
        });
    }

    // 3. Deduplicate overlapping vision boxes (prefer named & higher-confidence)
    fused.sort_by(|a, b| {
        let an = if a.name.is_empty() { 0 } else { 1 };
        let bn = if b.name.is_empty() { 0 } else { 1 };
        bn.cmp(&an).then_with(|| b.score.total_cmp(&a.score))
    });

    let mut deduped: Vec<VisualBox> = Vec::new();
    for item in fused {
        let mut dup = false;
        for kept in &deduped {
            if box_iou(item.rect, kept.rect) >= 0.55 {
                dup = true;
                break;
            }
            if item.name.is_empty() && !kept.name.is_empty() && containment(item.rect, kept.rect) >= 0.85
            {
                dup = true;
                break;
            }
        }
        if !dup {
            deduped.push(item);
        }
    }

    deduped
}
