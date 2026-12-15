"""Stage 1: Phantom's hands — visible cursor gliding, clicking, typing, and kill switch."""

from __future__ import annotations

import ctypes
import math
import sys
import threading
import time
from pathlib import Path
from typing import Callable, Optional, Sequence

# ---------------------------------------------------------------------------
# DPI awareness MUST be set before importing pyautogui / Win32 screen APIs.
# ---------------------------------------------------------------------------
_DPI_INITIALIZED = False


def enable_dpi_awareness() -> None:
    """Set Per-Monitor DPI awareness (2) so all coordinates are physical pixels."""
    global _DPI_INITIALIZED
    if _DPI_INITIALIZED or sys.platform != "win32":
        return
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)  # PROCESS_PER_MONITOR_DPI_AWARE
    except (AttributeError, OSError):
        try:
            ctypes.windll.user32.SetProcessDPIAware()
        except (AttributeError, OSError):
            pass
    _DPI_INITIALIZED = True


enable_dpi_awareness()

import pyautogui  # noqa: E402

pyautogui.FAILSAFE = True
pyautogui.PAUSE = 0.05

# ---------------------------------------------------------------------------
# Global Esc Kill Switch
# ---------------------------------------------------------------------------
VK_ESCAPE = 0x1B


class TaskAborted(Exception):
    """Raised when the user presses Esc to abort the current Phantom task."""


class _EscKillSwitch:
    """Lightweight global Esc listener using Win32 GetAsyncKeyState (no admin needed)."""

    def __init__(self, poll_interval: float = 0.015) -> None:
        self._poll_interval = poll_interval
        self._abort_event = threading.Event()
        self._suppress_until: float = 0.0
        self._started = False
        self._lock = threading.Lock()
        self._user32 = ctypes.windll.user32 if sys.platform == "win32" else None

    def _flush_key_state(self) -> None:
        if self._user32 is not None:
            self._user32.GetAsyncKeyState(VK_ESCAPE)

    def start(self) -> None:
        with self._lock:
            if self._started or self._user32 is None:
                return
            self._flush_key_state()
            self._started = True
            t = threading.Thread(target=self._loop, name="phantom-esc-killswitch", daemon=True)
            t.start()

    def _loop(self) -> None:
        assert self._user32 is not None
        while True:
            state = self._user32.GetAsyncKeyState(VK_ESCAPE)
            if state & 0x8001:  # currently down (0x8000) or pressed since last poll (0x0001)
                if time.monotonic() >= self._suppress_until:
                    self._abort_event.set()
            time.sleep(self._poll_interval)

    def suppress(self, duration: float = 0.2) -> None:
        """Temporarily ignore Esc while Phantom itself sends a synthetic Esc key."""
        self._suppress_until = max(self._suppress_until, time.monotonic() + duration)
        self._flush_key_state()

    def reset(self) -> None:
        """Clear abort state before starting a new task."""
        self._flush_key_state()
        self._abort_event.clear()

    def abort(self) -> None:
        self._abort_event.set()

    @property
    def is_aborted(self) -> bool:
        return self._abort_event.is_set()

    def check(self) -> None:
        if self._user32 is not None and time.monotonic() >= self._suppress_until:
            if self._user32.GetAsyncKeyState(VK_ESCAPE) & 0x8000:
                self._abort_event.set()
        if self._abort_event.is_set():
            raise TaskAborted("Task aborted by Esc kill switch.")


_kill_switch = _EscKillSwitch()
_kill_switch.start()


def reset_abort() -> None:
    """Reset the global Esc kill switch before starting a task."""
    _kill_switch.reset()


def abort_task() -> None:
    """Programmatically trigger task abort."""
    _kill_switch.abort()


def is_aborted() -> bool:
    """Return True if the global kill switch has been triggered."""
    return _kill_switch.is_aborted


def check_abort() -> None:
    """Raise TaskAborted immediately if Esc has been pressed."""
    _kill_switch.check()


def sleep(seconds: float) -> None:
    """Abort-aware sleep so waiting steps stop promptly on Esc."""
    end = time.monotonic() + max(0.0, seconds)
    while True:
        check_abort()
        remaining = end - time.monotonic()
        if remaining <= 0:
            break
        time.sleep(min(0.02, remaining))


