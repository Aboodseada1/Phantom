import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { HudState } from "./types";

interface CursorPayload {
  x: number;
  y: number;
  screen_w: number;
  screen_h: number;
}

const EDGE_AURA: Record<string, string> = {
  observing: "rgba(56, 189, 248, 0.24)",
  thinking: "rgba(139, 92, 246, 0.28)",
  acting: "rgba(245, 158, 11, 0.30)",
  done: "rgba(34, 197, 94, 0.36)",
  failed: "rgba(244, 63, 94, 0.36)",
  aborted: "rgba(244, 63, 94, 0.36)",
};

export default function Hud() {
  const [state, setState] = useState<string>("observing");
  const [cursor, setCursor] = useState<{ x: number; y: number }>({
    x: window.innerWidth / 2,
    y: window.innerHeight / 2,
  });

  useEffect(() => {
    const u1 = listen<HudState>("phantom://hud", (ev) => {
      setState(ev.payload.state || "observing");
    });
    const u2 = listen<CursorPayload>("phantom://cursor", (ev) => {
      const dpr = window.devicePixelRatio || 1;
      setCursor({
        x: ev.payload.x / dpr,
        y: ev.payload.y / dpr,
      });
    });
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
    };
  }, []);

  const aura = EDGE_AURA[state] ?? EDGE_AURA.observing;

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
          boxShadow: `inset 0 0 40px 2px ${aura}`,
        }}
      />
    </div>
  );
}
