# Security Policy

Because **Phantom** directly controls your mouse, keyboard, and shell, security and user safety are first-class architectural priorities.

---

## Built-In Safety Controls

1. **Global Hardware Kill Switch (`Esc`)**: Pressing `Esc` at any time immediately aborts mid-glide, mid-drag, mid-command, and mid-LLM HTTP request (`tokio::select!`), releasing any held mouse buttons or modifier keys cleanly.
2. **Corner `FAILSAFE`**: Moving the mouse cursor to physical `(0, 0)` (top-left corner) immediately aborts execution.
3. **OS Elevation Boundary (UIPI)**: Phantom runs at standard user privilege by default and never attempts to bypass Windows UIPI. Elevation is strictly opt-in via Windows UAC (`Run as Admin`).
4. **Shell Command Guardrails (`tools.rs`)**: `run_command` enforces timeouts, `Esc` cancellation, and blocks destructive patterns (`format`, `diskpart`, `bcdedit`, `rm -rf /`, `reg delete hklm`, system shutdown/restart).
5. **Zip Slip Protection (`tools.rs`)**: `unzip_file` validates every entry with `enclosed_name()` to prevent path-traversal writes outside the destination folder.
6. **Secret Hygiene**: `.env`, `device.json`, `logs/`, `memory/`, and `debug/` are git-ignored by default. Never commit API keys or personal logs.

---

## Reporting a Vulnerability

If you discover a security vulnerability in Phantom (for example, a command-blocklist bypass, path traversal, or credential leak):
- **Do not** open a public issue with exploit details.
- Report it privately via GitHub **Security Advisories** (`Security -> Advisories -> Report a vulnerability`) or contact the repository maintainer directly.
- Include reproduction steps, OS/version info, and potential impact. We will acknowledge reports promptly and coordinate a fix before public disclosure.
