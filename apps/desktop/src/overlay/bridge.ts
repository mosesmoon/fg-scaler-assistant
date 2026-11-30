// The overlay page's side of the commands and events of `src-tauri/src/overlay_window.rs`.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "../platform";
import type { OverlayPayload } from "./lines";

/** What the overlay page needs from the shell. */
export interface OverlayBridge {
  /** The card on display, if there is one. */
  getPayload(): Promise<OverlayPayload | null>;
  /** Calls `handler` when a newer card replaces the one on display; returns the function that stops it. */
  onPayload(handler: (payload: OverlayPayload) => void): Promise<() => void>;
  /** The card is rendered and `height` logical pixels high: size, place and show the window. */
  ready(height: number): Promise<void>;
  /** The countdown is over: close the window. */
  close(): Promise<void>;
}

/** The bridge to the Rust side. */
export const tauriOverlayBridge: OverlayBridge = {
  getPayload: () => invoke<OverlayPayload | null>("overlay_payload"),
  onPayload: (handler) => listen<OverlayPayload>("fgsa://overlay", (event) => handler(event.payload)),
  ready: (height) => invoke("overlay_ready", { height }),
  close: () => invoke("overlay_close"),
};

/** A card to look at when `overlay.html` is opened in a browser (`?demo`). */
export const demoPayload: OverlayPayload = {
  game: "demo",
  title: "Sample Game",
  tone: "normal",
  seconds: 10,
  lines: [
    { concept: "fg", result: "loaded", kind: "mako_loaded", params: { mode: "adaptive", target_fps: 120, max_multiplier: 3 } },
    {
      concept: "sr",
      result: "waiting",
      kind: "upscaler_waiting",
      params: { upscaler: { kind: "fsr", choice: { Fsr4: "lite_lossy" } }, select: "dlss_fsr_or_xess" },
    },
  ],
};

/** A bridge for a browser tab: shows the demo card and ignores the window commands. */
export const demoOverlayBridge: OverlayBridge = {
  getPayload: async () => demoPayload,
  onPayload: async () => () => {},
  ready: async () => {},
  close: async () => {
    console.info("[dev] the overlay window would close now");
  },
};

/** The Tauri bridge inside the app, the demo bridge in a browser. */
export function selectOverlayBridge(): OverlayBridge {
  return isTauri() ? tauriOverlayBridge : demoOverlayBridge;
}
