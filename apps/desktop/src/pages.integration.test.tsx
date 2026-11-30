// Pages replaced by small stand-ins that use the hooks and the shell the way the screen tasks
// will: a settings change reaches the whole app, and the first-run guide hands over to the games.

import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { useSettings } from "./hooks";
import { useShell } from "./shell/ShellContext";
import { methodsCalled, testStatus, testTransport } from "./test/helpers";

vi.mock("./pages/SettingsPage", () => ({
  SettingsPage: function SettingsPage() {
    const { settings, patch } = useSettings();
    return (
      <div>
        <span data-testid="theme">{settings?.theme}</span>
        <button onClick={() => void patch({ language: "zh-TW", theme: "light" })}>apply</button>
      </div>
    );
  },
}));

vi.mock("./pages/FirstRunPage", () => ({
  FirstRunPage: function FirstRunPage() {
    const shell = useShell();
    return (
      <div>
        <span data-testid="guide">guide ({String(shell.firstRun)})</span>
        <button onClick={shell.completeFirstRun}>done</button>
      </div>
    );
  },
}));

vi.mock("./pages/GamesPage", () => ({
  GamesPage: function GamesPage() {
    const shell = useShell();
    return (
      <div data-testid="page-page.games">
        <button onClick={shell.rerunFirstRun}>again</button>
      </div>
    );
  },
}));

beforeEach(() => {
  window.localStorage.clear();
  window.location.hash = "";
});

describe("screens built on the hooks", () => {
  it("a settings change from a page reaches the language and theme of the whole app", async () => {
    window.location.hash = "#/settings";
    const user = userEvent.setup();
    const transport = testTransport({ settings: { first_run_done: true } });
    render(<App transport={transport} status={testStatus} />);
    await waitFor(() => expect(screen.getByTestId("theme")).toHaveTextContent("auto"));
    expect(screen.getByRole("heading", { name: "FG-Scaler Assistant" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "apply" }));
    expect(await screen.findByRole("heading", { name: "FG-Scaler 助手" })).toBeInTheDocument();
    expect(document.querySelector(".fgsa-root")).toHaveAttribute("data-fgsa-theme", "light");
    expect(screen.getByTestId("theme")).toHaveTextContent("light");
    // the settings were read once for the whole app
    expect(methodsCalled(transport).filter((method) => method === "settings.get")).toHaveLength(1);
  });

  it("opens the first-run guide on the first start and leaves it for the games page", async () => {
    const user = userEvent.setup();
    const transport = testTransport();
    render(<App transport={transport} status={testStatus} />);
    expect(await screen.findByTestId("guide")).toHaveTextContent("guide (true)");
    await user.click(screen.getByRole("button", { name: "done" }));
    expect(await screen.findByTestId("page-page.games")).toBeInTheDocument();
    expect(window.location.hash).toBe("#/games");
    // The flag is kept in the backend's settings, not in the webview's storage.
    await waitFor(() =>
      expect(transport.calls.filter((call) => call.method === "settings.set").map((call) => call.params)).toEqual([
        { first_run_done: true },
      ]),
    );
    expect(window.localStorage.getItem("fgsa.firstRunDone")).toBeNull();
    expect(await transport.call("settings.get", {})).toMatchObject({ first_run_done: true });
  });

  it("does not open the guide again once the settings say it is done", async () => {
    const transport = testTransport({ settings: { first_run_done: true } });
    render(<App transport={transport} status={testStatus} />);
    expect(await screen.findByTestId("page-page.games")).toBeInTheDocument();
    expect(screen.queryByTestId("guide")).not.toBeInTheDocument();
    expect(methodsCalled(transport)).not.toContain("settings.set");
  });

  it("moves the old localStorage flag into the settings once, without showing the guide", async () => {
    window.localStorage.setItem("fgsa.firstRunDone", "1");
    const transport = testTransport();
    render(<App transport={transport} status={testStatus} />);
    expect(await screen.findByTestId("page-page.games")).toBeInTheDocument();
    await waitFor(() => expect(window.localStorage.getItem("fgsa.firstRunDone")).toBeNull());
    expect(screen.queryByTestId("guide")).not.toBeInTheDocument();
    const writes = transport.calls.filter((call) => call.method === "settings.set");
    expect(writes.map((call) => call.params)).toEqual([{ first_run_done: true }]);
    expect(await transport.call("settings.get", {})).toMatchObject({ first_run_done: true });
  });

  it("opens the guide again on request and writes first_run_done=false", async () => {
    const user = userEvent.setup();
    const transport = testTransport({ settings: { first_run_done: true } });
    render(<App transport={transport} status={testStatus} />);
    await user.click(await screen.findByRole("button", { name: "again" }));
    expect(await screen.findByTestId("guide")).toHaveTextContent("guide (true)");
    expect(window.location.hash).toBe("#/first-run");
    await waitFor(() => expect(transport.calls.filter((call) => call.method === "settings.set").map((call) => call.params)).toEqual([{ first_run_done: false }]));
  });
});
