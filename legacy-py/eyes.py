"""Stage 2: Phantom's eyes — UIA control inspection, mss capture, and PIL annotation."""

from __future__ import annotations

import ctypes
from ctypes import wintypes
from dataclasses import dataclass
from pathlib import Path
import sys
from typing import Iterable, Optional

# Ensure Per-Monitor DPI awareness is active before importing pywinauto / mss.
from hands import enable_dpi_awareness

enable_dpi_awareness()

import mss  # noqa: E402
from PIL import Image, ImageDraw, ImageFont  # noqa: E402
from pywinauto import Desktop  # noqa: E402

CLICKABLE_TYPES: frozenset[str] = frozenset(
    {
        # Core interactive controls
        "Button",
        "Edit",
        "MenuItem",
        "TabItem",
        "ListItem",
        "CheckBox",
        "Hyperlink",
        "ComboBox",
        "Document",
        # Layer 1 expanded WinUI 3 / Explorer / Office controls
        "DataItem",
        "TreeItem",
        "SplitButton",
        "RadioButton",
        "HeaderItem",
        "Slider",
        "ToggleButton",
    }
)

_PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_TOKEN_QUERY = 0x0008
_TOKEN_ELEVATION = 20

DEFAULT_ANNOTATED_PATH = Path("debug") / "annotated.png"
_click_counter: int = 0


