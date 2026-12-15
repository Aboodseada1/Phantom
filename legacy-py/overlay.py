"""Floating, click-through Windows 11 HUD overlay showing Phantom's live goal & progress."""

from __future__ import annotations

import ctypes
import gc
import queue
import sys
import threading
import time
from typing import Optional

from hands import enable_dpi_awareness

enable_dpi_awareness()

import tkinter as tk  # noqa: E402

# Win32 window style constants
_GWL_EXSTYLE = -20
_WS_EX_LAYERED = 0x00080000
_WS_EX_TRANSPARENT = 0x00000020
_WS_EX_TOOLWINDOW = 0x00000080
_WS_EX_NOACTIVATE = 0x08000000
_WS_EX_TOPMOST = 0x00000008
_WDA_EXCLUDEFROMCAPTURE = 0x00000011

_SWP_NOMOVE = 0x0002
_SWP_NOSIZE = 0x0001
_SWP_NOACTIVATE = 0x0010
_SWP_SHOWWINDOW = 0x0040
_SWP_FRAMECHANGED = 0x0020
_SW_SHOWNOACTIVATE = 4
_HWND_TOPMOST = -1

_STATE_COLORS = {
    "observing": "#38BDF8",  # sky cyan
    "thinking": "#A78BFA",   # violet
    "acting": "#F59E0B",     # amber
    "done": "#22C55E",       # emerald
    "failed": "#EF4444",     # red
    "aborted": "#EF4444",    # red
}


def _apply_win32_overlay_styles(root: tk.Tk) -> int:
    """Make the overlay click-through, non-focus-stealing, rounded, and invisible to capture."""
    if sys.platform != "win32":
        return 0
    try:
        user32 = ctypes.windll.user32
        root.update_idletasks()
        hwnd = int(user32.GetParent(root.winfo_id()) or root.winfo_id())

        style = user32.GetWindowLongW(hwnd, _GWL_EXSTYLE)
        new_style = (
            style
            | _WS_EX_LAYERED
            | _WS_EX_TRANSPARENT
            | _WS_EX_TOOLWINDOW
            | _WS_EX_NOACTIVATE
            | _WS_EX_TOPMOST
        )
        user32.SetWindowLongW(hwnd, _GWL_EXSTYLE, new_style)

        # Hide from mss/BitBlt screen capture so the HUD never covers UI elements for eyes.py.
        user32.SetWindowDisplayAffinity(hwnd, _WDA_EXCLUDEFROMCAPTURE)

        # Native Windows 11 rounded corners (DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2).
        try:
            dwmapi = ctypes.windll.dwmapi
            pref = ctypes.c_int(2)
            dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(pref), ctypes.sizeof(pref))
        except Exception:
            pass

        # Show without activating or stealing foreground focus.
        user32.ShowWindow(hwnd, _SW_SHOWNOACTIVATE)
        user32.SetWindowPos(
            hwnd,
            _HWND_TOPMOST,
            0,
            0,
            0,
            0,
            _SWP_NOMOVE | _SWP_NOSIZE | _SWP_NOACTIVATE | _SWP_SHOWWINDOW | _SWP_FRAMECHANGED,
        )
        return hwnd
    except Exception:
        return 0


def _truncate(text: str, limit: int) -> str:
    clean = " ".join(text.split())
    if len(clean) <= limit:
        return clean
    return clean[: limit - 1].rstrip() + "…"


