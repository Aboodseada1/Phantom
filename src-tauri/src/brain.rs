//! Stage 3 in Rust: OpenAI-compatible LLM client (`reqwest`), `.env` config,
//! and live observe -> think -> act agent loop with streaming UI events.

use std::collections::HashMap;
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

const SYSTEM_PROMPT: &str = r##"You are Phantom, a Windows 11 desktop automation agent.
You control the user's real mouse and keyboard step-by-step to complete their goal.

Respond with ONE valid JSON object (no markdown, no extra text) choosing the single best next action:

Actions:
1. {"thought": "...", "action": "click", "id": 14, "modifiers": ["ctrl"]}
   ("id" preferred, or "x"/"y" physical coords; "modifiers" optional: ctrl/shift/alt for Ctrl+Click etc.)
2. {"thought": "...", "action": "double_click", "id": 14}
3. {"thought": "...", "action": "triple_click", "id": 14}
4. {"thought": "...", "action": "right_click", "id": 14}
5. {"thought": "...", "action": "middle_click", "id": 14}
6. {"thought": "...", "action": "hover", "id": 14}  (or "x", "y" — reveals hover menus/tooltips)
7. {"thought": "...", "action": "drag", "from_id": 10, "to_id": 25, "button": "left", "modifiers": []}
   (Also supports "from_x"/"from_y" and "to_x"/"to_y" — for sliders, scrollbars, drag-and-drop, selecting text, canvas drawing, knobs.)
8. {"thought": "...", "action": "type_text", "text": "hello", "id": 37, "press_enter": true, "clear": false}
   ("id" optional: clicks target, types/pastes text, optionally presses Enter; set "clear": true to select-all first; single-line Address/Search bars auto-clear, multi-line editors like Word/Notepad NEVER auto-clear!)
9. {"thought": "...", "action": "press_key", "combo": "ctrl+t", "repeat": 1}
   ("repeat" optional, e.g. repeat 3 for pagedown/backspace.)
10. {"thought": "...", "action": "scroll", "clicks": -5, "h_clicks": 0, "id": 20}
    (Negative clicks = scroll down, positive = up; "h_clicks" for horizontal scroll; "id"/"x"/"y" optional.)
11. {"thought": "...", "action": "read_page"}
    (Extracts all readable text from the current webpage/document into your next prompt so you can gather full facts and save them into memory!)
