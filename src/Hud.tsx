import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { HudState } from "./types";

interface CursorPayload {
  x: number;
  y: number;
  screen_w: number;
  screen_h: number;
}

interface StateTheme {
  label: string;
  aura: string;
  accent: string;
  border: string;
  glow: string;
  sheen: string;
  opacity: number;
}

const STATE_THEMES: Record<string, StateTheme> = {
  observing: {
    label: "Scanning",
    aura: "rgba(56, 189, 248, 0.24)",
    accent: "#38BDF8",
    border: "rgba(56, 189, 248, 0.38)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.55), 0 0 18px rgba(56, 189, 248, 0.22)",
    sheen: "rgba(56, 189, 248, 0.14)",
    opacity: 0.62,
  },
  thinking: {
    label: "Thinking",
    aura: "rgba(139, 92, 246, 0.28)",
    accent: "#A78BFA",
    border: "rgba(167, 139, 250, 0.45)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.58), 0 0 22px rgba(139, 92, 246, 0.30)",
    sheen: "rgba(167, 139, 250, 0.18)",
    opacity: 0.76,
  },
  verifying: {
    label: "Verifying",
    aura: "rgba(20, 184, 166, 0.28)",
    accent: "#2DD4BF",
    border: "rgba(45, 212, 191, 0.48)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.58), 0 0 22px rgba(20, 184, 166, 0.28)",
    sheen: "rgba(45, 212, 191, 0.18)",
    opacity: 0.80,
  },
  acting: {
    label: "Doing",
    aura: "rgba(245, 158, 11, 0.30)",
    accent: "#FBBF24",
    border: "rgba(251, 191, 36, 0.40)",
    glow: "0 8px 24px rgba(2, 6, 23, 0.45), 0 0 18px rgba(245, 158, 11, 0.22)",
    sheen: "rgba(251, 191, 36, 0.16)",
    opacity: 0.34, // Smoothly fades ghost-transparent while executing an action!
  },
  done: {
    label: "Done",
    aura: "rgba(34, 197, 94, 0.36)",
    accent: "#34D399",
    border: "rgba(52, 211, 153, 0.52)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.58), 0 0 22px rgba(34, 197, 94, 0.28)",
    sheen: "rgba(52, 211, 153, 0.14)",
    opacity: 0.95,
  },
  failed: {
    label: "Failed",
    aura: "rgba(244, 63, 94, 0.36)",
    accent: "#FB7185",
    border: "rgba(251, 113, 133, 0.52)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.58), 0 0 22px rgba(244, 63, 94, 0.28)",
    sheen: "rgba(251, 113, 133, 0.14)",
    opacity: 0.95,
  },
  aborted: {
    label: "Stopped",
    aura: "rgba(244, 63, 94, 0.36)",
    accent: "#FB7185",
    border: "rgba(251, 113, 133, 0.50)",
    glow: "0 8px 28px rgba(2, 6, 23, 0.58), 0 0 20px rgba(244, 63, 94, 0.26)",
    sheen: "rgba(251, 113, 133, 0.14)",
    opacity: 0.94,
  },
};

