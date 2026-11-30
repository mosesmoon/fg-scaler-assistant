import { describe, expect, it, vi } from "vitest";
import { isShortcutAppId, languageFromSteam, normalizeAppId, readLibraryAppId, readRunningApp, readSteamLanguage, steamAppIdOf, steamGameId, watchAppLifetime } from "./steam";

describe("Steam app ids", () => {
  it("maps ordinary apps to steam:<id> and shortcuts (top bit set) to shortcut:<id>", () => {
    expect(steamGameId(1245620)).toBe("steam:1245620");
    expect(steamGameId(0x80000001)).toBe("shortcut:2147483649");
    expect(isShortcutAppId(0x7fffffff)).toBe(false);
    expect(isShortcutAppId(0x80000000)).toBe(true);
  });

  it("reads a signed 32-bit shortcut id as the unsigned one", () => {
    expect(normalizeAppId(-2147483647)).toBe(2147483649);
    expect(steamGameId(-2147483647)).toBe("shortcut:2147483649");
  });

  it("goes back from a game id to the app id", () => {
    expect(steamAppIdOf("steam:42")).toBe(42);
    expect(steamAppIdOf("shortcut:2147483649")).toBe(2147483649);
    expect(steamAppIdOf("heroic:legendary:x")).toBeNull();
  });
});

describe("what is read from Steam's router", () => {
  it("reads the running app", () => {
    expect(readRunningApp({ MainRunningApp: { appid: 10, display_name: "Ten" } })).toEqual({ appId: 10, name: "Ten" });
    expect(readRunningApp({ MainRunningApp: undefined })).toBeNull();
    expect(readRunningApp({})).toBeNull();
  });

  it("reads the app whose library page is open", () => {
    const at = (pathname: string) => ({ WindowStore: { GamepadUIMainWindowInstance: { m_history: { location: { pathname } } } } });
    expect(readLibraryAppId(at("/library/app/1245620"))).toBe(1245620);
    expect(readLibraryAppId(at("/library/app/1245620/achievements"))).toBe(1245620);
    expect(readLibraryAppId(at("/library/home"))).toBeNull();
    expect(readLibraryAppId({})).toBeNull();
  });
});

describe("Steam's language", () => {
  it("is Traditional Chinese only for tchinese", () => {
    expect(languageFromSteam("tchinese")).toBe("zh-TW");
    expect(languageFromSteam("schinese")).toBe("en");
    expect(languageFromSteam("english")).toBe("en");
    expect(languageFromSteam(null)).toBe("en");
  });

  it("is read through SteamClient.Settings", async () => {
    (globalThis as { SteamClient?: unknown }).SteamClient = { Settings: { GetCurrentLanguage: async () => "tchinese" } };
    expect(await readSteamLanguage()).toBe("tchinese");
    (globalThis as { SteamClient?: unknown }).SteamClient = { Settings: { GetCurrentLanguage: async () => { throw new Error("older Steam"); } } };
    expect(await readSteamLanguage()).toBeNull();
  });
});

describe("app lifetime notifications", () => {
  it("passes the unsigned app id and the running flag and can be stopped", () => {
    const unregister = vi.fn();
    let callback: (n: { unAppID: number; bRunning: boolean }) => void = () => undefined;
    (globalThis as { SteamClient?: unknown }).SteamClient = {
      GameSessions: { RegisterForAppLifetimeNotifications: (cb: typeof callback) => { callback = cb; return { unregister }; } },
    };
    const seen: Array<{ appId: number; running: boolean }> = [];
    const stop = watchAppLifetime((event) => seen.push(event));
    callback({ unAppID: -2147483647, bRunning: true });
    callback({ unAppID: 7, bRunning: false });
    expect(seen).toEqual([{ appId: 2147483649, running: true }, { appId: 7, running: false }]);
    stop();
    expect(unregister).toHaveBeenCalled();
  });

  it("does nothing when Steam has no such API", () => {
    expect(() => watchAppLifetime(() => undefined)()).not.toThrow();
  });
});
