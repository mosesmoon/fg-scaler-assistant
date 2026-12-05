import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { fixtureSummary } from "../dev-fixture";
import { ToolsPage } from "../pages/ToolsPage";
import { deferred, methodsCalled } from "../test/helpers";
import { foreignGame, renderPage, transportWith } from "./testUtils";

const openPath = vi.hoisted(() => vi.fn(async () => undefined));
const pickFolder = vi.hoisted(() => vi.fn(async (): Promise<string | null> => null));
vi.mock("../platform", async (importOriginal) => ({ ...(await importOriginal<typeof import("../platform")>()), openPath, pickFolder }));

beforeEach(() => {
  pickFolder.mockReset().mockResolvedValue(null);
  openPath.mockClear();
  window.location.hash = "";
});

const section = (id: string) => screen.getByTestId(`section-${id}`);

describe("the tools page", () => {
  it("shows every section with a sentence on what it is for", async () => {
    renderPage(<ToolsPage />);
    for (const name of ["Flatpak apps", "Steam Remote Play", "Diagnostics", "Installs by other tools", "Leftover files", "Interrupted installs"]) {
      expect(await screen.findByRole("button", { name })).toHaveAttribute("aria-expanded", "true");
    }
    expect(within(section("diagnostics")).getByText(/Writes a report about your MAKO setup/)).toBeInTheDocument();
  });

  it("renders in both languages without a missing text", async () => {
    for (const language of ["en", "zh-TW"] as const) {
      const { container, unmount } = renderPage(<ToolsPage />, { language });
      await screen.findByText(/^Gamehub$|^Gamehub$/);
      await waitFor(() => expect(screen.queryByText(/Loading|載入中/)).not.toBeInTheDocument());
      expect(container.textContent).not.toMatch(/\btools\.[a-z]+\.[A-Za-z_.]+/);
      unmount();
    }
  });
});

describe("Flatpak apps", () => {
  it("is a quiet 'not applicable' state without flatpak", async () => {
    renderPage(<ToolsPage />, { transport: transportWith({ "flatpak.status": () => ({ flatpak_available: false, apps: [] }) }) });
    expect(await screen.findByText(/Flatpak is not installed on this computer/)).toBeInTheDocument();
    expect(within(section("flatpak")).queryByRole("button", { name: "Set up" })).not.toBeInTheDocument();
  });

  it("lists relevant apps first, reveals the others with 'show all', and shows each state", async () => {
    const user = userEvent.setup();
    renderPage(<ToolsPage />);
    const emulator = await screen.findByTestId("flatpak-app-org.example.Emulator");
    expect(within(emulator).getByText("Extension: installed (branch 24.08)")).toBeInTheDocument();
    expect(within(emulator).getByText("Permissions: all added")).toBeInTheDocument();
    expect(within(screen.getByTestId("flatpak-app-org.example.Runner")).getByText(/wrong branch/)).toBeInTheDocument();
    expect(screen.queryByTestId("flatpak-app-org.example.Notes")).not.toBeInTheDocument();
    expect(screen.getByText("2 other apps are hidden")).toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: "Show all Flatpak apps" }));
    const rows = screen.getAllByTestId(/^flatpak-app-/).map((row) => row.getAttribute("data-testid"));
    expect(rows.slice(0, 3).sort()).toEqual(["flatpak-app-net.example.Gamehub", "flatpak-app-org.example.Emulator", "flatpak-app-org.example.Runner"]);
    expect(rows).toHaveLength(5);
  });

  it("sets an app up with progress, then undoes it and says the extension stays", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    const gate = deferred();
    transport.handlers["flatpak.setup"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "download", done: 30, total: 100, text_key: "progress.flatpak.download" });
      await gate.promise;
      return { app_id: params.app_id, branch: "24.08", extension_reinstalled: false, filesystem_added: 3, environment_added: 2 };
    };
    const row = await screen.findByTestId("flatpak-app-net.example.Gamehub");
    await user.click(within(row).getByRole("button", { name: "Set up" }));
    expect(await within(row).findByRole("progressbar")).toHaveAttribute("aria-valuenow", "30");
    expect(within(row).getByRole("status")).toHaveTextContent("Downloading MAKO's Flatpak files…");
    gate.resolve();
    expect(await within(row).findByText("Set up for branch 24.08")).toBeInTheDocument();
    expect(transport.calls.find((call) => call.method === "flatpak.setup")?.params).toMatchObject({ app_id: "net.example.Gamehub" });

    const emulator = screen.getByTestId("flatpak-app-org.example.Emulator");
    await user.click(within(emulator).getByRole("button", { name: "Undo" }));
    expect(await within(emulator).findByText("Removed 5 permissions this app had added")).toBeInTheDocument();
    expect(within(emulator).getByText(/The MAKO extension stays installed/)).toBeInTheDocument();
    expect(transport.calls.find((call) => call.method === "flatpak.undo")?.params).toEqual({ app_id: "org.example.Emulator" });
  });

  it("offers undo only for apps this tool set up and words a bundle mismatch", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    transport.handlers["flatpak.setup"] = () => {
      throw api.makeRpcError("no_matching_flatpak_bundle", { installed: "5.0.0", pinned: "5.1.0" });
    };
    const row = await screen.findByTestId("flatpak-app-net.example.Gamehub");
    expect(within(row).queryByRole("button", { name: "Undo" })).not.toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Set up" }));
    expect(await within(row).findByText(/No Flatpak files match your MAKO Renderer \(5\.0\.0; this app expects 5\.1\.0\)/)).toBeInTheDocument();
  });

  it("asks for MAKO Renderer first when it is not installed", async () => {
    renderPage(<ToolsPage />, { summary: { ...fixtureSummary(), mako_installed: false } });
    expect(await screen.findByText("MAKO Renderer is not installed yet")).toBeInTheDocument();
  });
});

