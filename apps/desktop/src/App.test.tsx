import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { App } from "./App";
import type { DevOptions } from "./dev-fixture";
import { methodsCalled, testStatus, testTransport as devTransport } from "./test/helpers";

/** A transport whose settings say the first-run guide is done (what these tests are not about). */
function testTransport(options: DevOptions = {}) {
  return devTransport({ ...options, settings: { first_run_done: true, ...options.settings } });
}

beforeEach(() => {
  window.localStorage.clear();
  window.location.hash = "";
});

async function shown(transport = testTransport(), status = testStatus) {
  render(<App transport={transport} status={status} />);
  // the shell is up once the start-up scan has finished
  await waitFor(() => expect(methodsCalled(transport)).toContain("mako.sync"));
  await screen.findByRole("navigation");
  return transport;
}

describe("the app shell", () => {
  it("shows the brand, the four tabs and the games page first", async () => {
    await shown();
    expect(screen.getByRole("heading", { name: "FG-Scaler Assistant" })).toBeInTheDocument();
    const tabs = within(screen.getByRole("tablist")).getAllByRole("tab");
    expect(tabs).toHaveLength(4);
    for (const name of [/Games/, /Updates/, /Tools/, /Settings/]) expect(screen.getByRole("tab", { name })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Games/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("page-page.games")).toBeInTheDocument();
  });

  it("follows the desktop's message language when no language is saved, and the saved one when there is", async () => {
    // jsdom reports en-US, as the webview does when LC_CTYPE is English on a Chinese desktop
    await shown(testTransport(), { ...testStatus, locale: "zh-TW" });
    expect(screen.getByRole("tab", { name: /遊戲/ })).toBeInTheDocument();
    expect(window.localStorage.getItem("fgsa.systemLanguage")).toBe("zh-TW");
    cleanup();
    await shown(testTransport({ settings: { language: "en" } }), { ...testStatus, locale: "zh-TW" });
    expect(screen.getByRole("tab", { name: /Games/ })).toBeInTheDocument();
  });

  it("runs settings, scan and sync in order at start", async () => {
    const transport = await shown();
    expect(methodsCalled(transport).filter((method) => ["settings.get", "games.scan", "mako.sync"].includes(method))).toEqual([
      "settings.get",
      "games.scan",
      "mako.sync",
    ]);
  });

  it("navigates between the tabs and keeps the route in the hash", async () => {
    const user = userEvent.setup();
    await shown();
    await user.click(screen.getByRole("tab", { name: /Tools/ }));
    expect(window.location.hash).toBe("#/tools");
    expect(await screen.findByTestId("page-page.tools")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Tools/ })).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("tab", { name: /Settings/ }));
    expect(await screen.findByTestId("page-page.settings")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /Updates/ }));
    expect(await screen.findByTestId("page-page.updates")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /Games/ }));
    expect(await screen.findByTestId("page-page.games")).toBeInTheDocument();
  });

  it("follows the hash when it changes from outside", async () => {
    await shown();
    act(() => {
      window.location.hash = "#/settings";
    });
    expect(await screen.findByTestId("page-page.settings")).toBeInTheDocument();
  });

  it("shows the launchers that were found, the GPU and the rescan button", async () => {
    await shown();
    const pill = screen.getByRole("group", { name: "Launcher write status" });
    expect(pill).toHaveTextContent("Steam");
    expect(pill).toHaveTextContent("Heroic");
    expect(pill).toHaveTextContent("Lutris");
    expect(screen.getByText("Radeon RX 7800 XT")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Rescan games" })).toBeEnabled();
  });

  it("shows each launcher's running state and write mode from launch.launchers", async () => {
    const transport = testTransport();
    transport.handlers["launch.launchers"] = () => [
      { launcher: "steam", found: true, flatpak: false, running: true, write_mode: "live", games: 2 },
      { launcher: "heroic", found: true, flatpak: false, running: true, write_mode: "must_close", games: 1 },
      { launcher: "lutris", found: false, flatpak: false, running: false, write_mode: "not_applicable", games: 0 },
    ];
    await shown(transport);
    const pill = await screen.findByRole("group", { name: "Launcher write status" });
    await waitFor(() => expect(pill).toHaveTextContent("Heroic: must be closed to write"));
    expect(pill).toHaveTextContent("Steam: live writes");
    expect(pill).not.toHaveTextContent("Lutris");
    expect(pill.querySelectorAll(".fgsa-pill__dot--ok")).toHaveLength(2);
    expect(methodsCalled(transport)).toContain("launch.launchers");
  });

  it("falls back to the scan summary for the pills when launch.launchers fails", async () => {
    const transport = testTransport();
    transport.handlers["launch.launchers"] = () => {
      throw api.makeRpcError("internal", {});
    };
    await shown(transport);
    await waitFor(() => expect(methodsCalled(transport)).toContain("launch.launchers"));
    const pill = screen.getByRole("group", { name: "Launcher write status" });
    expect(pill).toHaveTextContent("Steam");
    expect(pill).toHaveTextContent("Lutris");
  });

  it("reads the GPU label from app.gpu and keeps app_status as the fallback", async () => {
    const transport = testTransport();
    transport.handlers["app.gpu"] = () => ({
      gpus: [],
      main: { vendor: "amd", family: "rdna4", name: "Radeon RX 9070 XT", apu: false, fsr4_pack: null },
    });
    await shown(transport);
    expect(await screen.findByText("Radeon RX 9070 XT")).toBeInTheDocument();
    expect(screen.queryByText("Radeon RX 7800 XT")).not.toBeInTheDocument();
    cleanup();

    const broken = testTransport();
    broken.handlers["app.gpu"] = () => {
      throw api.makeRpcError("internal", {});
    };
    await shown(broken);
    await waitFor(() => expect(methodsCalled(broken)).toContain("app.gpu"));
    expect(screen.getByText("Radeon RX 7800 XT")).toBeInTheDocument();
  });

  it("rescans (scan, then sync) from the button", async () => {
    const user = userEvent.setup();
    const transport = await shown();
    await user.click(screen.getByRole("button", { name: "Rescan games" }));
    await waitFor(() => expect(methodsCalled(transport).filter((method) => method === "mako.sync")).toHaveLength(2));
    const calls = methodsCalled(transport).filter((method) => ["games.scan", "mako.sync"].includes(method));
    expect(calls).toEqual(["games.scan", "mako.sync", "games.scan", "mako.sync"]);
  });

  it("shows Update all with the count of components and games, and opens the updates page with it", async () => {
    const user = userEvent.setup();
    await shown();
    // the fixture has one store component, MAKO Renderer and one game with an update (counted as
    // the components page counts them)
    const button = await screen.findByRole("button", { name: /Update all \(3\)/ });
    expect(screen.getByRole("tab", { name: /Updates/ })).toHaveTextContent("3");
    await user.click(button);
    expect(window.location.hash).toBe("#/updates?action=update-all");
    expect(await screen.findByTestId("page-page.updates")).toBeInTheDocument();
  });

  it("hides Update all when nothing can be updated", async () => {
    const transport = testTransport();
    transport.handlers["components.status"] = () => [];
    transport.handlers["games.list"] = () => [];
    const mako = transport.handlers["mako.status"] as () => api.ResultOf<"mako.status">;
    transport.handlers["mako.status"] = () => ({ ...mako(), update: { kind: "up_to_date" } });
    await shown(transport);
    await waitFor(() => expect(methodsCalled(transport)).toContain("components.status"));
    expect(screen.queryByRole("button", { name: /Update all/ })).not.toBeInTheDocument();
  });

  it("collects log events in the activity drawer", async () => {
    const user = userEvent.setup();
    const transport = await shown();
    const drawer = screen.getByRole("region", { name: "Activity" });
    expect(drawer).toHaveTextContent("No activity yet");
    act(() => transport.emit({ type: "log", level: "info", key: "log.scaler.apply.ok", params: { game: "steam:910001" } }));
    // collapsed, the drawer shows the last entry
    await waitFor(() => expect(drawer).toHaveTextContent("Upscaling changed"));
    expect(drawer).toHaveTextContent("Thornveil Crown");
    act(() => transport.emit({ type: "log", level: "error", key: "log.mako.enable.failed", params: { game: "steam:910002", code: "game_running" } }));
    await user.click(within(drawer).getByRole("button", { name: "Show activity" }));
    const list = within(drawer).getByRole("list", { name: "Activity" });
    const entries = within(list).getAllByRole("listitem");
    expect(entries).toHaveLength(2);
    expect(entries[0]).toHaveTextContent("Upscaling changed");
    expect(entries[1]).toHaveTextContent("Turning MAKO on failed");
    expect(entries[1]).toHaveTextContent("Chromeline 2099");
    expect(entries[1]).toHaveTextContent("game_running");
  });

  it("shows the scan progress bar while scanning", async () => {
    const transport = testTransport({ scanDelayMs: 50 });
    render(<App transport={transport} status={testStatus} />);
    expect(await screen.findByRole("progressbar")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("progressbar")).not.toBeInTheDocument());
  });

  it("shows a warning with a retry when the scan fails", async () => {
    const user = userEvent.setup();
    const transport = testTransport();
    transport.handlers["games.scan"] = () => {
      throw api.makeRpcError("steam_not_found", {});
    };
    render(<App transport={transport} status={testStatus} />);
    await screen.findByText("Steam was not found.");
    transport.handlers["games.scan"] = testTransport().handlers["games.scan"]!;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(screen.queryByText("Steam was not found.")).not.toBeInTheDocument());
  });
});

