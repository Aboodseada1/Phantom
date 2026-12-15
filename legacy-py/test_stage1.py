"""Stage 1 test: opens Notepad via Win+R, glides to it, and types 'hello'.

Press Esc at any time to abort via the global kill switch,
or move the mouse to the top-left corner (0, 0) for pyautogui.FAILSAFE.
"""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes

import pyautogui

import hands


def _foreground_window_center() -> tuple[int, int] | None:
    """Return the physical pixel center of the current foreground window."""
    hwnd = ctypes.windll.user32.GetForegroundWindow()
    if not hwnd:
        return None
    rect = wintypes.RECT()
    if not ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(rect)):
        return None
    width = rect.right - rect.left
    height = rect.bottom - rect.top
    if width <= 0 or height <= 0:
        return None
    return (rect.left + width // 2, rect.top + height // 2)


def run(debug: bool = False) -> None:
    hands.reset_abort()
    hands.set_debug_mode(debug)

    print("Phantom Stage 1 test: Open Notepad via Win+R and type 'hello'.")
    print("Press Esc at any time to abort (or slam cursor to top-left corner).")
    if debug:
        print("Debug mode ON: click target dots will be saved to debug/.")

    try:
        hands.sleep(1.5)

        print("1. Opening Run dialog (Win+R)...")
        hands.press_key("win+r")
        hands.sleep(0.7)

        print("2. Typing 'notepad' and pressing Enter...")
        hands.type_text("notepad", interval=0.04)
        hands.press_key("enter")
        hands.sleep(1.5)

        center = _foreground_window_center()
        if center is not None:
            print(f"3. Gliding visibly to Notepad center {center} and clicking...")
            hands.click(center[0], center[1], duration=0.7)
            hands.sleep(0.2)

        print("4. Typing 'hello'...")
        hands.type_text("hello", interval=0.05)

        print("Done! Stage 1 test completed successfully.")
    except hands.TaskAborted:
        print("\n[ABORTED] Global Esc kill switch triggered.")
    except pyautogui.FailSafeException:
        print("\n[ABORTED] pyautogui.FAILSAFE triggered (cursor moved to corner).")


def main() -> None:
    parser = argparse.ArgumentParser(description="Phantom Stage 1 test (Win+R -> Notepad -> hello)")
    parser.add_argument(
        "--debug",
        action="store_true",
        help="Save a screenshot with a target dot to debug/ before every click",
    )
    args = parser.parse_args()
    run(debug=args.debug)


if __name__ == "__main__":
    main()
