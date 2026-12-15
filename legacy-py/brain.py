"""Stage 3: Phantom's brain - OpenAI-compatible LLM client and observe->act agent loop."""

from __future__ import annotations

import base64
import io
import json
import os
import re
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Optional

from PIL import Image
import pyautogui

import eyes
import hands
from overlay import GoalOverlay

DEFAULT_API_BASE = "https://aaseada.com/api/v1"
DEFAULT_MODEL = "qwen/qwen3.8-27b"

# Models verified on aaseada.com/api/v1 to accept OpenAI image_url payloads.
KNOWN_VISION_MODELS = {
    "qwen/qwen3.8-27b",
    "qwen3.8-27b",
    "qwen2.5-vl-72b",
}

SYSTEM_PROMPT = """\
You are Phantom, a Windows 11 desktop automation agent.
You control the user's real mouse and keyboard step-by-step to complete their task.

On every turn you receive:
- The user's goal
- The active window title and physical screen dimensions
- A numbered list of visible, enabled UI elements (e.g. `14: Button "Save"`)
- Usually an annotated screenshot with matching red numbered boxes
- A brief history of steps already taken

Respond with ONE valid JSON object (no markdown, no extra text) choosing the single best next action:

Actions:
1. {"thought": "...", "action": "click", "id": 14}
   (Clicks the center of UI element #14. Prefer "id" over coordinates whenever the target is listed.)
2. {"thought": "...", "action": "click", "x": 1280, "y": 720}
   (Use physical screen coordinates ONLY if the target is visible in the screenshot but missing from the UI list.)
3. {"thought": "...", "action": "double_click", "id": 14}  (or "x", "y")
4. {"thought": "...", "action": "right_click", "id": 14}   (or "x", "y")
5. {"thought": "...", "action": "type_text", "text": "hello"}
6. {"thought": "...", "action": "press_key", "combo": "win+r"}
   (Single key like "enter", "tab", "win" or hotkey like "win+r", "ctrl+s", "alt+f4".)
7. {"thought": "...", "action": "scroll", "clicks": -300, "id": 20}
   (Positive clicks scroll up, negative scroll down; "id" or "x"/"y" is optional.)
8. {"thought": "...", "action": "wait", "seconds": 1.0}
9. {"thought": "...", "action": "done", "summary": "Short summary of what was completed."}
10. {"thought": "...", "action": "fail", "reason": "Why the task cannot be completed."}

Rules:
- Keep "thought" brief (1 sentence).
- Elements may come from UIA (no tag), Windows taskbar (`[Taskbar]`), local Vision+OCR button detection (`[Vision]`), unnamed UI icons (`[Icon]`), or OCR text (`[OCR]`). You can click ANY of them by `"id"`.
- Opening/switching apps (IMPORTANT):
  1. First check if the target app is already the active window.
  2. Next check the UI elements tagged `[Taskbar]` at the bottom of the screen (e.g. `Button "Google Chrome - 1 running window pinned" [Taskbar]` or `Button "Notepad - 1 running window" [Taskbar]`). If the app is on the taskbar, CLICK its taskbar button directly!
  3. ONLY fall back to Start menu or `win+r` if the app is NOT active and NOT on the taskbar.
- If the active window warning says it is ELEVATED (Administrator) and Phantom is NOT running as Admin, Windows blocks clicks inside that window - either switch away (click a taskbar app) if your goal is elsewhere, or return `"fail"` explaining the user must run Phantom as Administrator to control that elevated app.
- Prefer clicking visible UI elements by "id" over typing blind shortcuts unless a shortcut is clearly cleaner (like `ctrl+t` inside an already-open browser or `enter` after typing into a search bar).
- Never repeat the exact same failed action; try another control or approach.
- Only return "done" after verifying on screen that the goal is actually achieved.
"""


# ---------------------------------------------------------------------------
# Minimal .env loader (no extra dependency)
# ---------------------------------------------------------------------------
def load_env(env_path: str | Path = ".env") -> None:
    """Load KEY=VALUE pairs from .env into os.environ without overwriting existing vars."""
    path = Path(env_path)
    if not path.is_file():
        return
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, val = line.split("=", 1)
        key = key.strip()
        val = val.strip().strip('"').strip("'")
        if key and key not in os.environ:
            os.environ[key] = val