class GoalOverlay:
    """Thread-safe floating HUD displaying Phantom's current goal and step status."""

    def __init__(self, goal: str, max_steps: int = 15, enabled: bool = True) -> None:
        self.goal = goal
        self.max_steps = max_steps
        self.enabled = enabled
        self._queue: queue.Queue[tuple[str, dict]] = queue.Queue()
        self._ready = threading.Event()
        self._closed = threading.Event()
        self._thread: Optional[threading.Thread] = None

    def start(self) -> "GoalOverlay":
        if not self.enabled or self._thread is not None:
            return self
        self._thread = threading.Thread(
            target=self._run_tk, name="phantom-overlay", daemon=True
        )
        self._thread.start()
        self._ready.wait(timeout=2.0)
        return self

    def update(
        self,
        status: str,
        step: Optional[int] = None,
        state: str = "observing",
    ) -> None:
        if not self.enabled:
            return
        self._queue.put(
            (
                "update",
                {"status": status, "step": step, "state": state},
            )
        )

    def finish(self, message: str, state: str = "done", linger: float = 1.6) -> None:
        """Show final Done/Aborted/Failed status briefly, then close the overlay."""
        if not self.enabled:
            return
        self._queue.put(("update", {"status": message, "step": None, "state": state}))
        if linger > 0:
            time.sleep(linger)
        self.close()

    def close(self) -> None:
        if not self.enabled or self._thread is None:
            return
        self._queue.put(("close", {}))
        if self._thread.is_alive():
            self._closed.wait(timeout=2.0)
            self._thread.join(timeout=1.0)
        self._thread = None

    def __enter__(self) -> "GoalOverlay":
        return self.start()

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def _run_tk(self) -> None:
        try:
            root = tk.Tk()
            root.withdraw()
            root.overrideredirect(True)
            root.attributes("-topmost", True)
            root.attributes("-alpha", 0.93)

            bg = "#0D1117"
            card_bg = "#131922"
            accent = _STATE_COLORS["observing"]

            # Outer border frame (colored by active state)
            border = tk.Frame(root, bg=accent, padx=2, pady=2)
            border.pack(fill="both", expand=True)

            body = tk.Frame(border, bg=card_bg, padx=18, pady=12)
            body.pack(fill="both", expand=True)

            # Row 1: Pulsing dot + PHANTOM + step counter + Esc hint
            top_row = tk.Frame(body, bg=card_bg)
            top_row.pack(fill="x")

            dot_label = tk.Label(
                top_row,
                text="●",
                fg=accent,
                bg=card_bg,
                font=("Segoe UI", 11, "bold"),
            )
            dot_label.pack(side="left")

            brand_label = tk.Label(
                top_row,
                text=" PHANTOM",
                fg="#F8FAFC",
                bg=card_bg,
                font=("Segoe UI", 10, "bold"),
            )
            brand_label.pack(side="left")

            step_label = tk.Label(
                top_row,
                text=f"  •  Step 0/{self.max_steps}",
                fg="#94A3B8",
                bg=card_bg,
                font=("Segoe UI", 10),
            )
            step_label.pack(side="left")

            hint_label = tk.Label(
                top_row,
                text="ESC to stop",
                fg="#64748B",
                bg=card_bg,
                font=("Segoe UI", 9, "bold"),
            )
            hint_label.pack(side="right")

            # Row 2: Goal line
            goal_row = tk.Frame(body, bg=card_bg)
            goal_row.pack(fill="x", pady=(6, 2))

            tk.Label(
                goal_row,
                text="GOAL",
                fg=accent,
                bg="#1E293B",
                padx=6,
                pady=1,
                font=("Segoe UI", 8, "bold"),
            ).pack(side="left", padx=(0, 8))

            goal_label = tk.Label(
                goal_row,
                text=_truncate(self.goal, 78),
                fg="#F1F5F9",
                bg=card_bg,
                font=("Segoe UI", 11, "bold"),
                anchor="w",
            )
            goal_label.pack(side="left", fill="x", expand=True)

            # Row 3: Live status line
            status_label = tk.Label(
                body,
                text="Starting Phantom...",
                fg="#CBD5E1",
                bg=card_bg,
                font=("Segoe UI", 10),
                anchor="w",
                justify="left",
            )
            status_label.pack(fill="x", pady=(4, 0))

            # Size & position at top-center of primary monitor
            root.title("Phantom Overlay")
            root.update_idletasks()
            screen_w = root.winfo_screenwidth()
            card_w = min(740, max(560, int(screen_w * 0.28)))
            card_h = max(112, root.winfo_reqheight())
            pos_x = max(0, (screen_w - card_w) // 2)
            pos_y = 14
            root.geometry(f"{card_w}x{card_h}+{pos_x}+{pos_y}")

            # Apply Win32 non-activating click-through styles and show via SW_SHOWNOACTIVATE.
            if sys.platform == "win32":
                _apply_win32_overlay_styles(root)
            else:
                root.deiconify()
            self._ready.set()

            pulse = {"tick": 0, "state": "observing"}

            def poll() -> None:
                try:
                    while True:
                        cmd, payload = self._queue.get_nowait()
                        if cmd == "close":
                            root.quit()
                            return
                        if cmd == "update":
                            st = payload.get("state", pulse["state"])
                            pulse["state"] = st
                            color = _STATE_COLORS.get(st, "#38BDF8")
                            border.configure(bg=color)
                            dot_label.configure(fg=color)
                            if payload.get("step") is not None:
                                step_label.configure(
                                    text=f"  •  Step {payload['step']}/{self.max_steps}"
                                )
                            if payload.get("status"):
                                status_label.configure(
                                    text=_truncate(str(payload["status"]), 92)
                                )
                except queue.Empty:
                    pass

                # Subtle pulse on the status dot while active
                pulse["tick"] += 1
                if pulse["state"] in ("observing", "thinking", "acting"):
                    color = _STATE_COLORS.get(pulse["state"], "#38BDF8")
                    dot_label.configure(fg=color if (pulse["tick"] // 8) % 2 == 0 else "#334155")

                root.after(45, poll)

            root.after(45, poll)
            root.mainloop()
            try:
                root.destroy()
            except Exception:
                pass
            del border, body, top_row, dot_label, brand_label, step_label, hint_label
            del goal_row, goal_label, status_label, root
            gc.collect()
            self._closed.set()
        except Exception:
            self._ready.set()
            self._closed.set()