# ---------------------------------------------------------------------------
# Debug Mode (saves a dot at the click target before every click)
# ---------------------------------------------------------------------------
_debug_mode: bool = False
_debug_dir: Path = Path("debug")
_before_click_hook: Optional[Callable[[int, int, str, Path], None]] = None


def set_debug_mode(
    enabled: bool,
    debug_dir: str | Path = "debug",
    before_click_hook: Optional[Callable[[int, int, str, Path], None]] = None,
) -> None:
    """Enable/disable saving a screenshot with a dot at the click target before every click."""
    global _debug_mode, _debug_dir, _before_click_hook
    _debug_mode = enabled
    _debug_dir = Path(debug_dir)
    if before_click_hook is not None:
        _before_click_hook = before_click_hook


def is_debug_mode() -> bool:
    return _debug_mode


def _save_debug_dot(x: int, y: int, action: str) -> None:
    if not _debug_mode:
        return
    if _before_click_hook is not None:
        _before_click_hook(x, y, action, _debug_dir)
        return
    # Lazy import keeps hands.py standalone when debug mode is off.
    import eyes

    eyes.save_click_debug(x, y, action=action, debug_dir=_debug_dir)


# ---------------------------------------------------------------------------
# Unicode-safe SendInput fallback for non-ASCII characters
# ---------------------------------------------------------------------------
_INPUT_KEYBOARD = 1
_KEYEVENTF_UNICODE = 0x0004
_KEYEVENTF_KEYUP = 0x0002


class _KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", ctypes.c_ushort),
        ("wScan", ctypes.c_ushort),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_long),
        ("dy", ctypes.c_long),
        ("mouseData", ctypes.c_ulong),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _HARDWAREINPUT(ctypes.Structure):
    _fields_ = [
        ("uMsg", ctypes.c_ulong),
        ("wParamL", ctypes.c_ushort),
        ("wParamH", ctypes.c_ushort),
    ]


class _INPUT_UNION(ctypes.Union):
    _fields_ = [("ki", _KEYBDINPUT), ("mi", _MOUSEINPUT), ("hi", _HARDWAREINPUT)]


class _INPUT(ctypes.Structure):
    _fields_ = [("type", ctypes.c_ulong), ("union", _INPUT_UNION)]


def _send_unicode_char(ch: str) -> None:
    """Type a single Unicode character on Windows via SendInput."""
    code = ord(ch)
    inputs = (_INPUT * 2)()
    inputs[0].type = _INPUT_KEYBOARD
    inputs[0].union.ki = _KEYBDINPUT(0, code, _KEYEVENTF_UNICODE, 0, 0)
    inputs[1].type = _INPUT_KEYBOARD
    inputs[1].union.ki = _KEYBDINPUT(0, code, _KEYEVENTF_UNICODE | _KEYEVENTF_KEYUP, 0, 0)
    ctypes.windll.user32.SendInput(2, ctypes.byref(inputs), ctypes.sizeof(_INPUT))


# ---------------------------------------------------------------------------
# Core Mouse & Keyboard Actions
# ---------------------------------------------------------------------------
DEFAULT_MOVE_DURATION = 0.32
MIN_MOVE_DURATION = 0.18
MAX_MOVE_DURATION = 0.42

_KEY_ALIASES = {
    "control": "ctrl",
    "windows": "win",
    "super": "win",
    "cmd": "win",
    "meta": "win",
    "return": "enter",
    "escape": "esc",
    "del": "delete",
    "pgup": "pageup",
    "pgdn": "pagedown",
}


def get_position() -> tuple[int, int]:
    """Return current cursor position in physical screen pixels."""
    pos = pyautogui.position()
    return (int(pos.x), int(pos.y))


def _adaptive_duration(start_x: int, start_y: int, target_x: int, target_y: int) -> float:
    """Compute a snappy, natural glide duration scaled by distance."""
    dist = math.hypot(target_x - start_x, target_y - start_y)
    return min(MAX_MOVE_DURATION, max(MIN_MOVE_DURATION, dist / 3200.0))