@dataclass
class LLMConfig:
    api_base: str
    api_key: str
    model: str = DEFAULT_MODEL
    vision: str = "auto"  # "auto" | "on" | "off"
    timeout: float = 45.0

    @classmethod
    def from_env(
        cls,
        model: Optional[str] = None,
        vision: Optional[str] = None,
        env_path: str | Path = ".env",
    ) -> "LLMConfig":
        load_env(env_path)
        api_base = os.environ.get("PHANTOM_API_BASE", DEFAULT_API_BASE).rstrip("/")
        api_key = os.environ.get("PHANTOM_API_KEY", "").strip()
        resolved_model = (model or os.environ.get("PHANTOM_MODEL") or DEFAULT_MODEL).strip()
        resolved_vision = (vision or os.environ.get("PHANTOM_VISION") or "auto").strip().lower()
        return cls(
            api_base=api_base,
            api_key=api_key,
            model=resolved_model,
            vision=resolved_vision,
        )

    def wants_vision(self) -> bool:
        if self.vision in ("on", "true", "1", "yes"):
            return True
        if self.vision in ("off", "false", "0", "no"):
            return False
        # auto: enable for known vision-capable models
        m = self.model.lower()
        return m in KNOWN_VISION_MODELS or "vl" in m or "vision" in m


# ---------------------------------------------------------------------------
# OpenAI-Compatible API Client (stdlib urllib)
# ---------------------------------------------------------------------------
class LLMError(RuntimeError):
    """Raised when an LLM API call fails."""


class LLMClient:
    """Minimal OpenAI-compatible client for Groq / aaseada / any /v1 endpoint."""

    def __init__(self, config: LLMConfig) -> None:
        if not config.api_key:
            raise LLMError(
                "Missing PHANTOM_API_KEY. Set it in .env or environment variables."
            )
        self.config = config
        self._vision_supported: Optional[bool] = None

    def _headers(self) -> dict[str, str]:
        return {
            "Authorization": f"Bearer {self.config.api_key}",
            "Content-Type": "application/json",
            "User-Agent": "Phantom/1.0",
        }

    def _request(self, method: str, path: str, payload: Optional[dict] = None) -> dict:
        url = f"{self.config.api_base}{path}"
        data = json.dumps(payload).encode("utf-8") if payload is not None else None
        req = urllib.request.Request(url, data=data, headers=self._headers(), method=method)
        try:
            with urllib.request.urlopen(req, timeout=self.config.timeout) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            err_body = e.read().decode("utf-8", errors="replace")
            raise LLMError(f"HTTP {e.code} from {url}: {err_body}") from e
        except urllib.error.URLError as e:
            raise LLMError(f"Connection error calling {url}: {e.reason}") from e

    def list_models(self) -> list[dict[str, Any]]:
        """Return raw model entries from GET /models."""
        data = self._request("GET", "/models")
        return list(data.get("data", []))

    def chat(
        self,
        messages: list[dict[str, Any]],
        max_tokens: int = 512,
        temperature: float = 0.0,
        json_mode: bool = True,
    ) -> tuple[str, str]:
        """Call POST /chat/completions and return (content_text, served_model_id)."""
        payload: dict[str, Any] = {
            "model": self.config.model,
            "messages": messages,
            "max_tokens": max_tokens,
            "temperature": temperature,
        }
        if json_mode:
            payload["response_format"] = {"type": "json_object"}

        try:
            body = self._request("POST", "/chat/completions", payload)
        except LLMError as e:
            msg = str(e).lower()
            # Graceful fallback 1: model doesn't support multimodal content arrays -> strip images.
            if "content must be a string" in msg and _has_image_content(messages):
                self._vision_supported = False
                text_only = _strip_images(messages)
                return self.chat(
                    text_only,
                    max_tokens=max_tokens,
                    temperature=temperature,
                    json_mode=json_mode,
                )
            # Graceful fallback 2: model doesn't support response_format -> retry plain.
            if json_mode and ("response_format" in msg or "json_object" in msg or "400" in msg):
                return self.chat(
                    messages,
                    max_tokens=max_tokens,
                    temperature=temperature,
                    json_mode=False,
                )
            raise

        choices = body.get("choices") or []
        if not choices:
            raise LLMError(f"Empty choices returned by API: {body}")
        content = (choices[0].get("message", {}).get("content") or "").strip()
        used_model = str(body.get("model") or self.config.model)
        return content, used_model

    @property
    def use_vision(self) -> bool:
        if self._vision_supported is False:
            return False
        return self.config.wants_vision()