describe("Steam Remote Play", () => {
  it("enables and removes it", async () => {
    const user = userEvent.setup();
    renderPage(<ToolsPage />);
    const box = within(await screen.findByTestId("section-remote-play"));
    await user.click(await box.findByRole("button", { name: "Enable Remote Play" }));
    expect(await box.findByText("Remote Play is enabled")).toBeInTheDocument();
    await user.click(await box.findByRole("button", { name: "Remove" }));
    expect(await box.findByText("Steam's own streaming client is back")).toBeInTheDocument();
  });

  it("says why it is unsupported and blocks the button", async () => {
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: false, managed: false, available: false, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false,
        launcher: null, configuration: null, unsupported: "flatpak_steam", recorded: false,
      }),
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    expect((await box.findAllByText(/Steam is installed as a Flatpak/)).length).toBeGreaterThan(0);
    expect(box.getByRole("button", { name: "Enable Remote Play" })).toHaveAttribute("aria-disabled", "true");
  });

  it.each([
    [{ reason: "stream_running", pids: [4, 5] }, /2 Remote Play streams are running\. End the stream/],
    [{ reason: "managed_by_decky", plugin: "mako_decky" }, /managed by the MAKO Decky plugin/],
    [{ reason: "client_changed" }, /Steam replaced its streaming client/],
    [{ reason: "unsupported", unsupported: "system_package" }, /system package/],
  ] as const)("translates the refusal %j", async (params, expected) => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    transport.handlers["remote_play.enable"] = () => {
      throw api.makeRpcError("remote_play_failed", params as never);
    };
    const box = within(await screen.findByTestId("section-remote-play"));
    await user.click(await box.findByRole("button", { name: "Enable Remote Play" }));
    expect(await box.findByText(expected)).toBeInTheDocument();
  });

  it("explains that Steam already replaced the client when removing", async () => {
    const user = userEvent.setup();
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: true, managed: true, available: true, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false,
        launcher: "/x/launch.sh", configuration: "/x/conf.toml", unsupported: null, recorded: true,
      }),
      "remote_play.disable": () => "steam_replaced_client",
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    await user.click(await box.findByRole("button", { name: "Remove" }));
    expect(await box.findByText("Steam had already replaced the client")).toBeInTheDocument();
    expect(box.getByText(/A Steam update put its own client back/)).toBeInTheDocument();
  });

  it("reapplies the override after Steam updated its streaming client", async () => {
    const user = userEvent.setup();
    let updated = true;
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: !updated, managed: true, available: true, running: [], profile_name: null, conflict: updated,
        steam_updated: updated, newer_client: false, launcher: "/x/launch.sh", configuration: "/x/conf.toml",
        unsupported: null, recorded: true,
      }),
      "remote_play.reapply": () => {
        updated = false;
        return "after_steam_update";
      },
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    expect(await box.findByText("Steam updated its streaming client")).toBeInTheDocument();
    expect(box.queryByRole("button", { name: "Enable Remote Play" })).not.toBeInTheDocument();
    await user.click(box.getByRole("button", { name: "Reapply" }));
    expect(await box.findByText("Remote Play is set up again after Steam's update")).toBeInTheDocument();
    expect(methodsCalled(transport).filter((method) => method === "remote_play.reapply")).toHaveLength(1);
    expect(box.queryByRole("button", { name: "Reapply" })).not.toBeInTheDocument();
  });

  it("moves the override to Steam's newer client", async () => {
    const user = userEvent.setup();
    let moved = false;
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: true, managed: true, available: true, running: [], profile_name: null, conflict: false,
        steam_updated: false, newer_client: !moved, launcher: "/x/launch.sh", configuration: "/x/conf.toml",
        unsupported: null, recorded: true,
      }),
      "remote_play.reapply": () => {
        moved = true;
        return "moved_to_newer_client";
      },
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    expect(await box.findByText("Steam now uses a newer streaming client")).toBeInTheDocument();
    await user.click(box.getByRole("button", { name: "Reapply" }));
    expect(await box.findByText("Remote Play now follows Steam's newer client")).toBeInTheDocument();
  });

  it("shows the plain conflict, without a reapply button, when this app did not make the setup", async () => {
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: false, managed: true, available: true, running: [], profile_name: null, conflict: true,
        steam_updated: true, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: false,
      }),
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    expect(await box.findByText("Files from an earlier setup are still here")).toBeInTheDocument();
    expect(box.queryByRole("button", { name: "Reapply" })).not.toBeInTheDocument();
  });

  it("does not allow removing while a stream runs", async () => {
    const transport = transportWith({
      "remote_play.status": () => ({
        installed: true, managed: true, available: true, running: [9], profile_name: null, conflict: false, steam_updated: false, newer_client: false,
        launcher: null, configuration: null, unsupported: null, recorded: true,
      }),
    });
    renderPage(<ToolsPage />, { transport });
    const box = within(await screen.findByTestId("section-remote-play"));
    expect(await box.findByText("1 stream running")).toBeInTheDocument();
    expect(box.getByRole("button", { name: "Remove" })).toHaveAttribute("aria-disabled", "true");
  });
});

