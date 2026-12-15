//! Persistent long-horizon task memory (`memory/latest_memory.json` + `memory/task_<id>.json`).
//! Keeps Phantom oriented across hundreds or thousands of steps (hours-long tasks)
//! with a constant-size prompt footprint: plan, completed milestones, research notes,
//! progress estimate, and what remains.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskMemory {
    pub run_id: u64,
    pub goal: String,
    pub plan: Vec<String>,
    pub completed: Vec<String>,
    pub notes: Vec<String>,
    pub current_focus: String,
    pub next_up: String,
    pub progress: String,
    pub steps_taken: usize,
}

impl TaskMemory {
    pub fn new(run_id: u64, goal: &str) -> Self {
        let mem = Self {
            run_id,
            goal: goal.to_string(),
            plan: Vec::new(),
            completed: Vec::new(),
            notes: Vec::new(),
            current_focus: "Analyzing initial state and creating task plan".into(),
            next_up: String::new(),
            progress: "0% — starting".into(),
            steps_taken: 0,
        };
        mem.save();
        mem
    }

    pub fn memory_dir() -> PathBuf {
        crate::project_root().join("memory")
    }

    pub fn save(&self) {
        let dir = Self::memory_dir();
        let _ = fs::create_dir_all(&dir);
        if let Ok(pretty) = serde_json::to_string_pretty(self) {
            let _ = fs::write(dir.join(format!("task_{}.json", self.run_id)), &pretty);
            let _ = fs::write(dir.join("latest_memory.json"), &pretty);
        }
    }

    /// Apply optional `"memory": { ... }` delta returned alongside any LLM action.
    pub fn apply_update(&mut self, step: usize, mem_val: Option<&Value>) {
        self.steps_taken = step;
        let Some(obj) = mem_val.and_then(|v| v.as_object()) else {
            self.save();
            return;
        };

        if let Some(arr) = obj.get("plan").and_then(|v| v.as_array()) {
            let new_plan: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .take(20)
                .collect();
            if !new_plan.is_empty() {
                self.plan = new_plan;
            }
        }

        if let Some(done_item) = obj.get("completed").and_then(|v| v.as_str()) {
            let clean = done_item.trim();
            if !clean.is_empty() && !self.completed.iter().any(|c| c == clean) {
                self.completed.push(clean.to_string());
                if self.completed.len() > 30 {
                    let overflow = self.completed.len() - 30;
                    self.completed.drain(0..overflow);
                }
            }
        }
        if let Some(arr) = obj.get("completed").and_then(|v| v.as_array()) {
            for item in arr.iter().filter_map(|v| v.as_str()) {
                let clean = item.trim();
                if !clean.is_empty() && !self.completed.iter().any(|c| c == clean) {
                    self.completed.push(clean.to_string());
                }
            }
            if self.completed.len() > 30 {
                let overflow = self.completed.len() - 30;
                self.completed.drain(0..overflow);
            }
        }

        if let Some(note) = obj
            .get("add_note")
            .or_else(|| obj.get("note"))
            .and_then(|v| v.as_str())
        {
            let clean = note.trim();
            if !clean.is_empty() && !self.notes.iter().any(|n| n == clean) {
                self.notes.push(clean.to_string());
                if self.notes.len() > 40 {
                    let overflow = self.notes.len() - 40;
                    self.notes.drain(0..overflow);
                }
            }
        }

        if let Some(focus) = obj.get("current_focus").and_then(|v| v.as_str()) {
            let clean = focus.trim();
            if !clean.is_empty() {
                self.current_focus = clean.to_string();
            }
        }

        if let Some(next) = obj.get("next").and_then(|v| v.as_str()) {
            let clean = next.trim();
            if !clean.is_empty() {
                self.next_up = clean.to_string();
            }
        }

        if let Some(prog) = obj.get("progress").and_then(|v| v.as_str()) {
            let clean = prog.trim();
            if !clean.is_empty() {
                self.progress = clean.to_string();
            }
        }

        self.save();
    }

    /// Render compact memory block injected into every prompt (constant token footprint).
    pub fn format_for_prompt(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("Progress: {} (step {})\n", self.progress, self.steps_taken));
        if !self.current_focus.is_empty() {
            out.push_str(&format!("Current focus: {}\n", self.current_focus));
        }
        if !self.next_up.is_empty() {
            out.push_str(&format!("Planned next: {}\n", self.next_up));
        }
        if !self.plan.is_empty() {
            out.push_str("Plan:\n");
            for (i, p) in self.plan.iter().enumerate() {
                out.push_str(&format!("  {}. {}\n", i + 1, p));
            }
        }
        if !self.completed.is_empty() {
            let start = self.completed.len().saturating_sub(10);
            out.push_str("Completed so far:\n");
            for c in &self.completed[start..] {
                out.push_str(&format!("  - {c}\n"));
            }
        }
        if !self.notes.is_empty() {
            let start = self.notes.len().saturating_sub(12);
            out.push_str("Research / working notes:\n");
            for n in &self.notes[start..] {
                out.push_str(&format!("  * {n}\n"));
            }
        }
        out
    }
}
