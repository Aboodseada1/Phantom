import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Activity,
  AlertTriangle,
  Brain,
  CheckCircle2,
  Cpu,
  Crosshair,
  Eye,
  EyeOff,
  Layers,
  List,
  Loader2,
  Maximize2,
  Minus,
  MousePointerClick,
  Play,
  RefreshCw,
  ScanEye,
  Search,
  Settings,
  Shield,
  ShieldAlert,
  Sparkles,
  Square,
  X,
  XCircle,
} from "lucide-react";
import phantomLogoMark from "./assets/phantom-mark-dark.png";
import type {
  AceUpdateSummary,
  ModelInfo,
  ObservationSummary,
  PhantomConfig,
  StepEvent,
  SystemStatus,
  TaskMemory,
} from "./types";

const DEFAULT_CONFIG: PhantomConfig = {
  api_base: "https://aaseada.com/api/v1",
  api_key: "",
  model: "qwen/qwen3.8-27b",
  planner_model: "",
  vision: "auto",
  detect_mode: "auto",
  token_mode: "balanced",
  exec_mode: "human",
  max_steps: 0,
  debug_clicks: false,
  show_overlay: true,
  auto_minimize: true,
  ace_learning: true,
};

const QUICK_GOALS = [
  "Open Chrome, open a new tab, and search for aaseada",
  "Open Notepad and type hello from Phantom",
  "Switch to File Explorer and inspect the active folder",
];

function PhantomLogo({ className = "h-5 w-auto" }: { className?: string }) {
  return (
    <img
      src={phantomLogoMark}
      alt="Phantom"
      draggable={false}
      className={`${className} object-contain select-none`}
    />
  );
}

function sourceBadgeStyle(source: string): string {
  switch (source) {
    case "taskbar":
      return "bg-sky-500/15 text-sky-300 border-sky-500/30";
    case "vision":
      return "bg-orange-500/15 text-orange-300 border-orange-500/30";
    case "icon":
      return "bg-amber-500/15 text-amber-300 border-amber-500/30";
    case "ocr":
      return "bg-fuchsia-500/15 text-fuchsia-300 border-fuchsia-500/30";
    default:
      return "bg-violet-500/15 text-violet-300 border-violet-500/30";
  }
}