def move_to(x: int, y: int, duration: Optional[float] = None) -> None:
    """Visibly glide the cursor to (x, y) using pyautogui.easeInOutQuad."""
    check_abort()
    target_x, target_y = int(round(x)), int(round(y))
    start_x, start_y = get_position()

    move_dur = _adaptive_duration(start_x, start_y, target_x, target_y) if duration is None else duration

    if move_dur <= 0 or (start_x == target_x and start_y == target_y):
        pyautogui.moveTo(target_x, target_y, duration=0, _pause=False)
        check_abort()
        return

    fps = 100
    steps = max(4, int(round(move_dur * fps)))
    step_delay = move_dur / steps
    start_time = time.perf_counter()

    for i in range(1, steps + 1):
        check_abort()
        t = i / steps
        eased = pyautogui.easeInOutQuad(t)
        nx = int(round(start_x + (target_x - start_x) * eased))
        ny = int(round(start_y + (target_y - start_y) * eased))
        # moveTo enforces pyautogui.FAILSAFE on every step.
        pyautogui.moveTo(nx, ny, duration=0, _pause=False)

        expected_elapsed = i * step_delay
        actual_elapsed = time.perf_counter() - start_time
        remaining = expected_elapsed - actual_elapsed
        if remaining > 0:
            time.sleep(remaining)

    check_abort()


def click(
    x: Optional[int] = None,
    y: Optional[int] = None,
    duration: Optional[float] = None,
) -> None:
    """Glide to (x, y) if provided, then left-click."""
    check_abort()
    if x is not None and y is not None:
        move_to(x, y, duration=duration)
    tx, ty = get_position()
    check_abort()
    _save_debug_dot(tx, ty, "click")
    pyautogui.click()


def double_click(
    x: Optional[int] = None,
    y: Optional[int] = None,
    duration: Optional[float] = None,
) -> None:
    """Glide to (x, y) if provided, then double-click."""
    check_abort()
    if x is not None and y is not None:
        move_to(x, y, duration=duration)
    tx, ty = get_position()
    check_abort()
    _save_debug_dot(tx, ty, "double_click")
    pyautogui.doubleClick()


def right_click(
    x: Optional[int] = None,
    y: Optional[int] = None,
    duration: Optional[float] = None,
) -> None:
    """Glide to (x, y) if provided, then right-click."""
    check_abort()
    if x is not None and y is not None:
        move_to(x, y, duration=duration)
    tx, ty = get_position()
    check_abort()
    _save_debug_dot(tx, ty, "right_click")
    pyautogui.rightClick()


def type_text(text: str, interval: float = 0.03) -> None:
    """Type text visibly character-by-character, checking Esc between keystrokes."""
    check_abort()
    for ch in text:
        check_abort()
        if ch == "\n":
            pyautogui.press("enter", _pause=False)
        elif ch == "\t":
            pyautogui.press("tab", _pause=False)
        elif 32 <= ord(ch) <= 126:
            pyautogui.write(ch, interval=0, _pause=False)
        elif sys.platform == "win32":
            pyautogui.failSafeCheck()
            _send_unicode_char(ch)
        else:
            pyautogui.write(ch, interval=0, _pause=False)
        if interval > 0:
            sleep(interval)
    check_abort()


def _parse_combo(combo: str | Sequence[str]) -> list[str]:
    if isinstance(combo, str):
        raw = combo.strip()
        if raw == "+":
            parts = ["+"]
        else:
            parts = [p.strip().lower() for p in raw.split("+") if p.strip()]
    else:
        parts = [str(p).strip().lower() for p in combo if str(p).strip()]
    return [_KEY_ALIASES.get(k, k) for k in parts]


def press_key(combo: str | Sequence[str]) -> None:
    """Press a single key (e.g. 'enter') or hotkey combo (e.g. 'win+r', 'ctrl+s')."""
    check_abort()
    keys = _parse_combo(combo)
    if not keys:
        return

    if "esc" in keys:
        _kill_switch.suppress(0.25)

    if len(keys) == 1:
        pyautogui.press(keys[0])
    else:
        pyautogui.hotkey(*keys, interval=0.05)
    check_abort()


def scroll(
    clicks: int,
    x: Optional[int] = None,
    y: Optional[int] = None,
    duration: Optional[float] = None,
) -> None:
    """Scroll vertically (positive = up, negative = down), optionally moving first."""
    check_abort()
    if x is not None and y is not None:
        move_to(x, y, duration=duration)
    check_abort()
    pyautogui.scroll(int(clicks))
    check_abort()
