// What the platform gives the page besides the backend call: the Rust side's status, the file
// manager, the folder picker, the system colour scheme and the overlay test. Outside Tauri (plain `vite dev` in a
// browser) every function has a harmless stand-in so the UI can be developed without Rust.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { api } from "@fgsa/ui";

/** True when the page runs inside the Tauri webview. */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** Why the overlay is not offered (`platform.rs`). */
export type OverlayUnsupportedReason = "native_wayland" | "gamescope" | "no_display";

/** What the platform allows for the game-start overlay. */
export type OverlaySupport =
  | { state: "supported"; xwayland: boolean }
  | { state: "unsupported"; reason: OverlayUnsupportedReason };

/** The main GPU as the Rust side found it (the backend has no method for it). */
export interface GpuInfo {
  vendor: "amd" | "nvidia" | "intel";
  family: "vega" | "rdna1" | "rdna2" | "rdna3" | "rdna35" | "rdna4" | "other" | null;
  name: string;
  apu: boolean;
}

/** The answer of the `app_status` command. */
export interface AppStatus {
  version: string;
  /** Why the backend could not be opened; the page shows it instead of the app. */
  fatal: api.RpcError | null;
  overlay: OverlaySupport;
  overlay_supported: boolean;
  gpu: GpuInfo | null;
  /** The desktop's message language (`zh-TW`); absent outside Tauri, where the browser's is used. */
  locale?: string | null;
}

/** The status outside Tauri: no fatal error, the overlay is not available, no GPU. */
export const devStatus: AppStatus = {
  version: "dev",
  fatal: null,
  overlay: { state: "unsupported", reason: "no_display" },
  overlay_supported: false,
  gpu: { vendor: "amd", family: "rdna3", name: "Radeon RX 7800 XT", apu: false },
};

/** Asks the Rust side for its status; the stand-in outside Tauri. */
export async function getAppStatus(): Promise<AppStatus> {
  if (!isTauri()) return devStatus;
  return invoke<AppStatus>("app_status");
}

/**
 * The URL of a cover image on disk for an `<img src>` (the `asset:` protocol, scoped by the Rust
 * side to the folders the backend reported covers in). `undefined` outside Tauri: the cover
 * component then draws its gradient.
 */
export function coverSrc(path: string | null | undefined): string | undefined {
  if (!path || !isTauri()) return undefined;
  return convertFileSrc(path);
}

/** Opens a folder or a file in the file manager; with `reveal` a file's folder is opened instead. */
export async function openPath(path: string, reveal = false): Promise<void> {
  if (!isTauri()) {
    console.info(`[dev] open ${reveal ? "(reveal) " : ""}${path}`);
    return;
  }
  await invoke("open_path", { path, reveal });
}

/** Options of [`pickFolder`]. */
export interface PickFolderOptions {
  /** The picker window's title. */
  title: string;
  /** Where the picker starts (its nearest existing folder is used); the system default otherwise. */
  startPath?: string | null;
}

/** Whether [`pickFolder`] can show a picker (only inside the desktop shell). */
export function canPickFolder(): boolean {
  return isTauri();
}

/**
 * Lets the user choose a folder with the system's folder picker and returns its path; `null` when
 * the user cancelled, when the picker failed or when the page runs outside the desktop shell.
 * Callers keep a typed path field next to it as the fallback and for pasting.
 */
export async function pickFolder({ title, startPath }: PickFolderOptions): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const picked = await invoke<string | null>("pick_folder", { title, startPath: startPath?.trim() || null });
    return typeof picked === "string" && picked !== "" ? picked : null;
  } catch (error) {
    console.warn("[fgsa] the folder picker failed", error);
    return null;
  }
}

/** The system colour scheme as the window toolkit reports it; `null` when it cannot tell. */
export async function systemTheme(): Promise<"dark" | "light" | null> {
  if (!isTauri()) return null;
  try {
    return await invoke<"dark" | "light" | null>("system_theme");
  } catch {
    return null;
  }
}

/** The answer of `overlay_test`. */
export interface OverlayTestResult {
  shown: boolean;
  reason: string | null;
}

/** Shows a sample game-start card (the settings page's test button). */
export async function overlayTest(): Promise<OverlayTestResult> {
  if (!isTauri()) return { shown: false, reason: "not running in the desktop app" };
  return invoke<OverlayTestResult>("overlay_test");
}
