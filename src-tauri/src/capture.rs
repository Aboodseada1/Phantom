//! Native Win32 GDI multi-monitor screen capture, PIL-style red box annotation,
//! and pre-click debug target dots.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use base64::Engine;
use image::{ImageFormat, Rgb, RgbImage};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};

use crate::eyes::UIElement;

static CLICK_COUNTER: AtomicUsize = AtomicUsize::new(0);

static FONT: Lazy<Option<FontArc>> = Lazy::new(|| {
    for path in [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ] {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(font) = FontArc::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    None
});

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn rect(&self) -> [i32; 4] {
        [self.left, self.top, self.left + self.width, self.top + self.height]
    }
}

pub fn list_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            list.push(MonitorInfo {
                left: r.left,
                top: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                is_primary: (info.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }

    if monitors.is_empty() {
        let (w, h) = crate::hands::screen_size();
        monitors.push(MonitorInfo {
            left: 0,
            top: 0,
            width: w.max(1),
            height: h.max(1),
            is_primary: true,
        });
    }
    monitors
}

fn intersection_area(a: [i32; 4], b: [i32; 4]) -> i64 {
    let ix1 = a[0].max(b[0]);
    let iy1 = a[1].max(b[1]);
    let ix2 = a[2].min(b[2]);
    let iy2 = a[3].min(b[3]);
    if ix2 <= ix1 || iy2 <= iy1 {
        0
    } else {
        (ix2 - ix1) as i64 * (iy2 - iy1) as i64
    }
}

pub fn select_monitor_for_rect(rect: [i32; 4]) -> MonitorInfo {
    let monitors = list_monitors();
    monitors
        .iter()
        .max_by_key(|m| intersection_area(rect, m.rect()))
        .cloned()
        .unwrap_or_else(|| monitors[0].clone())
}

pub fn select_monitor_for_point(x: i32, y: i32) -> MonitorInfo {
    let monitors = list_monitors();
    for m in &monitors {
        let r = m.rect();
        if x >= r[0] && x < r[2] && y >= r[1] && y < r[3] {
            return m.clone();
        }
    }
    monitors
        .into_iter()
        .find(|m| m.is_primary)
        .unwrap_or(MonitorInfo {
            left: 0,
            top: 0,
            width: 2560,
            height: 1440,
            is_primary: true,
        })
}

/// Fast Win32 GDI BitBlt capture of the given monitor (~12ms at 2560x1440).
pub fn capture_monitor(mon: &MonitorInfo) -> Result<RgbImage, String> {
    let width = mon.width;
    let height = mon.height;
    if width <= 0 || height <= 0 {
        return Err("Invalid monitor dimensions".into());
    }

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("GetDC failed".into());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return Err("CreateCompatibleDC failed".into());
        }
        let bmp = CreateCompatibleBitmap(screen_dc, width, height);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return Err("CreateCompatibleBitmap failed".into());
        }

        let old = SelectObject(mem_dc, bmp);
        let blt_ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, mon.left, mon.top, SRCCOPY);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = GetDIBits(
            mem_dc,
            bmp,
            0,
            height as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        if blt_ok.is_err() || lines == 0 {
            return Err("BitBlt/GetDIBits failed".into());
        }

        let mut rgb = vec![0u8; (width as usize) * (height as usize) * 3];
        for (src, dst) in bgra.chunks_exact(4).zip(rgb.chunks_exact_mut(3)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
        }

        RgbImage::from_raw(width as u32, height as u32, rgb)
            .ok_or_else(|| "Failed to build RgbImage".to_string())
    }
}

// ---------------------------------------------------------------------------
// Crisp Drawing Primitives (Boxes, Filled Pills, Anti-Aliased Text, Crosshair)
// ---------------------------------------------------------------------------
#[inline]
fn put_px(img: &mut RgbImage, x: i32, y: i32, color: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, color);
    }
}

#[inline]
fn blend_px(img: &mut RgbImage, x: i32, y: i32, color: Rgb<u8>, alpha: f32) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        let a = alpha.clamp(0.0, 1.0);
        let dst = img.get_pixel(x as u32, y as u32);
        let inv = 1.0 - a;
        let out = Rgb([
            (color[0] as f32 * a + dst[0] as f32 * inv).round() as u8,
            (color[1] as f32 * a + dst[1] as f32 * inv).round() as u8,
            (color[2] as f32 * a + dst[2] as f32 * inv).round() as u8,
        ]);
        img.put_pixel(x as u32, y as u32, out);
    }
}

