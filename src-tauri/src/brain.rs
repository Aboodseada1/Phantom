//! Stage 3 in Rust: OpenAI-compatible LLM client (`reqwest`), `.env` config,
//! and live observe -> think -> act agent loop with streaming UI events.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::capture;
use crate::eyes::{self, Observation, ObservationSummary};
use crate::hands::{self, HandsError};
use crate::memory::TaskMemory;
use crate::playbook::Playbook;
use crate::tools::{self, DocOptions};

pub const DEFAULT_API_BASE: &str = "https://aaseada.com/api/v1";
pub const DEFAULT_MODEL: &str = "qwen/qwen3.8-27b";

const KNOWN_VISION_MODELS: &[&str] = &["qwen/qwen3.8-27b", "qwen3.8-27b", "qwen2.5-vl-72b"];

const SYSTEM_PROMPT_HUMAN: &str = r##"You are Phantom, a VISIBLE Windows 11 desktop agent that operates the computer like a REAL HUMAN moving the mouse and clicking visible buttons, icons, menus, and windows.

Reply with ONE FLAT JSON object (no markdown, no extra text; NEVER nest an object inside "action"; ALWAYS include required parameter fields at TOP LEVEL!):
- Click: {"observe":"...","check":"yes/no/first-step + evidence","plan":"...","expected":"...","action":"click","id":14}
- Type: {"observe":"...","check":"...","plan":"...","expected":"...","action":"type_text","id":22,"text":"hello","press_enter":true}
- Key: {"observe":"...","check":"...","plan":"...","expected":"...","action":"press_key","combo":"ctrl+t"}
- Write: {"observe":"...","check":"...","plan":"...","expected":"...","action":"write_file","path":"Desktop\\a.txt","content":"hi"}

Actions (all fields TOP-LEVEL alongside observe/check/plan/expected):
- Mouse (PRIMARY - prefer clicking visible UI controls by "id", or normalized 0..1000 "nx"/"ny" via blue rulers & @(nx,ny); optional "modifiers":["ctrl"|"shift"|"alt"]):
  click | double_click | triple_click | right_click | middle_click | hover
  drag: from_id/to_id (or from_nx/from_ny -> to_nx/to_ny), optional button ("left"|"right")
- Keyboard:
  type_text: text, optional id, press_enter (bool), clear (bool; compact Edit boxes <=52px auto-clear; multi-line editors never auto-clear)
  press_key: combo (universal shortcuts ONLY: "win","ctrl+t","ctrl+w","ctrl+s","ctrl+c","ctrl+v","alt+f4","enter","escape","space","tab"), optional repeat (1-20)
  scroll: clicks (-down/+up), h_clicks, optional id/nx/ny
  batch: steps (max 8 actions; aborts if foreground window changes; fixed buttons only - NEVER in rich editors/dialogs)
- Document / File Helpers (ONLY for saving/reading files, screenshots, zip extraction, or building styled .docx/.pdf/.mid - NEVER to skip opening or using a desktop app!):
  read_page (reads text from currently open Chrome/app page) | screenshot: path, optional region [nx1,ny1,nx2,ny2]
  list_dir: path (Desktop, Downloads, Documents, Pictures, or full path) | unzip_file: zip_path, optional dest_dir
  write_file: path, content, append | read_file: path, max_chars | open_file: path
  create_docx | create_pdf: path, title, subtitle, author, markdown or source_md, open_after
  create_midi: path, bpm, tracks:[{name,channel,program,loop_beats,total_beats,notes:[{pitch,start,duration,velocity}]}], open_after (ch 9 drums: 36=Kick,38=Snare,39=Clap,42=CHH,46=OHH)
  wait: seconds | done: summary | fail: reason

Optional "memory" delta on any action (zero extra calls): {"plan":[...],"completed":"...","add_note":"...","current_focus":"...","next":"...","progress":"..."}

Human Operation Rules:
1. ALWAYS ACT LIKE A VISIBLE HUMAN WITH THE MOUSE: Look at `[Taskbar]` FIRST! If the app you need (Chrome, File Explorer, Word, Photoshop, FL Studio, Notepad, etc.) is already on `[Taskbar]`, CLICK its `[Taskbar]` icon directly with the mouse.
2. OPENING APPS NOT ON TASKBAR: Click the Windows `Start` button on `[Taskbar]` (or press `win`). Once Start is open, use `type_text` WITHOUT clicking the search bar and with `"press_enter": false` (e.g. `{"action":"type_text","text":"Settings","press_enter":false}`) so Windows Search shows the real results on the next screenshot, then CLICK the matching App result with the mouse! (NEVER hit Enter blindly in Start before seeing the matching App result; if no installed app matches, e.g. "Zorblax Studio", press `escape` to close Start and record it as not installed.)
3. DO EVERY GUI TASK VISIBLY: Open Settings by clicking Start -> Settings -> click Personalization/Colors (to check dark/light mode WITHOUT changing it) or System -> Display -> read resolution -> click `X` (Close). Create folders in File Explorer by clicking File Explorer on `[Taskbar]` -> Desktop -> New -> Folder. Browse Wikipedia/Google visually in a NEW Chrome tab (`+` button or `ctrl+t`). Compute in Calculator visibly. Type & save visibly in Notepad. Never bypass an app the user asked you to open!
4. NEVER guess obscure app hotkeys (e.g. in FL Studio click FILE->Import->MIDI file). Always prefer clicking visible menus/buttons with the mouse.
5. If "check" is "no" or NO VISIBLE CHANGE, change approach - NEVER repeat the same failed action. When history says `VERIFIED OK` for a file/doc tool, it ALREADY SUCCEEDED; never redo it, move straight to the next unfinished step!
6. File Explorer: click Desktop/Downloads in left sidebar or type full path in Address Bar. Calculator: open Calculator, type `"25*4+7="` once (or click buttons), read result, click `X` to close. Rich editors (Notion/Docs): type ONE line, Enter, verify screenshot, repeat.
7. Windows YOU opened and Chrome tabs YOU opened are YOURS - close them cleanly by clicking their `Close` (`X`) button or `ctrl+w` when finished. NEVER close, overwrite, or navigate away from the user's pre-existing tabs or windows!
8. Never return `done` without evidence in CURRENT screenshot/tool output (verify created files with `list_dir`). A strict QA verifier checks every `done`.
9. If active window is ELEVATED while Phantom is not Admin, return `fail` telling user to click 'Run as Admin'."##;

const SYSTEM_PROMPT_HYBRID: &str = r##"You are Phantom, a Windows 11 desktop automation agent controlling the real mouse, keyboard, and native tools.

Reply with ONE FLAT JSON object (no markdown, no extra text; NEVER nest an object inside "action"; ALWAYS include the required parameter fields for your chosen action at TOP LEVEL!):
- Click: {"observe":"...","check":"yes/no/first-step + evidence","plan":"...","expected":"...","action":"click","id":14}
- Launch: {"observe":"...","check":"...","plan":"...","expected":"...","action":"launch_app","target":"ms-settings:display"}
- Command: {"observe":"...","check":"...","plan":"...","expected":"...","action":"run_command","command":"..."}
- Write: {"observe":"...","check":"...","plan":"...","expected":"...","action":"write_file","path":"Desktop\\a.txt","content":"hi"}

Actions (all fields TOP-LEVEL alongside observe/check/plan/expected):
- Mouse ("id" preferred, or normalized 0..1000 "nx"/"ny" via blue rulers & @(nx,ny); optional "modifiers":["ctrl"|"shift"|"alt"]):
  click | double_click | triple_click | right_click | middle_click | hover
  drag: from_id/to_id (or from_nx/from_ny -> to_nx/to_ny), optional button ("left"|"right")
- Keyboard:
  type_text: text, optional id, press_enter (bool), clear (bool; compact Edit boxes <=52px auto-clear; multi-line editors never auto-clear)
  press_key: combo (e.g. "ctrl+t","ctrl+s","enter","escape","space"), optional repeat (1-20)
  scroll: clicks (-down/+up), h_clicks, optional id/nx/ny
  batch: steps (max 8 actions; aborts if foreground window changes; fixed buttons only - NEVER in rich editors/dialogs)
- Native Tools (use for background file/web/check steps where no specific GUI app was requested):
  screenshot: path (default Pictures/Screenshots/phantom.png), optional region [nx1,ny1,nx2,ny2]
  read_page (reads browser/app text) | list_windows | focus_window (query; native apps beat browser tabs)
  launch_app: target (REQUIRED - exe, URI like "ms-settings:display", "calc", "notepad", "explorer", "chrome", URL, or shell:AppsFolder\<AppID>), optional args (tracks opened windows as YOURS)
  run_command: command (REQUIRED - PowerShell), optional cwd, timeout_secs
  fetch_url: url, max_chars | download_file: url, optional path
  list_dir: path (supports Desktop, Downloads, Documents, Pictures, or full path) | unzip_file: zip_path, optional dest_dir
  write_file: path, content, append (relative paths -> Desktop\PhantomOutput\) | read_file: path, max_chars
  create_docx | create_pdf: path, title, subtitle, author, markdown or source_md, open_after
  create_midi: path, bpm, tracks:[{name,channel,program,loop_beats,total_beats,notes:[{pitch,start,duration,velocity}]}], open_after (ch 9 drums: 36=Kick,38=Snare,39=Clap,42=CHH,46=OHH)
  open_file: path | wait: seconds | done: summary | fail: reason

Optional "memory" delta on any action (zero extra calls): {"plan":[...],"completed":"...","add_note":"...","current_focus":"...","next":"...","progress":"..."}

Rules:
1. If "check" is "no" or NO VISIBLE CHANGE, change approach - NEVER repeat the same failed action. When history says `VERIFIED OK` for a native tool, it ALREADY SUCCEEDED; never redo it, move straight to the next unfinished step!
2. Check state cheaply FIRST (`run_command`, `list_windows`, `val="..."` on Edit boxes). If already satisfied (e.g. Dark Mode already on, PS already 1080x1080), skip redundant edits or return `done`.
3. RESPECT EXPLICIT APP/GUI TASKS: Whenever the goal explicitly names an app or GUI workflow (e.g. "Open Settings > Display", "using File Explorer", "Use Calculator", "Open a NEW Notepad and type...", "In Chrome, search...", "Open in Word"), you MUST VISIBLY open and operate that real app with mouse/keyboard (`launch_app` / `[Taskbar]` + `click` / `type_text` / `press_key`) - NEVER silently bypass an explicitly requested GUI app with `run_command`! Use native tools for background file/web/check steps, and never guess obscure app hotkeys (e.g. in FL Studio click FILE->Import->MIDI file).
4. Installed desktop apps FIRST (`Get-StartApps | ? Name -like '*App*'`, `launch_app "shell:AppsFolder\<AppID>"`, `[Taskbar]`, `focus_window`) before Chrome web versions.
5. File Explorer navigation: click sidebar item or type full absolute path (`C:\Users\...\Desktop`) in Address Bar - NOT relative "Desktop" or breadcrumb split-buttons.
6. Calculator: open `calc`, then type the full expression once (`"25*4+7="` or `"25*4+7"` + `press_enter:true`). Rich editors (Notion/Docs): type ONE line, Enter, verify screenshot, repeat.
7. Screenshots: use native `screenshot` tool unless explicitly asked to test `Win+Shift+S`. Always wait if an expected overlay/dialog isn't active yet.
8. Windows YOU launched (`Windows YOU launched`) and tabs YOU opened are YOURS - close them cleanly when finished; NEVER close/overwrite user windows or tabs.
9. Downloads: wait 2-3s for Save/IDM dialog or verify new file in `Downloads folder` before `done`.
10. Never return `done` without evidence in CURRENT screenshot/tool output (verify created files with `list_dir`). A strict QA verifier checks every `done`.
11. If active window is ELEVATED while Phantom is not Admin, return `fail` telling user to click 'Run as Admin'."##;

pub fn rules_path() -> PathBuf {
    crate::project_root().join("rules.md")
}

pub fn load_user_rules() -> String {
    let p = rules_path();
    fs::read_to_string(&p).unwrap_or_default()
}

pub fn save_user_rules(content: &str) -> Result<(), String> {
    fs::write(rules_path(), content).map_err(|e| format!("Failed saving rules.md: {e}"))
}

fn is_human_exec_mode(exec_mode: &str) -> bool {
    !exec_mode.trim().eq_ignore_ascii_case("hybrid")
}

fn is_blocked_in_human_mode(kind: &str) -> bool {
    matches!(
        kind,
        "run_command" | "launch_app" | "fetch_url" | "download_file" | "focus_window" | "list_windows"
    )
}

fn build_system_prompt(exec_mode: &str) -> String {
    let base_prompt = if is_human_exec_mode(exec_mode) {
        SYSTEM_PROMPT_HUMAN
    } else {
        SYSTEM_PROMPT_HYBRID
    };
    let device_line = crate::device::DeviceProfile::get().prompt_summary();
    let rules = load_user_rules();
    let cleaned: Vec<&str> = rules
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut prompt = format!(
        "{base_prompt}\n\n## Host Device Environment\n{device_line}"
    );
    if !cleaned.is_empty() {
        prompt.push_str(&format!(
            "\n\n## User Rules (HIGHEST PRIORITY - MUST FOLLOW STRICTLY)\n{}",
            cleaned.join("\n")
        ));
    }
    prompt
}

// ---------------------------------------------------------------------------
// Config (.env persistence)
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhantomConfig {
    pub api_base: String,
    pub api_key: String,
    pub model: String,
    #[serde(default)]
    pub planner_model: String, // Optional stronger model for Step 1 / recovery (empty = use `model`)
    pub vision: String,      // "auto" | "on" | "off"
    pub detect_mode: String, // "auto" | "always" | "off"
    #[serde(default = "default_token_mode")]
    pub token_mode: String,  // "eco" | "balanced" | "high"
    #[serde(default = "default_exec_mode")]
    pub exec_mode: String,   // "human" (visible mouse/keyboard only for OS/apps) | "hybrid" (+shell/CLI tools)
    pub max_steps: usize,
    pub debug_clicks: bool,
    pub show_overlay: bool,
    pub auto_minimize: bool,
    #[serde(default = "default_true")]
    pub ace_learning: bool,
}

