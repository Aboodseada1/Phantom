"""Local hybrid vision engine: Layer 2 (WinRT Native OCR) + Layer 3 (OmniParser v2 ONNX)."""

from __future__ import annotations

import asyncio
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
import re
import threading
import urllib.request
from typing import Optional

import numpy as np
from PIL import Image

MODEL_DIR = Path(__file__).resolve().parent / "models"
OMNIPARSER_PATH = MODEL_DIR / "omniparser_v2_icon_detect.onnx"
OMNIPARSER_URL = (
    "https://huggingface.co/onnx-community/OmniParser-v2.0_icon_detect/resolve/main/onnx/model.onnx"
)

_init_lock = threading.Lock()
_ort_session = None
_winrt_ocr_engine = None
_pool = ThreadPoolExecutor(max_workers=2, thread_name_prefix="phantom-vision")

# Noise pattern for skipping dense numeric table cells (e.g. "0%", "12.4 MB", "0.0")
# when OmniParser already detects interactive rows/buttons.
_STAT_NOISE_RE = re.compile(r"^[\d.,:%/+\-\s]+(?:%|ms|mb|gb|kb|b|mbps|kbps|ghz|mhz)?$", re.IGNORECASE)


@dataclass(frozen=True)
class VisualBox:
    """A visually detected clickable element in physical screen coordinates."""

    type: str        # "Control" | "Icon" | "Text"
    name: str
    rect: tuple[int, int, int, int]  # (left, top, right, bottom)
    source: str      # "vision" | "icon" | "ocr"
    score: float = 1.0


# ---------------------------------------------------------------------------
# Geometry Helpers
# ---------------------------------------------------------------------------
def _area(r: tuple[int, int, int, int]) -> int:
    return max(0, r[2] - r[0]) * max(0, r[3] - r[1])


def _inter_area(a: tuple[int, int, int, int], b: tuple[int, int, int, int]) -> int:
    ix1 = max(a[0], b[0])
    iy1 = max(a[1], b[1])
    ix2 = min(a[2], b[2])
    iy2 = min(a[3], b[3])
    if ix2 <= ix1 or iy2 <= iy1:
        return 0
    return (ix2 - ix1) * (iy2 - iy1)


def box_iou(a: tuple[int, int, int, int], b: tuple[int, int, int, int]) -> float:
    inter = _inter_area(a, b)
    if inter <= 0:
        return 0.0
    union = _area(a) + _area(b) - inter
    return inter / union if union > 0 else 0.0


def _containment(inner: tuple[int, int, int, int], outer: tuple[int, int, int, int]) -> float:
    a = _area(inner)
    if a <= 0:
        return 0.0
    return _inter_area(inner, outer) / a


def _center_in(inner: tuple[int, int, int, int], outer: tuple[int, int, int, int]) -> bool:
    cx = (inner[0] + inner[2]) * 0.5
    cy = (inner[1] + inner[3]) * 0.5
    return outer[0] <= cx <= outer[2] and outer[1] <= cy <= outer[3]


# ---------------------------------------------------------------------------
# Layer 2: Windows 11 Native OCR (WinRT - ~65ms offline)
# ---------------------------------------------------------------------------
def _get_winrt_ocr_engine():
    global _winrt_ocr_engine
    if _winrt_ocr_engine is not None:
        return _winrt_ocr_engine
    with _init_lock:
        if _winrt_ocr_engine is None:
            from winrt.windows.media.ocr import OcrEngine

            engine = OcrEngine.try_create_from_user_profile_languages()
            if engine is None:
                from winrt.windows.globalization import Language

                engine = OcrEngine.try_create_from_language(Language("en-US"))
            _winrt_ocr_engine = engine
    return _winrt_ocr_engine


def _run_winrt_ocr(crop_rgb: Image.Image) -> list[tuple[str, tuple[int, int, int, int]]]:
    """Run Windows 11 native WinRT OCR on an RGB crop -> [(text, (x1, y1, x2, y2))]."""
    try:
        from winrt.windows.graphics.imaging import (
            BitmapAlphaMode,
            BitmapPixelFormat,
            SoftwareBitmap,
        )
        from winrt.windows.storage.streams import DataWriter
    except ImportError:
        return []

    engine = _get_winrt_ocr_engine()
    if engine is None:
        return []

    rgba = crop_rgb.convert("RGBA")
    iw, ih = rgba.size
    if iw < 8 or ih < 8:
        return []

    raw = rgba.tobytes("raw", "BGRA")

    async def _recognize():
        writer = DataWriter()
        writer.write_bytes(raw)
        buf = writer.detach_buffer()
        sbmp = SoftwareBitmap.create_copy_from_buffer(
            buf,
            BitmapPixelFormat.BGRA8,
            iw,
            ih,
            BitmapAlphaMode.PREMULTIPLIED,
        )
        return await engine.recognize_async(sbmp)

    result = asyncio.run(_recognize())
    items: list[tuple[str, tuple[int, int, int, int]]] = []

    for line in result.lines:
        words = list(line.words)
        if not words:
            continue
        text = " ".join(w.text for w in words).strip()
        if not text:
            continue
        x1 = int(min(w.bounding_rect.x for w in words))
        y1 = int(min(w.bounding_rect.y for w in words))
        x2 = int(max(w.bounding_rect.x + w.bounding_rect.width for w in words))
        y2 = int(max(w.bounding_rect.y + w.bounding_rect.height for w in words))
        if (x2 - x1) >= 4 and (y2 - y1) >= 4:
            items.append((text, (x1, y1, x2, y2)))

    return items


