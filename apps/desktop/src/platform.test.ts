import { afterEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, convertFileSrc: (path: string) => `asset://${path}` }));

import { canPickFolder, pickFolder } from "./platform";

function inShell(on: boolean) {
  if (on) (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  else delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
}

afterEach(() => {
  inShell(false);
  invoke.mockReset();
  vi.restoreAllMocks();
});

describe("pickFolder", () => {
  it("returns null outside the desktop shell without calling it", async () => {
    expect(canPickFolder()).toBe(false);
    expect(await pickFolder({ title: "Choose" })).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("asks the shell's pick_folder command with the title and start folder", async () => {
    inShell(true);
    invoke.mockResolvedValueOnce("/home/player/Games");
    expect(canPickFolder()).toBe(true);
    expect(await pickFolder({ title: "Choose a folder", startPath: " /home/player " })).toBe("/home/player/Games");
    expect(invoke).toHaveBeenCalledWith("pick_folder", { title: "Choose a folder", startPath: "/home/player" });
  });

  it("returns null when the user cancels or the picker fails", async () => {
    inShell(true);
    vi.spyOn(console, "warn").mockImplementation(() => {});
    invoke.mockResolvedValueOnce(null);
    expect(await pickFolder({ title: "Choose", startPath: null })).toBeNull();
    expect(invoke).toHaveBeenLastCalledWith("pick_folder", { title: "Choose", startPath: null });
    invoke.mockRejectedValueOnce(new Error("no portal"));
    expect(await pickFolder({ title: "Choose" })).toBeNull();
  });
});