export default function App() {
  const [config, setConfig] = useState<PhantomConfig>(DEFAULT_CONFIG);
  const [status, setStatus] = useState<SystemStatus | null>(null);
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [loadingModels, setLoadingModels] = useState(false);

  const [goal, setGoal] = useState("");
  const [dryRun, setDryRun] = useState(false);
  const [running, setRunning] = useState(false);
  const [observing, setObserving] = useState(false);
  const [events, setEvents] = useState<StepEvent[]>([]);
  const [observation, setObservation] = useState<ObservationSummary | null>(null);
  const [memory, setMemory] = useState<TaskMemory | null>(null);

  const [activeTab, setActiveTab] = useState<"vision" | "controls" | "memory" | "click">("vision");
  const [controlFilter, setControlFilter] = useState<string>("all");
  const [controlSearch, setControlSearch] = useState<string>("");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [rulesText, setRulesText] = useState("");
  const [playbookText, setPlaybookText] = useState("");
  const [runTokens, setRunTokens] = useState(0);
  const [showApiKey, setShowApiKey] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  const feedEndRef = useRef<HTMLDivElement>(null);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3000);
  };

  const refreshSystemStatus = async () => {
    try {
      const s = await invoke<SystemStatus>("get_system_status");
      setStatus(s);
      setRunning(s.is_running);
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    (async () => {
      try {
        const cfg = await invoke<PhantomConfig>("get_config");
        setConfig(cfg);
      } catch {
        // use default
      }
      try {
        const rules = await invoke<string>("get_rules");
        setRulesText(rules);
      } catch {
        // ignore
      }
      try {
        const pb = await invoke<string>("get_playbook");
        setPlaybookText(pb);
      } catch {
        // ignore
      }
      await refreshSystemStatus();
    })();

    const unlistenAce = listen<AceUpdateSummary>("phantom://ace", async (ev) => {
      const s = ev.payload;
      try {
        const pb = await invoke<string>("get_playbook");
        setPlaybookText(pb);
      } catch {
        // ignore
      }
      showToast(
        `ACE Playbook evolved (+${s.added} tips, ${s.tagged} scored)${s.reflection ? `: ${s.reflection}` : ""}`
      );
    });

    const unlistenPromise = listen<StepEvent>("phantom://event", (ev) => {
      const data = ev.payload;
      if (data.observation) {
        setObservation(data.observation);
      }
      if (data.memory) {
        setMemory(data.memory);
      }
      if (typeof data.run_total_tokens === "number") {
        setRunTokens(data.run_total_tokens);
      }
      // Strip heavy base64 preview image from feed history & cap at 150 entries to prevent RAM growth on multi-hour runs.
      const lightEvent: StepEvent = { ...data, observation: null, memory: null };
      setEvents((prev) => {
        const next = [...prev, lightEvent];
        return next.length > 150 ? next.slice(next.length - 150) : next;
      });
      if (data.kind === "started") {
        setRunning(true);
        setRunTokens(0);
      }
      if (data.kind === "finished" || data.kind === "aborted" || (data.kind === "error" && data.success === false)) {
        setRunning(false);
        refreshSystemStatus();
      }
    });

    return () => {
      unlistenPromise.then((fn) => fn());
      unlistenAce.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    feedEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [events]);

  const handleLoadModels = async () => {
    setLoadingModels(true);
    try {
      const list = await invoke<ModelInfo[]>("fetch_models", { config });
      setModels(list);
      showToast(`Loaded ${list.length} models from endpoint`);
    } catch (e) {
      showToast(`Model fetch failed: ${String(e)}`);
    } finally {
      setLoadingModels(false);
    }
  };

  const handleSaveConfig = async (next: PhantomConfig = config) => {
    setConfig(next);
    try {
      await invoke("save_config", { config: next });
      await invoke("save_rules", { content: rulesText });
      await invoke("save_playbook", { content: playbookText });
      showToast("Settings, Rules & ACE Playbook saved");
    } catch (e) {
      showToast(`Save failed: ${String(e)}`);
    }
  };

  const handleStartGoal = async () => {
    const trimmed = goal.trim();
    if (!trimmed || running) return;
    setEvents([]);
    setRunning(true);
    try {
      await invoke("start_goal", { goal: trimmed, dryRun, config });
    } catch (e) {
      setRunning(false);
      showToast(String(e));
    }
  };

  const handleStopGoal = async () => {
    try {
      await invoke("stop_goal");
      setRunning(false);
      showToast("Stopped (Esc kill switch)");
    } catch {
      setRunning(false);
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && running) {
        e.preventDefault();
        handleStopGoal();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [running]);

  const handleObserve = async (delayMs: number) => {
    if (observing || running) return;
    setObserving(true);
    try {
      const obs = await invoke<ObservationSummary>("observe_once", {
        delayMs,
        detectMode: config.detect_mode,
        hideSelf: delayMs > 0,
      });
      setObservation(obs);
      setActiveTab("vision");
      showToast(`Captured ${obs.elements.length} controls in ${obs.elapsed_ms}ms`);
    } catch (e) {
      showToast(`Inspect failed: ${String(e)}`);
    } finally {
      setObserving(false);
    }
  };

  const handleTestHands = async () => {
    if (running) return;
    setRunning(true);
    try {
      const msg = await invoke<string>("test_hands_notepad", {
        debugClicks: config.debug_clicks,
      });
      showToast(msg);
    } catch (e) {
      showToast(String(e));
    } finally {
      setRunning(false);
      refreshSystemStatus();
    }
  };

  const layerCounts = useMemo(() => {
    const counts = { window: 0, taskbar: 0, vision: 0, icon: 0, ocr: 0 };
    if (!observation) return counts;
    for (const el of observation.elements) {
      if (el.source in counts) {
        counts[el.source as keyof typeof counts] += 1;
      }
    }
    return counts;
  }, [observation]);

  const filteredControls = useMemo(() => {
    if (!observation) return [];
    const q = controlSearch.trim().toLowerCase();
    return observation.elements.filter((el) => {
      if (controlFilter !== "all" && el.source !== controlFilter) return false;
      if (!q) return true;
      return (
        el.name.toLowerCase().includes(q) ||
        el.type.toLowerCase().includes(q) ||
        String(el.id) === q
      );
    });
  }, [observation, controlFilter, controlSearch]);

  const appWindow = getCurrentWindow();

  return (
    <div className="flex flex-col h-screen bg-[#090B10] text-slate-100 select-none overflow-hidden border border-white/[0.08]">
      {/* Custom Windows 11 Frameless Title Bar */}
      <header
        data-tauri-drag-region
        className="h-11 shrink-0 flex items-center justify-between px-3.5 bg-[#0C0F17] border-b border-white/[0.07]"
      >
        <div className="flex items-center gap-2.5 pointer-events-none">
          <PhantomLogo className="w-5 h-5" />
          <span className="text-[13px] font-semibold tracking-wider text-slate-100">PHANTOM</span>
          <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-300 border border-violet-500/25">
            RUST
          </span>

          {status && (
            <div className="hidden sm:flex items-center gap-2 ml-2 text-[11px] text-slate-400">
              <span className="px-2 py-0.5 rounded-full bg-white/[0.04] border border-white/[0.06] font-mono">
                {status.screen_width}×{status.screen_height} @ {status.refresh_hz}Hz
              </span>
              <span
                className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-full border ${
                  status.has_omniparser
                    ? "bg-emerald-500/10 text-emerald-300 border-emerald-500/25"
                    : "bg-amber-500/10 text-amber-300 border-amber-500/25"
                }`}
              >
                <Layers className="w-3 h-3" />
                {status.has_omniparser ? "3-Layer Vision Ready" : "UIA + WinRT OCR"}
              </span>
              {status.is_admin ? (
                <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border bg-cyan-500/10 text-cyan-300 border-cyan-500/25">
                  <Shield className="w-3 h-3" />
                  Admin
                </span>
              ) : (
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      await invoke("restart_as_admin");
                    } catch (e) {
                      showToast(String(e));
                    }
                  }}
                  title="Relaunch Phantom as Administrator so Windows UIPI never blocks elevated windows"
                  className="pointer-events-auto inline-flex items-center gap-1 px-2 py-0.5 rounded-full border bg-amber-500/10 hover:bg-amber-500/20 text-amber-300 border-amber-500/30 transition-colors cursor-pointer"
                >
                  <ShieldAlert className="w-3 h-3" />
                  Run as Admin
                </button>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs text-slate-300 hover:text-white hover:bg-white/[0.07] transition-colors cursor-pointer mr-2"
            title="Configure API, Model, and Detection Settings"
          >
            <Cpu className="w-3.5 h-3.5 text-violet-400" />
            <span className="max-w-[160px] truncate font-mono text-[11px]">{config.model}</span>
            <Settings className="w-3.5 h-3.5 text-slate-400" />
          </button>

          <button
            type="button"
            onClick={() => appWindow.minimize()}
            aria-label="Minimize"
            className="w-8 h-7 flex items-center justify-center rounded text-slate-400 hover:text-white hover:bg-white/[0.08] transition-colors cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => appWindow.toggleMaximize()}
            aria-label="Maximize"
            className="w-8 h-7 flex items-center justify-center rounded text-slate-400 hover:text-white hover:bg-white/[0.08] transition-colors cursor-pointer"
          >
            <Maximize2 className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={() => invoke("quit_app").catch(() => appWindow.close())}
            aria-label="Close"
            className="w-8 h-7 flex items-center justify-center rounded text-slate-400 hover:text-white hover:bg-rose-500/80 transition-colors cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      {/* Main 2-Column Workspace */}
      <main className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-4 p-4">
        {/* LEFT COLUMN: Goal Composer + Live Activity Timeline */}
        <section className="lg:col-span-5 flex flex-col gap-3.5 min-h-0">
          {/* Goal Composer Card */}
          <div className="bg-[#10141D] border border-white/[0.08] rounded-xl p-4 shadow-lg shadow-black/30">
            <div className="flex items-center justify-between mb-2.5">
              <div className="flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-violet-400" />
                <h1 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                  Mission Goal
                </h1>
              </div>
              <span className="text-[11px] text-slate-500 font-mono">ESC aborts anytime</span>
            </div>

            <textarea
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  handleStartGoal();
                }
              }}
              placeholder="Tell Phantom what to do on your desktop..."
              rows={3}
              disabled={running}
              className="w-full resize-none rounded-lg bg-[#090B10] border border-white/[0.09] focus:border-violet-500/70 focus:outline-none focus:ring-2 focus:ring-violet-500/20 px-3 py-2.5 text-sm text-slate-100 placeholder:text-slate-500 select-text transition-colors"
            />

            {/* Quick Goal Presets */}
            <div className="flex flex-wrap gap-1.5 mt-2.5">
              {QUICK_GOALS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  disabled={running}
                  onClick={() => setGoal(preset)}
                  className="text-[11px] px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.09] text-slate-300 border border-white/[0.06] transition-colors cursor-pointer truncate max-w-full"
                >
                  {preset}
                </button>
              ))}
            </div>

            {/* Compact Run Options */}
            <div className="flex flex-wrap items-center gap-2 mt-3 pt-3 border-t border-white/[0.06] text-[11px]">
              <label className="inline-flex items-center gap-1.5 px-2 py-1 rounded-md bg-white/[0.03] border border-white/[0.06] cursor-pointer text-slate-300 hover:bg-white/[0.06]">
                <input
                  type="checkbox"
                  checked={dryRun}
                  onChange={(e) => setDryRun(e.target.checked)}
                  className="accent-violet-500"
                />
                Dry Run
              </label>

              <label className="inline-flex items-center gap-1.5 px-2 py-1 rounded-md bg-white/[0.03] border border-white/[0.06] cursor-pointer text-slate-300 hover:bg-white/[0.06]">
                <input
                  type="checkbox"
                  checked={config.show_overlay}
                  onChange={(e) => setConfig({ ...config, show_overlay: e.target.checked })}
                  className="accent-violet-500"
                />
                Spotlight
              </label>

              <label className="inline-flex items-center gap-1.5 px-2 py-1 rounded-md bg-white/[0.03] border border-white/[0.06] cursor-pointer text-slate-300 hover:bg-white/[0.06]">
                <input
                  type="checkbox"
                  checked={config.debug_clicks}
                  onChange={(e) => setConfig({ ...config, debug_clicks: e.target.checked })}
                  className="accent-violet-500"
                />
                Click Dots
              </label>

              <label className="inline-flex items-center gap-1.5 px-2 py-1 rounded-md bg-white/[0.03] border border-white/[0.06] cursor-pointer text-slate-300 hover:bg-white/[0.06]">
                <input
                  type="checkbox"
                  checked={config.auto_minimize}
                  onChange={(e) => setConfig({ ...config, auto_minimize: e.target.checked })}
                  className="accent-violet-500"
                />
                Auto-Hide
              </label>

              <div className="ml-auto flex items-center gap-1.5">
                <select
                  value={config.exec_mode || "human"}
                  onChange={(e) => setConfig({ ...config, exec_mode: e.target.value })}
                  aria-label="Execution mode"
                  title="Human GUI moves the real mouse and clicks like a human (no shell/CLI shortcuts); Hybrid enables run_command and launch_app"
                  className="px-2 py-1 rounded-md bg-[#090B10] border border-white/[0.09] text-emerald-300 text-[11px] focus:outline-none focus:border-violet-500 cursor-pointer"
                >
                  <option value="human">Mode: Human GUI</option>
                  <option value="hybrid">Mode: Hybrid (+Shell)</option>
                </select>

                <select
                  value={config.detect_mode}
                  onChange={(e) => setConfig({ ...config, detect_mode: e.target.value })}
                  aria-label="Detection mode"
                  className="px-2 py-1 rounded-md bg-[#090B10] border border-white/[0.09] text-slate-300 text-[11px] focus:outline-none focus:border-violet-500 cursor-pointer"
                >
                  <option value="auto">Detect: Auto (3-Layer)</option>
                  <option value="always">Detect: Always OCR+Icons</option>
                  <option value="off">Detect: UIA Only</option>
                </select>
              </div>
            </div>

            {/* Action Buttons */}
            <div className="flex items-center gap-2 mt-3.5">
              {!running ? (
                <button
                  type="button"
                  onClick={handleStartGoal}
                  disabled={!goal.trim()}
                  className="flex-1 inline-flex items-center justify-center gap-2 h-9 px-4 rounded-lg bg-violet-600 hover:bg-violet-500 disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-semibold shadow-md shadow-violet-900/40 transition-colors cursor-pointer"
                >
                  <Play className="w-3.5 h-3.5 fill-current" />
                  {dryRun ? "Run Dry-Run" : "Run Goal"}
                </button>
              ) : (
                <button
                  type="button"
                  onClick={handleStopGoal}
                  className="flex-1 inline-flex items-center justify-center gap-2 h-9 px-4 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold shadow-md shadow-rose-900/40 transition-colors cursor-pointer"
                >
                  <Square className="w-3.5 h-3.5 fill-current" />
                  Stop Agent (Esc)
                </button>
              )}

              <button
                type="button"
                disabled={observing || running}
                onClick={() => handleObserve(2000)}
                className="inline-flex items-center gap-1.5 h-9 px-3 rounded-lg bg-[#171C28] hover:bg-[#1E2536] disabled:opacity-40 text-slate-200 text-xs font-medium border border-white/[0.08] transition-colors cursor-pointer"
                title="Minimize Phantom for 2 seconds, then capture the active window"
              >
                {observing ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin text-cyan-400" />
                ) : (
                  <ScanEye className="w-3.5 h-3.5 text-cyan-400" />
                )}
                Inspect (2s)
              </button>
            </div>
          </div>

          {/* Live Execution Feed */}
          <div className="flex-1 min-h-0 flex flex-col bg-[#10141D] border border-white/[0.08] rounded-xl overflow-hidden">
            <div className="px-4 py-2.5 border-b border-white/[0.07] flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Activity className="w-3.5 h-3.5 text-cyan-400" />
                <span className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                  Live Agent Feed
                </span>
                {runTokens > 0 && (
                  <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-300 border border-violet-500/25">
                    {runTokens.toLocaleString()} tok
                  </span>
                )}
              </div>
              {events.length > 0 && (
                <button
                  type="button"
                  onClick={() => setEvents([])}
                  className="text-[11px] text-slate-400 hover:text-slate-200 cursor-pointer"
                >
                  Clear
                </button>
              )}
            </div>

            <div className="flex-1 overflow-y-auto p-3 space-y-2 select-text">
              {events.length === 0 ? (
                <div className="h-full flex flex-col items-center justify-center text-center px-6 py-8 text-slate-500">
                  <MousePointerClick className="w-8 h-8 mb-2.5 text-slate-600" />
                  <p className="text-xs font-medium text-slate-400">Ready for your next goal</p>
                  <p className="text-[11px] mt-1 leading-relaxed">
                    Phantom checks the active window & taskbar first, glides smoothly with ease-in-out,
                    and falls back to WinRT OCR + OmniParser v2 automatically.
                  </p>
                </div>
              ) : (
                events.map((ev, idx) => (
                  <div
                    key={idx}
                    className={`rounded-lg p-2.5 border text-xs ${
                      ev.kind === "finished" && ev.success
                        ? "bg-emerald-500/10 border-emerald-500/25"
                        : ev.kind === "aborted" || ev.kind === "error" || (ev.kind === "finished" && !ev.success)
                        ? "bg-rose-500/10 border-rose-500/25"
                        : ev.kind === "acting"
                        ? "bg-amber-500/10 border-amber-500/25"
                        : "bg-[#151A26] border-white/[0.06]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 font-medium text-slate-200">
                        {ev.kind === "finished" && ev.success ? (
                          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                        ) : ev.kind === "aborted" || ev.kind === "error" || (ev.kind === "finished" && !ev.success) ? (
                          <XCircle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
                        ) : ev.kind === "observing" || ev.kind === "thinking" ? (
                          <Loader2 className="w-3.5 h-3.5 text-cyan-400 shrink-0" />
                        ) : (
                          <Crosshair className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                        )}
                        <span className="truncate">{ev.message}</span>
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0 text-[10px] font-mono text-slate-400">
                        {ev.step > 0 && <span>#{ev.step}</span>}
                        {ev.tokens_used != null && ev.tokens_used > 0 && (
                          <span className="text-violet-300">{ev.tokens_used}t</span>
                        )}
                        {ev.latency_ms != null && <span>{ev.latency_ms}ms</span>}
                      </div>
                    </div>

                    {ev.thought && (
                      <p className="mt-1.5 text-[11px] text-slate-300 leading-relaxed">{ev.thought}</p>
                    )}

                    {ev.action && (
                      <pre className="mt-1.5 px-2 py-1 rounded bg-black/35 text-[10px] font-mono text-cyan-300 overflow-x-auto">
                        {JSON.stringify(ev.action)}
                      </pre>
                    )}
                  </div>
                ))
              )}
              <div ref={feedEndRef} />
            </div>
          </div>
        </section>

        {/* RIGHT COLUMN: Annotated Vision & Controls Inspector */}
        <section className="lg:col-span-7 flex flex-col min-h-0 bg-[#10141D] border border-white/[0.08] rounded-xl overflow-hidden">
          {/* Inspector Header Tabs */}
          <div className="px-3.5 py-2.5 border-b border-white/[0.07] flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1 bg-[#090B10] p-0.5 rounded-lg border border-white/[0.06]">
              <button
                type="button"
                onClick={() => setActiveTab("vision")}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  activeTab === "vision"
                    ? "bg-violet-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Eye className="w-3.5 h-3.5" />
                Live Vision
              </button>
              <button
                type="button"
                onClick={() => setActiveTab("controls")}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  activeTab === "controls"
                    ? "bg-violet-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <List className="w-3.5 h-3.5" />
                Controls ({observation?.elements.length ?? 0})
              </button>
              <button
                type="button"
                onClick={() => setActiveTab("memory")}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  activeTab === "memory"
                    ? "bg-violet-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Brain className="w-3.5 h-3.5" />
                Memory
              </button>
              <button
                type="button"
                onClick={() => {
                  setActiveTab("click");
                  refreshSystemStatus();
                }}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  activeTab === "click"
                    ? "bg-violet-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Crosshair className="w-3.5 h-3.5" />
                Click Dot
              </button>
            </div>

            {observation && (
              <div className="flex items-center gap-1.5 text-[10px] font-mono">
                <span className="px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-300 border border-violet-500/25">
                  UIA {layerCounts.window}
                </span>
                <span className="px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/25">
                  TB {layerCounts.taskbar}
                </span>
                {observation.used_vision && (
                  <span className="px-1.5 py-0.5 rounded bg-orange-500/15 text-orange-300 border border-orange-500/25">
                    Vision {layerCounts.vision + layerCounts.icon + layerCounts.ocr}
                  </span>
                )}
                <span className="text-slate-400">{observation.elapsed_ms}ms</span>
              </div>
            )}
          </div>

          {/* Elevation Warning Banner */}
          {observation?.needs_elevation && (
            <div className="px-4 py-2 bg-amber-500/15 border-b border-amber-500/30 flex items-center gap-2 text-xs text-amber-200">
              <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0" />
              <span>
                <strong>{observation.window_title || "Active window"}</strong> is elevated (Admin).
                Phantom sees all controls via local OCR + OmniParser, but Windows requires running
                Phantom as Administrator to click inside it.
              </span>
            </div>
          )}

          {/* Tab Body */}
          <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
            {activeTab === "vision" && (
              <div className="flex-1 min-h-0 flex flex-col p-3">
                {observation?.preview_data_url ? (
                  <>
                    <div className="flex-1 min-h-0 bg-[#07090D] rounded-lg border border-white/[0.07] flex items-center justify-center overflow-hidden p-1">
                      <img
                        src={observation.preview_data_url}
                        alt="Annotated screen capture"
                        className="max-w-full max-h-full object-contain rounded"
                      />
                    </div>
                    <div className="mt-2 flex items-center justify-between text-[11px] text-slate-400 font-mono">
                      <span className="truncate max-w-[65%]">
                        Window: <strong className="text-slate-200">{observation.window_title || "(none)"}</strong>
                      </span>
                      <span>
                        Monitor {observation.monitor.width}×{observation.monitor.height} ({observation.monitor.left},
                        {observation.monitor.top})
                      </span>
                    </div>
                  </>
                ) : (
                  <div className="flex-1 flex flex-col items-center justify-center text-slate-500 text-center px-6">
                    <ScanEye className="w-10 h-10 mb-3 text-slate-600" />
                    <p className="text-sm font-medium text-slate-300">No capture yet</p>
                    <p className="text-xs mt-1 max-w-sm">
                      Click <span className="text-cyan-300 font-medium">Inspect (2s)</span> to focus any
                      window (Chrome, Task Manager, Photoshop, FL Studio) and preview Phantom's 3-layer
                      bounding boxes.
                    </p>
                  </div>
                )}
              </div>
            )}

            {activeTab === "controls" && (
              <div className="flex-1 min-h-0 flex flex-col">
                <div className="p-2.5 border-b border-white/[0.06] flex flex-wrap items-center gap-2">
                  <div className="relative flex-1 min-w-[160px]">
                    <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
                    <input
                      type="text"
                      value={controlSearch}
                      onChange={(e) => setControlSearch(e.target.value)}
                      placeholder="Filter by ID, name, or type..."
                      className="w-full pl-8 pr-3 py-1.5 rounded-md bg-[#090B10] border border-white/[0.08] text-xs text-slate-200 placeholder:text-slate-500 focus:outline-none focus:border-violet-500 select-text"
                    />
                  </div>
                  <div className="flex items-center gap-1">
                    {["all", "window", "taskbar", "vision", "icon", "ocr"].map((f) => (
                      <button
                        key={f}
                        type="button"
                        onClick={() => setControlFilter(f)}
                        className={`px-2 py-1 rounded text-[11px] capitalize cursor-pointer border transition-colors ${
                          controlFilter === f
                            ? "bg-violet-600 text-white border-violet-500"
                            : "bg-white/[0.03] text-slate-400 border-white/[0.06] hover:text-slate-200"
                        }`}
                      >
                        {f}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex-1 overflow-y-auto p-2.5 space-y-1 select-text">
                  {filteredControls.map((el) => {
                    const cx = Math.round((el.rect[0] + el.rect[2]) / 2);
                    const cy = Math.round((el.rect[1] + el.rect[3]) / 2);
                    return (
                      <div
                        key={el.id}
                        className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md bg-[#141925] hover:bg-[#192030] border border-white/[0.05] text-xs"
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          <span className="w-7 text-center font-mono text-[11px] font-semibold px-1 py-0.5 rounded bg-red-500/20 text-red-300 border border-red-500/30 shrink-0">
                            {el.id}
                          </span>
                          <span className="text-slate-400 font-mono text-[11px] shrink-0">
                            {el.type}
                          </span>
                          <span className="text-slate-100 truncate">
                            {el.name ? `"${el.name}"` : <em className="text-slate-500">(icon)</em>}
                          </span>
                        </div>
                        <div className="flex items-center gap-2 shrink-0">
                          <span
                            className={`text-[10px] px-1.5 py-0.5 rounded border uppercase font-medium ${sourceBadgeStyle(
                              el.source
                            )}`}
                          >
                            {el.source}
                          </span>
                          <span className="text-[10px] font-mono text-slate-500">
                            ({cx}, {cy})
                          </span>
                        </div>
                      </div>
                    );
                  })}
                  {filteredControls.length === 0 && (
                    <div className="text-center py-12 text-xs text-slate-500">
                      No matching elements.
                    </div>
                  )}
                </div>
              </div>
            )}

            {activeTab === "memory" && (
              <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-3.5 text-xs select-text">
                {memory ? (
                  <>
                    <div className="rounded-lg bg-[#141925] border border-violet-500/25 p-3">
                      <div className="flex items-center justify-between gap-2 mb-1">
                        <span className="text-[10px] font-semibold uppercase tracking-wider text-violet-300">
                          Task Progress
                        </span>
                        <span className="text-[11px] font-mono text-slate-400">
                          Step {memory.steps_taken}
                        </span>
                      </div>
                      <p className="text-sm font-semibold text-slate-100">{memory.progress}</p>
                      {memory.current_focus && (
                        <p className="text-[11px] text-slate-300 mt-1">
                          <span className="text-slate-500">Focus:</span> {memory.current_focus}
                        </p>
                      )}
                      {memory.next_up && (
                        <p className="text-[11px] text-cyan-300 mt-0.5">
                          <span className="text-slate-500">Next:</span> {memory.next_up}
                        </p>
                      )}
                    </div>

                    {memory.plan.length > 0 && (
                      <div className="rounded-lg bg-[#141925] border border-white/[0.07] p-3">
                        <p className="text-[10px] font-semibold uppercase tracking-wider text-slate-400 mb-2">
                          Plan
                        </p>
                        <ol className="space-y-1 text-slate-200 list-decimal list-inside">
                          {memory.plan.map((item, i) => (
                            <li key={i}>{item}</li>
                          ))}
                        </ol>
                      </div>
                    )}

                    {memory.completed.length > 0 && (
                      <div className="rounded-lg bg-[#141925] border border-emerald-500/20 p-3">
                        <p className="text-[10px] font-semibold uppercase tracking-wider text-emerald-300 mb-2">
                          Completed Milestones ({memory.completed.length})
                        </p>
                        <ul className="space-y-1 text-slate-300">
                          {memory.completed.map((c, i) => (
                            <li key={i} className="flex items-start gap-1.5">
                              <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0 mt-0.5" />
                              <span>{c}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}

                    {memory.notes.length > 0 && (
                      <div className="rounded-lg bg-[#141925] border border-cyan-500/20 p-3">
                        <p className="text-[10px] font-semibold uppercase tracking-wider text-cyan-300 mb-2">
                          Research & Working Notes ({memory.notes.length})
                        </p>
                        <ul className="space-y-1.5 text-slate-300">
                          {memory.notes.map((n, i) => (
                            <li key={i} className="pl-2 border-l-2 border-cyan-500/40">
                              {n}
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </>
                ) : (
                  <div className="h-full flex flex-col items-center justify-center text-slate-500 text-center px-6">
                    <Brain className="w-10 h-10 mb-3 text-slate-600" />
                    <p className="text-sm font-medium text-slate-300">Persistent Long-Task Memory</p>
                    <p className="text-xs mt-1 max-w-sm">
                      Start any goal to see Phantom's live plan, completed milestones, gathered research
                      notes, and remaining progress (also saved to <code className="text-violet-300">memory/latest_memory.json</code>).
                    </p>
                  </div>
                )}
              </div>
            )}

            {activeTab === "click" && (
              <div className="flex-1 min-h-0 flex flex-col p-3">
                {status?.last_click_preview ? (
                  <div className="flex-1 min-h-0 bg-[#07090D] rounded-lg border border-white/[0.07] flex items-center justify-center overflow-hidden p-1">
                    <img
                      src={status.last_click_preview}
                      alt="Last click debug target"
                      className="max-w-full max-h-full object-contain rounded"
                    />
                  </div>
                ) : (
                  <div className="flex-1 flex flex-col items-center justify-center text-slate-500 text-center px-6">
                    <Crosshair className="w-10 h-10 mb-3 text-slate-600" />
                    <p className="text-sm font-medium text-slate-300">No click dot saved yet</p>
                    <p className="text-xs mt-1 max-w-sm">
                      Enable <span className="text-violet-300">Click Dots</span> before running a goal
                      to capture a crosshair target image before every click.
                    </p>
                  </div>
                )}
              </div>
            )}
          </div>
        </section>
      </main>

      {/* Settings Slide-Over Drawer */}
      {settingsOpen && (
        <div className="fixed inset-0 z-40 flex justify-end bg-black/60 backdrop-blur-[2px]">
          <div className="w-full max-w-md h-full bg-[#0E121B] border-l border-white/[0.09] flex flex-col shadow-2xl">
            <div className="px-5 py-4 border-b border-white/[0.08] flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Settings className="w-4 h-4 text-violet-400" />
                <h2 className="text-sm font-semibold text-slate-100">Phantom Settings</h2>
              </div>
              <button
                type="button"
                onClick={() => setSettingsOpen(false)}
                className="p-1 rounded-md text-slate-400 hover:text-white hover:bg-white/[0.08] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto p-5 space-y-4 text-xs select-text">
              <div>
                <label className="block text-slate-300 font-medium mb-1">API Base URL</label>
                <input
                  type="text"
                  value={config.api_base}
                  onChange={(e) => setConfig({ ...config, api_base: e.target.value })}
                  className="w-full px-3 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 font-mono text-xs focus:outline-none focus:border-violet-500"
                />
              </div>

              <div>
                <label className="block text-slate-300 font-medium mb-1">API Key</label>
                <div className="relative">
                  <input
                    type={showApiKey ? "text" : "password"}
                    value={config.api_key}
                    onChange={(e) => setConfig({ ...config, api_key: e.target.value })}
                    className="w-full pl-3 pr-9 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 font-mono text-xs focus:outline-none focus:border-violet-500"
                  />
                  <button
                    type="button"
                    onClick={() => setShowApiKey((s) => !s)}
                    className="absolute right-2.5 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-200 cursor-pointer"
                  >
                    {showApiKey ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                  </button>
                </div>
              </div>

              <div>
                <div className="flex items-center justify-between mb-1">
                  <label className="text-slate-300 font-medium">Model</label>
                  <button
                    type="button"
                    onClick={handleLoadModels}
                    disabled={loadingModels}
                    className="inline-flex items-center gap-1 text-[11px] text-cyan-400 hover:text-cyan-300 cursor-pointer"
                  >
                    <RefreshCw className={`w-3 h-3 ${loadingModels ? "animate-spin" : ""}`} />
                    Fetch Models
                  </button>
                </div>
                <input
                  type="text"
                  value={config.model}
                  onChange={(e) => setConfig({ ...config, model: e.target.value })}
                  className="w-full px-3 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 font-mono text-xs focus:outline-none focus:border-violet-500"
                />
                {models.length > 0 && (
                  <div className="mt-2 max-h-40 overflow-y-auto rounded-lg border border-white/[0.07] bg-[#090B10] p-1 space-y-0.5">
                    {models.map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() => setConfig({ ...config, model: m.id })}
                        className={`w-full text-left px-2 py-1.5 rounded flex items-center justify-between text-[11px] font-mono cursor-pointer ${
                          config.model === m.id
                            ? "bg-violet-600/30 text-violet-200"
                            : "text-slate-300 hover:bg-white/[0.05]"
                        }`}
                      >
                        <span className="truncate">{m.id}</span>
                        <span className="text-[10px] text-slate-500 ml-2 shrink-0">
                          {m.vision_capable ? "VISION" : m.owned_by}
                        </span>
                      </button>
                    ))}
                  </div>
                )}
              </div>

              <div>
                <div className="flex items-center justify-between mb-1">
                  <label className="text-slate-300 font-medium">Planner Model (Optional)</label>
                  <span className="text-[10px] text-slate-500">Step 1 + stuck/error recovery</span>
                </div>
                <input
                  type="text"
                  value={config.planner_model ?? ""}
                  placeholder="Leave empty to use primary model (e.g. anthropic/claude-sonnet-4.5)"
                  onChange={(e) => setConfig({ ...config, planner_model: e.target.value })}
                  className="w-full px-3 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 placeholder:text-slate-600 font-mono text-xs focus:outline-none focus:border-violet-500"
                />
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-slate-300 font-medium mb-1">LLM Vision Mode</label>
                  <select
                    value={config.vision}
                    onChange={(e) => setConfig({ ...config, vision: e.target.value })}
                    className="w-full px-2.5 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 text-xs"
                  >
                    <option value="auto">Auto</option>
                    <option value="on">Always Send Image</option>
                    <option value="off">Text UIA Only</option>
                  </select>
                </div>
                <div>
                  <label className="block text-slate-300 font-medium mb-1">Token Saver</label>
                  <select
                    value={config.token_mode}
                    onChange={(e) => setConfig({ ...config, token_mode: e.target.value })}
                    className="w-full px-2.5 py-2 rounded-lg bg-[#090B10] border border-white/[0.09] text-slate-100 text-xs"
                  >
                    <option value="eco">Eco (960px, ~65% less tokens)</option>
                    <option value="balanced">Balanced (1280px, default)</option>
                    <option value="high">High (1600px, max detail)</option>
                  </select>
                </div>
              </div>

              <div>
                <div className="flex items-center justify-between mb-1">
                  <label className="text-slate-300 font-medium">
                    Max Steps ({config.max_steps === 0 ? "Unlimited (Long Tasks)" : config.max_steps})
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-[11px] text-cyan-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.max_steps === 0}
                      onChange={(e) =>
                        setConfig({ ...config, max_steps: e.target.checked ? 0 : 50 })
                      }
                      className="accent-cyan-500"
                    />
                    Unlimited
                  </label>
                </div>
                {config.max_steps > 0 && (
                  <input
                    type="range"
                    min={5}
                    max={500}
                    step={5}
                    value={Math.min(500, config.max_steps)}
                    onChange={(e) => setConfig({ ...config, max_steps: Number(e.target.value) })}
                    className="w-full accent-violet-500"
                  />
                )}
              </div>

              <div className="pt-3 border-t border-white/[0.07]">
                <div className="flex items-center justify-between mb-1">
                  <label className="text-slate-300 font-medium">Agent Rules (rules.md)</label>
                  <span className="text-[10px] text-slate-500 font-mono">Loaded every run</span>
                </div>
                <textarea
                  value={rulesText}
                  onChange={(e) => setRulesText(e.target.value)}
                  rows={5}
                  className="w-full rounded-lg bg-[#090B10] border border-white/[0.09] focus:border-violet-500/70 focus:outline-none px-3 py-2 text-[11px] font-mono text-slate-200 leading-relaxed resize-y"
                />
              </div>

              <div className="pt-3 border-t border-white/[0.07]">
                <div className="flex items-center justify-between mb-1">
                  <label className="text-slate-300 font-medium">ACE Learned Playbook (playbook.md)</label>
                  <label className="inline-flex items-center gap-1.5 text-[11px] text-emerald-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.ace_learning}
                      onChange={(e) => setConfig({ ...config, ace_learning: e.target.checked })}
                      className="accent-emerald-500"
                    />
                    Auto-Learn
                  </label>
                </div>
                <textarea
                  value={playbookText}
                  onChange={(e) => setPlaybookText(e.target.value)}
                  rows={6}
                  className="w-full rounded-lg bg-[#090B10] border border-white/[0.09] focus:border-emerald-500/70 focus:outline-none px-3 py-2 text-[11px] font-mono text-slate-200 leading-relaxed resize-y"
                />
              </div>

              {status?.device && (
                <div className="pt-3 border-t border-white/[0.07]">
                  <div className="flex items-center justify-between mb-2">
                    <p className="text-slate-300 font-medium">Detected Device Profile (device.json)</p>
                    <button
                      type="button"
                      onClick={async () => {
                        try {
                          await invoke("rescan_device");
                          await refreshSystemStatus();
                          showToast("Device specs re-scanned and saved to device.json");
                        } catch (e) {
                          showToast(String(e));
                        }
                      }}
                      className="inline-flex items-center gap-1 text-[11px] text-cyan-400 hover:text-cyan-300 cursor-pointer"
                    >
                      <RefreshCw className="w-3 h-3" />
                      Re-scan
                    </button>
                  </div>
                  <div className="rounded-lg bg-[#090B10] border border-white/[0.07] p-2.5 space-y-1 text-[11px] font-mono text-slate-300">
                    <div>OS: {status.device.os_version} ({status.device.arch})</div>
                    <div className="truncate">CPU: {status.device.cpu_name} ({status.device.cpu_threads} threads)</div>
                    <div>RAM: {status.device.total_ram_gb.toFixed(1)} GB</div>
                    <div className="truncate">GPU: {status.device.gpu_name}</div>
                    <div>
                      Displays: {status.device.displays.map((d) => `${d.width}×${d.height}@${d.refresh_hz}Hz`).join(", ")}
                    </div>
                  </div>
                </div>
              )}

              <div className="pt-3 border-t border-white/[0.07]">
                <p className="text-slate-400 font-medium mb-2">Hardware & Input Diagnostics</p>
                <button
                  type="button"
                  disabled={running}
                  onClick={() => {
                    setSettingsOpen(false);
                    handleTestHands();
                  }}
                  className="w-full inline-flex items-center justify-center gap-2 py-2 px-3 rounded-lg bg-[#171C28] hover:bg-[#1E2536] border border-white/[0.08] text-slate-200 font-medium cursor-pointer"
                >
                  <MousePointerClick className="w-3.5 h-3.5 text-cyan-400" />
                  Run Stage 1 Test (Win+R → Notepad → Glide & Type)
                </button>
              </div>
            </div>

            <div className="px-5 py-3.5 border-t border-white/[0.08] flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setSettingsOpen(false)}
                className="px-3.5 py-2 rounded-lg text-xs text-slate-300 hover:bg-white/[0.06] cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  handleSaveConfig(config);
                  setSettingsOpen(false);
                }}
                className="px-4 py-2 rounded-lg text-xs font-semibold bg-violet-600 hover:bg-violet-500 text-white cursor-pointer"
              >
                Save Settings
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Subtle Toast */}
      {toast && (
        <div className="fixed bottom-4 right-4 z-50 px-3.5 py-2 rounded-lg bg-[#161C2A] border border-violet-500/35 text-xs text-slate-100 shadow-xl">
          {toast}
        </div>
      )}
    </div>
  );
}