function StateGlyph({ state, accent }: { state: string; accent: string }) {
  if (state === "thinking") {
    return (
      <div className="relative w-7 h-7 flex items-center justify-center shrink-0">
        {/* Dual counter-rotating neural orbit rings */}
        <svg className="absolute inset-0 w-7 h-7 phantom-spin" viewBox="0 0 28 28" fill="none">
          <circle
            cx="14"
            cy="14"
            r="11"
            stroke={accent}
            strokeOpacity="0.28"
            strokeWidth="1.8"
          />
          <path
            d="M14 3 A11 11 0 0 1 25 14"
            stroke={accent}
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
        <svg className="absolute inset-0 w-7 h-7 phantom-spin-reverse" viewBox="0 0 28 28" fill="none">
          <path
            d="M14 21 A7 7 0 0 1 7 14"
            stroke="#38BDF8"
            strokeWidth="1.6"
            strokeLinecap="round"
          />
        </svg>
        <div className="flex items-center gap-[2px]">
          <span className="w-1 h-1 rounded-full phantom-dot-1" style={{ background: accent }} />
          <span className="w-1 h-1 rounded-full phantom-dot-2" style={{ background: accent }} />
          <span className="w-1 h-1 rounded-full phantom-dot-3" style={{ background: accent }} />
        </div>
      </div>
    );
  }

  if (state === "acting") {
    return (
      <div className="relative w-7 h-7 flex items-center justify-center shrink-0">
        {/* Expanding kinetic ripple + fast energy ring */}
        <span
          className="absolute inset-1 rounded-full border phantom-ripple"
          style={{ borderColor: accent }}
        />
        <svg className="absolute inset-0 w-7 h-7 phantom-spin-fast" viewBox="0 0 28 28" fill="none">
          <circle cx="14" cy="14" r="11" stroke={accent} strokeOpacity="0.24" strokeWidth="1.8" />
          <path
            d="M14 3 A11 11 0 0 1 24.4 10.5"
            stroke={accent}
            strokeWidth="2.2"
            strokeLinecap="round"
          />
        </svg>
        <svg className="w-3.5 h-3.5" viewBox="0 0 16 16" fill="none">
          <path
            d="M9.2 1.8L3.6 8.8H8L6.8 14.2L12.4 7.2H8L9.2 1.8Z"
            fill={accent}
          />
        </svg>
      </div>
    );
  }

  if (state === "verifying") {
    return (
      <div className="relative w-7 h-7 flex items-center justify-center shrink-0">
        <span
          className="absolute inset-0.5 rounded-full border phantom-ripple"
          style={{ borderColor: accent }}
        />
        <svg className="absolute inset-0 w-7 h-7 phantom-spin" viewBox="0 0 28 28" fill="none">
          <circle cx="14" cy="14" r="11" stroke={accent} strokeOpacity="0.28" strokeWidth="1.8" />
          <path
            d="M14 3 A11 11 0 0 1 25 14"
            stroke={accent}
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
        <svg className="w-3.5 h-3.5" viewBox="0 0 16 16" fill="none">
          <path
            d="M8 2L13 4.2V8.2C13 11.2 10.9 13.6 8 14.4C5.1 13.6 3 11.2 3 8.2V4.2L8 2Z"
            stroke={accent}
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
        </svg>
      </div>
    );
  }

  if (state === "done") {
    return (
      <div
        className="relative w-7 h-7 rounded-full flex items-center justify-center shrink-0"
        style={{ background: "rgba(52, 211, 153, 0.16)", border: `1.5px solid ${accent}` }}
      >
        <svg className="w-3.5 h-3.5" viewBox="0 0 16 16" fill="none">
          <path
            d="M3.2 8.4L6.5 11.6L12.8 4.8"
            stroke={accent}
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </div>
    );
  }

  if (state === "failed" || state === "aborted") {
    return (
      <div
        className="relative w-7 h-7 rounded-full flex items-center justify-center shrink-0"
        style={{ background: "rgba(251, 113, 133, 0.16)", border: `1.5px solid ${accent}` }}
      >
        <svg className="w-3.5 h-3.5" viewBox="0 0 16 16" fill="none">
          <path
            d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5"
            stroke={accent}
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
      </div>
    );
  }

  // Default: observing / scanning radar sweep
  return (
    <div className="relative w-7 h-7 flex items-center justify-center shrink-0">
      <span
        className="absolute inset-1 rounded-full border phantom-ripple"
        style={{ borderColor: accent }}
      />
      <svg className="absolute inset-0 w-7 h-7 phantom-spin" viewBox="0 0 28 28" fill="none">
        <circle cx="14" cy="14" r="11" stroke={accent} strokeOpacity="0.25" strokeWidth="1.6" />
        <path
          d="M14 3 A11 11 0 0 1 22.8 7.5"
          stroke={accent}
          strokeWidth="2"
          strokeLinecap="round"
        />
      </svg>
      <span className="w-2 h-2 rounded-full" style={{ background: accent }} />
    </div>
  );
}