fn fill_rect(img: &mut RgbImage, x1: i32, y1: i32, x2: i32, y2: i32, color: Rgb<u8>) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let sx = x1.clamp(0, w);
    let sy = y1.clamp(0, h);
    let ex = x2.clamp(0, w);
    let ey = y2.clamp(0, h);
    for y in sy..ey {
        for x in sx..ex {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

fn stroke_rect(
    img: &mut RgbImage,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    thickness: i32,
    color: Rgb<u8>,
) {
    fill_rect(img, x1, y1, x2, y1 + thickness, color);
    fill_rect(img, x1, y2 - thickness, x2, y2, color);
    fill_rect(img, x1, y1, x1 + thickness, y2, color);
    fill_rect(img, x2 - thickness, y1, x2, y2, color);
}

fn draw_circle_outline(img: &mut RgbImage, cx: i32, cy: i32, radius: i32, width: i32, color: Rgb<u8>) {
    let r_out = radius + width / 2;
    let r_in = (radius - width / 2).max(0);
    let r_out_sq = r_out * r_out;
    let r_in_sq = r_in * r_in;
    for dy in -r_out..=r_out {
        for dx in -r_out..=r_out {
            let d2 = dx * dx + dy * dy;
            if d2 <= r_out_sq && d2 >= r_in_sq {
                put_px(img, cx + dx, cy + dy, color);
            }
        }
    }
}

fn draw_circle_filled(img: &mut RgbImage, cx: i32, cy: i32, radius: i32, color: Rgb<u8>) {
    let r2 = radius * radius;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                put_px(img, cx + dx, cy + dy, color);
            }
        }
    }
}

fn measure_text(text: &str, px_size: f32) -> (i32, i32) {
    if let Some(font) = FONT.as_ref() {
        let scaled = font.as_scaled(PxScale::from(px_size));
        let mut width = 0.0f32;
        for ch in text.chars() {
            width += scaled.h_advance(scaled.glyph_id(ch));
        }
        let height = (scaled.ascent() - scaled.descent()).ceil() as i32;
        (width.ceil() as i32, height.max(12))
    } else {
        ((text.len() as i32) * 8, 12)
    }
}

fn draw_text(img: &mut RgbImage, x: i32, y: i32, text: &str, px_size: f32, color: Rgb<u8>) {
    let Some(font) = FONT.as_ref() else {
        return;
    };
    let scale = PxScale::from(px_size);
    let scaled = font.as_scaled(scale);
    let baseline = y as f32 + scaled.ascent();
    let mut caret_x = x as f32;

    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                if cov > 0.05 {
                    blend_px(
                        img,
                        bounds.min.x as i32 + gx as i32,
                        bounds.min.y as i32 + gy as i32,
                        color,
                        cov,
                    );
                }
            });
        }
        caret_x += scaled.h_advance(gid);
    }
}

/// Draw subtle resolution-independent normalized `0..1000` coordinate gridlines & edge rulers
/// so any VLM can locate exact `(nx, ny)` coordinates on 720p, 1080p, 1440p, 4K, or ultrawide displays.
fn draw_normalized_ruler_grid(img: &mut RgbImage) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w < 320 || h < 200 {
        return;
    }
    let grid_col = Rgb([56, 189, 248]); // subtle sky-cyan
    let pill_bg = Rgb([15, 23, 42]);
    let pill_fg = Rgb([125, 211, 252]);
    let font_sz = (h as f32 * 0.0105).clamp(10.0, 20.0);

    // Faint dotted gridlines every 100 normalized units (10% of screen width/height)
    for step in (100..=900).step_by(100) {
        let gx = ((step as f64 / 1000.0) * w as f64).round() as i32;
        let gy = ((step as f64 / 1000.0) * h as f64).round() as i32;

        // Vertical dotted line (every 4th pixel, 14% alpha)
        for y in (0..h).step_by(4) {
            blend_px(img, gx, y, grid_col, 0.14);
        }
        // Horizontal dotted line (every 4th pixel, 14% alpha)
        for x in (0..w).step_by(4) {
            blend_px(img, x, gy, grid_col, 0.14);
        }

        let label = step.to_string();
        let (tw, th) = measure_text(&label, font_sz);
        let pad_x = 3;
        let pad_y = 1;
        let pw = tw + pad_x * 2;
        let ph = th + pad_y * 2;

        // Top-edge X ruler pill
        let tx = (gx - pw / 2).clamp(0, (w - pw).max(0));
        fill_rect(img, tx, 0, tx + pw, ph, pill_bg);
        draw_text(img, tx + pad_x, pad_y, &label, font_sz, pill_fg);

        // Left-edge Y ruler pill
        let ty = (gy - ph / 2).clamp(0, (h - ph).max(0));
        fill_rect(img, 0, ty, pw, ty + ph, pill_bg);
        draw_text(img, pad_x, ty + pad_y, &label, font_sz, pill_fg);
    }
}