def _has_image_content(messages: list[dict[str, Any]]) -> bool:
    return any(isinstance(m.get("content"), list) for m in messages)


def _strip_images(messages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    cleaned: list[dict[str, Any]] = []
    for m in messages:
        content = m.get("content")
        if isinstance(content, list):
            parts = [p.get("text", "") for p in content if isinstance(p, dict) and p.get("type") == "text"]
            cleaned.append({**m, "content": "\n".join(parts)})
        else:
            cleaned.append(m)
    return cleaned


def _encode_screenshot(image_path: Path, max_width: int = 1600, quality: int = 82) -> str:
    """Load annotated PNG, resize for fast VLM upload, and return JPEG data URL."""
    with Image.open(image_path) as img:
        rgb = img.convert("RGB")
        if rgb.width > max_width:
            scale = max_width / rgb.width
            new_size = (max_width, max(1, int(round(rgb.height * scale))))
            rgb = rgb.resize(new_size, Image.Resampling.LANCZOS)
        buf = io.BytesIO()
        rgb.save(buf, format="JPEG", quality=quality)
    b64 = base64.b64encode(buf.getvalue()).decode("ascii")
    return f"data:image/jpeg;base64,{b64}"


def _extract_json(raw: str) -> dict[str, Any]:
    """Extract a JSON object from model output (tolerates <think> blocks and code fences)."""
    cleaned = re.sub(r"<think>.*?</think>", "", raw, flags=re.DOTALL | re.IGNORECASE).strip()

    fence = re.search(r"```(?:json)?\s*(\{.*?\})\s*```", cleaned, flags=re.DOTALL | re.IGNORECASE)
    if fence:
        cleaned = fence.group(1).strip()

    try:
        obj = json.loads(cleaned)
        if isinstance(obj, dict):
            return obj
    except json.JSONDecodeError:
        pass

    start = cleaned.find("{")
    end = cleaned.rfind("}")
    if start != -1 and end > start:
        obj = json.loads(cleaned[start : end + 1])
        if isinstance(obj, dict):
            return obj

    raise ValueError(f"Could not parse JSON action from model output: {raw!r}")


# ---------------------------------------------------------------------------
# Brain Decision + Execution Loop
# ---------------------------------------------------------------------------
def _build_user_prompt(
    goal: str,
    obs: eyes.Observation,
    history: list[str],
    max_elements: int = 200,
) -> str:
    mon = obs.monitor
    lines = obs.text_list.splitlines() if obs.text_list else []
    if len(lines) > max_elements:
        shown = "\n".join(lines[:max_elements]) + f"\n... ({len(lines) - max_elements} more truncated)"
    else:
        shown = "\n".join(lines) if lines else "(no clickable UIA elements detected)"

    hist_block = "\n".join(history[-8:]) if history else "(none yet)"
    elev_note = (
        "\nWARNING: Active window is ELEVATED (Administrator) while Phantom is NOT Admin - "
        "Windows UIPI will block clicks/keys inside this window (Taskbar clicks still work).\n"
        if obs.needs_elevation
        else ""
    )

    return (
        f"Goal: {goal}\n"
        f"Active window: {obs.window_title!r}\n"
        f"Screen monitor: left={mon['left']}, top={mon['top']}, "
        f"width={mon['width']}, height={mon['height']}"
        f"{elev_note}\n\n"
        f"Previous steps:\n{hist_block}\n\n"
        f"Clickable UI elements:\n{shown}\n\n"
        "Return ONLY the single JSON object for the next action."
    )


def decide_action(
    client: LLMClient,
    goal: str,
    obs: eyes.Observation,
    history: list[str],
) -> tuple[dict[str, Any], str, float]:
    """Ask the LLM for the next action given the current Observation."""
    prompt_text = _build_user_prompt(goal, obs, history)

    if client.use_vision and obs.image_path.is_file():
        data_url = _encode_screenshot(obs.image_path)
        user_content: Any = [
            {"type": "text", "text": prompt_text},
            {"type": "image_url", "image_url": {"url": data_url}},
        ]
    else:
        user_content = prompt_text

    messages = [
        {"role": "system", "content": SYSTEM_PROMPT},
        {"role": "user", "content": user_content},
    ]

    t0 = time.perf_counter()
    raw_text, used_model = client.chat(messages, max_tokens=512, temperature=0.0, json_mode=True)
    latency = time.perf_counter() - t0
    action = _extract_json(raw_text)
    return action, used_model, latency


def _resolve_target(action: dict[str, Any], obs: eyes.Observation) -> Optional[tuple[int, int]]:
    if "id" in action and action["id"] is not None:
        el = obs.get_element(int(action["id"]))
        if el is None:
            raise ValueError(f"Element id {action['id']} not found in active window.")
        return el.center
    if "x" in action and "y" in action and action["x"] is not None and action["y"] is not None:
        return (int(round(float(action["x"]))), int(round(float(action["y"]))))
    return None


def execute_action(action: dict[str, Any], obs: eyes.Observation) -> str:
    """Execute one structured action via hands.py and return a short log string."""
    kind = str(action.get("action", "")).strip().lower()

    if kind == "click":
        pt = _resolve_target(action, obs)
        if pt is None:
            hands.click()
            return "click()"
        hands.click(pt[0], pt[1])
        return f"click({pt[0]}, {pt[1]})"

    if kind == "double_click":
        pt = _resolve_target(action, obs)
        if pt is None:
            hands.double_click()
            return "double_click()"
        hands.double_click(pt[0], pt[1])
        return f"double_click({pt[0]}, {pt[1]})"

    if kind == "right_click":
        pt = _resolve_target(action, obs)
        if pt is None:
            hands.right_click()
            return "right_click()"
        hands.right_click(pt[0], pt[1])
        return f"right_click({pt[0]}, {pt[1]})"

    if kind == "type_text":
        text = str(action.get("text", ""))
        hands.type_text(text)
        if action.get("press_enter"):
            hands.press_key("enter")
            return f"type_text({text!r}) + enter"
        return f"type_text({text!r})"

    if kind == "press_key":
        combo = action.get("combo") or action.get("key") or ""
        hands.press_key(combo)
        return f"press_key({combo!r})"

    if kind == "scroll":
        clicks = int(action.get("clicks", -300))
        pt = _resolve_target(action, obs)
        if pt is None:
            hands.scroll(clicks)
            return f"scroll({clicks})"
        hands.scroll(clicks, pt[0], pt[1])
        return f"scroll({clicks}, {pt[0]}, {pt[1]})"

    if kind == "wait":
        secs = min(10.0, max(0.1, float(action.get("seconds", 1.0))))
        hands.sleep(secs)
        return f"wait({secs:.1f}s)"

    raise ValueError(f"Unknown action type: {kind!r}")


def _describe_action(action: dict[str, Any], obs: eyes.Observation) -> str:
    """Human-readable one-line action label for the on-screen HUD overlay."""
    kind = str(action.get("action", "")).strip().lower()
    if kind in ("click", "double_click", "right_click"):
        verb = {"click": "Clicking", "double_click": "Double-clicking", "right_click": "Right-clicking"}[kind]
        if action.get("id") is not None:
            el = obs.get_element(int(action["id"]))
            if el is not None:
                tag = " [Taskbar]" if el.source == "taskbar" else ""
                label = el.name or el.type
                return f'{verb} "{label}"{tag}'
            return f"{verb} #{action['id']}"
        return f"{verb} ({action.get('x')}, {action.get('y')})"
    if kind == "type_text":
        return f"Typing {action.get('text', '')!r}"
    if kind == "press_key":
        return f"Pressing {action.get('combo') or action.get('key') or ''}"
    if kind == "scroll":
        direction = "up" if int(action.get("clicks", -300)) > 0 else "down"
        return f"Scrolling {direction}"
    if kind == "wait":
        return f"Waiting {float(action.get('seconds', 1.0)):.1f}s..."
    return kind or "Working..."


def run_task(
    goal: str,
    max_steps: int = 15,
    dry_run: bool = False,
    debug: bool = False,
    model: Optional[str] = None,
    vision: Optional[str] = None,
    settle_delay: float = 0.45,
    show_overlay: bool = True,
    start_delay: float = 0.0,
    detect_mode: str = "auto",
) -> bool:
    """Run the full observe -> think -> act loop until done, failed, or aborted."""
    config = LLMConfig.from_env(model=model, vision=vision)
    client = LLMClient(config)

    hands.reset_abort()
    hands.set_debug_mode(debug)

    print(f"Phantom goal  : {goal}")
    print(f"Model         : {config.model} (vision={config.vision}, endpoint={config.api_base})")
    print(f"Safety        : Press Esc at any time to abort (FAILSAFE also ON).")
    if dry_run:
        print("Mode          : DRY RUN (no mouse/keyboard actions will be executed).")
    if debug:
        print("Debug         : Saving click target dots to debug/.")

    history: list[str] = []
    hud = GoalOverlay(goal=goal, max_steps=max_steps, enabled=show_overlay)
    hud.start()

    try:
        if start_delay > 0 and not dry_run:
            hud.update(f"Starting in {start_delay:.1f}s...", step=0, state="observing")
            hands.sleep(start_delay)

        for step in range(1, max_steps + 1):
            hands.check_abort()
            hud.update("Observing screen & taskbar...", step=step, state="observing")
            obs = eyes.observe(detect_mode=detect_mode)
            hands.check_abort()

            layers = "UIA+Vision(OCR+Icons)" if obs.used_vision else "UIA"
            print(
                f"\n[Step {step}/{max_steps}] Window={obs.window_title!r} "
                f"({len(obs.elements)} controls, {layers}) -> asking {config.model}..."
            )
            if obs.needs_elevation:
                print(
                    "  [WARNING] Active window is ELEVATED (Admin). "
                    "Run your terminal as Administrator to click inside it."
                )
            hud.update(f"Thinking ({config.model})...", step=step, state="thinking")
            action, used_model, latency = decide_action(client, goal, obs, history)
            hands.check_abort()

            kind = str(action.get("action", "")).strip().lower()
            thought = str(action.get("thought", "")).strip()
            print(f"  Model ({used_model}, {latency:.2f}s): {thought}")
            print(f"  Action: {json.dumps(action, ensure_ascii=False)}")

            if kind == "done":
                summary = str(action.get("summary", "Task completed."))
                print(f"\n[DONE] {summary}")
                hud.finish(f"Done: {summary}", state="done", linger=1.8)
                return True

            if kind == "fail":
                reason = str(action.get("reason", "Agent could not complete task."))
                print(f"\n[FAILED] {reason}")
                hud.finish(f"Failed: {reason}", state="failed", linger=1.8)
                return False

            if dry_run:
                hud.finish(f"Dry run: {_describe_action(action, obs)}", state="done", linger=1.2)
                print("\n[DRY RUN] Stopping before executing input action.")
                return True

            hud.update(_describe_action(action, obs), step=step, state="acting")
            try:
                summary = execute_action(action, obs)
                history.append(f"Step {step}: {summary} -> ok")
            except Exception as exec_err:
                print(f"  [Action error] {exec_err}")
                history.append(f"Step {step}: {action} -> ERROR: {exec_err}")

            hands.sleep(settle_delay)

        print(f"\n[STOPPED] Reached max_steps={max_steps}.")
        hud.finish(f"Stopped after {max_steps} steps.", state="failed", linger=1.6)
        return False

    except hands.TaskAborted:
        print("\n[ABORTED] Global Esc kill switch triggered.")
        hud.finish("Aborted (Esc pressed).", state="aborted", linger=1.2)
        return False
    except pyautogui.FailSafeException:
        print("\n[ABORTED] pyautogui.FAILSAFE triggered (cursor moved to corner).")
        hud.finish("Aborted (FAILSAFE corner triggered).", state="aborted", linger=1.2)
        return False
    finally:
        hud.close()


def test_connection(model: Optional[str] = None, vision: Optional[str] = None) -> None:
    """Non-intrusively test the LLM connection + dry-run decision on the active window."""
    config = LLMConfig.from_env(model=model, vision=vision)
    client = LLMClient(config)

    print(f"Endpoint : {config.api_base}")
    print(f"Model    : {config.model} (vision={config.vision})")

    obs = eyes.observe()
    print(f"Observed : {obs.window_title!r} ({len(obs.elements)} controls, {obs.image_path})")

    action, used_model, latency = decide_action(
        client,
        goal="Inspect the current screen and report what window is open, then return done.",
        obs=obs,
        history=[],
    )
    print(f"Response : ({used_model} in {latency:.2f}s)")
    print(json.dumps(action, indent=2, ensure_ascii=False))
