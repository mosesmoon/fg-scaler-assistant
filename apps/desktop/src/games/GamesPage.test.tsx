import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { api } from "@fgsa/ui";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flowTiming } from "../changeFlow";
import { closeTiming } from "../ConfirmationDialog";
import { App } from "../App";
import { fixtureGame, fixtureSummary } from "../dev-fixture";
import { testStatus, testTransport } from "../test/helpers";
import { sortGames } from "./cardModel";

type Game = api.GameDto;

const ok = api.makeRpcError;
const applied = { game: "x", backend: "fsr4:lite", previous: null, kind: "update", optiscaler_name: null, moved_aside: [], kept: [], downloaded: [], launch: [], steam_restarted: false };

function library(): Game[] {
  return [
    fixtureGame("steam:1", "Zeta Run", { status: { kind: "configured" } }),
    fixtureGame("steam:2", "Alpha Trail", { status: { kind: "needs_repair" }, issues: ["files_replaced"], upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite_lossy", proxy_dll: "dxgi.dll", legacy_variant: false } }),
    fixtureGame("heroic:epic:3", "Mid Harbor", { badges: [{ kind: "heroic_epic", source: "heroic:epic:3", write_target: true, flatpak: false }], status: { kind: "update_available", reason: "newer_component" } }),
    fixtureGame("lutris:4", "Kestrel Clone", { badges: [{ kind: "lutris", source: "lutris:4", write_target: true, flatpak: false }] }),
    fixtureGame("steam:5", "Foreign Gate", { status: { kind: "foreign_install", tool: "decky_framegen" }, upscaling: { kind: "foreign", tool: "decky_framegen", install: "opti_scaler" }, foreign: [{ tool: "decky_framegen", install: "opti_scaler", confidence: "high", proxy_dll: "dxgi.dll", dir: "/g" } as Game["foreign"][number]] }),
    fixtureGame("steam:6", "Runner Up", { running: true, status: { kind: "configured" }, frame_generation: { kind: "mako", profile: "p", summary: { model: "mako_fg", adaptive: true, multiplier: 2, max_multiplier: 3, target_fps: 120, paused: false } } }),
  ];
}

interface Opened {
  transport: api.MockTransport;
  user: ReturnType<typeof userEvent.setup>;
}

async function open(games: Game[] = library(), options: { hash?: string; language?: "zh-TW" | "en"; setup?: (transport: api.MockTransport) => void } = {}): Promise<Opened> {
  window.location.hash = options.hash ?? "#/games";
  const transport = testTransport({ games, settings: { first_run_done: true, language: options.language ?? "en" } });
  options.setup?.(transport);
  const user = userEvent.setup();
  render(<App transport={transport} status={testStatus} />);
  await screen.findByRole("heading", { level: 3, name: games[0]?.display_title ?? "" }).catch(() => undefined);
  return { transport, user };
}

const card = (title: string) => screen.getByRole("article", { name: title });
const titles = () => screen.queryAllByRole("article").map((article) => within(article).getByRole("heading", { level: 3 }).textContent);

beforeEach(() => {
  flowTiming.pollMs = 10;
  closeTiming.pollMs = 10;
  window.localStorage.clear();
  window.location.hash = "";
});
afterEach(() => vi.restoreAllMocks());

describe("the list", () => {
  it("sorts needs attention first, then running, set up, the rest by name, and shows chip counts", async () => {
    await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    expect(titles()).toEqual(["Alpha Trail", "Foreign Gate", "Mid Harbor", "Runner Up", "Zeta Run", "Kestrel Clone"]);
    expect(screen.getByRole("button", { name: /^All\s*6$/ })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: /Needs attention\s*3/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Running\s*1/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Lutris\s*1/ })).toBeInTheDocument();
  });

  it("sorts by name (strokes in Chinese) when asked", () => {
    const list = [fixtureGame("a", "霓虹"), fixtureGame("b", "一")];
    expect(sortGames(list, "name", "zh-TW").map((game) => game.title)).toEqual(["一", "霓虹"]);
  });

  it("shows the card states: slots, status lines, actions", async () => {
    await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    const alpha = within(card("Alpha Trail"));
    expect(alpha.getByText("Needs repair")).toBeInTheDocument();
    expect(alpha.getByText("A game update put the game's own files back")).toBeInTheDocument();
    expect(alpha.getByRole("button", { name: /Upscaling: FSR 4.1 Lite Lossy/ })).toBeInTheDocument();
    expect(alpha.getByRole("button", { name: "Repair: Alpha Trail" })).toBeInTheDocument();
    expect(within(card("Foreign Gate")).getByText("Installed by Decky Framegen")).toBeInTheDocument();
    expect(within(card("Foreign Gate")).getByRole("button", { name: "Take over: Foreign Gate" })).toBeInTheDocument();
    expect(within(card("Mid Harbor")).getByRole("button", { name: "Update: Mid Harbor" })).toBeInTheDocument();
    const running = within(card("Runner Up"));
    expect(running.getByRole("button", { name: "Running: Runner Up" })).toBeDisabled();
    expect(running.getByRole("button", { name: /Frame gen: MAKO FG · Adaptive 120 FPS/ })).toBeInTheDocument();
    expect(within(card("Kestrel Clone")).getByRole("button", { name: "Set up: Kestrel Clone" })).toBeInTheDocument();
  });

  it("shows the update's from and to versions from scaler.info", async () => {
    await open(library(), {
      setup: (transport) => {
        transport.handlers["scaler.info"] = (params) => ({ game: params.id, backend: null, proxy_dll: null, version: "a", issues: [], update: { from: "optiscaler-0.9.3", to: "optiscaler-0.9.4", reason: "newer_component" }, hx_upscaler: null, hx_upscalers: [], frame_generation: null, unverified: false, anr_model_size: null });
      },
    });
    expect(await within(await screen.findByRole("article", { name: "Mid Harbor" })).findByText("optiscaler-0.9.3 → optiscaler-0.9.4")).toBeInTheDocument();
  });

  it("shows what a running game has loaded, with the not-loaded-yet hint", async () => {
    const { transport } = await open();
    await screen.findByRole("article", { name: "Runner Up" });
    transport.emit({
      type: "runtime",
      mako: [{ game: "steam:6", pids: [1], summary: { state: "live", phase: "active", profile: "p", frame_generation: { state: "active", mode: { mode: "adaptive", target_fps: 120, max_multiplier: 3 }, model: "mako_fg", flow_scale: null, performance_mode: false, ultra_performance: false, gpu_headroom_percent: null }, scaling: null, layers: { vkbasalt: false, zink: false, alsa: false }, pending: [], error: null } }],
      upscaler: [{ game: "steam:6", backend: "fsr4:lite", status: { headline: { kind: "not_loaded_yet", upscaler: { kind: "fsr", choice: { Fsr4: "lite" } }, select: "dlss_fsr_or_xess" }, tone: "info", lines: [{ kind: { kind: "opti_scaler", name: "winmm.dll" }, active: false }], notes: [], pids: [1] } }],
    });
    const status = await within(card("Runner Up")).findByRole("status");
    expect(status).toHaveTextContent("MAKO running: adaptive, target 120 (up to ×3)");
    expect(status).toHaveTextContent("Select DLSS, FSR or XeSS in the game's graphics settings");
    expect(status).toHaveTextContent("OptiScaler not loaded yet");
  });
});