pub fn annotate_image(
    base: &RgbImage,
    elements: &[UIElement],
    mon: &MonitorInfo,
    output_path: &Path,
) -> Result<(RgbImage, PathBuf), String> {
    let mut img = base.clone();
    let img_w = img.width() as i32;
    let img_h = img.height() as i32;

    // Draw subtle normalized 0..1000 ruler grid first so element boxes & IDs sit cleanly on top.
    draw_normalized_ruler_grid(&mut img);

    let box_thickness = ((img_w as f32) / 1280.0).clamp(1.0, 3.0).round() as i32;
    let label_font_sz = (img_h as f32 * 0.0105).clamp(11.5, 22.0);

    let uia_box = Rgb([225, 30, 30]);
    let uia_pill = Rgb([210, 20, 20]);
    let vis_box = Rgb([245, 95, 25]);
    let vis_pill = Rgb([220, 75, 15]);
    let white = Rgb([255, 255, 255]);

    for el in elements {
        let x1 = (el.rect[0] - mon.left).clamp(0, img_w - 1);
        let y1 = (el.rect[1] - mon.top).clamp(0, img_h - 1);
        let x2 = (el.rect[2] - mon.left).clamp(0, img_w - 1);
        let y2 = (el.rect[3] - mon.top).clamp(0, img_h - 1);
        if x2 <= x1 + 1 || y2 <= y1 + 1 {
            continue;
        }

        let is_vision = matches!(el.source.as_str(), "vision" | "icon" | "ocr");
        let box_col = if is_vision { vis_box } else { uia_box };
        let pill_col = if is_vision { vis_pill } else { uia_pill };

        stroke_rect(&mut img, x1, y1, x2, y2, box_thickness, box_col);

        let label = el.id.to_string();
        let (tw, th) = measure_text(&label, label_font_sz);
        let pad_x = 4;
        let pad_y = 1;
        let pill_w = tw + pad_x * 2;
        let pill_h = th + pad_y * 2;

        let lx = x1.clamp(0, (img_w - pill_w).max(0));
        let ly = if y1 >= pill_h {
            y1 - pill_h
        } else {
            y1.clamp(0, (img_h - pill_h).max(0))
        };

        fill_rect(&mut img, lx, ly, lx + pill_w, ly + pill_h, pill_col);
        draw_text(&mut img, lx + pad_x, ly + pad_y, &label, label_font_sz, white);
    }

    if let Some(parent) = output_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    img.save(output_path)
        .map_err(|e| format!("Failed to save annotated PNG: {e}"))?;

    Ok((img, output_path.to_path_buf()))
}

pub fn encode_jpeg_data_url(img: &RgbImage, max_width: u32, quality: u8) -> Result<String, String> {
    let resized = if img.width() > max_width {
        let scale = max_width as f32 / img.width() as f32;
        let nh = ((img.height() as f32 * scale).round() as u32).max(1);
        image::imageops::resize(img, max_width, nh, image::imageops::FilterType::Triangle)
    } else {
        img.clone()
    };

    let mut buf = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode(
            resized.as_raw(),
            resized.width(),
            resized.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("JPEG encode failed: {e}"))?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(format!("data:image/jpeg;base64,{b64}"))
}

pub fn save_click_debug(x: i32, y: i32, action: &str) -> Result<PathBuf, String> {
    let idx = CLICK_COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
    let mon = select_monitor_for_point(x, y);
    let mut img = capture_monitor(&mon)?;

    let w = img.width() as i32;
    let h = img.height() as i32;
    let ix = (x - mon.left).clamp(0, w - 1);
    let iy = (y - mon.top).clamp(0, h - 1);

    let red = Rgb([255, 45, 45]);
    let yellow = Rgb([255, 220, 0]);
    let dark = Rgb([18, 22, 30]);
    let white = Rgb([255, 255, 255]);

    // Crosshair + outer ring + bright yellow dot
    fill_rect(&mut img, ix - 22, iy - 1, ix + 23, iy + 2, red);
    fill_rect(&mut img, ix - 1, iy - 22, ix + 2, iy + 23, red);
    draw_circle_outline(&mut img, ix, iy, 14, 3, red);
    draw_circle_filled(&mut img, ix, iy, 5, yellow);

    let label = format!("#{idx} {action} ({x}, {y})");
    let (tw, th) = measure_text(&label, 15.0);
    let pill_w = tw + 12;
    let pill_h = th + 6;
    let lx = (ix + 18).clamp(0, (w - pill_w).max(0));
    let ly = (iy - pill_h - 8).clamp(0, (h - pill_h).max(0));

    fill_rect(&mut img, lx, ly, lx + pill_w, ly + pill_h, dark);
    stroke_rect(&mut img, lx, ly, lx + pill_w, ly + pill_h, 2, red);
    draw_text(&mut img, lx + 6, ly + 3, &label, 15.0, white);

    let dir = crate::project_root().join("debug");
    let _ = fs::create_dir_all(&dir);
    let numbered = dir.join(format!("click_{idx:03}.png"));
    let latest = dir.join("last_click.png");
    img.save_with_format(&numbered, ImageFormat::Png)
        .map_err(|e| format!("Failed saving click debug PNG: {e}"))?;
    let _ = img.save_with_format(&latest, ImageFormat::Png);
    Ok(numbered)
}
