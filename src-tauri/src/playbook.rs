//! Native Rust ACE (Agentic Context Engineering) Playbook engine.
//!
//! Inspired by `ace-agent/ace` (arXiv:2510.04618):
//! - Structured `playbook.md` with per-app sections & `[id] helpful=X harmful=Y :: tip` bullets.
//! - App-scoped retrieval injects only `GENERAL` + the active app's section (~150-250 tokens).
//! - Post-run async Reflector + Curator makes ONE cheap text-only LLM call on the run trace
//!   to score bullets (`helpful`/`harmful`) and apply incremental `ADD`/`UPDATE`/`DELETE` deltas
//!   with deduplication and harmful-bullet pruning (0% CPU impact during runs).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::brain::{LlmClient, PhantomConfig};

const MAX_TOTAL_BULLETS: usize = 60;
const MAX_PROMPT_BULLETS: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookBullet {
    pub id: String,
    pub section: String,
    pub helpful: u32,
    pub harmful: u32,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct Playbook {
    pub sections: BTreeMap<String, Vec<PlaybookBullet>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AceUpdateSummary {
    pub reflection: String,
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub tagged: usize,
}

pub fn playbook_path() -> PathBuf {
    crate::project_root().join("playbook.md")
}

pub fn load_raw() -> String {
    fs::read_to_string(playbook_path()).unwrap_or_default()
}

pub fn save_raw(content: &str) -> Result<(), String> {
    fs::write(playbook_path(), content).map_err(|e| format!("Failed saving playbook.md: {e}"))
}

fn normalize_section(raw: &str) -> String {
    let up = raw
        .trim()
        .trim_start_matches('#')
        .trim()
        .to_ascii_uppercase()
        .replace(['-', ' '], "_");
    if up.is_empty() {
        "GENERAL".to_string()
    } else {
        up
    }
}

fn parse_bullet_line(line: &str, section: &str) -> Option<PlaybookBullet> {
    let s = line.trim();
    if !s.starts_with('[') {
        return None;
    }
    let close_bracket = s.find(']')?;
    let id = s[1..close_bracket].trim().to_string();
    let rest = s[close_bracket + 1..].trim();
    let (meta, content) = rest.split_once("::")?;
    let content = content.trim().to_string();
    if id.is_empty() || content.is_empty() {
        return None;
    }

    let mut helpful = 0u32;
    let mut harmful = 0u32;
    for tok in meta.split_whitespace() {
        if let Some(v) = tok.strip_prefix("helpful=") {
            helpful = v.parse().unwrap_or(0);
        } else if let Some(v) = tok.strip_prefix("harmful=") {
            harmful = v.parse().unwrap_or(0);
        }
    }

    Some(PlaybookBullet {
        id,
        section: section.to_string(),
        helpful,
        harmful,
        content,
    })
}

impl Playbook {
    pub fn load() -> Self {
        Self::parse(&load_raw())
    }

    pub fn parse(raw: &str) -> Self {
        let mut pb = Self::default();
        let mut cur_section = "GENERAL".to_string();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("## ") {
                cur_section = normalize_section(trimmed);
                pb.sections.entry(cur_section.clone()).or_default();
                continue;
            }
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(b) = parse_bullet_line(trimmed, &cur_section) {
                pb.sections.entry(cur_section.clone()).or_default().push(b);
            }
        }
        pb
    }

    pub fn render(&self) -> String {
        let mut out = String::from(
            "# Phantom Learned Playbook (ACE — Agentic Context Engineering)\n\
             # Automatically refined after runs via incremental Reflector + Curator deltas.\n\
             # Format: [id] helpful=N harmful=M :: actionable strategy\n",
        );

        // Always emit GENERAL first, then remaining sections alphabetically.
        let mut keys: Vec<String> = self.sections.keys().cloned().collect();
        keys.sort();
        if let Some(pos) = keys.iter().position(|k| k == "GENERAL") {
            let g = keys.remove(pos);
            keys.insert(0, g);
        }

        for sec in keys {
            let Some(bullets) = self.sections.get(&sec) else { continue };
            if bullets.is_empty() {
                continue;
            }
            out.push_str(&format!("\n## {sec}\n"));
            for b in bullets {
                out.push_str(&format!(
                    "[{}] helpful={} harmful={} :: {}\n",
                    b.id, b.helpful, b.harmful, b.content
                ));
            }
        }
        out
    }

    pub fn save(&self) -> Result<(), String> {
        save_raw(&self.render())
    }

    /// Infer the most relevant app section from the active window title.
    pub fn detect_app_section(window_title: &str) -> Option<&'static str> {
        let lower = window_title.to_ascii_lowercase();
        if lower.contains("chrome")
            || lower.contains("edge")
            || lower.contains("firefox")
            || lower.contains("brave")
        {
            Some("CHROME")
        } else if lower.contains("word") || lower.contains(".docx") {
            Some("WORD")
        } else if lower.contains("photoshop") {
            Some("PHOTOSHOP")
        } else if lower.contains("after effects") {
            Some("AFTER_EFFECTS")
        } else if lower.contains("fl studio") {
            Some("FL_STUDIO")
        } else if lower.contains("notepad") {
            Some("NOTEPAD")
        } else if lower.contains("file explorer") {
            Some("EXPLORER")
        } else if lower.contains("visual studio")
            || lower.contains("antigravity")
            || lower.contains("powershell")
            || lower.contains("terminal")
        {
            Some("DEV")
        } else {
            None
        }
    }

    /// Return a compact, app-scoped playbook snippet (~150-250 tokens max) for the active window.
    pub fn format_for_window(&self, window_title: &str) -> String {
        let app_sec = Self::detect_app_section(window_title);
        let mut selected: Vec<&PlaybookBullet> = Vec::new();

        if let Some(sec) = app_sec {
            if let Some(list) = self.sections.get(sec) {
                selected.extend(list.iter());
            }
        }
        if let Some(gen) = self.sections.get("GENERAL") {
            selected.extend(gen.iter());
        }

        // Filter out bullets proven harmful and rank by net helpfulness.
        selected.retain(|b| !(b.harmful >= 3 && b.harmful > b.helpful));
        selected.sort_by(|a, b| {
            let sa = a.helpful as i32 - a.harmful as i32;
            let sb = b.helpful as i32 - b.harmful as i32;
            sb.cmp(&sa)
        });
        selected.truncate(MAX_PROMPT_BULLETS);

        if selected.is_empty() {
            return String::new();
        }

        selected
            .into_iter()
            .map(|b| format!("[{}] {}", b.id, b.content))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn next_id_for_section(&self, section: &str) -> String {
        let prefix: String = section
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .take(3)
            .collect::<String>()
            .to_ascii_lowercase();
        let prefix = if prefix.is_empty() { "tip".into() } else { prefix };

        let mut max_num = 0u32;
        for list in self.sections.values() {
            for b in list {
                if let Some(num_str) = b.id.rsplit('-').next() {
                    if let Ok(n) = num_str.parse::<u32>() {
                        max_num = max_num.max(n);
                    }
                }
            }
        }
        format!("{prefix}-{:03}", max_num + 1)
    }

    fn is_near_duplicate(&self, candidate: &str) -> bool {
        let norm = |s: &str| -> Vec<String> {
            s.to_ascii_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 3)
                .map(str::to_string)
                .collect()
        };
        let c_words = norm(candidate);
        if c_words.is_empty() {
            return true;
        }
        for list in self.sections.values() {
            for b in list {
                let b_words = norm(&b.content);
                if b_words.is_empty() {
                    continue;
                }
                let overlap = c_words.iter().filter(|w| b_words.contains(w)).count();
                let ratio = overlap as f32 / c_words.len().min(b_words.len()) as f32;
                if ratio >= 0.72 {
                    return true;
                }
            }
        }
        false
    }

    fn prune_if_needed(&mut self) {
        // Drop bullets with harmful >= 3 and harmful > helpful
        for list in self.sections.values_mut() {
            list.retain(|b| !(b.harmful >= 3 && b.harmful > b.helpful));
        }
        // Cap total bullets by dropping lowest-scoring ones if over budget
        let total: usize = self.sections.values().map(Vec::len).sum();
        if total <= MAX_TOTAL_BULLETS {
            return;
        }
        let mut all: Vec<(i32, String)> = Vec::new();
        for list in self.sections.values() {
            for b in list {
                all.push((b.helpful as i32 - b.harmful as i32, b.id.clone()));
            }
        }
        all.sort_by_key(|(score, _)| *score);
        let to_drop: Vec<String> = all
            .into_iter()
            .take(total - MAX_TOTAL_BULLETS)
            .map(|(_, id)| id)
            .collect();
        for list in self.sections.values_mut() {
            list.retain(|b| !to_drop.contains(&b.id));
        }
    }

    pub fn apply_delta(&mut self, delta: &Value) -> AceUpdateSummary {
        let reflection = delta["reflection"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        let mut tagged = 0usize;
        let mut added = 0usize;
        let mut updated = 0usize;
        let mut deleted = 0usize;

        // 1. Update helpful / harmful counters
        if let Some(tags) = delta.get("tags").and_then(|v| v.as_array()) {
            for t in tags {
                let id = t["id"].as_str().unwrap_or("").trim();
                let tag = t["tag"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                if id.is_empty() {
                    continue;
                }
                for list in self.sections.values_mut() {
                    if let Some(b) = list.iter_mut().find(|b| b.id == id) {
                        match tag.as_str() {
                            "helpful" => {
                                b.helpful = b.helpful.saturating_add(1);
                                tagged += 1;
                            }
                            "harmful" => {
                                b.harmful = b.harmful.saturating_add(1);
                                tagged += 1;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        // 2. Apply incremental Curator operations (ADD / UPDATE / DELETE)
        if let Some(ops) = delta.get("operations").and_then(|v| v.as_array()) {
            for op in ops.iter().take(4) {
                let kind = op["op"].as_str().unwrap_or("").trim().to_ascii_uppercase();
                match kind.as_str() {
                    "ADD" => {
                        let content = op["content"].as_str().unwrap_or("").trim();
                        if content.len() < 12 || content.len() > 260 {
                            continue;
                        }
                        if self.is_near_duplicate(content) {
                            continue;
                        }
                        let sec = normalize_section(op["section"].as_str().unwrap_or("GENERAL"));
                        let id = self.next_id_for_section(&sec);
                        self.sections.entry(sec.clone()).or_default().push(PlaybookBullet {
                            id,
                            section: sec,
                            helpful: 1,
                            harmful: 0,
                            content: content.to_string(),
                        });
                        added += 1;
                    }
                    "UPDATE" => {
                        let id = op["id"].as_str().unwrap_or("").trim();
                        let content = op["content"].as_str().unwrap_or("").trim();
                        if id.is_empty() || content.len() < 12 || content.len() > 260 {
                            continue;
                        }
                        for list in self.sections.values_mut() {
                            if let Some(b) = list.iter_mut().find(|b| b.id == id) {
                                b.content = content.to_string();
                                updated += 1;
                            }
                        }
                    }
                    "DELETE" => {
                        let id = op["id"].as_str().unwrap_or("").trim();
                        if id.is_empty() {
                            continue;
                        }
                        for list in self.sections.values_mut() {
                            let before = list.len();
                            list.retain(|b| b.id != id);
                            if list.len() < before {
                                deleted += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        self.prune_if_needed();
        AceUpdateSummary {
            reflection,
            added,
            updated,
            deleted,
            tagged,
        }
    }
}

const REFLECTOR_CURATOR_PROMPT: &str = r#"You are Phantom's ACE Reflector & Curator.
Given a completed/aborted desktop automation run trace and the current Playbook, extract reusable, concrete lessons so Phantom solves future tasks faster with fewer retries.

Return ONLY one JSON object:
{
  "reflection": "1 short sentence diagnosing what worked or what caused retries/mistakes.",
  "tags": [
    {"id": "chr-001", "tag": "helpful"}
  ],
  "operations": [
    {"op": "ADD", "section": "CHROME", "content": "Concise, reusable strategy or pitfall (max 180 chars)."}
  ]
}

Rules:
- Only tag existing playbook IDs as "helpful" or "harmful" if the trace clearly showed them helping or hurting.
- Only ADD 0 to 2 genuinely reusable tips (NOT task-specific facts like a specific website URL or one-off filename).
- Valid sections: GENERAL, CHROME, WORD, PHOTOSHOP, AFTER_EFFECTS, FL_STUDIO, NOTEPAD, EXPLORER, DEV (or an uppercase app name).
- If the run had nothing new to learn, return empty "operations": []."#;

/// Run ONE fast text-only post-run Reflector+Curator pass to evolve `playbook.md`.
pub async fn evolve_from_trace(
    base_config: &PhantomConfig,
    goal: &str,
    status: &str,
    trace_summary: &str,
) -> Result<AceUpdateSummary, String> {
    let mut pb = Playbook::load();
    let current_pb = pb.render();

    // Use a fast text-only model for reflection (zero images, ~1s, cheap tokens).
    let mut cfg = base_config.clone();
    cfg.vision = "off".into();
    if cfg.api_base.contains("aaseada.com") {
        cfg.model = "openai/gpt-oss-120b".into();
    }

    let mut client = LlmClient::new(cfg)?;
    let user_msg = format!(
        "Goal: {goal}\nFinal status: {status}\n\nRun trace:\n{trace_summary}\n\nCurrent Playbook:\n{current_pb}\n\nReturn ONLY the JSON delta."
    );
    let messages = vec![
        json!({"role": "system", "content": REFLECTOR_CURATOR_PROMPT}),
        json!({"role": "user", "content": user_msg}),
    ];

    let (raw, _used, _usage) = client.chat(messages, true).await?;
    let cleaned = raw.trim();
    let parsed: Value = serde_json::from_str(cleaned)
        .or_else(|_| {
            let s = cleaned.find('{').ok_or("no json")?;
            let e = cleaned.rfind('}').ok_or("no json end")?;
            serde_json::from_str(&cleaned[s..=e]).map_err(|_| "parse failed")
        })
        .map_err(|_| format!("ACE JSON parse failed: {raw}"))?;

    let summary = pb.apply_delta(&parsed);
    if summary.added > 0 || summary.updated > 0 || summary.deleted > 0 || summary.tagged > 0 {
        pb.save()?;
    }
    Ok(summary)
}