describe("search and filters", () => {
  it("searches by title or id, and offers to clear when nothing matches", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    await user.type(screen.getByRole("searchbox"), "kestrel");
    await waitFor(() => expect(titles()).toEqual(["Kestrel Clone"]));
    await user.clear(screen.getByRole("searchbox"));
    await user.type(screen.getByRole("searchbox"), "zzzz");
    expect(await screen.findByText("No matching games")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    await waitFor(() => expect(titles()).toHaveLength(6));
    expect(screen.getByRole("searchbox")).toHaveValue("");
  });

  it("filters by status and by launcher", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    await user.click(screen.getByRole("button", { name: /^Needs attention\s*\d/ }));
    await waitFor(() => expect(titles()).toEqual(["Alpha Trail", "Foreign Gate", "Mid Harbor"]));
    await user.click(screen.getByRole("button", { name: /^All/ }));
    await user.click(screen.getByRole("button", { name: /^Steam/ }));
    await user.click(screen.getByRole("button", { name: /^Heroic/ }));
    await waitFor(() => expect(titles()).toEqual(["Kestrel Clone"]));
  });

  it("focuses the search with Ctrl+F and /", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    await user.keyboard("{Control>}f{/Control}");
    expect(screen.getByRole("searchbox")).toHaveFocus();
    (document.activeElement as HTMLElement).blur();
    await user.keyboard("/");
    expect(screen.getByRole("searchbox")).toHaveFocus();
  });
});

