export interface MonitorInfo {
  left: number;
  top: number;
  width: number;
  height: number;
  is_primary: boolean;
}

export interface UIElement {
  id: number;
  type: string;
  name: string;
  value?: string;
  rect: [number, number, number, number];
  source: "window" | "taskbar" | "vision" | "icon" | "ocr" | string;
}

export interface ObservationSummary {
  window_title: string;
  window_rect: [number, number, number, number];
  monitor: MonitorInfo;
  elements: UIElement[];
  text_list: string;
  image_path: string;
  preview_data_url: string;
  is_elevated: boolean;
  needs_elevation: boolean;
  used_vision: boolean;
  is_loading?: boolean;
  elapsed_ms: number;
}

export interface PhantomConfig {
  api_base: string;
  api_key: string;
  model: string;
  planner_model: string;
  vision: "auto" | "on" | "off" | string;
  detect_mode: "auto" | "always" | "off" | string;
  token_mode: "eco" | "balanced" | "high" | string;
  exec_mode: "human" | "hybrid" | string;
  max_steps: number;
  debug_clicks: boolean;
  show_overlay: boolean;
  auto_minimize: boolean;
  ace_learning: boolean;
}

export interface AceUpdateSummary {
  reflection: string;
  added: number;
  updated: number;
  deleted: number;
  tagged: number;
}

export interface ModelInfo {
  id: string;
  owned_by: string;
  context_window: number | null;
  vision_capable: boolean;
}

export interface DisplaySpec {
  name: string;
  left: number;
  top: number;
  width: number;
  height: number;
  refresh_hz: number;
  is_primary: boolean;
}

export interface DeviceProfile {
  os: string;
  os_version: string;
  arch: string;
  cpu_name: string;
  cpu_threads: number;
  total_ram_gb: number;
  gpu_name: string;
  displays: DisplaySpec[];
  primary_width: number;
  primary_height: number;
  primary_refresh_hz: number;
}

export interface SystemStatus {
  screen_width: number;
  screen_height: number;
  refresh_hz: number;
  cpu_cores: number;
  device: DeviceProfile;
  is_admin: boolean;
  has_omniparser: boolean;
  is_running: boolean;
  last_click_preview: string | null;
}

export interface TaskMemory {
  run_id: number;
  goal: string;
  plan: string[];
  completed: string[];
  notes: string[];
  current_focus: string;
  next_up: string;
  progress: string;
  steps_taken: number;
}

export interface StepEvent {
  kind:
    | "started"
    | "observing"
    | "thinking"
    | "acting"
    | "step_result"
    | "finished"
    | "error"
    | "aborted"
    | string;
  step: number;
  max_steps: number;
  message: string;
  thought: string | null;
  action: Record<string, unknown> | null;
  model_used: string | null;
  latency_ms: number | null;
  observation: ObservationSummary | null;
  memory?: TaskMemory | null;
  success: boolean | null;
  tokens_used?: number | null;
  run_total_tokens?: number | null;
}

export interface HudState {
  visible: boolean;
  goal: string;
  step: number;
  max_steps: number;
  status: string;
  state: "observing" | "thinking" | "acting" | "done" | "failed" | "aborted" | string;
}
