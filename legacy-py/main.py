"""Phantom - Windows 11 visible mouse/keyboard agent CLI (Stages 1, 2, and 3)."""

from __future__ import annotations

import argparse
import sys

import brain
import hands
import test_stage1
import test_stage2

SUBCOMMANDS = {"run", "test-ai", "models", "test-hands", "see"}


def _normalize_argv(argv: list[str]) -> list[str]:
    """Allow `python main.py "do something" --dry-run` as shorthand for `run`."""
    for idx, arg in enumerate(argv):
        if arg in ("-h", "--help"):
            return argv
        if arg.startswith("-"):
            continue
        if arg in SUBCOMMANDS:
            return argv
        return argv[:idx] + ["run"] + argv[idx:]
    return argv


def _cmd_models() -> None:
    config = brain.LLMConfig.from_env()
    client = brain.LLMClient(config)
    models = client.list_models()
    print(f"Endpoint: {config.api_base} ({len(models)} models)\n")
    for m in models:
        mid = m.get("id", "")
        owner = m.get("owned_by", "")
        ctx = m.get("context_window")
        ctx_str = f"ctx={ctx}" if ctx else ""
        print(f"  {mid:44s} {owner:18s} {ctx_str}")


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="phantom",
        description="Phantom: Windows 11 visible GUI agent.",
    )
    parser.add_argument(
        "--debug",
        action="store_true",
        help="Save a screenshot with a dot at the click target before every click.",
    )

    sub = parser.add_subparsers(dest="command", required=True)

    # Stage 3: Run natural-language task
    run_p = sub.add_parser("run", help="Run a task with Phantom's AI brain.")
    run_p.add_argument("goal", nargs="+", help="Natural-language task for Phantom to perform.")
    run_p.add_argument("--model", default=None, help="Override PHANTOM_MODEL (e.g. qwen/qwen3.8-27b).")
    run_p.add_argument(
        "--vision",
        choices=["auto", "on", "off"],
        default=None,
        help="Screenshot vision mode (default: auto).",
    )
    run_p.add_argument("--max-steps", type=int, default=15, help="Max observe->act iterations.")
    run_p.add_argument("--delay", type=float, default=1.0, help="Seconds before starting (default: 1.0).")
    run_p.add_argument(
        "--dry-run",
        action="store_true",
        help="Observe & ask AI for the first action without moving mouse or keyboard.",
    )
    run_p.add_argument(
        "--no-overlay",
        action="store_true",
        help="Disable the floating on-screen goal HUD overlay.",
    )
    run_p.add_argument(
        "--detect",
        choices=["auto", "always", "off"],
        default="auto",
        help="Local OCR+Icon hybrid detection mode (default: auto).",
    )
    run_p.add_argument("--debug", action="store_true", default=argparse.SUPPRESS)

    # Stage 3: Test AI connection non-intrusively
    ai_p = sub.add_parser("test-ai", help="Test AI connection with current screen (no mouse/keyboard).")
    ai_p.add_argument("--model", default=None, help="Override PHANTOM_MODEL.")
    ai_p.add_argument("--vision", choices=["auto", "on", "off"], default=None)

    # List API models
    sub.add_parser("models", help="List available models from PHANTOM_API_BASE.")

    # Stage 1 test
    th_p = sub.add_parser("test-hands", help="Run Stage 1 test: Win+R -> Notepad -> type 'hello'.")
    th_p.add_argument("--debug", action="store_true", default=argparse.SUPPRESS)

    # Stage 2 test
    see_p = sub.add_parser("see", help="Inspect active window and save debug/annotated.png.")
    see_p.add_argument("--delay", type=float, default=0.0, help="Seconds to wait before capture.")
    see_p.add_argument("--click", type=int, default=None, help="Optional element ID to click.")
    see_p.add_argument(
        "--detect",
        choices=["auto", "always", "off"],
        default="auto",
        help="Local OCR+Icon hybrid detection mode (default: auto).",
    )
    see_p.add_argument("--debug", action="store_true", default=argparse.SUPPRESS)

    raw_argv = sys.argv[1:]
    if not raw_argv:
        goal = input("Goal for Phantom: ").strip()
        if not goal:
            parser.print_help()
            return
        brain.run_task(goal=goal, start_delay=1.0, show_overlay=True)
        return

    args = parser.parse_args(_normalize_argv(raw_argv))
    hands.set_debug_mode(args.debug)

    if args.command == "run":
        goal = " ".join(args.goal).strip()
        brain.run_task(
            goal=goal,
            max_steps=args.max_steps,
            dry_run=args.dry_run,
            debug=args.debug,
            model=args.model,
            vision=args.vision,
            show_overlay=not args.no_overlay,
            start_delay=args.delay,
            detect_mode=args.detect,
        )
    elif args.command == "test-ai":
        brain.test_connection(model=args.model, vision=args.vision)
    elif args.command == "models":
        _cmd_models()
    elif args.command == "test-hands":
        test_stage1.run(debug=args.debug)
    elif args.command == "see":
        test_stage2.run(
            delay=args.delay,
            click_id=args.click,
            debug=args.debug,
            detect_mode=args.detect,
        )


if __name__ == "__main__":
    main()
