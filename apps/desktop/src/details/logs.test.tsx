import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { LogsPanel } from "../panels/LogsPanel";
import { logTiming } from "./LogView";
import { helixGame, noFolderGame, plainGame } from "./devGames";
import { clientWrapper } from "../test/helpers";
import { gameOf, handle, paramsOf, renderPanel, transportFor } from "./testkit";

beforeEach(() => {
  logTiming.refreshMs = 20;
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe("the logs panel", () => {
  it("shows the end of the log that exists, with its path", async () => {
    renderPanel(LogsPanel, gameOf(plainGame.id));
    expect(await screen.findByText(/OptiScaler v0.7.9/)).toBeInTheDocument();
    expect(screen.getByTestId("logs-path")).toHaveTextContent("/OptiScaler.log");
    // Only one log exists for this game: a heading, not a selector.
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.getByRole("heading", { name: "OptiScaler.log" })).toBeInTheDocument();
    expect(screen.queryByTestId("logs-truncated")).toBeNull();
  });

  it("lets the user choose between OptiScaler.log and helixsr.log, with a typed summary of the HelixSR log", async () => {
    renderPanel(LogsPanel, gameOf(helixGame.id));
    const u = userEvent.setup();
    // The game uses HelixSR: its log is the first one shown.
    expect(await screen.findByText(/HelixSR 3.4.1 starting/)).toBeInTheDocument();
    const summary = screen.getByTestId("logs-summary");
    expect(summary).toHaveTextContent("HelixSR 3.4.1");
    expect(summary).toHaveTextContent("Wave size 32");
    expect(summary).toHaveTextContent("3 problem lines");
    expect(within(summary).getAllByRole("listitem")).toHaveLength(3);
    // Problem lines are marked in the text too, in words for screen readers.
    const text = screen.getByLabelText("Text of helixsr.log");
    expect(text.querySelectorAll(".is-problem").length).toBeGreaterThanOrEqual(3);
    expect(within(text).getAllByText(/Problem line:/).length).toBeGreaterThanOrEqual(3);
    expect(screen.getByTestId("logs-truncated")).toHaveTextContent("Truncated: showing the last 1 KiB of the file.");

    await u.click(screen.getByRole("radio", { name: "OptiScaler.log" }));
    expect(await screen.findByText(/OptiScaler v0.7.9/)).toBeInTheDocument();
    expect(screen.queryByTestId("logs-summary")).toBeNull();
    expect(screen.queryByTestId("logs-truncated")).toBeNull();
    await u.click(screen.getByRole("radio", { name: "helixsr.log" }));
    expect(await screen.findByText(/HelixSR 3.4.1 starting/)).toBeInTheDocument();
  });

  it("shows what the backend's typed summary says, not what the text seems to say", async () => {
    const transport = transportFor();
    handle(transport, "scaler.log", ({ which }) =>
      which === "helix_sr"
        ? { path: "/g/helixsr.log", text: "HelixSR 9.9.9 starting\nwave size: network kernels wave32\nerror in the text\n", truncated: false, summary: { version: "3.4.2", wave_size: 64, wave_line: "", problems: [] } }
        : null,
    );
    renderPanel(LogsPanel, gameOf(helixGame.id), { transport });
    const summary = await screen.findByTestId("logs-summary");
    expect(summary).toHaveTextContent("HelixSR 3.4.2");
    expect(summary).toHaveTextContent("Wave size 64");
    expect(summary).toHaveTextContent("No problem lines");
    expect(screen.getByLabelText("Text of helixsr.log").querySelectorAll(".is-problem")).toHaveLength(0);
  });

  it("is reachable by keyboard: arrow keys change the log, the buttons are in the tab order", async () => {
    renderPanel(LogsPanel, gameOf(helixGame.id));
    const u = userEvent.setup();
    await screen.findByText(/HelixSR 3.4.1 starting/);
    screen.getByRole("radio", { name: "helixsr.log" }).focus();
    await u.keyboard("{ArrowLeft}");
    expect(await screen.findByText(/OptiScaler v0.7.9/)).toBeInTheDocument();
    await u.tab();
    expect(screen.getByRole("button", { name: "Refresh" })).toHaveFocus();
    await u.tab();
    expect(screen.getByRole("button", { name: "Copy" })).toHaveFocus();
    await u.tab();
    expect(screen.getByRole("button", { name: "Open file location" })).toHaveFocus();
  });

  it("reads the log again on refresh", async () => {
    const game = gameOf(plainGame.id);
    const transport = transportFor();
    let version = 1;
    handle(transport, "scaler.log", ({ which }) =>
      which === "opti_scaler" ? { path: "/g/OptiScaler.log", text: `version ${version}\n`, truncated: false } : null,
    );
    renderPanel(LogsPanel, game, { transport });
    const u = userEvent.setup();
    expect(await screen.findByText("version 1")).toBeInTheDocument();
    version = 2;
    await u.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("version 2")).toBeInTheDocument();
  });

  it("copies the text and opens the file's location", async () => {
    const u = userEvent.setup();
    const write = vi.spyOn(navigator.clipboard, "writeText");
    const info = vi.spyOn(console, "info").mockImplementation(() => undefined);
    renderPanel(LogsPanel, gameOf(plainGame.id));
    await screen.findByText(/OptiScaler v0.7.9/);
    await u.click(screen.getByRole("button", { name: "Copy" }));
    await waitFor(() => expect(write).toHaveBeenCalledWith(expect.stringContaining("OptiScaler v0.7.9")));
    expect(await screen.findByRole("button", { name: "Copied" })).toBeInTheDocument();
    await u.click(screen.getByRole("button", { name: "Open file location" }));
    expect(info).toHaveBeenCalledWith(expect.stringContaining("(reveal)"));
  });

  it("explains that the game has to be started once when no log exists yet", async () => {
    const { transport } = renderPanel(LogsPanel, gameOf(noFolderGame.id));
    expect(await screen.findByTestId("logs-empty")).toHaveTextContent("Start the game once");
    expect(screen.getByRole("heading", { name: "No log yet" })).toBeInTheDocument();
    // Refresh asks again.
    const before = paramsOf(transport, "scaler.log").length;
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(paramsOf(transport, "scaler.log").length).toBeGreaterThan(before));
  });

  it("shows an error when the logs cannot be read", async () => {
    const transport = transportFor();
    handle(transport, "scaler.log", () => {
      throw api.makeRpcError("game_unavailable", { game: "x" });
    });
    renderPanel(LogsPanel, gameOf(plainGame.id), { transport });
    expect(await screen.findByText("The game is unavailable (its library is offline or it is not installed).")).toBeInTheDocument();
  });

  it("shows a loading state first", async () => {
    const transport = transportFor();
    handle(transport, "scaler.log", () => new Promise(() => undefined));
    renderPanel(LogsPanel, gameOf(plainGame.id), { transport });
    expect(await screen.findByText("Loading")).toBeInTheDocument();
  });

  it("keeps the end of a growing log in view", async () => {
    const transport = transportFor();
    let lines = 3;
    handle(transport, "scaler.log", ({ which }) =>
      which === "opti_scaler" ? { path: "/g/OptiScaler.log", text: Array.from({ length: lines }, (_, i) => `line ${i + 1}`).join("\n"), truncated: false } : null,
    );
    const game = gameOf(plainGame.id);
    renderPanel(LogsPanel, game, { transport });
    expect(await screen.findByText("line 3")).toBeInTheDocument();
    lines = 5;
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("line 5")).toBeInTheDocument();
  });
});