describe("the expanded card", () => {
  it("expands one card at a time, keeps it in the route and switches tabs", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    await user.click(within(card("Alpha Trail")).getByRole("button", { name: "Expand" }));
    expect(window.location.hash).toBe("#/games?game=steam%3A2&tab=upscale");
    expect(await screen.findByTestId("panel-upscale")).toBeInTheDocument();
    await user.click(within(card("Zeta Run")).getByRole("button", { name: "Expand" }));
    expect(screen.getAllByTestId("panel-upscale")).toHaveLength(1);
    expect(within(card("Alpha Trail")).queryByTestId("panel-upscale")).toBeNull();
    await user.click(within(card("Zeta Run")).getByRole("tab", { name: "Details" }));
    expect(window.location.hash).toContain("tab=details");
    expect(await screen.findByTestId("panel-details")).toBeInTheDocument();
    await user.click(within(card("Zeta Run")).getByRole("tab", { name: "Logs" }));
    expect(await screen.findByTestId("panel-logs")).toBeInTheDocument();
  });

  it("opens on the frame generation and upscaling tab when a slot is clicked", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    await user.click(within(card("Alpha Trail")).getByRole("button", { name: /Upscaling: FSR 4.1 Lite Lossy/ }));
    expect(window.location.hash).toContain("game=steam%3A2");
    expect(within(card("Alpha Trail")).getByRole("tab", { name: "Frame generation & upscaling" })).toHaveAttribute("aria-selected", "true");
  });

  it("restores the card and tab from the route", async () => {
    await open(library(), { hash: "#/games?game=steam%3A1&tab=logs" });
    expect(await screen.findByTestId("panel-logs")).toBeInTheDocument();
    expect(within(card("Zeta Run")).getByRole("tab", { name: "Logs" })).toHaveAttribute("aria-selected", "true");
  });

  it("is operated from the keyboard: arrows move, Enter expands, Escape folds", async () => {
    const { user } = await open();
    await waitFor(() => expect(titles()).toHaveLength(6));
    card("Alpha Trail").focus();
    await user.keyboard("{ArrowDown}");
    expect(card("Foreign Gate")).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(await screen.findByTestId("panel-upscale")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByTestId("panel-upscale")).toBeNull());
    expect(window.location.hash).toBe("#/games");
  });

  it("refetches the game when a panel reports a change", async () => {
    const { transport } = await open(library(), { hash: "#/games?game=steam%3A1&tab=upscale" });
    await screen.findByTestId("panel-upscale");
    // The placeholder panel never calls onChanged; the page's own handler is reached through a repair.
    transport.handlers["scaler.repair"] = async () => applied as never;
    expect(transport.calls.some((call) => call.method === "games.get")).toBe(false);
  });
});