fn default_token_mode() -> String {
    "balanced".to_string()
}

fn default_exec_mode() -> String {
    "human".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for PhantomConfig {
    fn default() -> Self {
        Self {
            api_base: DEFAULT_API_BASE.to_string(),
            api_key: String::new(),
            model: DEFAULT_MODEL.to_string(),
            planner_model: String::new(),
            vision: "auto".to_string(),
            detect_mode: "auto".to_string(),
            token_mode: "balanced".to_string(),
            exec_mode: "human".to_string(),
            max_steps: 0, // 0 = Unlimited until goal is done
            debug_clicks: false,
            show_overlay: true,
            auto_minimize: true,
            ace_learning: true,
        }
    }
}

impl PhantomConfig {
    pub fn load() -> Self {
        let env_path = crate::project_root().join(".env");
        let mut map = HashMap::<String, String>::new();
        if let Ok(content) = fs::read_to_string(&env_path) {
            for raw in content.lines() {
                let line = raw.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_string();
                    let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                    map.insert(key, val);
                }
            }
        }

        let get = |k: &str| {
            map.get(k)
                .cloned()
                .or_else(|| std::env::var(k).ok())
                .unwrap_or_default()
        };

        let mut cfg = Self::default();
        let base = get("PHANTOM_API_BASE");
        if !base.is_empty() {
            cfg.api_base = base.trim_end_matches('/').to_string();
        }
        cfg.api_key = get("PHANTOM_API_KEY");
        let model = get("PHANTOM_MODEL");
        if !model.is_empty() {
            cfg.model = model;
        }
        cfg.planner_model = get("PHANTOM_PLANNER_MODEL");
        let vision = get("PHANTOM_VISION");
        if !vision.is_empty() {
            cfg.vision = vision.to_ascii_lowercase();
        }
        let detect = get("PHANTOM_DETECT");
        if !detect.is_empty() {
            cfg.detect_mode = detect.to_ascii_lowercase();
        }
        let token_mode = get("PHANTOM_TOKEN_MODE");
        if !token_mode.is_empty() {
            cfg.token_mode = token_mode.to_ascii_lowercase();
        }
        let exec_mode = get("PHANTOM_EXEC_MODE");
        if !exec_mode.is_empty() {
            cfg.exec_mode = exec_mode.to_ascii_lowercase();
        }
        if let Ok(n) = get("PHANTOM_MAX_STEPS").parse::<usize>() {
            if n <= 10_000 {
                cfg.max_steps = n; // 0 = unlimited
            }
        }
        let ace = get("PHANTOM_ACE");
        if !ace.is_empty() {
            cfg.ace_learning = !matches!(ace.to_ascii_lowercase().as_str(), "false" | "0" | "off" | "no");
        }
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let env_path = crate::project_root().join(".env");
        let body = format!(
            "PHANTOM_API_BASE={}\nPHANTOM_API_KEY={}\nPHANTOM_MODEL={}\nPHANTOM_PLANNER_MODEL={}\nPHANTOM_VISION={}\nPHANTOM_DETECT={}\nPHANTOM_TOKEN_MODE={}\nPHANTOM_EXEC_MODE={}\nPHANTOM_MAX_STEPS={}\nPHANTOM_ACE={}\n",
            self.api_base.trim().trim_end_matches('/'),
            self.api_key.trim(),
            self.model.trim(),
            self.planner_model.trim(),
            self.vision.trim(),
            self.detect_mode.trim(),
            self.token_mode.trim(),
            self.exec_mode.trim(),
            self.max_steps,
            self.ace_learning,
        );
        fs::write(&env_path, body).map_err(|e| format!("Failed writing .env: {e}"))
    }

    pub fn image_budget(&self) -> (u32, u8, usize) {
        // (max_jpeg_width, jpeg_quality, max_prompt_elements)
        // Kept lean so vision prompts stay comfortably under ~5.5K tokens (prevents proxy TPM downgrade!).
        match self.token_mode.as_str() {
            "eco" => (960, 65, 50),
            "high" => (1440, 80, 120),
            _ => (1152, 72, 75),
        }
    }

    pub fn wants_vision(&self) -> bool {
        match self.vision.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "yes" => true,
            "off" | "false" | "0" | "no" => false,
            _ => {
                let m = self.model.to_ascii_lowercase();
                KNOWN_VISION_MODELS.iter().any(|&km| km == m)
                    || m.contains("vl")
                    || m.contains("vision")
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub owned_by: String,
    pub context_window: Option<u64>,
    pub vision_capable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudState {
    pub visible: bool,
    pub goal: String,
    pub step: usize,
    pub max_steps: usize,
    pub status: String,
    pub state: String, // "observing" | "thinking" | "acting" | "done" | "failed" | "aborted"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StepEvent {
    pub kind: String, // "started" | "observing" | "thinking" | "acting" | "step_result" | "finished" | "error" | "aborted"
    pub step: usize,
    pub max_steps: usize,
    pub message: String,
    pub thought: Option<String>,
    pub action: Option<Value>,
    pub model_used: Option<String>,
    pub latency_ms: Option<u64>,
    pub observation: Option<ObservationSummary>,
    pub memory: Option<TaskMemory>,
    pub success: Option<bool>,
    pub tokens_used: Option<u64>,
    pub run_total_tokens: Option<u64>,
}

// ---------------------------------------------------------------------------
// OpenAI-Compatible API Client
// ---------------------------------------------------------------------------
pub struct LlmClient {
    http: reqwest::Client,
    config: PhantomConfig,
    vision_supported: bool,
}

impl LlmClient {
    pub fn new(config: PhantomConfig) -> Result<Self, String> {
        if config.api_key.trim().is_empty() {
            return Err("Missing PHANTOM_API_KEY. Open Settings to configure your API key.".into());
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(45))
            .user_agent("Phantom-Rust/1.0")
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        let vision_supported = config.wants_vision();
        Ok(Self {
            http,
            config,
            vision_supported,
        })
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, String> {
        let url = format!("{}/models", self.config.api_base.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.config.api_key)
            .send()
            .await
            .map_err(|e| format!("Request failed: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| format!("Read error: {e}"))?;
        if !status.is_success() {
            return Err(format!("HTTP {status}: {text}"));
        }
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
        let list = json
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut models: Vec<ModelInfo> = list
            .into_iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?.to_string();
                let owned_by = m
                    .get("owned_by")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let context_window = m.get("context_window").and_then(|v| v.as_u64());
                let vision_capable = is_vision_model_id(&id);
                Some(ModelInfo {
                    id,
                    owned_by,
                    context_window,
                    vision_capable,
                })
            })
            .collect();
        models.sort_by(|a, b| b.vision_capable.cmp(&a.vision_capable).then_with(|| a.id.cmp(&b.id)));
        Ok(models)
    }

    pub async fn chat(
        &mut self,
        messages: Vec<Value>,
        json_mode: bool,
    ) -> Result<(String, String, TokenUsage), String> {
        self.chat_with_model(messages, json_mode, None).await
    }

    pub async fn chat_with_model(
        &mut self,
        messages: Vec<Value>,
        json_mode: bool,
        model_override: Option<&str>,
    ) -> Result<(String, String, TokenUsage), String> {
        let url = format!(
            "{}/chat/completions",
            self.config.api_base.trim_end_matches('/')
        );

        let target_model = model_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.config.model)
            .to_string();

        let mut payload = build_chat_payload(&target_model, messages.clone(), json_mode);

        let expecting_vision = has_image_content(&messages) && self.config.wants_vision();

        // Resilient retry loop for multi-hour tasks (transient 429/5xx/network hiccups
        // + STRICT blind-model proxy-fallback guard when vision was requested).
        let mut last_err = String::new();
        let mut blind_model_seen: Option<String> = None;

        for attempt in 0..5u32 {
            if hands::is_aborted() {
                return Err(HandsError::Aborted.to_string());
            }
            let send_res = self
                .http
                .post(&url)
                .bearer_auth(&self.config.api_key)
                .json(&payload)
                .send()
                .await;

            match send_res {
                Ok(resp) => {
                    let status = resp.status();
                    let text = resp.text().await.map_err(|e| format!("Read error: {e}"))?;
                    if status.is_success() {
                        let parsed: Value = serde_json::from_str(&text)
                            .map_err(|e| format!("Invalid API JSON: {e}"))?;
                        let content = parsed["choices"][0]["message"]["content"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let used = parsed["model"]
                            .as_str()
                            .unwrap_or(&self.config.model)
                            .to_string();
                        let usage = TokenUsage {
                            prompt_tokens: parsed["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
                            completion_tokens: parsed["usage"]["completion_tokens"]
                                .as_u64()
                                .unwrap_or(0),
                            total_tokens: parsed["usage"]["total_tokens"].as_u64().unwrap_or(0),
                        };
                        if content.is_empty() {
                            last_err = format!("Empty model response: {text}");
                            continue;
                        }
                        // STRICT Vision Guard: if an API proxy silently downgraded a vision call
                        // to a BLIND text-only model (e.g. openai/gpt-oss-120b / gpt-oss-20b),
                        // NEVER execute its blind guess! Back off & retry until vision returns.
                        if expecting_vision && is_known_text_only_model(&used) {
                            blind_model_seen = Some(used);
                            let wait_ms = match attempt {
                                0 => 1500,
                                1 => 2500,
                                2 => 4000,
                                _ => 5500,
                            };
                            let end = Instant::now() + Duration::from_millis(wait_ms);
                            while Instant::now() < end {
                                if hands::is_aborted() {
                                    return Err(HandsError::Aborted.to_string());
                                }
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            }
                            continue;
                        }
                        return Ok((content, used, usage));
                    }
                    let code = status.as_u16();
                    let lower = text.to_ascii_lowercase();
                    // Fallback 1: "content must be a string"
                    // IMPORTANT: On load-balanced proxies (like aaseada.com), exceeding the vision model's
                    // per-request token limit (~6K tok) causes the proxy to route to a text-only fallback
                    // (gpt-oss-120b) which rejects `image_url` with HTTP 400 "content must be a string"!
                    // If vision was expected on a known vision model, NEVER permanently kill vision -
                    // shrink the text part inside `payload` and retry WITH the screenshot intact!
                    if lower.contains("content must be a string") && has_image_content(&messages) {
                        if expecting_vision {
                            blind_model_seen = Some("text-only-proxy-fallback".into());
                            shrink_user_text_in_payload(&mut payload, 4200);
                            let wait_ms = 1200 + (attempt as u64) * 900;
                            let end = Instant::now() + Duration::from_millis(wait_ms);
                            while Instant::now() < end {
                                if hands::is_aborted() {
                                    return Err(HandsError::Aborted.to_string());
                                }
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            }
                            continue;
                        }
                        self.vision_supported = false;
                        let text_only = strip_images(&messages);
                        return Box::pin(self.chat_with_model(text_only, json_mode, model_override))
                            .await;
                    }
                    // Fallback 1b: auto-adapt max_tokens -> max_completion_tokens for newer OpenAI/reasoning models
                    if code == 400
                        && lower.contains("max_completion_tokens")
                        && payload.get("max_tokens").is_some()
                    {
                        if let Some(obj) = payload.as_object_mut() {
                            obj.remove("max_tokens");
                            obj.insert("max_completion_tokens".into(), json!(1600));
                        }
                        continue;
                    }
                    // Fallback 1c: auto-drop temperature if a reasoning model only allows default temperature=1
                    if code == 400
                        && lower.contains("temperature")
                        && (lower.contains("unsupported") || lower.contains("default"))
                        && payload.get("temperature").is_some()
                    {
                        if let Some(obj) = payload.as_object_mut() {
                            obj.remove("temperature");
                        }
                        continue;
                    }
                    // Fallback 1d: auto-drop reasoning_effort if a proxy or model snapshot rejects it
                    if code == 400
                        && lower.contains("reasoning_effort")
                        && payload.get("reasoning_effort").is_some()
                    {
                        if let Some(obj) = payload.as_object_mut() {
                            obj.remove("reasoning_effort");
                        }
                        continue;
                    }
                    // Fallback 2: model doesn't support response_format=json_object -> retry plain
                    if json_mode
                        && (lower.contains("response_format")
                            || lower.contains("json_object")
                            || code == 400)
                    {
                        return Box::pin(self.chat_with_model(messages, false, model_override))
                            .await;
                    }
                    // Retry transient rate-limit / server errors with exponential backoff
                    if code == 429 || code >= 500 {
                        last_err = format!("HTTP {status}: {text}");
                        let backoff_ms = 1200u64 * (1u64 << attempt.min(3));
                        let end = Instant::now() + Duration::from_millis(backoff_ms);
                        while Instant::now() < end {
                            if hands::is_aborted() {
                                return Err(HandsError::Aborted.to_string());
                            }
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        continue;
                    }
                    return Err(format!("HTTP {status}: {text}"));
                }
                Err(e) => {
                    last_err = format!("LLM request failed: {e}");
                    let backoff_ms = 1200u64 * (1u64 << attempt.min(3));
                    let end = Instant::now() + Duration::from_millis(backoff_ms);
                    while Instant::now() < end {
                        if hands::is_aborted() {
                            return Err(HandsError::Aborted.to_string());
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        }

        if let Some(blind) = blind_model_seen {
            return Err(format!(
                "API proxy downgraded vision model {:?} to blind text-only model {:?} (5 attempts). Refused to act blindly - retry in a moment or switch to a dedicated vision API in Settings.",
                self.config.model, blind
            ));
        }
        Err(last_err)
    }

    pub fn use_vision(&self) -> bool {
        self.vision_supported && self.config.wants_vision()
    }
}

fn bare_model_name(model_id: &str) -> String {
    let lower = model_id.trim().to_ascii_lowercase();
    lower
        .rsplit_once('/')
        .map(|(_, tail)| tail.to_string())
        .unwrap_or(lower)
}

fn uses_max_completion_tokens(model_id: &str) -> bool {
    let b = bare_model_name(model_id);
    b.starts_with("gpt-5")
        || b.starts_with("o1")
        || b.starts_with("o3")
        || b.starts_with("o4")
}

fn uses_low_reasoning(model_id: &str) -> bool {
    let b = bare_model_name(model_id);
    b.starts_with("gpt-5") || b.starts_with("o3") || b.starts_with("o4")
}

fn omits_zero_temperature(model_id: &str) -> bool {
    let b = bare_model_name(model_id);
    b.starts_with("gpt-5") || b.starts_with("o1") || b.starts_with("o3") || b.starts_with("o4")
}

fn is_vision_model_id(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let b = bare_model_name(&lower);
    // Exclude non-vision audio, speech, embedding, moderation, and text-only utility models
    if b.contains("audio")
        || b.contains("realtime")
        || b.contains("transcribe")
        || b.contains("tts")
        || b.contains("whisper")
        || b.contains("embedding")
        || b.contains("moderation")
        || b.contains("dall-e")
        || b.contains("sora")
        || b.contains("gpt-oss")
    {
        return false;
    }
    KNOWN_VISION_MODELS.iter().any(|&km| km == lower)
        || b.starts_with("gpt-5")
        || b.starts_with("gpt-4.1")
        || b.starts_with("gpt-4o")
        || b.starts_with("o1")
        || b.starts_with("o3")
        || b.starts_with("o4-mini")
        || b.starts_with("claude-3")
        || b.starts_with("claude-4")
        || b.starts_with("claude-sonnet")
        || b.starts_with("claude-opus")
        || b.starts_with("claude-haiku")
        || b.starts_with("gemini-")
        || lower.contains("vl")
        || lower.contains("vision")
        || lower.contains("pixtral")
        || lower.contains("llava")
}

fn build_chat_payload(target_model: &str, messages: Vec<Value>, json_mode: bool) -> Value {
    let mut payload = json!({
        "model": target_model,
        "messages": messages,
    });
    if uses_max_completion_tokens(target_model) {
        payload["max_completion_tokens"] = json!(1800);
    } else {
        payload["max_tokens"] = json!(950);
    }
    if uses_low_reasoning(target_model) {
        payload["reasoning_effort"] = json!("low");
    }
    if !omits_zero_temperature(target_model) {
        payload["temperature"] = json!(0.1);
    }
    if json_mode {
        payload["response_format"] = json!({"type": "json_object"});
    }
    payload
}

fn is_known_text_only_model(model_id: &str) -> bool {
    let m = model_id.to_ascii_lowercase();
    m.contains("gpt-oss")
        || m.contains("llama-3.3")
        || m.contains("llama-3.2-1b")
        || m.contains("llama-3.2-3b")
        || m.contains("mistral-small")
        || m.contains("qwen3-14b")
        || m.contains("qwen3-4b")
        || m.contains("qwen3-1.7b")
        || m.contains("qwen3-0.6b")
}

fn has_image_content(messages: &[Value]) -> bool {
    messages.iter().any(|m| m.get("content").map(|c| c.is_array()).unwrap_or(false))
}

fn strip_images(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .map(|m| {
            if let Some(arr) = m.get("content").and_then(|c| c.as_array()) {
                let text: String = arr
                    .iter()
                    .filter_map(|p| {
                        if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                            p.get("text").and_then(|t| t.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut cloned = m.clone();
                cloned["content"] = Value::String(text);
                cloned
            } else {
                m.clone()
            }
        })
        .collect()
}

fn shrink_user_text_in_payload(payload: &mut Value, max_chars: usize) {
    if let Some(msgs) = payload.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for m in msgs.iter_mut() {
            if let Some(arr) = m.get_mut("content").and_then(|c| c.as_array_mut()) {
                for part in arr.iter_mut() {
                    if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                        if let Some(txt) = part.get("text").and_then(|t| t.as_str()) {
                            if txt.chars().count() > max_chars {
                                let clipped: String = txt.chars().take(max_chars).collect();
                                part["text"] = Value::String(format!(
                                    "{clipped}\n... [trimmed to fit vision model token window]"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Automatically unwrap nested `"action": {"action": "run_command", ...}` objects into a flat JSON action
/// so models that accidentally nest the action object never trigger `Unknown action type: ""`.
fn normalize_action_json(mut v: Value) -> Value {
    if let Some(obj) = v.as_object_mut() {
        if obj.get("action").map(|a| a.is_object()).unwrap_or(false) {
            if let Some(Value::Object(inner)) = obj.remove("action") {
                for (k, val) in inner {
                    obj.insert(k, val);
                }
            }
        }
    }
    v
}

fn extract_json(raw: &str) -> Result<Value, String> {
    // Strip <think>...</think> blocks if present
    let mut cleaned = raw.trim().to_string();
    while let (Some(s), Some(e)) = (cleaned.find("<think>"), cleaned.find("</think>")) {
        if e > s {
            cleaned.replace_range(s..e + "</think>".len(), "");
        } else {
            break;
        }
    }
    let cleaned = cleaned.trim();

    if let Ok(v) = serde_json::from_str::<Value>(cleaned) {
        if v.is_object() {
            return Ok(normalize_action_json(v));
        }
    }

    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if end > start {
            if let Ok(v) = serde_json::from_str::<Value>(&cleaned[start..=end]) {
                if v.is_object() {
                    return Ok(normalize_action_json(v));
                }
            }
        }
    }

    Err(format!("Could not parse JSON action from model output: {raw}"))
}

// ---------------------------------------------------------------------------
// Persistent Run Logger (logs/latest.json + logs/latest.log + logs/last_run/)
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunStepLog {
    step: usize,
    window_title: String,
    element_count: usize,
    used_vision: bool,
    needs_elevation: bool,
    observe_ms: u64,
    model_used: Option<String>,
    llm_ms: Option<u64>,
    tokens_used: Option<u64>,
    raw_response: Option<String>,
    thought: Option<String>,
    action: Option<Value>,
    description: Option<String>,
    outcome: String,
    screenshot: Option<String>,
    elements_sample: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunLog {
    run_id: u64,
    goal: String,
    model: String,
    detect_mode: String,
    dry_run: bool,
    status: String, // "running" | "done" | "failed" | "aborted" | "max_steps" | "error"
    final_message: String,
    total_tokens: u64,
    steps: Vec<RunStepLog>,
}

struct RunLogger {
    logs_dir: PathBuf,
    run_img_dir: PathBuf,
    run_json_path: PathBuf,
    data: RunLog,
}

impl RunLogger {
    fn new(goal: &str, config: &PhantomConfig, dry_run: bool) -> Self {
        let run_id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let logs_dir = crate::project_root().join("logs");
        let run_img_dir = logs_dir.join("last_run");
        let _ = fs::create_dir_all(&logs_dir);
        let _ = fs::remove_dir_all(&run_img_dir);
        let _ = fs::create_dir_all(&run_img_dir);
        let run_json_path = logs_dir.join(format!("run_{run_id}.json"));

        let logger = Self {
            logs_dir,
            run_img_dir,
            run_json_path,
            data: RunLog {
                run_id,
                goal: goal.to_string(),
                model: config.model.clone(),
                detect_mode: config.detect_mode.clone(),
                dry_run,
                status: "running".into(),
                final_message: String::new(),
                total_tokens: 0,
                steps: Vec::new(),
            },
        };
        logger.flush();
        logger
    }

    fn save_step_screenshot(&self, step: usize, obs: &Observation) -> Option<String> {
        let p = self.run_img_dir.join(format!("step_{step:02}.png"));
        // Keep a rolling window of the latest 30 step PNGs so multi-hour runs never fill disk.
        if step > 30 {
            let old = self.run_img_dir.join(format!("step_{:02}.png", step - 30));
            let _ = fs::remove_file(old);
        }
        if obs.annotated_image.save(&p).is_ok() {
            Some(p.to_string_lossy().to_string())
        } else {
            None
        }
    }

    fn record_step(&mut self, entry: RunStepLog) {
        if let Some(t) = entry.tokens_used {
            self.data.total_tokens = self.data.total_tokens.saturating_add(t);
        }
        // Compact older step element lists to keep RAM and JSON flush tiny during multi-hour runs.
        if self.data.steps.len() >= 10 {
            let old_idx = self.data.steps.len() - 10;
            self.data.steps[old_idx].elements_sample.clear();
        }
        self.data.steps.push(entry);
        if self.data.steps.len() > 250 {
            let drop_n = self.data.steps.len() - 250;
            self.data.steps.drain(0..drop_n);
        }
        self.flush();
    }

    fn finish(&mut self, status: &str, message: &str) {
        self.data.status = status.to_string();
        self.data.final_message = message.to_string();
        self.flush();
    }

    fn flush(&self) {
        if let Ok(pretty) = serde_json::to_string_pretty(&self.data) {
            let _ = fs::write(&self.run_json_path, &pretty);
            let _ = fs::write(self.logs_dir.join("latest.json"), &pretty);
        }

        let mut text = String::new();
        text.push_str(&format!(
            "=== PHANTOM RUN {} ===\nGoal   : {}\nModel  : {} (detect={}, dry_run={})\nTokens : {}\nStatus : {} - {}\n\n",
            self.data.run_id,
            self.data.goal,
            self.data.model,
            self.data.detect_mode,
            self.data.dry_run,
            self.data.total_tokens,
            self.data.status,
            self.data.final_message
        ));
        for s in &self.data.steps {
            text.push_str(&format!(
                "[Step {:02}] Window={:?} ({} controls, vision={}, elev={}, observe={}ms)\n",
                s.step, s.window_title, s.element_count, s.used_vision, s.needs_elevation, s.observe_ms
            ));
            if let Some(m) = &s.model_used {
                text.push_str(&format!(
                    "  LLM    : {} ({}ms, {} tok)\n",
                    m,
                    s.llm_ms.unwrap_or(0),
                    s.tokens_used.unwrap_or(0)
                ));
            }
            if let Some(t) = &s.thought {
                text.push_str(&format!("  Thought: {}\n", t));
            }
            if let Some(a) = &s.action {
                text.push_str(&format!("  Action : {}\n", a));
            }
            if let Some(d) = &s.description {
                text.push_str(&format!("  Desc   : {}\n", d));
            }
            text.push_str(&format!("  Result : {}\n", s.outcome));
            if let Some(img) = &s.screenshot {
                text.push_str(&format!("  Image  : {}\n", img));
            }
            text.push('\n');
        }
        let _ = fs::write(self.logs_dir.join("latest.log"), text);
    }
}

// ---------------------------------------------------------------------------
// Downloads Folder Tracker (verifies real downloads started / completed)
// ---------------------------------------------------------------------------
struct DownloadsTracker {
    dir: Option<PathBuf>,
    baseline: HashMap<String, (u64, u64)>, // filename -> (len, mtime_secs)
    prev_sizes: HashMap<String, u64>,
}

impl DownloadsTracker {
    fn new() -> Self {
        let dir = std::env::var("USERPROFILE")
            .ok()
            .map(|p| PathBuf::from(p).join("Downloads"))
            .filter(|p| p.is_dir());
        let baseline = dir.as_deref().map(Self::snapshot).unwrap_or_default();
        let prev_sizes = baseline.iter().map(|(k, v)| (k.clone(), v.0)).collect();
        Self {
            dir,
            baseline,
            prev_sizes,
        }
    }

    fn snapshot(dir: &std::path::Path) -> HashMap<String, (u64, u64)> {
        let mut map = HashMap::new();
        let Ok(entries) = fs::read_dir(dir) else {
            return map;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let len = meta.len();
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            map.insert(name, (len, mtime));
        }
        map
    }

    fn describe_changes(&mut self) -> String {
        let Some(dir) = &self.dir else {
            return "(Downloads folder unavailable)".into();
        };
        let current = Self::snapshot(dir);
        let mut events: Vec<String> = Vec::new();

        for (name, (len, mtime)) in &current {
            let changed = match self.baseline.get(name) {
                None => true,
                Some((old_len, old_mtime)) => len != old_len || mtime != old_mtime,
            };
            if !changed {
                continue;
            }
            let prev = self.prev_sizes.get(name).copied().unwrap_or(0);
            let growing = *len > prev;
            let lower = name.to_ascii_lowercase();
            let is_partial = lower.ends_with(".crdownload")
                || lower.ends_with(".part")
                || lower.ends_with(".tmp")
                || lower.ends_with(".opdownload");
            let size_mb = *len as f64 / (1024.0 * 1024.0);
            let size_str = if size_mb >= 1.0 {
                format!("{size_mb:.2} MB")
            } else {
                format!("{:.1} KB", *len as f64 / 1024.0)
            };

            let tag = if is_partial || growing {
                "ACTIVE DOWNLOAD"
            } else {
                "NEW FILE DOWNLOADED"
            };
            events.push(format!("{tag}: \"{name}\" ({size_str})"));
        }

        self.prev_sizes = current.into_iter().map(|(k, v)| (k, v.0)).collect();

        if events.is_empty() {
            "(no new files in Downloads yet)".into()
        } else {
            events.sort();
            events.join("; ")
        }
    }
}

fn is_low_value_tray_item(name: &str, goal_lower: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let wants_sys = goal_lower.contains("volume")
        || goal_lower.contains("sound")
        || goal_lower.contains("wifi")
        || goal_lower.contains("network")
        || goal_lower.contains("battery")
        || goal_lower.contains("clock")
        || goal_lower.contains("time")
        || goal_lower.contains("tray")
        || goal_lower.contains("language")
        || goal_lower.contains("keyboard");
    if wants_sys {
        return false;
    }
    n.starts_with("tray input indicator")
        || n.starts_with("network ")
        || n.starts_with("volume ")
        || n.starts_with("power battery")
        || n.starts_with("clock ")
        || n == "show hidden icons"
        || n == "show desktop"
        || n == "no unread messages"
}

fn format_compact_element(el: &eyes::UIElement, mon: &capture::MonitorInfo) -> String {
    let clean = el.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated = if clean.chars().count() > 50 {
        let s: String = clean.chars().take(48).collect();
        format!("{s}…")
    } else {
        clean
    };
    let tag = match el.source.as_str() {
        "taskbar" => " [Taskbar]",
        "vision" => " [Vision]",
        "icon" => " [Icon]",
        "ocr" => " [OCR]",
        _ => "",
    };
    let (cx, cy) = el.center();
    let nx = (((cx - mon.left) as f64 / mon.width.max(1) as f64) * 1000.0)
        .round()
        .clamp(0.0, 1000.0) as i32;
    let ny = (((cy - mon.top) as f64 / mon.height.max(1) as f64) * 1000.0)
        .round()
        .clamp(0.0, 1000.0) as i32;
    let val_part = if !el.value.is_empty() && el.value != truncated {
        format!(" val={:?}", el.value)
    } else {
        String::new()
    };
    format!(
        "{}:{} \"{}\"{} @({nx},{ny}){tag}",
        el.id, el.kind, truncated, val_part
    )
}

fn thumb_diff_ratio(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    a.iter()
        .zip(b.iter())
        .filter(|(x, y)| x.abs_diff(**y) > 10)
        .count() as f32
        / a.len() as f32
}

fn is_verified_native_tool(kind: &str) -> bool {
    matches!(
        kind,
        "write_file"
            | "read_file"
            | "read_page"
            | "fetch_url"
            | "download_file"
            | "run_command"
            | "list_dir"
            | "list_windows"
            | "unzip_file"
            | "create_docx"
            | "create_pdf"
            | "create_midi"
            | "screenshot"
    )
}

fn is_non_gui_action(kind: &str) -> bool {
    is_verified_native_tool(kind) || kind == "wait"
}

fn compact_tool_snippet(text: &str, max_chars: usize) -> String {
    let one_line: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut out: String = one_line.chars().take(max_chars).collect();
    if one_line.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_user_prompt(
    goal: &str,
    obs: &Observation,
    history: &[String],
    memory: &TaskMemory,
    playbook_tips: &str,
    loop_warning: Option<&str>,
    change_note: Option<&str>,
    owned_windows: &[String],
    downloads_status: &str,
    last_read_text: Option<&str>,
    max_elements: usize,
) -> String {
    let s = &obs.summary;
    let goal_lower = goal.to_ascii_lowercase();

    let mut window_lines: Vec<String> = Vec::new();
    let mut taskbar_lines: Vec<String> = Vec::new();
    for el in &s.elements {
        // Drop low-value empty UIA containers and noisy system tray icons to save tokens.
        if el.source == "window" && el.kind == "Document" && el.name.is_empty() {
            continue;
        }
        if el.source == "taskbar" {
            if is_low_value_tray_item(&el.name, &goal_lower) {
                continue;
            }
            taskbar_lines.push(format_compact_element(el, &s.monitor));
        } else {
            window_lines.push(format_compact_element(el, &s.monitor));
        }
    }

    // ALWAYS preserve all [Taskbar] icons (Start, Chrome, File Explorer, pinned/running apps)
    // so heavy windows like Chrome never slice the taskbar out of the prompt!
    let win_budget = max_elements.saturating_sub(taskbar_lines.len()).max(20);
    let mut sections: Vec<String> = Vec::new();
    if window_lines.len() > win_budget {
        sections.push(format!(
            "{}\n... ({} more window elements truncated)",
            window_lines[..win_budget].join("\n"),
            window_lines.len() - win_budget
        ));
    } else if !window_lines.is_empty() {
        sections.push(window_lines.join("\n"));
    }
    if !taskbar_lines.is_empty() {
        sections.push(format!(
            "--- Taskbar Icons (always clickable with mouse) ---\n{}",
            taskbar_lines.join("\n")
        ));
    }
    let shown = if sections.is_empty() {
        "(no clickable UI elements detected)".to_string()
    } else {
        sections.join("\n")
    };

    let hist = if history.is_empty() {
        "(none yet)".to_string()
    } else {
        let start = history.len().saturating_sub(6);
        history[start..].join("\n")
    };

    let elev_warn = if s.needs_elevation {
        "\nWARNING: Active window is ELEVATED (Administrator) while Phantom is NOT Admin - Windows UIPI blocks ALL mouse/keyboard input while this window is focused!\n"
    } else {
        ""
    };

    let loading_note = if s.is_loading {
        "\nPage/App loading: STILL LOADING (browser Stop button or busy cursor detected)\n"
    } else {
        "\nPage/App loading: idle\n"
    };

    let loop_block = match loop_warning {
        Some(w) => format!("\nLOOP WARNING: {w}\n"),
        None => String::new(),
    };

    let mem_block = memory.format_for_prompt();
    let pb_block = if playbook_tips.trim().is_empty() {
        String::new()
    } else {
        format!("\nLearned Playbook (app-scoped):\n{playbook_tips}\n")
    };
    let page_text_block = match last_read_text {
        Some(t) if !t.trim().is_empty() => {
            let clipped = if t.chars().count() > 2400 {
                let s: String = t.chars().take(2400).collect();
                format!("{s}\n... [truncated]")
            } else {
                t.to_string()
            };
            format!("\nTool / Page output:\n{clipped}\n")
        }
        _ => String::new(),
    };
    let change_block = match change_note {
        Some(c) if !c.trim().is_empty() => format!("\nSINCE YOUR LAST ACTION: {c}\n"),
        _ => String::new(),
    };
    let owned_block = if owned_windows.is_empty() {
        String::new()
    } else {
        format!(
            "\nWindows YOU launched (close these when finished; never close user windows): {}\n",
            owned_windows.join(" | ")
        )
    };

    format!(
        "Goal: {goal}\nActive window: {:?}\nMonitor: {}x{} (offset {},{}){}\nDownloads folder: {}{}{}{}{}{}\n\nTask Memory:\n{}{}\nRecent steps:\n{}\n\nUI elements:\n{}\n\nReturn ONLY ONE JSON object with observe, check, plan, expected, action.",
        s.window_title,
        s.monitor.width,
        s.monitor.height,
        s.monitor.left,
        s.monitor.top,
        loading_note,
        downloads_status,
        elev_warn,
        change_block,
        owned_block,
        loop_block,
        pb_block,
        mem_block,
        page_text_block,
        hist,
        shown
    )
}

pub fn describe_action(action: &Value, obs: &Observation) -> String {
    let kind = action["action"].as_str().unwrap_or("").to_ascii_lowercase();
    match kind.as_str() {
        "click" | "double_click" | "triple_click" | "right_click" | "middle_click" | "hover" => {
            let verb = match kind.as_str() {
                "double_click" => "Double-clicking",
                "triple_click" => "Triple-clicking",
                "right_click" => "Right-clicking",
                "middle_click" => "Middle-clicking",
                "hover" => "Hovering",
                _ => "Clicking",
            };
            if let Some(id) = action.get("id").and_then(|v| v.as_u64()) {
                if let Some(el) = obs.get_element(id as usize) {
                    let tag = match el.source.as_str() {
                        "taskbar" => " [Taskbar]",
                        "vision" => " [Vision]",
                        "icon" => " [Icon]",
                        "ocr" => " [OCR]",
                        _ => "",
                    };
                    let label = if el.name.is_empty() {
                        el.kind.as_str()
                    } else {
                        el.name.as_str()
                    };
                    return format!("{verb} \"{label}\"{tag}");
                }
                return format!("{verb} #{id}");
            }
            if let (Some(nx), Some(ny)) = (
                action.get("nx").and_then(|v| v.as_f64()),
                action.get("ny").and_then(|v| v.as_f64()),
            ) {
                return format!("{verb} @({:.0}, {:.0})", nx, ny);
            }
            format!(
                "{verb} ({}, {})",
                action["x"].as_i64().unwrap_or(0),
                action["y"].as_i64().unwrap_or(0)
            )
        }
        "drag" => {
            let from = action
                .get("from_id")
                .and_then(|v| v.as_u64())
                .map(|id| format!("#{id}"))
                .or_else(|| {
                    Some(format!(
                        "@({:.0},{:.0})",
                        action.get("from_nx")?.as_f64()?,
                        action.get("from_ny")?.as_f64()?
                    ))
                })
                .unwrap_or_else(|| {
                    format!(
                        "({}, {})",
                        action["from_x"].as_i64().unwrap_or(0),
                        action["from_y"].as_i64().unwrap_or(0)
                    )
                });
            let to = action
                .get("to_id")
                .and_then(|v| v.as_u64())
                .map(|id| format!("#{id}"))
                .or_else(|| {
                    Some(format!(
                        "@({:.0},{:.0})",
                        action.get("to_nx")?.as_f64()?,
                        action.get("to_ny")?.as_f64()?
                    ))
                })
                .unwrap_or_else(|| {
                    format!(
                        "({}, {})",
                        action["to_x"].as_i64().unwrap_or(0),
                        action["to_y"].as_i64().unwrap_or(0)
                    )
                });
            format!("Dragging {from} → {to}")
        }
        "type_text" => {
            let text = action["text"].as_str().unwrap_or("");
            if let Some(id) = action.get("id").and_then(|v| v.as_u64()) {
                if let Some(el) = obs.get_element(id as usize) {
                    let label = if el.name.is_empty() {
                        el.kind.as_str()
                    } else {
                        el.name.as_str()
                    };
                    return format!("Clicking \"{label}\" & typing {text:?}");
                }
            }
            format!("Typing {text:?}")
        }
        "press_key" => {
            let combo = action["combo"]
                .as_str()
                .or_else(|| action["key"].as_str())
                .unwrap_or("");
            let rep = action["repeat"].as_u64().unwrap_or(1);
            if rep > 1 {
                format!("Pressing {combo} ×{rep}")
            } else {
                format!("Pressing {combo}")
            }
        }
        "scroll" => {
            let v = action["clicks"].as_i64().unwrap_or(0);
            let h = action["h_clicks"].as_i64().unwrap_or(0);
            if h != 0 && v == 0 {
                if h > 0 { "Scrolling right".into() } else { "Scrolling left".into() }
            } else if v > 0 {
                "Scrolling up".into()
            } else {
                "Scrolling down".into()
            }
        }
        "batch" => {
            let n = action["steps"].as_array().map(|a| a.len()).unwrap_or(0);
            format!("Running batch ({n} actions)")
        }
        "screenshot" => format!(
            "Taking screenshot {:?}",
            action["path"].as_str().unwrap_or("Pictures/Screenshots")
        ),
        "read_page" => "Reading page text...".into(),
        "list_windows" => "Listing open windows...".into(),
        "focus_window" => format!(
            "Focusing window {:?}",
            action["query"].as_str().unwrap_or("")
        ),
        "launch_app" => format!(
            "Launching {:?}",
            action["target"].as_str().unwrap_or("")
        ),
        "run_command" => {
            let cmd = action["command"].as_str().unwrap_or("");
            let short: String = cmd.chars().take(52).collect();
            format!("Running command {short:?}")
        }
        "fetch_url" => format!("Fetching URL {:?}", action["url"].as_str().unwrap_or("")),
        "download_file" => format!(
            "Downloading {:?}",
            action["url"].as_str().unwrap_or("")
        ),
        "list_dir" => format!(
            "Listing directory {:?}",
            action["path"].as_str().unwrap_or("PhantomOutput")
        ),
        "unzip_file" => format!(
            "Extracting ZIP {:?}",
            action["zip_path"].as_str().unwrap_or("")
        ),
        "write_file" => {
            let p = action["path"].as_str().unwrap_or("file");
            let verb = if action["append"].as_bool().unwrap_or(false) {
                "Appending to"
            } else {
                "Writing"
            };
            format!("{verb} {p:?}")
        }
        "read_file" => format!("Reading file {:?}", action["path"].as_str().unwrap_or("")),
        "create_docx" => format!("Creating Word DOCX {:?}", action["path"].as_str().unwrap_or("")),
        "create_pdf" => format!("Creating PDF {:?}", action["path"].as_str().unwrap_or("")),
        "create_midi" => format!("Creating MIDI {:?}", action["path"].as_str().unwrap_or("")),
        "open_file" => format!("Opening file {:?}", action["path"].as_str().unwrap_or("")),
        "wait" => format!("Waiting {:.1}s...", action["seconds"].as_f64().unwrap_or(1.0)),
        _ => kind,
    }
}

fn parse_modifiers(action: &Value) -> Vec<String> {
    action
        .get("modifiers")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn resolve_point_fields(
    action: &Value,
    obs: &Observation,
    id_key: &str,
    nx_key: &str,
    ny_key: &str,
    x_key: &str,
    y_key: &str,
) -> Result<Option<(i32, i32)>, String> {
    if let Some(id) = action.get(id_key).and_then(|v| v.as_u64()) {
        let el = obs
            .get_element(id as usize)
            .ok_or_else(|| format!("Element id {id} not found in active observation"))?;
        return Ok(Some(el.center()));
    }
    // Resolution-independent normalized 0..1000 monitor coordinates (works on any display/DPI/offset).
    if let (Some(nx), Some(ny)) = (
        action.get(nx_key).and_then(|v| v.as_f64()),
        action.get(ny_key).and_then(|v| v.as_f64()),
    ) {
        let mon = &obs.summary.monitor;
        let px = mon.left
            + ((nx.clamp(0.0, 1000.0) / 1000.0) * mon.width.max(1) as f64).round() as i32;
        let py = mon.top
            + ((ny.clamp(0.0, 1000.0) / 1000.0) * mon.height.max(1) as f64).round() as i32;
        return Ok(Some((px, py)));
    }
    if let (Some(x), Some(y)) = (
        action.get(x_key).and_then(|v| v.as_f64()),
        action.get(y_key).and_then(|v| v.as_f64()),
    ) {
        return Ok(Some((x.round() as i32, y.round() as i32)));
    }
    Ok(None)
}

fn resolve_target(action: &Value, obs: &Observation) -> Result<Option<(i32, i32)>, String> {
    resolve_point_fields(action, obs, "id", "nx", "ny", "x", "y")
}

fn execute_action(action: &Value, obs: &Observation) -> Result<String, Result<HandsError, String>> {
    let kind = action["action"].as_str().unwrap_or("").to_ascii_lowercase();
    let map_h = |e: HandsError| Err(Ok(e));
    let mods = parse_modifiers(action);

    match kind.as_str() {
        "click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let is_start_btn = action
                .get("id")
                .and_then(|v| v.as_u64())
                .and_then(|id| obs.get_element(id as usize))
                .map(|el| el.source == "taskbar" && el.name.trim().eq_ignore_ascii_case("start"))
                .unwrap_or(false);
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "left", 1, &mods, None).or_else(map_h)?;
            if is_start_btn {
                // Let Windows 11 Start menu finish its open animation before capturing next frame.
                hands::sleep_abortable(Duration::from_millis(450)).or_else(map_h)?;
            }
            Ok(match pt {
                Some((x, y)) => format!("click({x}, {y})"),
                None => "click()".into(),
            })
        }
        "double_click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "left", 2, &mods, None).or_else(map_h)?;
            Ok(match pt {
                Some((x, y)) => format!("double_click({x}, {y})"),
                None => "double_click()".into(),
            })
        }
        "triple_click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "left", 3, &mods, None).or_else(map_h)?;
            Ok(match pt {
                Some((x, y)) => format!("triple_click({x}, {y})"),
                None => "triple_click()".into(),
            })
        }
        "right_click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "right", 1, &mods, None).or_else(map_h)?;
            Ok(match pt {
                Some((x, y)) => format!("right_click({x}, {y})"),
                None => "right_click()".into(),
            })
        }
        "middle_click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "middle", 1, &mods, None).or_else(map_h)?;
            Ok(match pt {
                Some((x, y)) => format!("middle_click({x}, {y})"),
                None => "middle_click()".into(),
            })
        }
        "hover" => {
            let Some((x, y)) = resolve_target(action, obs).map_err(Err)? else {
                return Err(Err("hover requires id or x/y".into()));
            };
            hands::hover(x, y, None).or_else(map_h)?;
            Ok(format!("hover({x}, {y})"))
        }
        "drag" => {
            let Some((fx, fy)) = resolve_point_fields(
                action,
                obs,
                "from_id",
                "from_nx",
                "from_ny",
                "from_x",
                "from_y",
            )
            .map_err(Err)?
            else {
                return Err(Err(
                    "drag requires from_id, from_nx/from_ny, or from_x/from_y".into(),
                ));
            };
            let Some((tx, ty)) =
                resolve_point_fields(action, obs, "to_id", "to_nx", "to_ny", "to_x", "to_y")
                    .map_err(Err)?
            else {
                return Err(Err(
                    "drag requires to_id, to_nx/to_ny, or to_x/to_y".into(),
                ));
            };
            let btn = action["button"].as_str().unwrap_or("left");
            hands::drag(fx, fy, tx, ty, btn, &mods, None).or_else(map_h)?;
            Ok(format!("drag(({fx},{fy})->({tx},{ty}))"))
        }
        "type_text" => {
            let text = action["text"].as_str().unwrap_or("");
            let win_l = obs.summary.window_title.trim().to_ascii_lowercase();
            let is_win_search = win_l == "search" || win_l == "start";
            if let Some((x, y)) = resolve_target(action, obs).map_err(Err)? {
                hands::click(Some(x), Some(y), None).or_else(map_h)?;
                // Windows 11 Start -> SearchHost transition needs ~400ms after clicking the Search pill.
                let click_settle_ms = if is_win_search { 400 } else { 120 };
                hands::sleep_abortable(Duration::from_millis(click_settle_ms)).or_else(map_h)?;
                // Smart single-line auto-clear:
                // - Respect explicit `"clear": true/false` when provided.
                // - Never send Ctrl+A inside Windows Start/Search (breaks SearchHost input).
                // - Otherwise auto-Ctrl+A on SINGLE-LINE fields (e.g. Address/Search/File name bars
                //   or dialog inputs like Photoshop Width/Height with height <= 52px), while NEVER
                //   wiping multi-line document editors like Word ("Page N content"), Notepad, or Notion!
                let should_select_all = if is_win_search {
                    false
                } else {
                    match action.get("clear").and_then(|v| v.as_bool()) {
                        Some(explicit) => explicit,
                        None => action
                            .get("id")
                            .and_then(|v| v.as_u64())
                            .and_then(|id| obs.get_element(id as usize))
                            .map(|el| {
                                let height = (el.rect[3] - el.rect[1]).abs();
                                let name_l = el.name.to_ascii_lowercase();
                                let is_compact_input = height > 0 && height <= 52;
                                let is_single_line = height > 0 && height < 80;
                                let is_bar = name_l.contains("address")
                                    || name_l.contains("search")
                                    || name_l.contains("file name")
                                    || name_l.contains("open:");
                                (el.kind == "Edit" && is_compact_input)
                                    || (is_single_line && (is_bar || el.kind == "ComboBox"))
                            })
                            .unwrap_or(false),
                    }
                };
                if should_select_all {
                    hands::press_key("ctrl+a").or_else(map_h)?;
                    hands::sleep_abortable(Duration::from_millis(50)).or_else(map_h)?;
                }
            }
            let use_paste = action["paste"].as_bool().unwrap_or(text.chars().count() > 60);
            if use_paste {
                hands::paste_text(text).or_else(map_h)?;
            } else {
                hands::type_text(text, 20).or_else(map_h)?;
            }
            if action["press_enter"].as_bool().unwrap_or(false) {
                if is_win_search {
                    // Wait for Windows 11 Search results to update so Enter doesn't launch a default pinned app!
                    hands::sleep_abortable(Duration::from_millis(850)).or_else(map_h)?;
                }
                hands::press_key("enter").or_else(map_h)?;
                if is_win_search {
                    hands::sleep_abortable(Duration::from_millis(500)).or_else(map_h)?;
                }
                Ok(format!("type_text({text:?}) + enter"))
            } else {
                // In Windows Start/Search, wait 650ms so the next screenshot already shows loaded search results.
                let settle_ms = if is_win_search { 650 } else { 60 };
                hands::sleep_abortable(Duration::from_millis(settle_ms)).or_else(map_h)?;
                if let Some(val) = eyes::read_focused_value() {
                    Ok(format!("type_text({text:?}) [field now={val:?}]"))
                } else {
                    Ok(format!("type_text({text:?})"))
                }
            }
        }
        "press_key" => {
            let combo = action["combo"]
                .as_str()
                .or_else(|| action["key"].as_str())
                .unwrap_or("");
            let repeat = action["repeat"].as_u64().unwrap_or(1).clamp(1, 20);
            for i in 0..repeat {
                hands::press_key(combo).or_else(map_h)?;
                if i + 1 < repeat {
                    hands::sleep_abortable(Duration::from_millis(60)).or_else(map_h)?;
                }
            }
            if combo.trim().eq_ignore_ascii_case("win") {
                hands::sleep_abortable(Duration::from_millis(450)).or_else(map_h)?;
            }
            Ok(format!("press_key({combo:?} x{repeat})"))
        }
        "scroll" => {
            let v_clicks = action["clicks"].as_i64().unwrap_or(0) as i32;
            let h_clicks = action["h_clicks"].as_i64().unwrap_or(0) as i32;
            let final_v = if v_clicks == 0 && h_clicks == 0 {
                -5
            } else {
                v_clicks
            };
            let wr = obs.summary.window_rect;
            let content_center = (
                (wr[0] + wr[2]) / 2,
                (wr[1] + 220).min((wr[1] + wr[3]) / 2).max(wr[1] + 180),
            );
            let pt = resolve_target(action, obs).map_err(Err)?;
            // Avoid accidentally scrolling on a browser tab/toolbar at the very top of the window.
            let target = match pt {
                Some((x, y)) if y >= wr[1] + 155 => Some((x, y)),
                _ => Some(content_center),
            };
            let (ox, oy) = target.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::scroll(final_v, h_clicks, ox, oy, None).or_else(map_h)?;
            // Let Chromium/Windows smooth-scroll finish so next UIA rects match pixels cleanly.
            hands::sleep_abortable(Duration::from_millis(240)).or_else(map_h)?;
            Ok(format!("scroll(v={final_v}, h={h_clicks})"))
        }
        "batch" => {
            let Some(steps) = action["steps"].as_array() else {
                return Err(Err("batch requires a `steps` array of sub-actions".into()));
            };
            if steps.is_empty() {
                return Err(Err("batch `steps` array cannot be empty".into()));
            }
            let initial_win = eyes::active_window_title();
            let mut ran = 0usize;
            for sub in steps.iter().take(8) {
                let sub_kind = sub["action"].as_str().unwrap_or("").to_ascii_lowercase();
                if sub_kind == "batch" {
                    return Err(Err("Nested batch actions are not allowed".into()));
                }
                execute_action(sub, obs)?;
                ran += 1;
                hands::sleep_abortable(Duration::from_millis(45)).or_else(map_h)?;
                // Safety guard: abort mid-batch if a dialog, popup, or tab stole foreground focus!
                let cur_win = eyes::active_window_title();
                if !initial_win.is_empty() && !cur_win.is_empty() && cur_win != initial_win {
                    return Ok(format!(
                        "batch({ran} actions; stopped early because active window changed to {cur_win:?})"
                    ));
                }
            }
            Ok(format!("batch({ran} actions)"))
        }
        "screenshot" => {
            let p = action["path"].as_str();
            let region = action.get("region").and_then(|v| v.as_array()).and_then(|arr| {
                if arr.len() == 4 {
                    Some([
                        arr[0].as_f64()?,
                        arr[1].as_f64()?,
                        arr[2].as_f64()?,
                        arr[3].as_f64()?,
                    ])
                } else {
                    None
                }
            });
            tools::take_screenshot(p, region, Some(&obs.summary.monitor)).map_err(Err)
        }
        "read_page" => Ok("read_page".into()),
        "list_windows" => tools::list_windows().map_err(Err),
        "focus_window" => {
            let q = action["query"].as_str().unwrap_or("");
            tools::focus_window(q).map_err(Err)
        }
        "launch_app" => {
            let t = action["target"].as_str().unwrap_or("");
            let a = action["args"].as_str();
            tools::launch_app(t, a).map_err(Err)
        }
        "run_command" => Ok("run_command".into()),
        "fetch_url" => Ok("fetch_url".into()),
        "download_file" => Ok("download_file".into()),
        "list_dir" => Ok("list_dir".into()),
        "unzip_file" => {
            let zp = action["zip_path"].as_str().unwrap_or("");
            let dest = action["dest_dir"].as_str();
            tools::unzip_file(zp, dest).map_err(Err)
        }
        "write_file" => {
            let path = action["path"].as_str().unwrap_or("");
            let content = action["content"].as_str().unwrap_or("");
            let append = action["append"].as_bool().unwrap_or(false);
            tools::write_file(path, content, append).map_err(Err)
        }
        "read_file" => Ok("read_file".into()),
        "create_docx" => {
            let opts = DocOptions {
                path: action["path"].as_str().unwrap_or("document.docx"),
                title: action["title"].as_str(),
                subtitle: action["subtitle"].as_str(),
                author: action["author"].as_str(),
                markdown: action["markdown"].as_str().or_else(|| action["content"].as_str()),
                source_md: action["source_md"].as_str(),
                chapter_page_breaks: action["chapter_page_breaks"].as_bool().unwrap_or(true),
                open_after: action["open_after"].as_bool().unwrap_or(false),
            };
            tools::create_docx(opts).map_err(Err)
        }
        "create_pdf" => {
            let opts = DocOptions {
                path: action["path"].as_str().unwrap_or("document.pdf"),
                title: action["title"].as_str(),
                subtitle: action["subtitle"].as_str(),
                author: action["author"].as_str(),
                markdown: action["markdown"].as_str().or_else(|| action["content"].as_str()),
                source_md: action["source_md"].as_str(),
                chapter_page_breaks: action["chapter_page_breaks"].as_bool().unwrap_or(true),
                open_after: action["open_after"].as_bool().unwrap_or(false),
            };
            tools::create_pdf(opts).map_err(Err)
        }
        "create_midi" => {
            let path = action["path"].as_str().unwrap_or("beat.mid");
            let bpm = action["bpm"].as_f64().unwrap_or(140.0);
            let open_after = action["open_after"].as_bool().unwrap_or(false);
            tools::create_midi(path, bpm, &action["tracks"], open_after).map_err(Err)
        }
        "open_file" => {
            let path = action["path"].as_str().unwrap_or("");
            tools::open_file(path).map_err(Err)
        }
        "wait" => {
            let secs = action["seconds"].as_f64().unwrap_or(1.0).clamp(0.1, 10.0);
            hands::sleep_abortable(Duration::from_secs_f64(secs)).or_else(map_h)?;
            Ok(format!("wait({secs:.1}s)"))
        }
        other => Err(Err(format!("Unknown action type: {other:?}"))),
    }
}

pub async fn run_agent_loop<FEvent, FHud>(
    goal: String,
    config: PhantomConfig,
    dry_run: bool,
    mut emit_event: FEvent,
    mut emit_hud: FHud,
) -> Result<bool, String>
where
    FEvent: FnMut(StepEvent),
    FHud: FnMut(HudState),
{
    // max_steps == 0 means Unlimited (runs until done / failed / Esc).
    let unlimited = config.max_steps == 0;
    let max_steps = if unlimited {
        usize::MAX
    } else {
        config.max_steps.clamp(1, 10_000)
    };
    let ui_max_steps = if unlimited { 0 } else { max_steps };
    let detect_mode = config.detect_mode.clone();
    let human_mode = is_human_exec_mode(&config.exec_mode);
    let (img_max_w, img_quality, max_prompt_elems) = config.image_budget();
    let system_prompt = build_system_prompt(&config.exec_mode);
    let mut client = LlmClient::new(config.clone())?;

    hands::reset_abort();
    hands::set_debug_mode(config.debug_clicks);

    let mut history: Vec<String> = Vec::new();
    let mut logger = RunLogger::new(&goal, &config, dry_run);
    let mut memory = TaskMemory::new(logger.data.run_id, &goal);
    let playbook = Playbook::load();
    let mut downloads = DownloadsTracker::new();
    let mut last_read_text: Option<String> = None;
    let mut last_sig: Option<(String, String)> = None;
    let mut recent_cycle_sigs: Vec<(String, String)> = Vec::new();
    let mut cycle_loop_detected = false;
    let mut repeat_count: usize = 0;
    let mut run_tokens: u64 = 0;
    let mut prev_thumb: Option<Vec<u8>> = None;
    let mut prev_el_sigs: HashSet<String> = HashSet::new();
    let mut prev_action_kind = String::new();
    let mut prev_succeeded = false;
    let mut idle_streak: usize = 0;
    let mut consecutive_errors: usize = 0;
    let mut recent_error_steps: Vec<usize> = Vec::new();
    let mut done_rejections: usize = 0;
    let mut owned_windows: Vec<String> = Vec::new();

    emit_event(StepEvent {
        kind: "started".into(),
        max_steps: ui_max_steps,
        message: format!("Starting goal: {goal}"),
        model_used: Some(config.model.clone()),
        memory: Some(memory.clone()),
        run_total_tokens: Some(0),
        ..Default::default()
    });

    if !dry_run {
        emit_hud(HudState {
            visible: true,
            goal: goal.clone(),
            step: 0,
            max_steps,
            status: "Active".into(),
            state: "observing".into(),
        });
        // Minimal 120ms settle so auto-minimize finishes cleanly before Step 1 capture.
        if let Err(he) = tokio::task::spawn_blocking(|| {
            hands::sleep_abortable(Duration::from_millis(120))
        })
        .await
        .map_err(|e| e.to_string())?
        {
            logger.finish("aborted", &he.to_string());
            emit_event(StepEvent {
                kind: "aborted".into(),
                max_steps,
                message: he.to_string(),
                success: Some(false),
                ..Default::default()
            });
            return Ok(false);
        }
    }

    for step in 1..=max_steps {
        if let Err(he) = hands::check_abort() {
            logger.finish("aborted", &he.to_string());
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: he.to_string(),
                state: "aborted".into(),
            });
            emit_event(StepEvent {
                kind: "aborted".into(),
                step,
                max_steps,
                message: he.to_string(),
                success: Some(false),
                run_total_tokens: Some(run_tokens),
                ..Default::default()
            });
            return Ok(false);
        }

        emit_hud(HudState {
            visible: true,
            goal: goal.clone(),
            step,
            max_steps,
            status: "Observing screen & taskbar...".into(),
            state: "observing".into(),
        });
        emit_event(StepEvent {
            kind: "observing".into(),
            step,
            max_steps,
            message: "Scanning UIA, taskbar, and local vision...".into(),
            run_total_tokens: Some(run_tokens),
            ..Default::default()
        });

        let dm = detect_mode.clone();
        let obs = tokio::task::spawn_blocking(move || eyes::observe(&dm, true))
            .await
            .map_err(|e| format!("Observe join error: {e}"))??;
        let step_img = logger.save_step_screenshot(step, &obs);
        let elem_sample: Vec<String> = obs
            .summary
            .elements
            .iter()
            .take(60)
            .map(|e| e.format_line())
            .collect();

        if let Err(he) = hands::check_abort() {
            logger.finish("aborted", &he.to_string());
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: he.to_string(),
                state: "aborted".into(),
            });
            emit_event(StepEvent {
                kind: "aborted".into(),
                step,
                max_steps,
                message: he.to_string(),
                observation: Some(obs.summary),
                success: Some(false),
                run_total_tokens: Some(run_tokens),
                ..Default::default()
            });
            return Ok(false);
        }

        emit_hud(HudState {
            visible: true,
            goal: goal.clone(),
            step,
            max_steps,
            status: format!("Thinking ({})...", config.model),
            state: "thinking".into(),
        });
        emit_event(StepEvent {
            kind: "thinking".into(),
            step,
            max_steps,
            message: format!(
                "Observed {:?} ({} controls in {}ms)",
                obs.summary.window_title,
                obs.summary.elements.len(),
                obs.summary.elapsed_ms
            ),
            model_used: Some(config.model.clone()),
            latency_ms: Some(obs.summary.elapsed_ms),
            observation: Some(obs.summary.clone()),
            run_total_tokens: Some(run_tokens),
            ..Default::default()
        });

        let loop_warn_str = if cycle_loop_detected {
            Some(format!(
                "OSCILLATION LOOP DETECTED! You repeated the exact same action cycle on {:?} without advancing the goal. You MUST try a different approach (e.g. type with press_enter:false and click the visible result, or click a different control).",
                obs.summary.window_title
            ))
        } else if repeat_count >= 1 {
            if let Some((_, prev_desc)) = &last_sig {
                Some(format!(
                    "You just did ({prev_desc}) and the window stayed {:?}. Do NOT repeat that exact action! Change approach immediately.",
                    obs.summary.window_title
                ))
            } else {
                None
            }
        } else {
            None
        };

        // Patch 3: Raw-screenshot visual diff + UI element diff + idle_streak (skips non-GUI tools!).
        let cur_el_sigs: HashSet<String> = obs
            .summary
            .elements
            .iter()
            .map(|e| format!("{}:{}:{}", e.kind, e.name, e.value))
            .collect();
        let change_note = if step > 1 {
            let ratio = prev_thumb
                .as_ref()
                .map(|p| thumb_diff_ratio(p, &obs.raw_thumb))
                .unwrap_or(1.0);
            let added: Vec<String> = cur_el_sigs
                .difference(&prev_el_sigs)
                .take(8)
                .cloned()
                .collect();
            let removed: Vec<String> = prev_el_sigs
                .difference(&cur_el_sigs)
                .take(8)
                .cloned()
                .collect();
            if prev_succeeded && is_verified_native_tool(&prev_action_kind) {
                idle_streak = 0;
                format!(
                    "Previous step (`{prev_action_kind}`) was a VERIFIED native tool whose result is already recorded as VERIFIED OK in Recent History above. Do NOT repeat it; proceed immediately to the next unfinished step."
                )
            } else if is_non_gui_action(&prev_action_kind) {
                idle_streak = 0;
                format!(
                    "Previous action `{prev_action_kind}` was a background/non-GUI step (screen change {:.2}%).",
                    ratio * 100.0
                )
            } else if ratio < 0.0005 && added.is_empty() && removed.is_empty() {
                idle_streak += 1;
                format!(
                    "NO VISIBLE CHANGE since your last GUI action (x{idle_streak}). It likely did nothing. You MUST change approach!"
                )
            } else {
                idle_streak = 0;
                format!(
                    "Screen changed {:.2}%. New UI: {:?}. Gone UI: {:?}",
                    ratio * 100.0,
                    added,
                    removed
                )
            }
        } else {
            String::new()
        };
        prev_thumb = Some(obs.raw_thumb.clone());
        prev_el_sigs = cur_el_sigs;

        let downloads_status = downloads.describe_changes();
        let playbook_tips = playbook.format_for_window(&obs.summary.window_title);
        let prompt_text = build_user_prompt(
            &goal,
            &obs,
            &history,
            &memory,
            &playbook_tips,
            loop_warn_str.as_deref(),
            if change_note.is_empty() {
                None
            } else {
                Some(change_note.as_str())
            },
            &owned_windows,
            &downloads_status,
            last_read_text.as_deref(),
            max_prompt_elems,
        );
        // Consume one-shot extracted page text so we don't pay tokens for it on future steps.
        last_read_text = None;
        let user_content = if client.use_vision() {
            let data_url =
                capture::encode_jpeg_data_url(&obs.annotated_image, img_max_w, img_quality)?;
            json!([
                {"type": "text", "text": prompt_text},
                {"type": "image_url", "image_url": {"url": data_url}}
            ])
        } else {
            Value::String(prompt_text)
        };

        let messages = vec![
            json!({"role": "system", "content": system_prompt}),
            json!({"role": "user", "content": user_content}),
        ];

        // Optional dual-model planner: engage `planner_model` on Step 1, idle_streak >= 2,
        // 2+ consecutive errors, or 2+ errors within the last 4 steps (breaks alternating error loops).
        let recent_errs = recent_error_steps
            .iter()
            .filter(|&&s| step.saturating_sub(s) <= 4)
            .count();
        let use_planner = !config.planner_model.trim().is_empty()
            && (step == 1
                || idle_streak >= 2
                || consecutive_errors >= 2
                || recent_errs >= 2
                || cycle_loop_detected);
        let step_model_override = if use_planner {
            Some(config.planner_model.as_str())
        } else {
            None
        };

        let t_llm = Instant::now();
        let chat_res = tokio::select! {
            res = client.chat_with_model(messages, true, step_model_override) => res,
            _ = async {
                loop {
                    if hands::is_aborted() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            } => {
                let msg = HandsError::Aborted.to_string();
                logger.finish("aborted", &msg);
                emit_hud(HudState {
                    visible: true,
                    goal: goal.clone(),
                    step,
                    max_steps,
                    status: msg.clone(),
                    state: "aborted".into(),
                });
                emit_event(StepEvent {
                    kind: "aborted".into(),
                    step,
                    max_steps,
                    message: msg,
                    latency_ms: Some(t_llm.elapsed().as_millis() as u64),
                    success: Some(false),
                    run_total_tokens: Some(run_tokens),
                    ..Default::default()
                });
                return Ok(false);
            }
        };
        let (raw_resp, used_model, usage) = match chat_res {
            Ok(v) => v,
            Err(e) => {
                logger.record_step(RunStepLog {
                    step,
                    window_title: obs.summary.window_title.clone(),
                    element_count: obs.summary.elements.len(),
                    used_vision: obs.summary.used_vision,
                    needs_elevation: obs.summary.needs_elevation,
                    observe_ms: obs.summary.elapsed_ms,
                    model_used: Some(config.model.clone()),
                    llm_ms: Some(t_llm.elapsed().as_millis() as u64),
                    tokens_used: None,
                    raw_response: None,
                    thought: None,
                    action: None,
                    description: None,
                    outcome: format!("LLM ERROR: {e}"),
                    screenshot: step_img,
                    elements_sample: elem_sample,
                });
                logger.finish("error", &e);
                return Err(e);
            }
        };
        let latency_ms = t_llm.elapsed().as_millis() as u64;
        let step_tokens = if usage.total_tokens > 0 {
            Some(usage.total_tokens)
        } else {
            None
        };
        run_tokens = run_tokens.saturating_add(usage.total_tokens);

        if let Err(he) = hands::check_abort() {
            logger.finish("aborted", &he.to_string());
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: he.to_string(),
                state: "aborted".into(),
            });
            emit_event(StepEvent {
                kind: "aborted".into(),
                step,
                max_steps,
                message: he.to_string(),
                model_used: Some(used_model),
                latency_ms: Some(latency_ms),
                success: Some(false),
                tokens_used: step_tokens,
                run_total_tokens: Some(run_tokens),
                ..Default::default()
            });
            return Ok(false);
        }

        let action = match extract_json(&raw_resp) {
            Ok(a) => a,
            Err(e) => {
                logger.record_step(RunStepLog {
                    step,
                    window_title: obs.summary.window_title.clone(),
                    element_count: obs.summary.elements.len(),
                    used_vision: obs.summary.used_vision,
                    needs_elevation: obs.summary.needs_elevation,
                    observe_ms: obs.summary.elapsed_ms,
                    model_used: Some(used_model),
                    llm_ms: Some(latency_ms),
                    tokens_used: step_tokens,
                    raw_response: Some(raw_resp),
                    thought: None,
                    action: None,
                    description: None,
                    outcome: format!("JSON PARSE ERROR: {e}"),
                    screenshot: step_img,
                    elements_sample: elem_sample,
                });
                logger.finish("error", &e);
                return Err(e);
            }
        };
        let kind = action["action"].as_str().unwrap_or("").to_ascii_lowercase();
        let thought = [
            action["observe"].as_str().filter(|s| !s.trim().is_empty()),
            action["check"].as_str().filter(|s| !s.trim().is_empty()),
            action["thought"].as_str().filter(|s| !s.trim().is_empty()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ");
        let expected = action["expected"].as_str().unwrap_or("").trim().to_string();
        let desc = describe_action(&action, &obs);

        // Update persistent TaskMemory whenever the model includes a "memory" delta (zero extra API calls!).
        memory.apply_update(step, action.get("memory"));

        // Patch 4: Skeptical QA Verifier on `done` (max 2 rejections, skipped on dry_run).
        if kind == "done" && !dry_run && done_rejections < 2 {
            let claimed = action["summary"].as_str().unwrap_or("Goal completed.");
            let recent_hist = if history.is_empty() {
                "(none)".to_string()
            } else {
                let st = history.len().saturating_sub(8);
                history[st..].join("\n")
            };
            let elems_brief: Vec<String> = obs
                .summary
                .elements
                .iter()
                .take(60)
                .map(|e| format_compact_element(e, &obs.summary.monitor))
                .collect();
            let vq = format!(
                "Goal: {goal}\nActive window: {:?}\nDownloads folder: {downloads_status}\nOwned windows launched by agent: {:?}\nRecent steps:\n{recent_hist}\n\nVisible UI elements (sample):\n{}\n\nThe agent claims it finished: {claimed}\nBe a strict, skeptical QA verifier. Using ONLY the screenshot, active window, UI elements, and recent tool outputs above, is the goal genuinely and cleanly achieved right now? Reply ONLY ONE JSON object: {{\"achieved\": true|false, \"evidence\": \"...\", \"missing\": \"...\"}}",
                obs.summary.window_title,
                owned_windows,
                elems_brief.join("\n")
            );
            let v_user = if client.use_vision() {
                let data_url =
                    capture::encode_jpeg_data_url(&obs.annotated_image, img_max_w, img_quality)?;
                json!([
                    {"type": "text", "text": vq},
                    {"type": "image_url", "image_url": {"url": data_url}}
                ])
            } else {
                Value::String(vq)
            };
            let vmsgs = vec![
                json!({"role": "system", "content": "You are a strict QA verifier. Output ONE valid JSON object only."}),
                json!({"role": "user", "content": v_user}),
            ];
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: "Verifying goal completion...".into(),
                state: "verifying".into(),
            });
            if let Ok((vraw, _, vu)) = client.chat_with_model(vmsgs, true, step_model_override).await {
                run_tokens = run_tokens.saturating_add(vu.total_tokens);
                if let Ok(v) = extract_json(&vraw) {
                    if !v["achieved"].as_bool().unwrap_or(true) {
                        done_rejections += 1;
                        let missing = v["missing"]
                            .as_str()
                            .unwrap_or("Outcome not visibly verified on screen.");
                        let rej_msg = format!(
                            "Step {step}: you claimed done ({claimed:?}) but STRICT QA VERIFIER REJECTED IT (#{done_rejections}/2). Missing: {missing}"
                        );
                        history.push(rej_msg.clone());
                        prev_action_kind = "verify_rejected".into();
                        logger.record_step(RunStepLog {
                            step,
                            window_title: obs.summary.window_title.clone(),
                            element_count: obs.summary.elements.len(),
                            used_vision: obs.summary.used_vision,
                            needs_elevation: obs.summary.needs_elevation,
                            observe_ms: obs.summary.elapsed_ms,
                            model_used: Some(used_model),
                            llm_ms: Some(latency_ms),
                            tokens_used: step_tokens,
                            raw_response: Some(raw_resp),
                            thought: Some(thought),
                            action: Some(action),
                            description: Some("done (verifier rejected)".into()),
                            outcome: format!("VERIFIER REJECTED: {missing}"),
                            screenshot: step_img,
                            elements_sample: elem_sample,
                        });
                        emit_event(StepEvent {
                            kind: "error".into(),
                            step,
                            max_steps,
                            message: format!("QA Verifier rejected done: {missing}"),
                            run_total_tokens: Some(run_tokens),
                            ..Default::default()
                        });
                        continue;
                    }
                }
            }
        }

        if kind == "done" {
            let raw_summary = action["summary"]
                .as_str()
                .unwrap_or("Goal completed.")
                .to_string();
            let summary = format!("Done in {step} steps - {raw_summary}");
            logger.record_step(RunStepLog {
                step,
                window_title: obs.summary.window_title.clone(),
                element_count: obs.summary.elements.len(),
                used_vision: obs.summary.used_vision,
                needs_elevation: obs.summary.needs_elevation,
                observe_ms: obs.summary.elapsed_ms,
                model_used: Some(used_model.clone()),
                llm_ms: Some(latency_ms),
                tokens_used: step_tokens,
                raw_response: Some(raw_resp),
                thought: Some(thought.clone()),
                action: Some(action.clone()),
                description: Some("done".into()),
                outcome: format!("DONE: {summary}"),
                screenshot: step_img,
                elements_sample: elem_sample,
            });
            logger.finish("done", &summary);
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: format!("Done: {summary}"),
                state: "done".into(),
            });
            emit_event(StepEvent {
                kind: "finished".into(),
                step,
                max_steps,
                message: summary,
                thought: Some(thought),
                action: Some(action),
                model_used: Some(used_model),
                latency_ms: Some(latency_ms),
                observation: Some(obs.summary),
                memory: Some(memory.clone()),
                success: Some(true),
                tokens_used: step_tokens,
                run_total_tokens: Some(run_tokens),
            });
            return Ok(true);
        }

        if kind == "fail" {
            let reason = action["reason"]
                .as_str()
                .unwrap_or("Agent could not complete the goal.")
                .to_string();
            logger.record_step(RunStepLog {
                step,
                window_title: obs.summary.window_title.clone(),
                element_count: obs.summary.elements.len(),
                used_vision: obs.summary.used_vision,
                needs_elevation: obs.summary.needs_elevation,
                observe_ms: obs.summary.elapsed_ms,
                model_used: Some(used_model.clone()),
                llm_ms: Some(latency_ms),
                tokens_used: step_tokens,
                raw_response: Some(raw_resp),
                thought: Some(thought.clone()),
                action: Some(action.clone()),
                description: Some("fail".into()),
                outcome: format!("FAILED: {reason}"),
                screenshot: step_img,
                elements_sample: elem_sample,
            });
            logger.finish("failed", &reason);
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: format!("Failed: {reason}"),
                state: "failed".into(),
            });
            emit_event(StepEvent {
                kind: "finished".into(),
                step,
                max_steps,
                message: reason,
                thought: Some(thought),
                action: Some(action),
                model_used: Some(used_model),
                latency_ms: Some(latency_ms),
                observation: Some(obs.summary),
                memory: Some(memory.clone()),
                success: Some(false),
                tokens_used: step_tokens,
                run_total_tokens: Some(run_tokens),
            });
            return Ok(false);
        }

        if dry_run {
            logger.record_step(RunStepLog {
                step,
                window_title: obs.summary.window_title.clone(),
                element_count: obs.summary.elements.len(),
                used_vision: obs.summary.used_vision,
                needs_elevation: obs.summary.needs_elevation,
                observe_ms: obs.summary.elapsed_ms,
                model_used: Some(used_model.clone()),
                llm_ms: Some(latency_ms),
                tokens_used: step_tokens,
                raw_response: Some(raw_resp),
                thought: Some(thought.clone()),
                action: Some(action.clone()),
                description: Some(desc.clone()),
                outcome: "DRY RUN".into(),
                screenshot: step_img,
                elements_sample: elem_sample,
            });
            logger.finish("done", &format!("Dry run planned: {desc}"));
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: format!("Dry run: {desc}"),
                state: "done".into(),
            });
            emit_event(StepEvent {
                kind: "finished".into(),
                step,
                max_steps,
                message: format!("Dry run planned: {desc}"),
                thought: Some(thought),
                action: Some(action),
                model_used: Some(used_model),
                latency_ms: Some(latency_ms),
                observation: Some(obs.summary),
                memory: Some(memory.clone()),
                success: Some(true),
                tokens_used: step_tokens,
                run_total_tokens: Some(run_tokens),
            });
            return Ok(true);
        }

        // Track repeat-action signatures on the same window to break loops cleanly.
        // Exempt incremental `write_file` appends (different chapter content on the same file is normal progress).
        let sig_detail = if kind == "write_file" {
            let content_len = action["content"].as_str().map(|s| s.len()).unwrap_or(0);
            let head: String = action["content"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(40)
                .collect();
            format!("{desc} [{content_len}:{head}]")
        } else {
            desc.clone()
        };
        let cur_sig = (obs.summary.window_title.clone(), sig_detail);
        if last_sig.as_ref() == Some(&cur_sig) {
            repeat_count += 1;
        } else {
            last_sig = Some(cur_sig);
            repeat_count = 0;
        }
        // Detect 2-step oscillation loops (e.g. Search -> XBOX -> Search -> XBOX with flickering OCR IDs).
        let cycle_key = match kind.as_str() {
            "type_text" => format!(
                "type_text:{}",
                action["text"].as_str().unwrap_or("").trim().to_ascii_lowercase()
            ),
            "press_key" => format!(
                "press_key:{}",
                action["combo"].as_str().unwrap_or("").trim().to_ascii_lowercase()
            ),
            "click" => desc.to_ascii_lowercase(),
            _ => format!("{kind}:{desc}"),
        };
        let cycle_sig = (obs.summary.window_title.trim().to_ascii_lowercase(), cycle_key);
        cycle_loop_detected = kind != "write_file"
            && recent_cycle_sigs
                .iter()
                .rev()
                .take(4)
                .any(|prev| prev == &cycle_sig);
        recent_cycle_sigs.push(cycle_sig);
        if recent_cycle_sigs.len() > 8 {
            recent_cycle_sigs.remove(0);
        }

        emit_hud(HudState {
            visible: true,
            goal: goal.clone(),
            step,
            max_steps,
            status: desc.clone(),
            state: "acting".into(),
        });
        emit_event(StepEvent {
            kind: "acting".into(),
            step,
            max_steps,
            message: desc.clone(),
            thought: Some(thought.clone()),
            action: Some(action.clone()),
            model_used: Some(used_model.clone()),
            latency_ms: Some(latency_ms),
            memory: Some(memory.clone()),
            tokens_used: step_tokens,
            run_total_tokens: Some(run_tokens),
            ..Default::default()
        });

        let exec_res = if human_mode && is_blocked_in_human_mode(&kind) {
            Err(Err(format!(
                "`{kind}` is disabled in Human GUI mode! Move the real mouse and click visible icons on [Taskbar], or click the Start button on [Taskbar] and type the app name like a real human."
            )))
        } else if kind == "read_page" {
            let extracted = tokio::task::spawn_blocking(|| eyes::extract_active_page_text(3500))
                .await
                .map_err(|e| format!("read_page join error: {e}"))?;
            let char_len = extracted.chars().count();
            let snip = compact_tool_snippet(&extracted, 140);
            last_read_text = Some(extracted);
            Ok(format!("read_page({char_len} chars): {snip}"))
        } else if kind == "read_file" {
            let p = action["path"].as_str().unwrap_or("").to_string();
            let max_c = action["max_chars"].as_u64().unwrap_or(4000) as usize;
            let res = tokio::task::spawn_blocking(move || tools::read_file(&p, max_c))
                .await
                .map_err(|e| format!("read_file join error: {e}"))?;
            match res {
                Ok(text) => {
                    let char_len = text.chars().count();
                    let snip = compact_tool_snippet(&text, 140);
                    last_read_text = Some(text);
                    Ok(format!("read_file({char_len} chars): {snip}"))
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "list_windows" {
            let res = tokio::task::spawn_blocking(tools::list_windows)
                .await
                .map_err(|e| format!("list_windows join error: {e}"))?;
            match res {
                Ok(text) => {
                    let char_len = text.chars().count();
                    let snip = compact_tool_snippet(&text, 140);
                    last_read_text = Some(text);
                    Ok(format!("list_windows({char_len} chars): {snip}"))
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "list_dir" {
            let p = action["path"].as_str().map(str::to_string);
            let max_e = action["max_entries"].as_u64().unwrap_or(80) as usize;
            let res = tokio::task::spawn_blocking(move || tools::list_dir(p.as_deref(), max_e))
                .await
                .map_err(|e| format!("list_dir join error: {e}"))?;
            match res {
                Ok(text) => {
                    let char_len = text.chars().count();
                    let snip = compact_tool_snippet(&text, 140);
                    last_read_text = Some(text);
                    Ok(format!("list_dir({char_len} chars): {snip}"))
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "run_command" {
            let cmd = action["command"].as_str().unwrap_or("").to_string();
            let cwd = action["cwd"].as_str().map(str::to_string);
            let timeout = action["timeout_secs"].as_u64().unwrap_or(20);
            let res = tokio::task::spawn_blocking(move || {
                tools::run_command(&cmd, cwd.as_deref(), timeout)
            })
            .await
            .map_err(|e| format!("run_command join error: {e}"))?;
            match res {
                Ok(text) => {
                    let snip = compact_tool_snippet(&text, 160);
                    last_read_text = Some(text);
                    Ok(format!("run_command -> {snip}"))
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "fetch_url" {
            let u = action["url"].as_str().unwrap_or("").to_string();
            let max_c = action["max_chars"].as_u64().unwrap_or(6000) as usize;
            match tools::fetch_url(&u, max_c).await {
                Ok(text) => {
                    let char_len = text.chars().count();
                    let snip = compact_tool_snippet(&text, 140);
                    last_read_text = Some(text);
                    Ok(format!("fetch_url({char_len} chars): {snip}"))
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "launch_app" {
            // Patch 5: Track newly opened windows owned by Phantom so it closes them cleanly when finished.
            let before = tokio::task::spawn_blocking(|| tools::list_windows().unwrap_or_default())
                .await
                .unwrap_or_default();
            let t = action["target"].as_str().unwrap_or("").to_string();
            let a = action["args"].as_str().map(str::to_string);
            let res = tokio::task::spawn_blocking(move || tools::launch_app(&t, a.as_deref()))
                .await
                .map_err(|e| format!("launch_app join error: {e}"))?;
            match res {
                Ok(summary) => {
                    // Esc-abortable 1.5s wait for launched window to register in Win32 EnumWindows
                    if let Err(he) = tokio::task::spawn_blocking(|| {
                        hands::sleep_abortable(Duration::from_millis(1500))
                    })
                    .await
                    .map_err(|e| format!("launch wait join error: {e}"))?
                    {
                        Err(Ok(he))
                    } else {
                        let after = tokio::task::spawn_blocking(|| {
                            tools::list_windows().unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default();
                        let before_set: HashSet<&str> = before.lines().skip(1).collect();
                        let new_wins: Vec<String> = after
                            .lines()
                            .skip(1)
                            .filter(|l| !before_set.contains(l))
                            .map(|l| l.trim().to_string())
                            .collect();
                        if !new_wins.is_empty() {
                            for w in &new_wins {
                                if !owned_windows.contains(w) && owned_windows.len() < 12 {
                                    owned_windows.push(w.clone());
                                }
                            }
                            last_read_text = Some(format!(
                                "launch_app opened these windows (YOU OWN THEM - close when finished):\n{}",
                                new_wins.join("\n")
                            ));
                        }
                        Ok(summary)
                    }
                }
                Err(e) => Err(Err(e)),
            }
        } else if kind == "download_file" {
            let u = action["url"].as_str().unwrap_or("").to_string();
            let p = action["path"].as_str().map(str::to_string);
            match tools::download_file(&u, p.as_deref()).await {
                Ok(summary) => Ok(summary),
                Err(e) => Err(Err(e)),
            }
        } else {
            let action_clone = action.clone();
            let obs_clone = obs.clone();
            tokio::task::spawn_blocking(move || execute_action(&action_clone, &obs_clone))
                .await
                .map_err(|e| format!("Execute join error: {e}"))?
        };

        prev_action_kind = kind.clone();
        match exec_res {
            Ok(summary) => {
                prev_succeeded = true;
                consecutive_errors = 0;
                // Deterministic native tools return verified OS/filesystem output directly;
                // GUI & async app-launch actions stay honestly marked until the next screenshot confirms them.
                let hist_line = if is_verified_native_tool(&kind) {
                    format!("Step {step}: {desc} -> VERIFIED OK: {summary}")
                } else if expected.is_empty() {
                    format!(
                        "Step {step}: {desc} [{summary}] -> executed (verify GUI effect in next screenshot)"
                    )
                } else {
                    format!(
                        "Step {step}: {desc} [{summary}] -> executed (verify GUI effect in next screenshot); expected: {expected}"
                    )
                };
                history.push(hist_line);
                logger.record_step(RunStepLog {
                    step,
                    window_title: obs.summary.window_title.clone(),
                    element_count: obs.summary.elements.len(),
                    used_vision: obs.summary.used_vision,
                    needs_elevation: obs.summary.needs_elevation,
                    observe_ms: obs.summary.elapsed_ms,
                    model_used: Some(used_model),
                    llm_ms: Some(latency_ms),
                    tokens_used: step_tokens,
                    raw_response: Some(raw_resp),
                    thought: Some(thought),
                    action: Some(action),
                    description: Some(desc),
                    outcome: format!("OK: {summary}"),
                    screenshot: step_img,
                    elements_sample: elem_sample,
                });
            }
            Err(Ok(he)) => {
                logger.record_step(RunStepLog {
                    step,
                    window_title: obs.summary.window_title.clone(),
                    element_count: obs.summary.elements.len(),
                    used_vision: obs.summary.used_vision,
                    needs_elevation: obs.summary.needs_elevation,
                    observe_ms: obs.summary.elapsed_ms,
                    model_used: Some(used_model),
                    llm_ms: Some(latency_ms),
                    tokens_used: step_tokens,
                    raw_response: Some(raw_resp),
                    thought: Some(thought),
                    action: Some(action.clone()),
                    description: Some(desc),
                    outcome: format!("ABORTED: {he}"),
                    screenshot: step_img,
                    elements_sample: elem_sample,
                });
                logger.finish("aborted", &he.to_string());
                emit_hud(HudState {
                    visible: true,
                    goal: goal.clone(),
                    step,
                    max_steps,
                    status: he.to_string(),
                    state: "aborted".into(),
                });
                emit_event(StepEvent {
                    kind: "aborted".into(),
                    step,
                    max_steps,
                    message: he.to_string(),
                    action: Some(action),
                    success: Some(false),
                    run_total_tokens: Some(run_tokens),
                    ..Default::default()
                });
                return Ok(false);
            }
            Err(Err(err_msg)) => {
                prev_succeeded = false;
                consecutive_errors += 1;
                recent_error_steps.push(step);
                if recent_error_steps.len() > 16 {
                    recent_error_steps.remove(0);
                }
                history.push(format!("Step {step}: {desc} -> ERROR: {err_msg}"));
                logger.record_step(RunStepLog {
                    step,
                    window_title: obs.summary.window_title.clone(),
                    element_count: obs.summary.elements.len(),
                    used_vision: obs.summary.used_vision,
                    needs_elevation: obs.summary.needs_elevation,
                    observe_ms: obs.summary.elapsed_ms,
                    model_used: Some(used_model),
                    llm_ms: Some(latency_ms),
                    tokens_used: step_tokens,
                    raw_response: Some(raw_resp),
                    thought: Some(thought),
                    action: Some(action.clone()),
                    description: Some(desc),
                    outcome: format!("ERROR: {err_msg}"),
                    screenshot: step_img,
                    elements_sample: elem_sample,
                });
                emit_event(StepEvent {
                    kind: "error".into(),
                    step,
                    max_steps,
                    message: format!("Action error: {err_msg}"),
                    action: Some(action),
                    run_total_tokens: Some(run_tokens),
                    ..Default::default()
                });
            }
        }

        // No artificial delay between actions - only a tiny 60ms OS input flush;
        // the LLM's natural thinking latency + its own explicit `wait` actions handle pacing.
        if let Err(he) = tokio::task::spawn_blocking(|| {
            hands::sleep_abortable(Duration::from_millis(60))
        })
        .await
        .map_err(|e| e.to_string())?
        {
            logger.finish("aborted", &he.to_string());
            emit_hud(HudState {
                visible: true,
                goal: goal.clone(),
                step,
                max_steps,
                status: he.to_string(),
                state: "aborted".into(),
            });
            emit_event(StepEvent {
                kind: "aborted".into(),
                step,
                max_steps,
                message: he.to_string(),
                memory: Some(memory.clone()),
                success: Some(false),
                run_total_tokens: Some(run_tokens),
                ..Default::default()
            });
            return Ok(false);
        }
    }

    let stop_msg = format!("Stopped after reaching max_steps ({max_steps}).");
    logger.finish("max_steps", &stop_msg);
    emit_hud(HudState {
        visible: true,
        goal,
        step: max_steps,
        max_steps,
        status: stop_msg.clone(),
        state: "failed".into(),
    });
    emit_event(StepEvent {
        kind: "finished".into(),
        step: max_steps,
        max_steps,
        message: stop_msg,
        success: Some(false),
        run_total_tokens: Some(run_tokens),
        ..Default::default()
    });
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_obs(left: i32, top: i32, width: i32, height: i32) -> Observation {
        Observation {
            summary: ObservationSummary {
                window_title: "Test".into(),
                window_rect: [left, top, left + width, top + height],
                monitor: capture::MonitorInfo {
                    left,
                    top,
                    width,
                    height,
                    is_primary: left == 0 && top == 0,
                },
                elements: vec![],
                text_list: String::new(),
                image_path: String::new(),
                preview_data_url: String::new(),
                used_vision: false,
                is_elevated: false,
                needs_elevation: false,
                is_loading: false,
                elapsed_ms: 0,
            },
            annotated_image: image::RgbImage::new(1, 1),
            raw_thumb: Vec::new(),
        }
    }

    #[test]
    fn test_normalized_coords_across_any_resolution_and_multimonitor() {
        // 1080p primary
        let o1080 = dummy_obs(0, 0, 1920, 1080);
        assert_eq!(
            resolve_target(&json!({"nx": 500, "ny": 500}), &o1080).unwrap(),
            Some((960, 540))
        );
        // 1440p primary
        let o1440 = dummy_obs(0, 0, 2560, 1440);
        assert_eq!(
            resolve_target(&json!({"nx": 500, "ny": 250}), &o1440).unwrap(),
            Some((1280, 360))
        );
        // 4K UHD primary
        let o4k = dummy_obs(0, 0, 3840, 2160);
        assert_eq!(
            resolve_target(&json!({"nx": 250, "ny": 750}), &o4k).unwrap(),
            Some((960, 1620))
        );
        // Secondary monitor at negative virtual desktop offset (-1920, 120)
        let o_left = dummy_obs(-1920, 120, 1920, 1080);
        assert_eq!(
            resolve_target(&json!({"nx": 500, "ny": 500}), &o_left).unwrap(),
            Some((-960, 660))
        );
    }

    #[test]
    fn test_blind_model_fallback_detector() {
        assert!(is_known_text_only_model("openai/gpt-oss-120b"));
        assert!(is_known_text_only_model("llama-3.3-70b"));
        assert!(!is_known_text_only_model("qwen/qwen3.8-27b"));
        assert!(!is_known_text_only_model("claude-sonnet-4-5"));
        assert!(!is_known_text_only_model("gemini-2.5-pro"));
    }

    #[test]
    fn test_nested_action_json_unwrapping() {
        let raw = r#"{"observe":"saw explorer","check":"no","action":{"action":"run_command","command":"dir","timeout_secs":10}}"#;
        let parsed = extract_json(raw).expect("extract_json failed");
        assert_eq!(parsed["action"].as_str(), Some("run_command"));
        assert_eq!(parsed["command"].as_str(), Some("dir"));
        assert_eq!(parsed["observe"].as_str(), Some("saw explorer"));
    }

    #[test]
    fn test_openai_gpt5_payload_and_vision_detection() {
        // GPT-5.4-mini uses max_completion_tokens + low reasoning (omits temperature) + json_object + vision
        let p5 = build_chat_payload("gpt-5.4-mini", vec![json!({"role":"user","content":"hi"})], true);
        assert_eq!(p5["max_completion_tokens"], json!(1800));
        assert_eq!(p5["reasoning_effort"], json!("low"));
        assert!(p5.get("max_tokens").is_none());
        assert!(p5.get("temperature").is_none());
        assert_eq!(p5["response_format"]["type"], json!("json_object"));
        assert!(is_vision_model_id("gpt-5.4-mini"));
        assert!(is_vision_model_id("openai/gpt-5.4"));
        assert!(is_vision_model_id("gpt-4.1-mini"));
        assert!(is_vision_model_id("claude-sonnet-4-5"));
        assert!(is_vision_model_id("gemini-2.5-flash"));
        assert!(!is_vision_model_id("gpt-4o-realtime-preview"));
        assert!(!is_vision_model_id("openai/gpt-oss-120b"));

        // Classic OpenAI-compatible models keep max_tokens + temperature
        let p4 = build_chat_payload("gpt-4.1-mini", vec![json!({"role":"user","content":"hi"})], true);
        assert_eq!(p4["max_tokens"], json!(950));
        assert_eq!(p4["temperature"], json!(0.1));
        assert!(p4.get("max_completion_tokens").is_none());
        assert!(p4.get("reasoning_effort").is_none());

        // o-series reasoning models use max_completion_tokens + low reasoning and omit temperature
        let po = build_chat_payload("o4-mini", vec![json!({"role":"user","content":"hi"})], true);
        assert_eq!(po["max_completion_tokens"], json!(1800));
        assert_eq!(po["reasoning_effort"], json!("low"));
        assert!(po.get("temperature").is_none());

        // Compact tool snippet preserves inline stdout for verified history
        assert_eq!(compact_tool_snippet("exit=0\n\ndark\n", 40), "exit=0 dark");
        assert!(is_verified_native_tool("write_file"));
        assert!(is_verified_native_tool("run_command"));
        assert!(!is_verified_native_tool("click"));
        assert!(!is_verified_native_tool("launch_app"));

        // Human GUI mode (default) strips & blocks shell/CLI bypasses
        assert!(is_human_exec_mode("human"));
        assert!(!is_human_exec_mode("hybrid"));
        assert!(is_blocked_in_human_mode("run_command"));
        assert!(is_blocked_in_human_mode("launch_app"));
        assert!(is_blocked_in_human_mode("fetch_url"));
        assert!(!is_blocked_in_human_mode("click"));
        assert!(!is_blocked_in_human_mode("type_text"));
        assert!(!is_blocked_in_human_mode("create_docx"));
        assert!(!SYSTEM_PROMPT_HUMAN.contains("run_command:"));
        assert!(!SYSTEM_PROMPT_HUMAN.contains("launch_app:"));
        assert!(SYSTEM_PROMPT_HYBRID.contains("run_command:"));
    }

    #[test]
    fn test_taskbar_never_truncated_in_heavy_window_prompt() {
        let mut obs = dummy_obs(0, 0, 2560, 1440);
        obs.summary.window_title = "Google Chrome".into();
        for i in 1..=140 {
            obs.summary.elements.push(eyes::UIElement {
                id: i,
                kind: "Button".into(),
                name: format!("Tab {i}"),
                value: String::new(),
                rect: [i as i32 * 10, 10, i as i32 * 10 + 40, 40],
                source: "window".into(),
            });
        }
        obs.summary.elements.push(eyes::UIElement {
            id: 141,
            kind: "Button".into(),
            name: "Start".into(),
            value: String::new(),
            rect: [20, 1390, 60, 1430],
            source: "taskbar".into(),
        });
        obs.summary.elements.push(eyes::UIElement {
            id: 142,
            kind: "Button".into(),
            name: "File Explorer".into(),
            value: String::new(),
            rect: [120, 1390, 160, 1430],
            source: "taskbar".into(),
        });
        let mem = TaskMemory::new(1, "Test");
        let prompt = build_user_prompt("Test", &obs, &[], &mem, "", None, None, &[], "none", None, 75);
        assert!(prompt.contains("141:Button \"Start\""));
        assert!(prompt.contains("142:Button \"File Explorer\""));
        assert!(prompt.contains("[Taskbar]"));
    }
}