describe("refreshing a running game's log", () => {
  it("reads again every few seconds while the game runs", async () => {
    const { transport } = renderPanel(LogsPanel, gameOf(helixGame.id));
    await screen.findByText(/HelixSR 3.4.1 starting/);
    const first = paramsOf(transport, "scaler.log").length;
    await waitFor(() => expect(paramsOf(transport, "scaler.log").length).toBeGreaterThan(first + 2));
    expect(screen.getByText(/refreshes every few seconds/)).toBeInTheDocument();
    // The new lines of the running game show up.
    await waitFor(() => expect(screen.getByLabelText("Text of helixsr.log").textContent).toMatch(/frame 12[6-9]\d|frame 1[3-9]\d\d/));
  });

  it("does not read again for a game that is not running", async () => {
    const game = gameOf(plainGame.id);
    const { transport } = renderPanel(LogsPanel, game);
    await screen.findByText(/OptiScaler v0.7.9/);
    const first = paramsOf(transport, "scaler.log").length;
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 120));
    });
    expect(paramsOf(transport, "scaler.log")).toHaveLength(first);
    expect(screen.queryByText(/refreshes every few seconds/)).toBeNull();
  });

  it("stops while the tab is hidden and goes on when it is shown again", async () => {
    const transport = transportFor();
    const Wrapper = clientWrapper(transport);
    const game = gameOf(helixGame.id);
    const tree = (hidden: boolean) => (
      <Wrapper>
        <div hidden={hidden}>
          <LogsPanel game={game} onChanged={() => undefined} />
        </div>
      </Wrapper>
    );
    const view = render(tree(false));
    await screen.findByText(/HelixSR 3.4.1 starting/);
    view.rerender(tree(true));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 60));
    });
    const hiddenCount = paramsOf(transport, "scaler.log").length;
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    expect(paramsOf(transport, "scaler.log")).toHaveLength(hiddenCount);
    view.rerender(tree(false));
    await waitFor(() => expect(paramsOf(transport, "scaler.log").length).toBeGreaterThan(hiddenCount));
  });
});

describe("languages", () => {
  it.each(["en", "zh-TW"] as const)("renders without a missing message key in %s", async (language) => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const { container } = renderPanel(LogsPanel, gameOf(helixGame.id), { language });
    await screen.findByTestId("logs-summary");
    expect(container.textContent).not.toMatch(/\b(details|logs|action)\.[A-Za-z_]+/);
    if (language === "zh-TW") {
      expect(screen.getByRole("button", { name: "重新整理" })).toBeInTheDocument();
      expect(screen.getByTestId("logs-truncated")).toHaveTextContent("已截斷");
    }
    expect(warn).not.toHaveBeenCalled();
  });

  it("renders the empty state in Traditional Chinese", async () => {
    renderPanel(LogsPanel, gameOf(noFolderGame.id), { language: "zh-TW" });
    expect(await screen.findByRole("heading", { name: "還沒有記錄檔" })).toBeInTheDocument();
  });
});