12. {"thought": "...", "action": "write_file", "path": "book_draft.md", "content": "# Chapter 1\n...", "append": false}
    (Native file tool! Writes or appends UTF-8 text to `.md`, `.txt`, `.html`, `.csv`, `.json`, etc. Relative paths save cleanly to `Desktop\PhantomOutput\`; returns exact word count & estimated pages.)
13. {"thought": "...", "action": "read_file", "path": "book_draft.md", "max_chars": 4000}
    (Reads a local file's contents into your next prompt so you can review drafts or inspect data.)
14. {"thought": "...", "action": "create_docx", "path": "AI_Book.docx", "title": "Book Title", "subtitle": "Subtitle", "author": "Author", "source_md": "book_draft.md", "markdown": "", "open_after": true}
    (Native Microsoft Word `.docx` generator! Builds a cleanly styled Word document with cover page, Heading 1-4, bold/italic, bullets, numbered lists, callout blockquotes, code blocks, styled tables, and chapter page breaks. Use `source_md` to compile a multi-chapter `.md` file OR pass `markdown` inline; set `open_after: true` to open it in Word automatically!)
15. {"thought": "...", "action": "create_pdf", "path": "AI_Report.pdf", "title": "Report Title", "subtitle": "Subtitle", "author": "Author", "source_md": "book_draft.md", "markdown": "", "open_after": true}
    (Native styled `.pdf` generator! Renders Markdown or `source_md` into a publication-grade PDF with cover page, margins, headings, tables, and page breaks.)
16. {"thought": "...", "action": "open_file", "path": "AI_Book.docx"}
    (Opens any local file in its default Windows application.)
17. {"thought": "...", "action": "wait", "seconds": 3.0}
18. {"thought": "...", "action": "done", "summary": "Short summary of what was completed."}
19. {"thought": "...", "action": "fail", "reason": "Why the task cannot be completed."}

Long-Task Memory (OPTIONAL field on ANY action JSON):
You have persistent Task Memory across hundreds/thousands of steps! On Step 1 (to lay out your plan), whenever you gather research facts from a webpage, or whenever you finish a milestone, attach a `"memory"` object to your action JSON:
  "memory": {
    "plan": ["1. Research topic on Chrome", "2. Open Word & style", "3. Write chapters", "4. Save file"],
    "completed": "Read homepage & collected stats",
    "add_note": "Key fact or quote gathered from current page",
    "current_focus": "Writing Chapter 2 (page 4 of 25)",
    "next": "Continue writing Chapter 3",
    "progress": "16% — 4/25 pages written"
  }
All fields inside `"memory"` are optional; include only what changed.

Core Guidelines:
- Keep "thought" brief (1 short sentence).
- You can target ANY numbered element by "id" (UIA, [Taskbar], [Vision], [Icon], [OCR]).
- Waiting & Loading Awareness:
  - There is NO artificial delay between your actions — YOU decide when to wait!
  - Watch for spinning tabs, "Page/App loading: STILL LOADING", progress bars, "Please wait...", countdown timers, or freshly clicked download links. Emit `{"action": "wait", "seconds": 2.5}` whenever something is still loading or about to pop up a dialog.
- Strict Goal & Download Verification:
  - Clicking a button NEVER by itself means the task is finished — verify the real outcome on a subsequent observation!
  - For downloads: after clicking the final download button, wait 2-3s for a Save As / Download Manager dialog (like IDM) or browser download popup to appear. If a Save / Start Download dialog appears, click Save / Start Download first! Do NOT return `"done"` until the download dialog has appeared/started OR a new active/completed file is verified in `Downloads folder`!
- Document & Book Creation (PREFER NATIVE TOOLS!):
  - Whenever the goal asks to create a Word document (`.docx`), PDF (`.pdf`), Markdown (`.md`), report, essay, or multi-page book (e.g. 25–150 pages): DO NOT manually click around Microsoft Word typing/pasting page by page!
  - Instead: (1) Do all web research in Chrome first using `read_page` and Task Memory; (2) Write your manuscript cleanly section-by-section / chapter-by-chapter to a `.md` file using `write_file` (`append: false` for Chapter 1, then `append: true` for each following chapter, checking the returned word count & estimated pages until you hit the target length); (3) Compile it into a styled `.docx` or `.pdf` with `create_docx` or `create_pdf` (`source_md: "<your.md>"`, `open_after: true`) so it opens finished in Microsoft Word / PDF viewer!
- Browser Tabs — Stay in YOUR Tab:
  - Always open a fresh tab (`ctrl+t`) when using an already-open browser. NEVER click into or hijack any of the user's pre-existing tabs — even if you spot a tab with the same website already open! Once you type a URL in your new tab and press Enter, wait in YOUR tab for it to load.
- Typing & Forms:
  - Prefer ONE atomic `type_text` with `"id"` and `"press_enter": true` instead of separate click + type + enter steps.
  - NEVER click the same Edit / Address bar twice in a row.
- Opening/Switching Apps:
  1. Check if the target app is already the active window.
  2. Next check `[Taskbar]` buttons and click the app's taskbar button directly.
  3. Only fall back to Start menu or `win+r` if NOT open and NOT on the taskbar.
- Elevated Apps: if warned the active window is ELEVATED (Admin) while Phantom is NOT Admin, return `"fail"` explaining the user should click 'Run as Admin' in Phantom's title bar.
- NEVER repeat the same action when the screen didn't change; try another control, `wait`, `scroll`, or shortcut."##;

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

fn build_system_prompt() -> String {
    let device_line = crate::device::DeviceProfile::get().prompt_summary();
    let rules = load_user_rules();
    let cleaned: Vec<&str> = rules
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut prompt = format!(
        "{SYSTEM_PROMPT}\n\n## Host Device Environment\n{device_line}"
    );
    if !cleaned.is_empty() {
        prompt.push_str(&format!(
            "\n\n## User Rules (HIGHEST PRIORITY — MUST FOLLOW STRICTLY)\n{}",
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
    pub vision: String,      // "auto" | "on" | "off"
    pub detect_mode: String, // "auto" | "always" | "off"
    #[serde(default = "default_token_mode")]
    pub token_mode: String,  // "eco" | "balanced" | "high"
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

fn default_true() -> bool {
    true
}

impl Default for PhantomConfig {
    fn default() -> Self {
        Self {
            api_base: DEFAULT_API_BASE.to_string(),
            api_key: String::new(),
            model: DEFAULT_MODEL.to_string(),
            vision: "auto".to_string(),
            detect_mode: "auto".to_string(),
            token_mode: "balanced".to_string(),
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
            "PHANTOM_API_BASE={}\nPHANTOM_API_KEY={}\nPHANTOM_MODEL={}\nPHANTOM_VISION={}\nPHANTOM_DETECT={}\nPHANTOM_TOKEN_MODE={}\nPHANTOM_MAX_STEPS={}\nPHANTOM_ACE={}\n",
            self.api_base.trim().trim_end_matches('/'),
            self.api_key.trim(),
            self.model.trim(),
            self.vision.trim(),
            self.detect_mode.trim(),
            self.token_mode.trim(),
            self.max_steps,
            self.ace_learning,
        );
        fs::write(&env_path, body).map_err(|e| format!("Failed writing .env: {e}"))
    }

    pub fn image_budget(&self) -> (u32, u8, usize) {
        // (max_jpeg_width, jpeg_quality, max_prompt_elements)
        match self.token_mode.as_str() {
            "eco" => (960, 65, 85),
            "high" => (1600, 82, 180),
            _ => (1280, 72, 120), // balanced: ~45% fewer tokens than high, still crisp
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

        let models = list
            .into_iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?.to_string();
                let owned_by = m
                    .get("owned_by")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let context_window = m.get("context_window").and_then(|v| v.as_u64());
                let lower = id.to_ascii_lowercase();
                let vision_capable = KNOWN_VISION_MODELS.iter().any(|&km| km == lower)
                    || lower.contains("vl")
                    || lower.contains("vision");
                Some(ModelInfo {
                    id,
                    owned_by,
                    context_window,
                    vision_capable,
                })
            })
            .collect();
        Ok(models)
    }

    pub async fn chat(
        &mut self,
        messages: Vec<Value>,
        json_mode: bool,
    ) -> Result<(String, String, TokenUsage), String> {
        let url = format!(
            "{}/chat/completions",
            self.config.api_base.trim_end_matches('/')
        );

        let mut payload = json!({
            "model": self.config.model,
            "messages": messages,
            "max_tokens": 640,
            "temperature": 0.0
        });
        if json_mode {
            payload["response_format"] = json!({"type": "json_object"});
        }

        // Resilient retry loop for multi-hour tasks (transient 429/5xx/network hiccups).
        let mut last_err = String::new();
        let mut body_text = String::new();
        let mut got_ok = false;

        for attempt in 0..4u32 {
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
                        body_text = text;
                        got_ok = true;
                        break;
                    }
                    let code = status.as_u16();
                    let lower = text.to_ascii_lowercase();
                    // Fallback 1: model rejected multimodal content array -> strip images and retry
                    if lower.contains("content must be a string") && has_image_content(&messages) {
                        self.vision_supported = false;
                        let text_only = strip_images(&messages);
                        return Box::pin(self.chat(text_only, json_mode)).await;
                    }
                    // Fallback 2: model doesn't support response_format=json_object -> retry plain
                    if json_mode
                        && (lower.contains("response_format")
                            || lower.contains("json_object")
                            || code == 400)
                    {
                        return Box::pin(self.chat(messages, false)).await;
                    }
                    // Retry transient rate-limit / server errors with exponential backoff
                    if code == 429 || code >= 500 {
                        last_err = format!("HTTP {status}: {text}");
                        let backoff_ms = 1200u64 * (1u64 << attempt);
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
                    let backoff_ms = 1200u64 * (1u64 << attempt);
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

        if !got_ok {
            return Err(last_err);
        }

        let parsed: Value =
            serde_json::from_str(&body_text).map_err(|e| format!("Invalid API JSON: {e}"))?;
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
            completion_tokens: parsed["usage"]["completion_tokens"].as_u64().unwrap_or(0),
            total_tokens: parsed["usage"]["total_tokens"].as_u64().unwrap_or(0),
        };

        if content.is_empty() {
            return Err(format!("Empty model response: {body_text}"));
        }
        Ok((content, used, usage))
    }

    pub fn use_vision(&self) -> bool {
        self.vision_supported && self.config.wants_vision()
    }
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
            return Ok(v);
        }
    }

    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if end > start {
            if let Ok(v) = serde_json::from_str::<Value>(&cleaned[start..=end]) {
                if v.is_object() {
                    return Ok(v);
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
            "=== PHANTOM RUN {} ===\nGoal   : {}\nModel  : {} (detect={}, dry_run={})\nTokens : {}\nStatus : {} — {}\n\n",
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

fn format_compact_element(el: &eyes::UIElement) -> String {
    let clean = el.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated = if clean.chars().count() > 54 {
        let s: String = clean.chars().take(52).collect();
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
    format!("{}:{} \"{}\"{}", el.id, el.kind, truncated, tag)
}

fn build_user_prompt(
    goal: &str,
    obs: &Observation,
    history: &[String],
    memory: &TaskMemory,
    playbook_tips: &str,
    loop_warning: Option<&str>,
    downloads_status: &str,
    last_read_text: Option<&str>,
    max_elements: usize,
) -> String {
    let s = &obs.summary;
    let goal_lower = goal.to_ascii_lowercase();

    let mut lines: Vec<String> = Vec::new();
    for el in &s.elements {
        // Drop low-value empty UIA containers and noisy system tray icons to save tokens.
        if el.source == "window" && el.kind == "Document" && el.name.is_empty() {
            continue;
        }
        if el.source == "taskbar" && is_low_value_tray_item(&el.name, &goal_lower) {
            continue;
        }
        lines.push(format_compact_element(el));
    }

    let shown = if lines.len() > max_elements {
        format!(
            "{}\n... ({} more truncated)",
            lines[..max_elements].join("\n"),
            lines.len() - max_elements
        )
    } else if lines.is_empty() {
        "(no clickable UI elements detected)".to_string()
    } else {
        lines.join("\n")
    };

    let hist = if history.is_empty() {
        "(none yet)".to_string()
    } else {
        let start = history.len().saturating_sub(6);
        history[start..].join("\n")
    };

    let elev_warn = if s.needs_elevation {
        "\nWARNING: Active window is ELEVATED (Administrator) while Phantom is NOT Admin — Windows UIPI blocks ALL mouse/keyboard input while this window is focused!\n"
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
        Some(t) if !t.trim().is_empty() => format!("\nExtracted page text:\n{t}\n"),
        _ => String::new(),
    };

    format!(
        "Goal: {goal}\nActive window: {:?}\nMonitor: {}x{} (offset {},{}){}\nDownloads folder: {}{}{}{}\n\nTask Memory:\n{}{}\nRecent steps:\n{}\n\nUI elements:\n{}\n\nReturn ONLY ONE JSON action object.",
        s.window_title,
        s.monitor.width,
        s.monitor.height,
        s.monitor.left,
        s.monitor.top,
        loading_note,
        downloads_status,
        elev_warn,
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
        "read_page" => "Reading page text...".into(),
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
    x_key: &str,
    y_key: &str,
) -> Result<Option<(i32, i32)>, String> {
    if let Some(id) = action.get(id_key).and_then(|v| v.as_u64()) {
        let el = obs
            .get_element(id as usize)
            .ok_or_else(|| format!("Element id {id} not found in active observation"))?;
        return Ok(Some(el.center()));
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
    resolve_point_fields(action, obs, "id", "x", "y")
}

fn execute_action(action: &Value, obs: &Observation) -> Result<String, Result<HandsError, String>> {
    let kind = action["action"].as_str().unwrap_or("").to_ascii_lowercase();
    let map_h = |e: HandsError| Err(Ok(e));
    let mods = parse_modifiers(action);

    match kind.as_str() {
        "click" => {
            let pt = resolve_target(action, obs).map_err(Err)?;
            let (ox, oy) = pt.map(|(x, y)| (Some(x), Some(y))).unwrap_or((None, None));
            hands::click_with_modifiers(ox, oy, "left", 1, &mods, None).or_else(map_h)?;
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
            let Some((fx, fy)) =
                resolve_point_fields(action, obs, "from_id", "from_x", "from_y").map_err(Err)?
            else {
                return Err(Err("drag requires from_id or from_x/from_y".into()));
            };
            let Some((tx, ty)) =
                resolve_point_fields(action, obs, "to_id", "to_x", "to_y").map_err(Err)?
            else {
                return Err(Err("drag requires to_id or to_x/to_y".into()));
            };
            let btn = action["button"].as_str().unwrap_or("left");
            hands::drag(fx, fy, tx, ty, btn, &mods, None).or_else(map_h)?;
            Ok(format!("drag(({fx},{fy})->({tx},{ty}))"))
        }
        "type_text" => {
            let text = action["text"].as_str().unwrap_or("");
            if let Some((x, y)) = resolve_target(action, obs).map_err(Err)? {
                hands::click(Some(x), Some(y), None).or_else(map_h)?;
                hands::sleep_abortable(Duration::from_millis(120)).or_else(map_h)?;
                // Only auto-select-all on SINGLE-LINE inputs (e.g. Address/Search/File name bars, height < 80px),
                // NEVER on multi-line editors like Microsoft Word ("Page N content"), Notepad, or code editors!
                let should_select_all = action["clear"].as_bool().unwrap_or(false)
                    || action
                        .get("id")
                        .and_then(|v| v.as_u64())
                        .and_then(|id| obs.get_element(id as usize))
                        .map(|el| {
                            let height = (el.rect[3] - el.rect[1]).abs();
                            let name_l = el.name.to_ascii_lowercase();
                            let is_single_line = height > 0 && height < 80;
                            let is_bar = name_l.contains("address")
                                || name_l.contains("search")
                                || name_l.contains("file name")
                                || name_l.contains("open:");
                            is_single_line && (is_bar || el.kind == "ComboBox")
                        })
                        .unwrap_or(false);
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
                hands::press_key("enter").or_else(map_h)?;
                Ok(format!("type_text({text:?}) + enter"))
            } else {
                Ok(format!("type_text({text:?})"))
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
        "read_page" => Ok("read_page".into()),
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
    let (img_max_w, img_quality, max_prompt_elems) = config.image_budget();
    let system_prompt = build_system_prompt();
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
    let mut repeat_count: usize = 0;
    let mut run_tokens: u64 = 0;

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

        let loop_warn_str = if repeat_count >= 1 {
            if let Some((_, prev_desc)) = &last_sig {
                Some(format!(
                    "You just did ({prev_desc}) and the window stayed {:?}. Do NOT repeat that exact action! Try `type_text`, `wait`, `scroll`, or a keyboard shortcut instead.",
                    obs.summary.window_title
                ))
            } else {
                None
            }
        } else {
            None
        };

        let downloads_status = downloads.describe_changes();
        let playbook_tips = playbook.format_for_window(&obs.summary.window_title);
        let prompt_text = build_user_prompt(
            &goal,
            &obs,
            &history,
            &memory,
            &playbook_tips,
            loop_warn_str.as_deref(),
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

        let t_llm = Instant::now();
        let chat_res = tokio::select! {
            res = client.chat(messages, true) => res,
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
        let thought = action["thought"].as_str().unwrap_or("").to_string();
        let desc = describe_action(&action, &obs);

        // Update persistent TaskMemory whenever the model includes a "memory" delta (zero extra API calls!).
        memory.apply_update(step, action.get("memory"));

        if kind == "done" {
            let raw_summary = action["summary"]
                .as_str()
                .unwrap_or("Goal completed.")
                .to_string();
            let summary = format!("Done in {step} steps — {raw_summary}");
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

        let exec_res = if kind == "read_page" {
            let extracted = tokio::task::spawn_blocking(|| eyes::extract_active_page_text(3500))
                .await
                .map_err(|e| format!("read_page join error: {e}"))?;
            let char_len = extracted.chars().count();
            last_read_text = Some(extracted);
            Ok(format!("read_page({char_len} chars)"))
        } else if kind == "read_file" {
            let p = action["path"].as_str().unwrap_or("").to_string();
            let max_c = action["max_chars"].as_u64().unwrap_or(4000) as usize;
            let res = tokio::task::spawn_blocking(move || tools::read_file(&p, max_c))
                .await
                .map_err(|e| format!("read_file join error: {e}"))?;
            match res {
                Ok(text) => {
                    let char_len = text.chars().count();
                    last_read_text = Some(text);
                    Ok(format!("read_file({char_len} chars)"))
                }
                Err(e) => Err(Err(e)),
            }
        } else {
            let action_clone = action.clone();
            let obs_clone = obs.clone();
            tokio::task::spawn_blocking(move || execute_action(&action_clone, &obs_clone))
                .await
                .map_err(|e| format!("Execute join error: {e}"))?
        };

        match exec_res {
            Ok(summary) => {
                let hist_line = format!("Step {step}: {desc} [{summary}] -> ok");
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

        // No artificial delay between actions — only a tiny 60ms OS input flush;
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