@dataclass(frozen=True)
class UIElement:
    """A clickable element in physical screen coordinates (from UIA, Taskbar, OCR, or Icon detector)."""

    id: int
    type: str
    name: str
    rect: tuple[int, int, int, int]  # (left, top, right, bottom)
    source: str = "window"  # "window" | "taskbar" | "vision" | "icon" | "ocr"

    @property
    def center(self) -> tuple[int, int]:
        left, top, right, bottom = self.rect
        return ((left + right) // 2, (top + bottom) // 2)

    def format_line(self) -> str:
        clean_name = " ".join(self.name.split())
        tag_map = {
            "taskbar": " [Taskbar]",
            "vision": " [Vision]",
            "icon": " [Icon]",
            "ocr": " [OCR]",
        }
        suffix = tag_map.get(self.source, "")
        return f'{self.id}: {self.type} "{clean_name}"{suffix}'

    def to_dict(self) -> dict:
        return {
            "id": self.id,
            "type": self.type,
            "name": self.name,
            "rect": list(self.rect),
            "source": self.source,
        }


@dataclass
class Observation:
    """Combined 3-layer (UIA + Taskbar + OCR/Icon) snapshot of the active window."""

    window_title: str
    window_rect: tuple[int, int, int, int]
    monitor: dict
    elements: list[UIElement]
    text_list: str
    image_path: Path
    is_elevated: bool = False
    needs_elevation: bool = False
    used_vision: bool = False

    def get_element(self, element_id: int) -> Optional[UIElement]:
        for el in self.elements:
            if el.id == element_id:
                return el
        return None


# ---------------------------------------------------------------------------
# Helpers: mss monitors, fonts, geometry
# ---------------------------------------------------------------------------
def _open_mss():
    factory = getattr(mss, "MSS", mss.mss)
    return factory()


def _load_font(size: int = 14) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for font_name in ("segoeui.ttf", "arial.ttf", "consola.ttf"):
        try:
            return ImageFont.truetype(font_name, size=size)
        except OSError:
            continue
    return ImageFont.load_default()


def _intersection_area(a: tuple[int, int, int, int], b: tuple[int, int, int, int]) -> int:
    ix1 = max(a[0], b[0])
    iy1 = max(a[1], b[1])
    ix2 = min(a[2], b[2])
    iy2 = min(a[3], b[3])
    if ix2 <= ix1 or iy2 <= iy1:
        return 0
    return (ix2 - ix1) * (iy2 - iy1)


def _monitor_rect(mon: dict) -> tuple[int, int, int, int]:
    left = int(mon["left"])
    top = int(mon["top"])
    return (left, top, left + int(mon["width"]), top + int(mon["height"]))


def _select_monitor_for_rect(monitors: list[dict], rect: tuple[int, int, int, int]) -> dict:
    """Pick the physical monitor with the largest overlap with `rect`."""
    physical = monitors[1:] if len(monitors) > 1 else monitors
    best_mon = physical[0]
    best_area = -1
    for mon in physical:
        area = _intersection_area(rect, _monitor_rect(mon))
        if area > best_area:
            best_area = area
            best_mon = mon
    return best_mon


def _select_monitor_for_point(monitors: list[dict], x: int, y: int) -> dict:
    """Pick the physical monitor containing physical point (x, y)."""
    for mon in monitors[1:]:
        left, top, right, bottom = _monitor_rect(mon)
        if left <= x < right and top <= y < bottom:
            return mon
    return monitors[0]


def _clamp(value: int, low: int, high: int) -> int:
    return max(low, min(high, value))


# ---------------------------------------------------------------------------
# UIA Active Window Inspection & Elevation Detection (Layer 1)
# ---------------------------------------------------------------------------
def get_active_hwnd() -> int:
    """Return the Win32 handle of the current foreground window."""
    return int(ctypes.windll.user32.GetForegroundWindow())


def is_current_process_admin() -> bool:
    """Return True if Phantom itself is running with Administrator privileges."""
    if sys.platform != "win32":
        return False
    try:
        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


def is_window_elevated(hwnd: int) -> bool:
    """Return True if `hwnd` belongs to an elevated (Administrator) process."""
    if sys.platform != "win32" or not hwnd:
        return False
    pid = wintypes.DWORD(0)
    ctypes.windll.user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    if not pid.value:
        return False

    kernel32 = ctypes.windll.kernel32
    advapi32 = ctypes.windll.advapi32
    hproc = kernel32.OpenProcess(_PROCESS_QUERY_LIMITED_INFORMATION, False, pid.value)
    if not hproc:
        return int(kernel32.GetLastError()) == 5  # ERROR_ACCESS_DENIED
    try:
        htoken = wintypes.HANDLE()
        if not advapi32.OpenProcessToken(hproc, _TOKEN_QUERY, ctypes.byref(htoken)):
            return int(kernel32.GetLastError()) == 5
        try:
            elevation = wintypes.DWORD(0)
            ret_len = wintypes.DWORD(0)
            ok = advapi32.GetTokenInformation(
                htoken,
                _TOKEN_ELEVATION,
                ctypes.byref(elevation),
                ctypes.sizeof(elevation),
                ctypes.byref(ret_len),
            )
            return bool(ok and elevation.value)
        finally:
            kernel32.CloseHandle(htoken)
    finally:
        kernel32.CloseHandle(hproc)


def _get_taskbar_hwnds() -> list[int]:
    """Return Win32 handles for primary and any secondary Windows taskbars."""
    hwnds: list[int] = []
    user32 = ctypes.windll.user32
    primary = int(user32.FindWindowW("Shell_TrayWnd", None))
    if primary:
        hwnds.append(primary)
    secondary = 0
    while True:
        secondary = int(user32.FindWindowExW(0, secondary, "Shell_SecondaryTrayWnd", None))
        if not secondary:
            break
        hwnds.append(secondary)
    return hwnds


def _collect_controls(
    hwnd: int,
    source: str,
    bounds: Optional[tuple[int, int, int, int]],
    seen: set[tuple[str, str, tuple[int, int, int, int]]],
) -> tuple[str, tuple[int, int, int, int], list[tuple[str, str, tuple[int, int, int, int], str]]]:
    win = Desktop(backend="uia").window(handle=hwnd).wrapper_object()
    title = win.window_text() or ""
    wr = win.rectangle()
    win_rect = (int(wr.left), int(wr.top), int(wr.right), int(wr.bottom))

    collected: list[tuple[str, str, tuple[int, int, int, int], str]] = []
    for info in win.element_info.descendants():
        try:
            ctype = info.control_type
            if ctype not in CLICKABLE_TYPES:
                continue
            if not info.enabled or not info.visible:
                continue

            r = info.rectangle
            rect = (int(r.left), int(r.top), int(r.right), int(r.bottom))
            if (rect[2] - rect[0]) < 2 or (rect[3] - rect[1]) < 2:
                continue

            if bounds is not None and _intersection_area(rect, bounds) == 0:
                continue

            name = (info.name or "").strip()
            key = (ctype, name, rect)
            if key in seen:
                continue
            seen.add(key)
            collected.append((ctype, name, rect, source))
        except Exception:
            # Controls can disappear mid-scan (tooltips, animations, COM errors).
            continue

    return title, win_rect, collected


def list_active_elements(
    hwnd: Optional[int] = None,
    bounds: Optional[tuple[int, int, int, int]] = None,
    include_taskbar: bool = True,
) -> tuple[str, tuple[int, int, int, int], list[UIElement]]:
    """Inspect the active window (+ taskbar) via pywinauto (uia) for clickable controls.

    Returns:
        (window_title, window_rect, elements)
    """
    target_hwnd = hwnd or get_active_hwnd()
    if not target_hwnd:
        return ("", (0, 0, 0, 0), [])

    seen: set[tuple[str, str, tuple[int, int, int, int]]] = set()
    taskbar_hwnds = set(_get_taskbar_hwnds()) if include_taskbar else set()

    active_source = "taskbar" if target_hwnd in taskbar_hwnds else "window"
    window_title, window_rect, raw_items = _collect_controls(
        target_hwnd, active_source, bounds, seen
    )

    if include_taskbar:
        for tb_hwnd in taskbar_hwnds:
            if tb_hwnd == target_hwnd:
                continue
            try:
                _, _, tb_items = _collect_controls(tb_hwnd, "taskbar", bounds, seen)
                raw_items.extend(tb_items)
            except Exception:
                continue

    # Visual reading order: top-to-bottom bands, then left-to-right.
    raw_items.sort(key=lambda item: (item[2][1] // 12, item[2][0]))

    elements = [
        UIElement(id=idx, type=ctype, name=name, rect=rect, source=src)
        for idx, (ctype, name, rect, src) in enumerate(raw_items, start=1)
    ]
    return (window_title, window_rect, elements)


def format_elements(elements: Iterable[UIElement]) -> str:
    """Format elements as lines like: 14: Button "Save"."""
    return "\n".join(el.format_line() for el in elements)


# ---------------------------------------------------------------------------
# Screen Capture (mss) & PIL Annotation
# ---------------------------------------------------------------------------
def capture_screen(
    monitor_index: Optional[int] = None,
    target_rect: Optional[tuple[int, int, int, int]] = None,
) -> tuple[Image.Image, dict]:
    """Capture screen via mss, returning (PIL.Image, monitor_dict with offsets)."""
    with _open_mss() as sct:
        monitors = sct.monitors
        if monitor_index is not None:
            mon = monitors[monitor_index]
        elif target_rect is not None:
            mon = _select_monitor_for_rect(monitors, target_rect)
        else:
            mon = monitors[1] if len(monitors) > 1 else monitors[0]

        grab = sct.grab(mon)
        img = Image.frombytes("RGB", grab.size, grab.bgra, "raw", "BGRX")
        return img, dict(mon)


def annotate_screenshot(
    image: Image.Image,
    elements: Iterable[UIElement],
    monitor: dict,
    output_path: str | Path = DEFAULT_ANNOTATED_PATH,
) -> Path:
    """Draw numbered red boxes (accounting for monitor offsets) and save PNG."""
    annotated = image.copy()
    draw = ImageDraw.Draw(annotated)
    font = _load_font(size=14)

    mon_left = int(monitor["left"])
    mon_top = int(monitor["top"])
    img_w, img_h = annotated.size

    uia_box_color = (225, 30, 30)
    uia_tag_bg = (210, 20, 20)
    vision_box_color = (245, 95, 25)
    vision_tag_bg = (220, 75, 15)
    tag_fg = (255, 255, 255)

    for el in elements:
        x1 = _clamp(el.rect[0] - mon_left, 0, img_w - 1)
        y1 = _clamp(el.rect[1] - mon_top, 0, img_h - 1)
        x2 = _clamp(el.rect[2] - mon_left, 0, img_w - 1)
        y2 = _clamp(el.rect[3] - mon_top, 0, img_h - 1)
        if x2 <= x1 or y2 <= y1:
            continue

        is_vision = el.source in ("vision", "icon", "ocr")
        box_color = vision_box_color if is_vision else uia_box_color
        tag_bg = vision_tag_bg if is_vision else uia_tag_bg

        draw.rectangle([x1, y1, x2, y2], outline=box_color, width=2)

        label = str(el.id)
        bbox = draw.textbbox((0, 0), label, font=font)
        tw = bbox[2] - bbox[0]
        th = bbox[3] - bbox[1]
        pad_x, pad_y = 4, 2
        pill_w = tw + pad_x * 2
        pill_h = th + pad_y * 2

        # Place label just above the box when space allows, else inside top-left.
        lx = _clamp(x1, 0, max(0, img_w - pill_w))
        ly = y1 - pill_h if y1 >= pill_h else _clamp(y1, 0, max(0, img_h - pill_h))

        draw.rectangle([lx, ly, lx + pill_w, ly + pill_h], fill=tag_bg)
        draw.text((lx + pad_x - bbox[0], ly + pad_y - bbox[1]), label, fill=tag_fg, font=font)

    out = Path(output_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    annotated.save(out)
    return out


def _get_window_rect(hwnd: int) -> tuple[int, int, int, int]:
    """Fast Win32 GetWindowRect in physical pixels (avoids redundant UIA lookup)."""
    if not hwnd:
        return (0, 0, 0, 0)
    rect = wintypes.RECT()
    if ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(rect)):
        return (int(rect.left), int(rect.top), int(rect.right), int(rect.bottom))
    return (0, 0, 0, 0)


def _should_run_vision(
    win_elements: list[UIElement],
    win_rect: tuple[int, int, int, int],
    needs_elevation: bool,
    detect_mode: str,
) -> bool:
    """Decide whether to trigger Layer 2 (WinRT OCR) + Layer 3 (OmniParser v2 Icons)."""
    mode = detect_mode.lower().strip()
    if mode in ("off", "uia", "none"):
        return False
    if mode in ("always", "hybrid", "on"):
        return True

    # "auto": trigger whenever UIA is blocked or sparse on the active window.
    if needs_elevation or len(win_elements) < 10:
        return True

    win_area = max(1, (win_rect[2] - win_rect[0]) * (win_rect[3] - win_rect[1]))
    # Exclude huge container Document/Pane boxes when checking interior UIA coverage.
    small_area = sum(
        max(0, e.rect[2] - e.rect[0]) * max(0, e.rect[3] - e.rect[1])
        for e in win_elements
        if e.type != "Document" and (e.rect[2] - e.rect[0]) * (e.rect[3] - e.rect[1]) < win_area * 0.4
    )
    return (small_area / win_area) < 0.04


def _merge_uia_and_vision(
    uia_elements: list[UIElement],
    visual_boxes: list,
) -> list[UIElement]:
    """Merge UIA/Taskbar elements with local OCR/Icon detections, avoiding duplicate boxes."""
    import vision

    combined: list[tuple[str, str, tuple[int, int, int, int], str]] = [
        (el.type, el.name, el.rect, el.source) for el in uia_elements
    ]

    # Pre-filter small UIA elements (ignoring huge full-window Document/List boxes).
    non_container_uia = [
        el for el in uia_elements
        if el.type != "Document" and (el.rect[2] - el.rect[0]) * (el.rect[3] - el.rect[1]) < 400_000
    ]

    for vb in visual_boxes:
        duplicate = False
        vcx = (vb.rect[0] + vb.rect[2]) * 0.5
        vcy = (vb.rect[1] + vb.rect[3]) * 0.5
        for el in non_container_uia:
            if vision.box_iou(vb.rect, el.rect) >= 0.35:
                duplicate = True
                break
            if el.rect[0] <= vcx <= el.rect[2] and el.rect[1] <= vcy <= el.rect[3]:
                # Center lands inside an existing clickable UIA/Taskbar button -> keep UIA.
                duplicate = True
                break
        if not duplicate:
            combined.append((vb.type, vb.name, vb.rect, vb.source))

    combined.sort(key=lambda item: (item[2][1] // 12, item[2][0]))
    return [
        UIElement(id=idx, type=ctype, name=name, rect=rect, source=src)
        for idx, (ctype, name, rect, src) in enumerate(combined, start=1)
    ]


def observe(
    output_path: str | Path = DEFAULT_ANNOTATED_PATH,
    monitor_index: Optional[int] = None,
    hwnd: Optional[int] = None,
    include_taskbar: bool = True,
    detect_mode: str = "auto",
) -> Observation:
    """Inspect active window via 3-layer hybrid detection (UIA + WinRT OCR + OmniParser v2).

    detect_mode:
        - "auto"   : Layer 1 UIA + Taskbar always; Layer 2/3 OCR+Icons when UIA is blocked or sparse.
        - "always" : Always fuse UIA + Taskbar + WinRT OCR + OmniParser v2 Icons.
        - "off"    : Layer 1 UIA + Taskbar only.
    """
    target_hwnd = hwnd or get_active_hwnd()
    approx_rect = _get_window_rect(target_hwnd)
    elevated = is_window_elevated(target_hwnd)
    needs_elev = elevated and not is_current_process_admin()

    img, mon = capture_screen(monitor_index=monitor_index, target_rect=approx_rect)
    mon_bounds = _monitor_rect(mon)

    win_title, win_rect, elements = list_active_elements(
        hwnd=target_hwnd, bounds=mon_bounds, include_taskbar=include_taskbar
    )

    win_only = [e for e in elements if e.source == "window"]
    used_vision = False

    if _should_run_vision(win_only, win_rect, needs_elev, detect_mode):
        try:
            import vision

            mon_left, mon_top = int(mon["left"]), int(mon["top"])
            img_w, img_h = img.size
            crop_rect = (
                _clamp(win_rect[0] - mon_left, 0, img_w),
                _clamp(win_rect[1] - mon_top, 0, img_h),
                _clamp(win_rect[2] - mon_left, 0, img_w),
                _clamp(win_rect[3] - mon_top, 0, img_h),
            )
            visual_boxes = vision.detect_visual_elements(img, crop_rect, mon_left, mon_top)
            if visual_boxes:
                elements = _merge_uia_and_vision(elements, visual_boxes)
                used_vision = True
        except Exception:
            pass

    saved_path = annotate_screenshot(img, elements, mon, output_path=output_path)
    text_list = format_elements(elements)

    return Observation(
        window_title=win_title,
        window_rect=win_rect,
        monitor=mon,
        elements=elements,
        text_list=text_list,
        image_path=saved_path,
        is_elevated=elevated,
        needs_elevation=needs_elev,
        used_vision=used_vision,
    )


# ---------------------------------------------------------------------------
# Click Target Debug Visualization
# ---------------------------------------------------------------------------
def save_click_debug(
    x: int,
    y: int,
    action: str = "click",
    debug_dir: str | Path = "debug",
) -> Path:
    """Capture screen and draw a visible target dot at physical (x, y) before clicking."""
    global _click_counter
    _click_counter += 1

    with _open_mss() as sct:
        mon = _select_monitor_for_point(sct.monitors, int(x), int(y))
        grab = sct.grab(mon)
        img = Image.frombytes("RGB", grab.size, grab.bgra, "raw", "BGRX")

    ix = int(x) - int(mon["left"])
    iy = int(y) - int(mon["top"])
    img_w, img_h = img.size
    ix = _clamp(ix, 0, img_w - 1)
    iy = _clamp(iy, 0, img_h - 1)

    draw = ImageDraw.Draw(img)
    font = _load_font(size=14)

    # Crosshair + target ring + solid center dot.
    arm = 20
    draw.line([(ix - arm, iy), (ix + arm, iy)], fill=(255, 40, 40), width=2)
    draw.line([(ix, iy - arm), (ix, iy + arm)], fill=(255, 40, 40), width=2)
    draw.ellipse([ix - 14, iy - 14, ix + 14, iy + 14], outline=(255, 40, 40), width=3)
    draw.ellipse([ix - 5, iy - 5, ix + 5, iy + 5], fill=(255, 220, 0), outline=(180, 0, 0), width=2)

    label = f"#{_click_counter} {action} ({x}, {y})"
    bbox = draw.textbbox((0, 0), label, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    pad_x, pad_y = 6, 3
    pill_w, pill_h = tw + pad_x * 2, th + pad_y * 2

    lx = _clamp(ix + 18, 0, max(0, img_w - pill_w))
    ly = _clamp(iy - pill_h - 8, 0, max(0, img_h - pill_h))
    draw.rectangle([lx, ly, lx + pill_w, ly + pill_h], fill=(20, 20, 20), outline=(255, 40, 40), width=2)
    draw.text((lx + pad_x - bbox[0], ly + pad_y - bbox[1]), label, fill=(255, 255, 255), font=font)

    out_dir = Path(debug_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    numbered_path = out_dir / f"click_{_click_counter:03d}.png"
    latest_path = out_dir / "last_click.png"
    img.save(numbered_path)
    img.save(latest_path)
    return numbered_path