describe("diagnostics", () => {
  it("shows the privacy notice before the open and copy actions, then the findings", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    const box = within(await screen.findByTestId("section-diagnostics"));
    expect(box.queryByRole("button", { name: "Open location" })).not.toBeInTheDocument();
    await user.click(await box.findByRole("button", { name: "Create report" }));
    const notice = await box.findByTestId("diagnostics-notice");
    const open = box.getByRole("button", { name: "Open location" });
    const copy = box.getByRole("button", { name: "Copy file path" });
    expect(notice).toHaveTextContent(/folder paths and the names of programs/);
    expect(notice.compareDocumentPosition(open) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(notice.compareDocumentPosition(copy) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // findings
    const findings = within(box.getByTestId("diagnostics-result"));
    expect(findings.getByText("Installed by this app, version 5.0.0 (managed by this app)")).toBeInTheDocument();
    expect(findings.getByText("This app")).toBeInTheDocument();
    expect(findings.getByText("Valid")).toBeInTheDocument();
    expect(findings.getByText("Radeon RX 7800 XT")).toBeInTheDocument();
    expect(findings.getByText("Found")).toBeInTheDocument();
    await user.click(open);
    expect(openPath).toHaveBeenCalledWith(expect.stringMatching(/mako-diagnostics-2026-11-30\.txt$/), true);
    await user.click(copy);
    await waitFor(() => expect(box.getByRole("button", { name: "Copied" })).toBeInTheDocument());
    expect(transport.calls.find((call) => call.method === "diagnostics.run")?.params).toMatchObject({ out_dir: "/dev/null/diagnostics" });
  });

  it("writes the report to a folder chosen with the system folder picker or typed", async () => {
    const user = userEvent.setup();
    pickFolder.mockResolvedValueOnce("/home/player/reports");
    const { transport } = renderPage(<ToolsPage />);
    const box = within(await screen.findByTestId("section-diagnostics"));
    await user.click(await box.findByRole("button", { name: "Browse…" }));
    expect(pickFolder).toHaveBeenCalledWith({ title: "Choose where the diagnostics report is written", startPath: "/dev/null/diagnostics" });
    const field = box.getByRole("textbox", { name: "Report folder (leave empty for the default)" });
    await waitFor(() => expect(field).toHaveValue("/home/player/reports"));
    await user.click(box.getByRole("button", { name: "Create report" }));
    await waitFor(() => expect(transport.calls.find((call) => call.method === "diagnostics.run")?.params).toMatchObject({ out_dir: "/home/player/reports" }));
    // a relative path is refused before anything runs
    await user.clear(field);
    await user.type(field, "reports");
    expect(box.getByRole("alert")).toHaveTextContent("Enter a full path that starts with /.");
    expect(await box.findByRole("button", { name: "Create a new report" })).toBeDisabled();
  });

  it("shows no notice when the report cannot contain paths, and words a failure", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    transport.handlers["diagnostics.run"] = () => ({ source: "basic", report_file: null, may_contain_paths: false, findings: [{ kind: "no_gpu" }] });
    const box = within(await screen.findByTestId("section-diagnostics"));
    await user.click(await box.findByRole("button", { name: "Create report" }));
    expect(await box.findByText(/basic check made by this app/)).toBeInTheDocument();
    expect(box.queryByTestId("diagnostics-notice")).not.toBeInTheDocument();
    expect(box.queryByRole("button", { name: "Open location" })).not.toBeInTheDocument();

    transport.handlers["diagnostics.run"] = () => {
      throw api.makeRpcError("diagnostics_failed", { reason: "helper_missing" });
    };
    await user.click(box.getByRole("button", { name: "Create a new report" }));
    expect(await box.findByText("MAKO's diagnostics helper is not installed.")).toBeInTheDocument();
  });
});