describe("theme and language from the saved settings", () => {
  it("speaks Traditional Chinese and applies the saved theme", async () => {
    const transport = testTransport({ settings: { language: "zh-TW", theme: "light" } });
    await shown(transport);
    expect(await screen.findByRole("tab", { name: /^遊戲/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /元件與更新/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "FG-Scaler 助手" })).toBeInTheDocument();
    expect(document.querySelector(".fgsa-root")).toHaveAttribute("data-fgsa-theme", "light");
    expect(document.documentElement.lang).toBe("zh-TW");
    expect(window.localStorage.getItem("fgsa.language")).toBe("zh-TW");
  });
});

describe("a backend that could not be opened", () => {
  it("shows the fatal error instead of the app and calls nothing", async () => {
    const transport = testTransport();
    const fatal = api.makeRpcError("steam_not_found", {}, "no such folder");
    render(<App transport={transport} status={{ ...testStatus, fatal }} />);
    expect(await screen.findByText("The app could not start")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("no such folder");
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
    expect(transport.calls).toHaveLength(0);
  });

  it("shows the fatal screen with a retry when the settings cannot be read", async () => {
    const user = userEvent.setup();
    const transport = testTransport();
    const settings = transport.handlers["settings.get"]!;
    let broken = true;
    transport.handlers["settings.get"] = (params) => {
      if (broken) throw api.makeRpcError("state_error", {});
      return settings(params);
    };
    render(<App transport={transport} status={testStatus} />);
    expect(await screen.findByText("The app could not start")).toBeInTheDocument();
    broken = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("navigation")).toBeInTheDocument();
  });
});