export default function Hud() {
  const [hud, setHud] = useState<HudState>({
    visible: true,
    goal: "",
    step: 0,
    max_steps: 0,
    status: "Active",
    state: "observing",
  });
  const [cursor, setCursor] = useState<{ x: number; y: number }>({
    x: window.innerWidth / 2,
    y: window.innerHeight / 2,
  });

  const [viewport, setViewport] = useState<{ w: number; h: number }>({
    w: window.innerWidth,
    h: window.innerHeight,
  });

  useEffect(() => {
    const onResize = () => setViewport({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    const u1 = listen<HudState>("phantom://hud", (ev) => {
      setHud((prev) => ({ ...prev, ...ev.payload }));
      setViewport({ w: window.innerWidth, h: window.innerHeight });
    });
    const u2 = listen<CursorPayload>("phantom://cursor", (ev) => {
      const dpr = window.devicePixelRatio || 1;
      setCursor({
        x: ev.payload.x / dpr,
        y: ev.payload.y / dpr,
      });
      if (ev.payload.screen_w > 0 && ev.payload.screen_h > 0) {
        setViewport({
          w: ev.payload.screen_w / dpr,
          h: ev.payload.screen_h / dpr,
        });
      }
    });
    return () => {
      window.removeEventListener("resize", onResize);
      u1.then((f) => f());
      u2.then((f) => f());
    };
  }, []);

  const state = hud.state || "observing";
  const theme = STATE_THEMES[state] ?? STATE_THEMES.observing;
  const isActive =
    state === "observing" || state === "thinking" || state === "verifying" || state === "acting";

  // Cursor-proximity ghost fade: if Phantom's cursor moves near the bottom-right pill on any display,
  // make it ultra-transparent so it never visually obstructs anything being clicked.
  const pillCenterX = viewport.w - 150;
  const pillCenterY = viewport.h - 92;
  const distToPill = Math.hypot(cursor.x - pillCenterX, cursor.y - pillCenterY);
  const pillOpacity = distToPill < 240 ? Math.min(theme.opacity, 0.12) : theme.opacity;

  const stepLabel =
    hud.step > 0
      ? hud.max_steps > 0 && hud.max_steps < 100_000
        ? `#${hud.step}/${hud.max_steps}`
        : `#${hud.step}`
      : "INIT";

  return (
    <div className="fixed inset-0 w-screen h-screen pointer-events-none select-none overflow-hidden">
      {/* Full-screen dark vignette where only the area around the cursor stays bright */}
      <div
        className="absolute inset-0"
        style={{
          background: `
            radial-gradient(
              circle 230px at ${cursor.x}px ${cursor.y}px,
              rgba(0, 0, 0, 0) 0%,
              rgba(4, 6, 14, 0.12) 45%,
              rgba(4, 6, 14, 0.54) 100%
            ),
            radial-gradient(
              ellipse 86% 86% at 50% 50%,
              rgba(0, 0, 0, 0) 56%,
              rgba(2, 4, 10, 0.62) 100%
            )
          `,
        }}
      />

      {/* Subtle perimeter glow indicating Phantom is active */}
      <div
        className="absolute inset-0 transition-shadow duration-300"
        style={{
          boxShadow: `inset 0 0 40px 2px ${theme.aura}`,
        }}
      />

      {/* Compact Bottom-Right Animated Status Pill (auto-transparent while executing & near cursor) */}
      <div
        className="fixed bottom-16 right-5 transition-all duration-300 ease-out"
        style={{
          opacity: pillOpacity,
          transform: state === "acting" ? "scale(0.96)" : "scale(1)",
        }}
      >
        <div
          className="relative overflow-hidden flex items-center gap-2.5 px-3 py-2 rounded-2xl min-w-[215px] max-w-[300px]"
          style={{
            background: "rgba(9, 12, 22, 0.72)",
            backdropFilter: "blur(14px)",
            WebkitBackdropFilter: "blur(14px)",
            border: `1px solid ${theme.border}`,
            boxShadow: theme.glow,
          }}
        >
          {/* Animated shimmer sweep during active states */}
          {isActive && (
            <div
              className="absolute inset-0 pointer-events-none phantom-sheen"
              style={{
                background: `linear-gradient(105deg, transparent 25%, ${theme.sheen} 50%, transparent 75%)`,
              }}
            />
          )}

          <StateGlyph state={state} accent={theme.accent} />

          <div className="min-w-0 flex-1 relative z-10">
            <div className="flex items-center gap-1.5">
              <span
                className="text-[10px] font-bold uppercase tracking-wider"
                style={{ color: theme.accent }}
              >
                {theme.label}
              </span>
              <span className="text-[10px] font-mono text-slate-400/90">{stepLabel}</span>
              <span className="ml-auto text-[9px] font-mono text-slate-500 tracking-wide">
                ESC
              </span>
            </div>
            <p className="text-[11px] text-slate-200/95 truncate leading-tight mt-0.5">
              {hud.status || "Working..."}
            </p>
          </div>

          {/* Live micro equalizer wave when thinking, verifying, or doing */}
          {(state === "thinking" || state === "verifying" || state === "acting") && (
            <div className="flex items-end gap-[2.5px] h-3.5 shrink-0 pl-0.5 relative z-10">
              <span
                className="w-[2.5px] h-full rounded-full origin-bottom phantom-wave-1"
                style={{ background: theme.accent }}
              />
              <span
                className="w-[2.5px] h-full rounded-full origin-bottom phantom-wave-2"
                style={{ background: theme.accent }}
              />
              <span
                className="w-[2.5px] h-full rounded-full origin-bottom phantom-wave-3"
                style={{ background: theme.accent }}
              />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