describe("installs by other tools", () => {
  const games = [
    foreignGame("steam:11", "Alpha Quest", [{ tool: "decky_framegen", confidence: "high" }]),
    foreignGame("steam:12", "Beta Run", [{ tool: "helix_sr_setup", install: "unknown", confidence: "low" }]),
  ];
  const result: api.ResultOf<"tools.takeover"> = {
    game: "steam:11",
    tool: "decky_framegen",
    moved: [["/a", "/b"], ["/c", "/d"]],
    ini_restored: ["Upscaling"],
    launch_removed: [],
    manual_steps: [{ kind: "remove_launch_fragment", text: "~/fgmod/fgmod %command%" }],
    left_in_place: ["/games/Alpha Quest/x.dll"],
    suggested: "fsr4:lite_lossy",
  };

  it("lists high-confidence finds with a button and low-confidence ones as manual", async () => {
    renderPage(<ToolsPage />, { games });
    const alpha = await screen.findByTestId("foreign-steam:11-decky_framegen");
    expect(within(alpha).getByText("Decky Framegen")).toBeInTheDocument();
    expect(within(alpha).getByRole("button", { name: "Take over" })).toBeInTheDocument();
    const beta = screen.getByTestId("foreign-steam:12-helix_sr_setup");
    expect(within(beta).queryByRole("button")).not.toBeInTheDocument();
    expect(within(beta).getByText("Remove by hand")).toBeInTheDocument();
    expect(within(beta).getByText(/Remove it with HelixSR setup, then scan again/)).toBeInTheDocument();
    expect(within(beta).getByText("Only partly recognised")).toBeInTheDocument();
  });

  it("explains what take-over does, does nothing when declined, and shows the manual steps afterwards", async () => {
    const user = userEvent.setup();
    const takeover = vi.fn(async () => result);
    renderPage(<ToolsPage />, { games, transport: transportWith({ "tools.takeover": takeover }, games) });
    const writeText = vi.spyOn(navigator.clipboard, "writeText");
    const alpha = await screen.findByTestId("foreign-steam:11-decky_framegen");
    await user.click(within(alpha).getByRole("button", { name: "Take over" }));
    const dialog = await screen.findByRole("dialog", { name: "Take over Decky Framegen's install?" });
    expect(within(dialog).getByText(/restores Alpha Quest and removes Decky Framegen's install from it/)).toBeInTheDocument();
    expect(within(dialog).getByText(/It does not adopt the other tool's files/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Not now" }));
    expect(takeover).not.toHaveBeenCalled();

    await user.click(within(alpha).getByRole("button", { name: "Take over" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Take over" }));
    expect(takeover).toHaveBeenCalledWith({ id: "steam:11" });
    const done = await screen.findByTestId("takeover-result-steam:11");
    expect(within(done).getByText("Alpha Quest: Decky Framegen's install was removed")).toBeInTheDocument();
    expect(within(done).getByText("~/fgmod/fgmod %command%")).toBeInTheDocument();
    await user.click(within(done).getByRole("button", { name: "Copy" }));
    expect(writeText).toHaveBeenCalledWith("~/fgmod/fgmod %command%");
    await user.click(within(done).getByRole("button", { name: "Open the game's card" }));
    expect(window.location.hash).toBe("#/games?game=steam%3A11&tab=upscale");
  });

  it("shows a refusal from the backend and keeps the row", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />, { games });
    transport.handlers["tools.takeover"] = () => {
      throw api.makeRpcError("game_running", { id: "steam:11" } as never);
    };
    const alpha = await screen.findByTestId("foreign-steam:11-decky_framegen");
    await user.click(within(alpha).getByRole("button", { name: "Take over" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Take over" }));
    expect(await within(alpha).findByText("The game is running. Close it first.")).toBeInTheDocument();
  });

  it("has an empty state", async () => {
    renderPage(<ToolsPage />);
    expect(await screen.findByText("No installs by other tools were found.")).toBeInTheDocument();
  });
});

describe("leftover files", () => {
  it("scans, groups by game with reasons, and moves the safe ones to the trash", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    const box = within(await screen.findByTestId("section-leftovers"));
    await user.click(box.getByRole("button", { name: "Scan games" }));
    const thornveil = await screen.findByTestId("leftovers-steam:910001");
    expect(within(thornveil).getByText("Old backup of a file that is back in place (Scaler Assistant), backup of /games/Thornveil Crown/dxgi.dll")).toBeInTheDocument();
    expect(within(thornveil).getByText("Check by hand")).toBeInTheDocument();
    expect(within(thornveil).getAllByRole("checkbox")).toHaveLength(2);
    await user.click(within(thornveil).getByRole("checkbox", { name: /OptiScaler\.log/ }));
    await user.click(within(thornveil).getByRole("button", { name: "Move 1 to the trash" }));
    expect(transport.calls.find((call) => call.method === "tools.remove_leftovers")?.params).toEqual({
      id: "steam:910001",
      paths: ["/games/Thornveil Crown/dxgi.dll.bak"],
    });
    const report = await screen.findByTestId("leftovers-report-steam:910001");
    expect(within(report).getByText("1 file moved to the trash (Thornveil Crown)")).toBeInTheDocument();
    expect(screen.getByTestId("leftovers-steam:910001")).toBeInTheDocument();
  });

  it("reports items left in place because they were too large", async () => {
    const user = userEvent.setup();
    renderPage(<ToolsPage />);
    const box = within(await screen.findByTestId("section-leftovers"));
    await user.click(box.getByRole("button", { name: "Scan games" }));
    const quillmoor = await screen.findByTestId("leftovers-lutris:12");
    await user.click(within(quillmoor).getByRole("button", { name: "Move 1 to the trash" }));
    const report = await screen.findByTestId("leftovers-report-lutris:12");
    expect(within(report).getByText("1 item was left in place because it is too large to trash")).toBeInTheDocument();
    expect(within(report).getByText("/games/Quillmoor Saga/old-state.tar")).toBeInTheDocument();
    await user.click(within(report).getByRole("button", { name: "Open location" }));
    expect(openPath).toHaveBeenCalledWith("/games/Quillmoor Saga");
  });

  it("shows progress while scanning and an empty result", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    const gate = deferred<api.ResultOf<"tools.leftovers">>();
    transport.handlers["tools.leftovers"] = () => gate.promise;
    const box = within(await screen.findByTestId("section-leftovers"));
    await user.click(box.getByRole("button", { name: "Scan games" }));
    expect(await box.findByText("Checked 0 of 4 games")).toBeInTheDocument();
    expect(box.getByRole("progressbar")).toBeInTheDocument();
    gate.resolve([]);
    expect(await box.findByText("No leftover files were found.")).toBeInTheDocument();
    expect(methodsCalled(transport).filter((method) => method === "tools.leftovers")).toHaveLength(4);
  });

  it("shows a failure of the scan", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<ToolsPage />);
    transport.handlers["tools.leftovers"] = () => {
      throw api.makeRpcError("internal", {} as never);
    };
    const box = within(await screen.findByTestId("section-leftovers"));
    await user.click(box.getByRole("button", { name: "Scan games" }));
    expect(await box.findByText("An internal error occurred.")).toBeInTheDocument();
  });
});

describe("interrupted installs", () => {
  it("lists the games with the warning and the folder to inspect, deleting nothing", async () => {
    const user = userEvent.setup();
    const summary: api.ScanSummaryDto = {
      ...fixtureSummary(),
      warnings: [
        { code: "interrupted_install", launcher: "steam", game: "steam:910002", path: "/games/Chromeline 2099", detail: null },
        { code: "state_was_reset", launcher: null, game: null, path: null, detail: null },
      ],
    };
    const { transport } = renderPage(<ToolsPage />, { summary });
    const rows = await screen.findAllByTestId("interrupted-row");
    expect(rows).toHaveLength(1);
    expect(within(rows[0] as HTMLElement).getByText("Chromeline 2099")).toBeInTheDocument();
    expect(within(rows[0] as HTMLElement).getByText(/A change to this game's files did not finish/)).toBeInTheDocument();
    await user.click(within(rows[0] as HTMLElement).getByRole("button", { name: "Open location" }));
    expect(openPath).toHaveBeenCalledWith("/games/Chromeline 2099");
    expect(methodsCalled(transport).some((method) => /remove|delete/.test(method))).toBe(false);
  });

  it("has an empty state", async () => {
    renderPage(<ToolsPage />);
    expect(await screen.findByText("No interrupted installs.")).toBeInTheDocument();
  });
});

describe("keyboard", () => {
  it("opens the take-over dialog from the keyboard and closes it with Escape", async () => {
    const user = userEvent.setup();
    renderPage(<ToolsPage />, { games: [foreignGame("steam:11", "Alpha Quest", [{}])] });
    const alpha = await screen.findByTestId("foreign-steam:11-decky_framegen");
    within(alpha).getByRole("button", { name: "Take over" }).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("collapses a section with the keyboard", async () => {
    const user = userEvent.setup();
    renderPage(<ToolsPage />);
    const head = await screen.findByRole("button", { name: "Diagnostics" });
    head.focus();
    await user.keyboard("{Enter}");
    expect(head).toHaveAttribute("aria-expanded", "false");
  });
});