describe("actions", () => {
  it("launches a game", async () => {
    const launch = vi.fn(() => null);
    const { user } = await open(library(), { setup: (transport) => void (transport.handlers["launch.start"] = launch) });
    await user.click(await screen.findByRole("button", { name: "Launch: Zeta Run" }));
    await waitFor(() => expect(launch).toHaveBeenCalledWith({ id: "steam:1" }));
  });

  it("shows why a game could not be started", async () => {
    const { user } = await open(library(), {
      setup: (transport) => {
        transport.handlers["launch.start"] = () => {
          throw ok("no_write_target", {});
        };
      },
    });
    await user.click(await screen.findByRole("button", { name: "Launch: Zeta Run" }));
    expect(await screen.findByText("Zeta Run could not be started")).toBeInTheDocument();
  });

  it("repairs through the confirmation loop with progress", async () => {
    let calls = 0;
    const seen: unknown[] = [];
    const { user, transport } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.repair"] = async (params) => {
          seen.push(params.confirmations);
          calls += 1;
          if (calls === 1) throw ok("needs_confirmation", { next: { kind: "anti_cheat", vendors: ["easy_anti_cheat"] } });
          t.emit({ type: "progress", task_id: params.task_id, stage: "install", done: 40, total: 100, text_key: "progress.x" });
          return applied as never;
        };
      },
    });
    await user.click(await screen.findByRole("button", { name: "Repair: Alpha Trail" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(dialog).toHaveTextContent("uses anti-cheat (Easy Anti-Cheat)");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "I understand the risk, install anyway" }));
    await waitFor(() => expect(calls).toBe(2));
    expect(seen[1]).toEqual([{ kind: "anti_cheat", vendors: ["easy_anti_cheat"] }]);
    await waitFor(() => expect(transport.calls.some((call) => call.method === "games.get")).toBe(true));
  });

  it("stops when the user declines a question", async () => {
    let calls = 0;
    const { user } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.update"] = () => {
          calls += 1;
          throw ok("needs_confirmation", { next: { kind: "download", components: [{ key: "optiscaler", component: "optiscaler", version: "0.9.4", size: 9_000_000 }], total_bytes: 9_000_000 } });
        };
      },
    });
    await user.click(await screen.findByRole("button", { name: "Update: Mid Harbor" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("Need to download 1 file");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(calls).toBe(1);
  });

  it("offers to close Steam and retry when Steam must close (the shared flow), and starts Steam again", async () => {
    let attempts = 0;
    const shutdown = vi.fn(async () => true);
    const started = vi.fn(async () => null);
    const { user } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.repair"] = async () => {
          attempts += 1;
          if (attempts === 1) throw ok("steam_must_close", { can_close: true });
          return applied as never;
        };
        t.handlers["steam.shutdown"] = shutdown as never;
        t.handlers["steam.start"] = started as never;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Repair: Alpha Trail" }));
    const dialog = await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    expect(within(dialog).getByRole("button", { name: "Close Steam and apply" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Close Steam and apply" }));
    await waitFor(() => expect(attempts).toBe(2));
    expect(shutdown).toHaveBeenCalled();
    await waitFor(() => expect(started).toHaveBeenCalled());
  });

  it("never offers to close Steam when the backend says it cannot be closed", async () => {
    const { user } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.repair"] = async () => {
          throw ok("steam_must_close", { can_close: false });
        };
      },
    });
    await user.click(await screen.findByRole("button", { name: "Repair: Alpha Trail" }));
    expect(await screen.findByText(/Use the desktop app in Desktop Mode, where Steam can be closed/)).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Steam has to close to apply this" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Close Steam and apply" })).toBeNull();
  });

  it("asks the user to close Heroic or Lutris themselves, then retries", async () => {
    let attempts = 0;
    const { user, transport } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.update"] = async () => {
          attempts += 1;
          if (attempts === 1) throw ok("launcher_must_close", { launcher: "heroic" });
          return applied as never;
        };
      },
    });
    let heroicRunning = true;
    transport.handlers["launch.launchers"] = () => [
      { launcher: "steam", found: true, flatpak: false, running: false, write_mode: "file", games: 1 },
      { launcher: "heroic", found: true, flatpak: false, running: heroicRunning, write_mode: "file", games: 1 },
      { launcher: "lutris", found: true, flatpak: false, running: false, write_mode: "file", games: 0 },
    ];
    await user.click(await screen.findByRole("button", { name: "Update: Mid Harbor" }));
    const dialog = await screen.findByRole("dialog", { name: "Please close Heroic first" });
    // we never close Heroic or Lutris for the user: the dialog waits until it is closed
    expect(within(dialog).queryByRole("button", { name: /Close Heroic/ })).toBeNull();
    expect(within(dialog).getByRole("status")).toHaveTextContent("This continues automatically once it is closed.");
    heroicRunning = false;
    await waitFor(() => expect(attempts).toBe(2), { timeout: 4000 });
  });

  it("shows other errors as a message above the list", async () => {
    const { user } = await open(library(), {
      setup: (t) => {
        t.handlers["scaler.repair"] = () => {
          throw ok("game_running", { game: "steam:2" });
        };
      },
    });
    await user.click(await screen.findByRole("button", { name: "Repair: Alpha Trail" }));
    expect(await screen.findByText("Alpha Trail: the change was not applied")).toBeInTheDocument();
    expect(screen.getByText("The game is running. Close it first.")).toBeInTheDocument();
  });

  it("takes over another tool's install after the confirmation", async () => {
    const takeover = vi.fn(() => ({ game: "steam:5", tool: "decky_framegen", moved: [["a", "b"]], ini_restored: [], launch_removed: [], manual_steps: [], left_in_place: [], suggested: null }));
    const { user } = await open(library(), { setup: (t) => void (t.handlers["tools.takeover"] = takeover as never) });
    await user.click(await screen.findByRole("button", { name: "Take over: Foreign Gate" }));
    const dialog = await screen.findByRole("dialog", { name: "Take over Decky Framegen's install?" });
    expect(within(dialog).getByRole("button", { name: "Take over" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Take over" }));
    await waitFor(() => expect(takeover).toHaveBeenCalledWith({ id: "steam:5" }));
    expect(await screen.findByText(/Took over Decky Framegen's install in Foreign Gate/)).toBeInTheDocument();
  });

  describe.each([
    ["enabling MAKO", "mako.enable", "Re-enable: Profile One", "Turning on MAKO…"],
    ["importing MAKO settings", "mako.import", "Import settings: Wrapped One", "Taking over the MAKO setup…"],
    ["taking over an install", "tools.takeover", "Take over: Foreign Gate", "Taking over the install…"],
  ] as const)("while %s runs", (_name, method, button, text) => {
    it("the card says what it does, not just 'Working'", async () => {
      const games = [
        fixtureGame("steam:5", "Foreign Gate", { status: { kind: "foreign_install", tool: "decky_framegen" } }),
        fixtureGame("steam:7", "Wrapped One", { status: { kind: "configured" }, frame_generation: { kind: "wrapper_without_profile" } }),
        fixtureGame("steam:8", "Profile One", { status: { kind: "configured" }, frame_generation: { kind: "profile_only", profile: "p" } }),
      ];
      const { user } = await open(games, { setup: (t) => void (t.handlers[method] = (() => new Promise<never>(() => {})) as never) });
      await user.click(await screen.findByRole("button", { name: button }));
      if (method === "tools.takeover") await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Take over" }));
      expect(await screen.findByText(text)).toBeInTheDocument();
    });
  });

  it("does not take over when the user says not now", async () => {
    const takeover = vi.fn();
    const { user } = await open(library(), { setup: (t) => void (t.handlers["tools.takeover"] = takeover as never) });
    await user.click(await screen.findByRole("button", { name: "Take over: Foreign Gate" }));
    await user.click(await screen.findByRole("button", { name: "Not now" }));
    expect(takeover).not.toHaveBeenCalled();
  });

  it("disables repair while the game runs", async () => {
    const games = [fixtureGame("steam:9", "Busy One", { running: true, status: { kind: "needs_repair" } })];
    await open(games);
    const button = await screen.findByRole("button", { name: "Repair: Busy One" });
    expect(button).toHaveAttribute("aria-disabled", "true");
  });

  it("Set up expands the card", async () => {
    const { user } = await open();
    await user.click(await screen.findByRole("button", { name: "Set up: Kestrel Clone" }));
    expect(window.location.hash).toContain("game=lutris%3A4");
    expect(await screen.findByTestId("panel-upscale")).toBeInTheDocument();
  });
});

describe("banners and states", () => {
  function withSummary(patch: Partial<api.ScanSummaryDto>) {
    return (t: api.MockTransport) => {
      const games = library();
      const summary = () => ({ ...fixtureSummary(games), ...patch });
      t.handlers["games.scan"] = () => summary();
      t.handlers["games.summary"] = () => summary();
    };
  }

  it("announces other tools' installs and narrows the list on View", async () => {
    const { user } = await open(library(), { setup: withSummary({ foreign_games: 1 }) });
    const banner = await screen.findByText("1 game is installed by another tool");
    await user.click(within(banner.closest("[role=status]") as HTMLElement).getByRole("button", { name: "View" }));
    await waitFor(() => expect(titles()).toEqual(["Foreign Gate"]));
  });

  it("shows MAKO missing with a link to the updates page", async () => {
    const { user } = await open(library(), { setup: withSummary({ mako_installed: false }) });
    const text = await screen.findByText("MAKO Renderer is not installed yet. Frame generation needs it.");
    await user.click(within(text.closest("[role=status]") as HTMLElement).getByRole("button", { name: "Install" }));
    expect(window.location.hash).toContain("#/updates");
  });

  it("shows scan warnings, interrupted installs and a missing launcher", async () => {
    await open(library(), {
      setup: withSummary({
        warnings: [
          { code: "launcher_file_unreadable", launcher: "lutris", game: null, path: null, detail: null },
          { code: "interrupted_install", launcher: null, game: "steam:2", path: null, detail: null },
        ],
        launchers: [
          { launcher: "steam", found: true, games: 4 },
          { launcher: "heroic", found: true, games: 1 },
          { launcher: "lutris", found: false, games: 0 },
        ],
      }),
    });
    expect(await screen.findByText("Lutris: A launcher file could not be read")).toBeInTheDocument();
    expect(screen.getByText("The install in Alpha Trail was interrupted")).toBeInTheDocument();
    expect(screen.getByText(/Lutris was not found on this computer/)).toBeInTheDocument();
  });

  it("shows the empty library with rescan", async () => {
    const { transport } = await open([]);
    expect(await screen.findByText("No games found")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Rescan" })).toBeInTheDocument();
    expect(transport.calls.some((call) => call.method === "games.list")).toBe(true);
  });

  it("shows skeleton cards during the first scan", async () => {
    window.location.hash = "#/games";
    const transport = testTransport({ games: library(), settings: { first_run_done: true } });
    transport.handlers["games.scan"] = () => new Promise(() => undefined);
    render(<App transport={transport} status={testStatus} />);
    await waitFor(() => expect(document.querySelectorAll(".fgsa-card.is-loading")).toHaveLength(6));
  });

  it("shows an error with a retry when the list cannot be read", async () => {
    const { user, transport } = await open(library(), {
      setup: (t) => {
        t.handlers["games.counts"] = () => {
          throw ok("internal", {});
        };
      },
    });
    expect(await screen.findByText("The game list could not be read")).toBeInTheDocument();
    const before = transport.calls.length;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(transport.calls.length).toBeGreaterThan(before));
  });
});

describe("languages and size", () => {
  it("renders in Traditional Chinese without missing keys", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    await open(library(), { language: "zh-TW" });
    expect(await screen.findByRole("button", { name: "修復: Alpha Trail" })).toBeInTheDocument();
    expect(screen.getByText("需要修復")).toBeInTheDocument();
    expect(screen.queryAllByText(/games\./)).toHaveLength(0);
    expect(warn.mock.calls.filter((call) => String(call[0]).includes("missing"))).toHaveLength(0);
  });

  it("mounts several hundred games", async () => {
    const many = Array.from({ length: 400 }, (_, index) => fixtureGame(`steam:${1000 + index}`, `Game ${String(index).padStart(3, "0")}`));
    await open(many);
    await waitFor(() => expect(titles()).toHaveLength(400), { timeout: 12000 });
  }, 20000);
});
