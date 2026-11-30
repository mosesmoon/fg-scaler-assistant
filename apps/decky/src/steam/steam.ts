// What the panel reads from Steam's own UI. Names come from `@decky/ui` (`Router`, `SteamClient`) as the
// reference plugins use them (`SP/DeckyMultiFrameGen/src/hooks/useSelectedGame.ts`,
// `SP/scaler-assistant/decky/src/index.tsx`).

import { Router } from "@decky/ui";
import type { api } from "@fgsa/ui";

/** Non-Steam shortcuts have 32-bit app ids with the top bit set. */
export const SHORTCUT_FLAG = 0x80000000;

/** Steam hands out shortcut ids both unsigned and as signed 32-bit numbers: this is the unsigned one. */
export function normalizeAppId(appId: number): number {
  return appId >>> 0;
}

export function isShortcutAppId(appId: number): boolean {
  return normalizeAppId(appId) >= SHORTCUT_FLAG;
}

/** The project's game id for a Steam app id (`steam:<appid>` or `shortcut:<appid>`). */
export function steamGameId(appId: number): api.GameId {
  const id = normalizeAppId(appId);
  return isShortcutAppId(id) ? `shortcut:${id}` : `steam:${id}`;
}

/** The Steam app id a `steam:` or `shortcut:` game id stands for. */
export function steamAppIdOf(id: api.GameId): number | null {
  const match = /^(?:steam|shortcut):(\d+)$/.exec(id);
  return match?.[1] === undefined ? null : Number(match[1]);
}

/** The game Steam says is running now. */
export interface RunningApp {
  appId: number;
  name: string | null;
}

interface RouterLike {
  MainRunningApp?: { appid?: number; display_name?: string } | null;
  WindowStore?: {
    GamepadUIMainWindowInstance?: { m_history?: { location?: { pathname?: string } } };
  };
}

const LIBRARY_APP = /\/library\/app\/(\d+)/;

/** The running game (Steam's `MainRunningApp`), or `null`. */
export function readRunningApp(router: RouterLike = Router as unknown as RouterLike): RunningApp | null {
  const app = router.MainRunningApp;
  if (!app || typeof app.appid !== "number") return null;
  return { appId: normalizeAppId(app.appid), name: app.display_name ?? null };
}

/** The app whose page is open in the library (read from the main window's router history), or `null`. */
export function readLibraryAppId(router: RouterLike = Router as unknown as RouterLike): number | null {
  const path = router.WindowStore?.GamepadUIMainWindowInstance?.m_history?.location?.pathname ?? "";
  const match = LIBRARY_APP.exec(path);
  return match?.[1] === undefined ? null : normalizeAppId(Number(match[1]));
}

/** Steam's current UI language name (`english`, `tchinese`, ...), or `null` when Steam cannot say. */
export async function readSteamLanguage(): Promise<string | null> {
  try {
    const language = await SteamClient.Settings.GetCurrentLanguage();
    return typeof language === "string" ? language : null;
  } catch {
    return null;
  }
}

/** Steam's language names that are Traditional Chinese; everything else is shown in English. */
export function languageFromSteam(name: string | null): "zh-TW" | "en" {
  return name === "tchinese" ? "zh-TW" : "en";
}

/** A running app lifetime notification (`SteamClient.GameSessions.RegisterForAppLifetimeNotifications`). */
export interface AppLifetime {
  appId: number;
  running: boolean;
}

/** Calls `handler` when a game starts or stops; returns the function that stops listening. */
export function watchAppLifetime(handler: (event: AppLifetime) => void): () => void {
  try {
    const registration = SteamClient.GameSessions.RegisterForAppLifetimeNotifications((notification) => {
      handler({ appId: normalizeAppId(notification.unAppID), running: notification.bRunning });
    });
    return () => registration.unregister();
  } catch {
    return () => undefined;
  }
}
