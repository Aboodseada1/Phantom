"""Stage 2 test: inspect active window UIA controls and save debug/annotated.png.

Usage:
    python test_stage2.py --delay 3          # wait 3s so you can focus any window
    python test_stage2.py --click 5 --debug  # also click element #5 and save debug dot
"""

from __future__ import annotations

import argparse

import pyautogui

import eyes
import hands


def run(
    delay: float = 0.0,
    click_id: int | None = None,
    debug: bool = False,
    detect_mode: str = "auto",
) -> None:
    hands.reset_abort()
    hands.set_debug_mode(debug)

    try:
        if delay > 0:
            print(f"Focus the target window now... capturing in {delay:.1f}s (Esc to abort).")
            hands.sleep(delay)

        obs = eyes.observe(detect_mode=detect_mode)
        layers = "UIA + Local Vision (WinRT OCR + OmniParser v2)" if obs.used_vision else "UIA + Taskbar"
        print(f"Active window : {obs.window_title!r}")
        print(f"Window rect   : {obs.window_rect}")
        print(f"Monitor       : {obs.monitor}")
        print(f"Detection     : {layers} (mode={detect_mode})")
        if obs.needs_elevation:
            print("WARNING       : Active window is ELEVATED (Admin). Run terminal as Admin to click inside it!")
        print(f"Annotated PNG : {obs.image_path.resolve()}")
        print(f"Elements found: {len(obs.elements)}")
        print("-" * 50)
        if obs.text_list:
            print(obs.text_list)
        else:
            print("(no visible enabled clickable UIA elements found)")

        if click_id is not None:
            el = obs.get_element(click_id)
            if el is None:
                print(f"\nElement id {click_id} not found.")
                return
            cx, cy = el.center
            print(f"\nClicking {el.format_line()} at ({cx}, {cy})...")
            hands.click(cx, cy)
            if debug:
                print("Saved pre-click debug dot to debug/last_click.png")
    except hands.TaskAborted:
        print("\n[ABORTED] Global Esc kill switch triggered.")
    except pyautogui.FailSafeException:
        print("\n[ABORTED] pyautogui.FAILSAFE triggered.")


def main() -> None:
    parser = argparse.ArgumentParser(description="Phantom Stage 2 test (eyes.py)")
    parser.add_argument(
        "--delay",
        type=float,
        default=0.0,
        help="Seconds to wait before inspecting the active window (default: 0)",
    )
    parser.add_argument(
        "--click",
        type=int,
        default=None,
        help="Optional element ID to glide to and click after inspecting",
    )
    parser.add_argument(
        "--debug",
        action="store_true",
        help="Enable click debug mode (saves dot at click target before every click)",
    )
    parser.add_argument(
        "--detect",
        choices=["auto", "always", "off"],
        default="auto",
        help="Local OCR+Icon hybrid detection mode (default: auto)",
    )
    args = parser.parse_args()
    run(delay=args.delay, click_id=args.click, debug=args.debug, detect_mode=args.detect)


if __name__ == "__main__":
    main()