# ---------------------------------------------------------------------------
# Layer 3: Microsoft OmniParser v2.0 ONNX Icon Detector (~140ms offline)
# ---------------------------------------------------------------------------
def ensure_omniparser_model() -> Optional[Path]:
    """Ensure models/omniparser_v2_icon_detect.onnx is present locally."""
    if OMNIPARSER_PATH.is_file() and OMNIPARSER_PATH.stat().st_size > 1_000_000:
        return OMNIPARSER_PATH
    try:
        MODEL_DIR.mkdir(parents=True, exist_ok=True)
        tmp = OMNIPARSER_PATH.with_suffix(".onnx.part")
        req = urllib.request.Request(OMNIPARSER_URL, headers={"User-Agent": "Phantom/1.0"})
        with urllib.request.urlopen(req, timeout=60) as r, open(tmp, "wb") as f:
            while True:
                chunk = r.read(1024 * 256)
                if not chunk:
                    break
                f.write(chunk)
        tmp.replace(OMNIPARSER_PATH)
        return OMNIPARSER_PATH
    except Exception:
        return None


def _get_icon_session():
    global _ort_session
    if _ort_session is not None:
        return _ort_session
    with _init_lock:
        if _ort_session is None:
            try:
                import onnxruntime as ort
            except ImportError:
                return None
            model_path = ensure_omniparser_model()
            if model_path is None:
                return None
            opts = ort.SessionOptions()
            opts.intra_op_num_threads = 6
            opts.inter_op_num_threads = 1
            opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
            _ort_session = ort.InferenceSession(
                str(model_path),
                sess_options=opts,
                providers=["CPUExecutionProvider"],
            )
    return _ort_session


def _run_icon_detector(
    crop_rgb: Image.Image,
    conf_threshold: float = 0.18,
    iou_threshold: float = 0.45,
) -> list[tuple[float, tuple[int, int, int, int]]]:
    """Run OmniParser v2.0 YOLOv8 ONNX on an RGB crop -> [(conf, (x1, y1, x2, y2))]."""
    sess = _get_icon_session()
    if sess is None:
        return []

    cw, ch = crop_rgb.size
    if cw < 16 or ch < 16:
        return []

    # Standard YOLOv8 letterbox to 640x640
    size = 640
    scale = min(size / cw, size / ch)
    nw, nh = max(1, int(round(cw * scale))), max(1, int(round(ch * scale)))
    pad_x = (size - nw) // 2
    pad_y = (size - nh) // 2

    resized = crop_rgb.resize((nw, nh), Image.Resampling.BILINEAR)
    canvas = Image.new("RGB", (size, size), (114, 114, 114))
    canvas.paste(resized, (pad_x, pad_y))

    arr = np.asarray(canvas, dtype=np.float32) * (1.0 / 255.0)
    tensor = np.transpose(arr, (2, 0, 1))[None, ...]

    input_name = sess.get_inputs()[0].name
    out = sess.run(None, {input_name: tensor})[0]  # (1, 5, 8400)
    preds = out[0].T
    mask = preds[:, 4] >= conf_threshold
    preds = preds[mask]
    if len(preds) == 0:
        return []

    cx, cy, bw, bh, conf = preds[:, 0], preds[:, 1], preds[:, 2], preds[:, 3], preds[:, 4]
    x1 = np.clip((cx - bw * 0.5 - pad_x) / scale, 0, cw - 1)
    y1 = np.clip((cy - bh * 0.5 - pad_y) / scale, 0, ch - 1)
    x2 = np.clip((cx + bw * 0.5 - pad_x) / scale, 0, cw - 1)
    y2 = np.clip((cy + bh * 0.5 - pad_y) / scale, 0, ch - 1)

    # Fast NumPy NMS
    order = np.argsort(-conf)
    keep: list[int] = []
    while len(order) > 0:
        i = int(order[0])
        keep.append(i)
        if len(order) == 1:
            break
        rest = order[1:]
        xx1 = np.maximum(x1[i], x1[rest])
        yy1 = np.maximum(y1[i], y1[rest])
        xx2 = np.minimum(x2[i], x2[rest])
        yy2 = np.minimum(y2[i], y2[rest])
        inter = np.maximum(0.0, xx2 - xx1) * np.maximum(0.0, yy2 - yy1)
        area_i = np.maximum(1.0, (x2[i] - x1[i]) * (y2[i] - y1[i]))
        area_r = np.maximum(1.0, (x2[rest] - x1[rest]) * (y2[rest] - y1[rest]))
        iou = inter / (area_i + area_r - inter + 1e-6)
        order = rest[iou < iou_threshold]

    results: list[tuple[float, tuple[int, int, int, int]]] = []
    max_box_area = cw * ch * 0.45  # Ignore huge container boxes covering half the window.
    for idx in keep:
        rx1, ry1, rx2, ry2 = int(round(x1[idx])), int(round(y1[idx])), int(round(x2[idx])), int(round(y2[idx]))
        w, h = rx2 - rx1, ry2 - ry1
        if w < 8 or h < 8 or (w * h) > max_box_area:
            continue
        results.append((float(conf[idx]), (rx1, ry1, rx2, ry2)))

    return results


# ---------------------------------------------------------------------------
# Parallel Fusion: Layer 2 (WinRT OCR) + Layer 3 (OmniParser v2 Icons)
# ---------------------------------------------------------------------------
def detect_visual_elements(
    image: Image.Image,
    crop_img_rect: tuple[int, int, int, int],
    mon_left: int,
    mon_top: int,
    enable_ocr: bool = True,
    enable_icons: bool = True,
    icon_conf: float = 0.22,
) -> list[VisualBox]:
    """Run local WinRT OCR and OmniParser v2 in parallel on the window crop and fuse results.

    Args:
        image: Full monitor PIL RGB image.
        crop_img_rect: Active window region in image coordinates (x1, y1, x2, y2).
        mon_left, mon_top: Physical screen offset of the captured monitor.

    Returns:
        Fused list of VisualBox in global physical screen coordinates.
    """
    cx1, cy1, cx2, cy2 = crop_img_rect
    if (cx2 - cx1) < 16 or (cy2 - cy1) < 16:
        return []

    crop = image.crop((cx1, cy1, cx2, cy2)).convert("RGB")
    ox = mon_left + cx1
    oy = mon_top + cy1

    fut_ocr = _pool.submit(_run_winrt_ocr, crop) if enable_ocr else None
    fut_icons = _pool.submit(_run_icon_detector, crop, icon_conf) if enable_icons else None

    ocr_raw = fut_ocr.result() if fut_ocr is not None else []
    icon_raw = fut_icons.result() if fut_icons is not None else []

    # Translate local crop coords to global physical screen coords.
    ocr_items = [
        (txt, (r[0] + ox, r[1] + oy, r[2] + ox, r[3] + oy))
        for txt, r in ocr_raw
    ]
    icon_items = [
        (conf, (r[0] + ox, r[1] + oy, r[2] + ox, r[3] + oy))
        for conf, r in icon_raw
    ]

    fused: list[VisualBox] = []
    used_ocr: set[int] = set()

    # 1. Start from OmniParser v2 boxes and attach any OCR text inside each box.
    for conf, irect in icon_items:
        matched: list[tuple[int, int, str]] = []
        for idx, (txt, orect) in enumerate(ocr_items):
            if _center_in(orect, irect) or _containment(orect, irect) >= 0.5:
                matched.append((orect[1] // 10, orect[0], txt))
                used_ocr.add(idx)

        if matched:
            matched.sort(key=lambda m: (m[0], m[1]))
            label = " ".join(m[2] for m in matched).strip()
            fused.append(
                VisualBox(type="Control", name=label, rect=irect, source="vision", score=conf)
            )
        else:
            fused.append(
                VisualBox(type="Icon", name="", rect=irect, source="icon", score=conf)
            )

    # 2. Keep meaningful unmatched OCR text labels (e.g. menu items, headings, links).
    has_icons = len(icon_items) > 0
    for idx, (txt, orect) in enumerate(ocr_items):
        if idx in used_ocr:
            continue
        clean = txt.strip()
        if len(clean) < 2:
            continue
        # Skip dense pure-number table cells ("0%", "12.4 MB") when icons already cover rows.
        if has_icons and _STAT_NOISE_RE.match(clean):
            continue
        # Pad tiny text bbox slightly so it's easier to see and click.
        padded = (orect[0] - 3, orect[1] - 2, orect[2] + 3, orect[3] + 2)
        fused.append(
            VisualBox(type="Text", name=clean, rect=padded, source="ocr", score=0.9)
        )

    # 3. Remove nested/duplicate low-score vision boxes that heavily overlap higher-score ones.
    fused.sort(key=lambda b: (1 if b.name else 0, b.score), reverse=True)
    deduped: list[VisualBox] = []
    for box in fused:
        duplicate = False
        for kept in deduped:
            if box_iou(box.rect, kept.rect) >= 0.55:
                duplicate = True
                break
            # Drop unnamed icon nested inside a named control of similar size.
            if not box.name and kept.name and _containment(box.rect, kept.rect) >= 0.85:
                duplicate = True
                break
        if not duplicate:
            deduped.append(box)

    return deduped
