import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { DetailsPanel } from "../panels/DetailsPanel";
import { flowTiming } from "../changeFlow";
import { foreignGame, helixGame, heroicGame, mergedGame, noFolderGame, plainGame } from "./devGames";
import { gameOf, handle, paramsOf, renderPanel, transportFor } from "./testkit";

const user = () => userEvent.setup();

const picker = vi.hoisted(() => ({ pickFolder: vi.fn(async (): Promise<string | null> => null), canPickFolder: vi.fn(() => false) }));
vi.mock("../platform", async (importOriginal) => ({ ...(await importOriginal<typeof import("../platform")>()), ...picker }));

beforeEach(() => {
  flowTiming.pollMs = 10;
});
afterEach(() => {
  vi.restoreAllMocks();
  picker.pickFolder.mockReset().mockResolvedValue(null);
  picker.canPickFolder.mockReset().mockReturnValue(false);
});

const has = (id: string) => screen.queryByTestId(id) !== null;

describe("which blocks appear", () => {
  it("shows facts, launch options, folder, OptiScaler name and recording for a plain Steam game, and nothing that does not apply", async () => {
    renderPanel(DetailsPanel, gameOf(plainGame.id));
    expect(await screen.findByTestId("details-facts")).toBeInTheDocument();
    expect(await screen.findByText(/WINEDLLOVERRIDES/)).toBeInTheDocument();
    for (const id of ["details-launch", "details-folder", "details-opti-name", "details-recording", "details-danger"]) {
      expect(has(id)).toBe(true);
    }
    for (const id of ["details-write-target", "details-helix", "details-foreign"]) expect(has(id)).toBe(false);
    // Leftovers only appear when there are some.
    expect(has("details-leftovers")).toBe(false);
  });

  it("lists the facts of the game, with copy buttons", async () => {
    renderPanel(DetailsPanel, gameOf(plainGame.id));
    const facts = await screen.findByTestId("details-facts");
    expect(within(facts).getByText("DirectX 12")).toBeInTheDocument();
    expect(within(facts).getByText("DLSS, FSR 3")).toBeInTheDocument();
    expect(within(facts).getByText("Easy Anti-Cheat")).toBeInTheDocument();
    expect(within(facts).getByText("lantern-drift")).toBeInTheDocument();
    expect(within(facts).getByText(/writes here/)).toBeInTheDocument();
    expect(within(facts).getAllByRole("button", { name: "Copy" }).length).toBeGreaterThanOrEqual(3);
    expect(within(facts).getByRole("button", { name: "Open game folder" })).toBeInTheDocument();
  });

  it("shows the executable folder, the Wine prefix and what MAKO matches (games.details)", async () => {
    const transport = transportFor();
    handle(transport, "games.details", ({ id }) => ({
      id,
      exe_dir: "/g/lantern/Binaries/Win64",
      exe: "LanternDrift-Win64-Shipping.exe",
      wine_prefix: "/home/player/.local/share/Steam/steamapps/compatdata/9100001/pfx",
      sources: [],
      mako: { profile: "lantern-drift", executables: ["LanternDrift-Win64-Shipping.exe"] },
    }));
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const facts = await screen.findByTestId("details-facts");
    expect(await within(facts).findByText("/g/lantern/Binaries/Win64")).toBeInTheDocument();
    expect(within(facts).getByText("/home/player/.local/share/Steam/steamapps/compatdata/9100001/pfx")).toBeInTheDocument();
    expect(within(facts).getByText("MAKO matches")).toBeInTheDocument();
    expect(within(facts).getAllByText("LanternDrift-Win64-Shipping.exe")).toHaveLength(2);
  });

  it("lists each entry of a merged game with its folder and its own launch options", async () => {
    renderPanel(DetailsPanel, gameOf(mergedGame.id));
    const sources = await screen.findByTestId("details-sources");
    const entries = within(sources).getAllByRole("listitem");
    expect(entries).toHaveLength(2);
    expect(entries[0]).toHaveTextContent("heroic:epic:moss-harbor");
    expect(entries[0]).toHaveTextContent("DLL overrides");
    expect(entries[1]).toHaveTextContent("steam:shortcut:3000001");
    expect(entries[1]).toHaveTextContent("Current launch options");
    expect(entries[1]).toHaveTextContent(/writes here/);
  });

  it("shows the write target selector only for a game with more than one source", async () => {
    renderPanel(DetailsPanel, gameOf(mergedGame.id));
    expect(await screen.findByTestId("details-write-target")).toBeInTheDocument();
    expect(screen.getAllByText(/writes here/).length).toBeGreaterThan(0);
  });

  it("shows HelixSR's form only with a HelixSR install, the foreign block only with another tool's install", async () => {
    const helix = renderPanel(DetailsPanel, gameOf(helixGame.id));
    expect(await screen.findByTestId("details-helix")).toBeInTheDocument();
    expect(await screen.findByText("Sharpening")).toBeInTheDocument();
    helix.unmount();
    renderPanel(DetailsPanel, gameOf(foreignGame.id));
    expect(await screen.findByTestId("details-foreign")).toBeInTheDocument();
    expect(has("details-helix")).toBe(false);
    // Another tool's slot: OptiScaler's name is not ours to change.
    expect(has("details-opti-name")).toBe(false);
  });

  it("explains an unknown folder and offers to choose one", async () => {
    renderPanel(DetailsPanel, gameOf(noFolderGame.id));
    expect(await screen.findByTestId("details-folder-unknown")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose game folder…" })).toBeInTheDocument();
    expect(has("details-opti-name")).toBe(false);
  });

  it("hides frame recording with the reason for Heroic and Lutris", async () => {
    renderPanel(DetailsPanel, gameOf(heroicGame.id));
    const section = await screen.findByTestId("details-recording");
    await waitFor(() => expect(within(section).getByText(/only available for Steam games/)).toBeInTheDocument());
    expect(within(section).queryByRole("radio")).toBeNull();
  });

  it("lists the entries a Heroic game's launch options hold", async () => {
    renderPanel(DetailsPanel, gameOf(heroicGame.id));
    expect(await screen.findByText("MAKO wrapper")).toBeInTheDocument();
    expect(screen.getByText(/Only the entries this tool added/)).toBeInTheDocument();
  });
});

describe("write target", () => {
  async function chooseHeroic() {
    const u = user();
    await u.click(await screen.findByRole("button", { name: /Entry that receives launch options/ }));
    await u.click(await screen.findByRole("option", { name: /heroic:epic:moss-harbor/ }));
    return u;
  }

  it("changes where launch options are written and shows what was moved", async () => {
    const { transport, onChanged } = renderPanel(DetailsPanel, gameOf(mergedGame.id));
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    const result = await screen.findByTestId("details-write-target-result");
    expect(result).toHaveTextContent("Heroic · Epic");
    expect(result).toHaveTextContent("Nothing of this tool's needed to move.");
    expect(paramsOf(transport, "games.change_write_target")).toEqual([{ id: mergedGame.id, target: "heroic:epic:moss-harbor" }]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("reports the migration when the wrapper and DLL overrides moved", async () => {
    const transport = transportFor();
    handle(transport, "games.change_write_target", ({ id, target }) => ({
      game: id,
      old: "steam:shortcut:3000001",
      new: target,
      migration: { mako_wrapper: true, dll_overrides: ["dxgi", "winmm"] },
    }));
    renderPanel(DetailsPanel, gameOf(mergedGame.id), { transport });
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    const result = await screen.findByTestId("details-write-target-result");
    expect(result).toHaveTextContent("The MAKO wrapper was moved.");
    expect(result).toHaveTextContent("DLL overrides moved: dxgi, winmm.");
  });

  it("shows a refusal that has no flow of its own as an error", async () => {
    const transport = transportFor();
    handle(transport, "games.change_write_target", ({ id, target }) => {
      throw api.makeRpcError("invalid_write_target", { game: id, target });
    });
    const { onChanged } = renderPanel(DetailsPanel, gameOf(mergedGame.id), { transport });
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    expect(await screen.findByText("That launcher entry cannot receive this game's launch options.")).toBeInTheDocument();
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("asks to close Steam, closes it, tries again and starts Steam afterwards", async () => {
    const transport = transportFor();
    let attempts = 0;
    handle(transport, "games.change_write_target", ({ id, target }) => {
      attempts += 1;
      if (attempts === 1) throw api.makeRpcError("steam_must_close", {});
      return { game: id, old: "steam:shortcut:3000001", new: target, migration: { mako_wrapper: false, dll_overrides: [] } };
    });
    handle(transport, "steam.shutdown", () => true);
    handle(transport, "steam.start", () => null);
    renderPanel(DetailsPanel, gameOf(mergedGame.id), { transport });
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    const dialog = await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    expect(within(dialog).getByRole("button", { name: "Close Steam and apply" })).toHaveFocus();
    await u.click(within(dialog).getByRole("button", { name: "Close Steam and apply" }));
    expect(await screen.findByTestId("details-write-target-result")).toBeInTheDocument();
    expect(attempts).toBe(2);
    expect(paramsOf(transport, "steam.shutdown")).toHaveLength(1);
    expect(paramsOf(transport, "steam.start")).toHaveLength(1);
  });

  it("changes nothing when the user cancels the Steam dialog (Escape cancels too)", async () => {
    const transport = transportFor();
    handle(transport, "games.change_write_target", () => {
      throw api.makeRpcError("steam_must_close", {});
    });
    const { onChanged } = renderPanel(DetailsPanel, gameOf(mergedGame.id), { transport });
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    await u.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(paramsOf(transport, "games.change_write_target")).toHaveLength(1);
    expect(screen.queryByTestId("details-write-target-result")).toBeNull();
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("waits for the user to close Heroic and then goes on by itself", async () => {
    const transport = transportFor();
    let attempts = 0;
    handle(transport, "games.change_write_target", ({ id, target }) => {
      attempts += 1;
      if (attempts === 1) throw api.makeRpcError("launcher_must_close", { launcher: "heroic" });
      return { game: id, old: "steam:shortcut:3000001", new: target, migration: { mako_wrapper: false, dll_overrides: [] } };
    });
    let polls = 0;
    handle(transport, "launch.launchers", () => {
      polls += 1;
      return [{ launcher: "heroic", found: true, flatpak: false, running: polls < 3, write_mode: "file", games: 1 }];
    });
    renderPanel(DetailsPanel, gameOf(mergedGame.id), { transport });
    const u = await chooseHeroic();
    await u.click(screen.getByRole("button", { name: "Write here instead" }));
    await screen.findByRole("dialog", { name: "Please close Heroic first" });
    expect(await screen.findByTestId("details-write-target-result")).toBeInTheDocument();
    expect(attempts).toBe(2);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("game folder", () => {
  it("checks the path, sends it to the backend and scans again", async () => {
    const { transport, onChanged } = renderPanel(DetailsPanel, gameOf(noFolderGame.id));
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Choose game folder…" }));
    const field = screen.getByRole("textbox", { name: "Game folder" });
    await u.type(field, "games/orchard");
    await u.click(screen.getByRole("button", { name: "Use this folder" }));
    expect(await screen.findByText("Enter the full path, starting with /.")).toBeInTheDocument();
    expect(paramsOf(transport, "games.set_manual_folder")).toHaveLength(0);
    await u.clear(field);
    await u.type(field, "/home/player/Games/orchard");
    await u.click(screen.getByRole("button", { name: "Use this folder" }));
    expect(await screen.findByText("The folder was saved and the games were scanned again.")).toBeInTheDocument();
    expect(paramsOf(transport, "games.set_manual_folder")).toEqual([{ id: noFolderGame.id, folder: "/home/player/Games/orchard" }]);
    expect(paramsOf(transport, "games.scan")).toHaveLength(1);
    expect(onChanged).toHaveBeenCalled();
  });

  it("shows what the backend says about a folder that does not exist", async () => {
    const { transport, onChanged } = renderPanel(DetailsPanel, gameOf(noFolderGame.id));
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Choose game folder…" }));
    await u.type(screen.getByRole("textbox", { name: "Game folder" }), "/missing/place");
    await u.click(screen.getByRole("button", { name: "Use this folder" }));
    expect(await screen.findByText("There is no folder at /missing/place.")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Game folder" })).toHaveAttribute("aria-invalid", "true");
    expect(paramsOf(transport, "games.scan")).toHaveLength(0);
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("opens the system folder picker and uses the chosen folder", async () => {
    picker.canPickFolder.mockReturnValue(true);
    picker.pickFolder.mockResolvedValueOnce("/home/player/Games/orchard");
    const { transport, onChanged } = renderPanel(DetailsPanel, gameOf(noFolderGame.id));
    await user().click(await screen.findByRole("button", { name: "Choose game folder…" }));
    expect(await screen.findByText("The folder was saved and the games were scanned again.")).toBeInTheDocument();
    expect(picker.pickFolder).toHaveBeenCalledWith(expect.objectContaining({ title: `Choose the folder of ${noFolderGame.display_title}` }));
    expect(paramsOf(transport, "games.set_manual_folder")).toEqual([{ id: noFolderGame.id, folder: "/home/player/Games/orchard" }]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("keeps the typed field when the picker is cancelled, and Browse… opens it again", async () => {
    picker.canPickFolder.mockReturnValue(true);
    picker.pickFolder.mockResolvedValueOnce(null).mockResolvedValueOnce("/srv/games/orchard");
    const { transport } = renderPanel(DetailsPanel, gameOf(noFolderGame.id));
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Choose game folder…" }));
    expect(await screen.findByRole("textbox", { name: "Game folder" })).toHaveValue("");
    expect(paramsOf(transport, "games.set_manual_folder")).toHaveLength(0);
    await u.click(screen.getByRole("button", { name: "Browse…" }));
    await waitFor(() => expect(paramsOf(transport, "games.set_manual_folder")).toEqual([{ id: noFolderGame.id, folder: "/srv/games/orchard" }]));
  });

  it("can forget a folder that was chosen by hand", async () => {
    const game = gameOf(plainGame.id);
    game.folder_origin = "manual";
    const { transport } = renderPanel(DetailsPanel, game);
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Forget the chosen folder" }));
    expect(await screen.findByText(/The chosen folder was forgotten/)).toBeInTheDocument();
    expect(paramsOf(transport, "games.set_manual_folder")).toEqual([{ id: plainGame.id, folder: null }]);
  });
});

describe("OptiScaler file name", () => {
  async function pick(name: RegExp) {
    const u = user();
    await u.click(await screen.findByRole("button", { name: /OptiScaler file name/ }));
    await u.click(await screen.findByRole("option", { name }));
    return u;
  }

  it("shows the name in use, why it was chosen and when to try which", async () => {
    renderPanel(DetailsPanel, gameOf(plainGame.id));
    const section = await screen.findByTestId("details-opti-name");
    expect(await within(section).findByText(/already installed as dxgi.dll/)).toBeInTheDocument();
    const u = user();
    await u.click(within(section).getByRole("button", { name: "Which name should I try?" }));
    expect(within(section).getByText(/First fallback/)).toBeInTheDocument();
    expect(within(section).getByText("winmm.dll")).toBeInTheDocument();
  });

  it("changes the name through the confirmation questions and says what happened", async () => {
    const transport = transportFor();
    const seen: unknown[] = [];
    handle(transport, "scaler.set_opti_name", ({ id, name, confirmations }) => {
      seen.push(confirmations);
      if (confirmations.length === 0) {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "download", components: [{ key: "optiscaler", component: "optiscaler", version: "0.7.9", size: 9_437_184 }], total_bytes: 9_437_184 } });
      }
      return {
        game: id, backend: "fsr4:lite_lossy", previous: "fsr4:lite_lossy", kind: "update", optiscaler_name: name, moved_aside: [], kept: [],
        downloaded: [], launch: [], steam_restarted: false, combo_warning: null, frame_generation: null,
      };
    });
    const { onChanged } = renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = await pick(/winmm.dll/);
    await u.click(screen.getByRole("button", { name: "Use this name" }));
    const dialog = await screen.findByRole("dialog", { name: "Need to download 1 file" });
    expect(dialog).toHaveTextContent("9 MB");
    await u.click(within(dialog).getByRole("button", { name: "Download and continue" }));
    expect(await screen.findByTestId("details-opti-done")).toHaveTextContent("OptiScaler is now installed as winmm.dll.");
    expect(seen).toHaveLength(2);
    expect(seen[1]).toEqual([{ kind: "download", components: [{ key: "optiscaler", component: "optiscaler", version: "0.7.9", size: 9_437_184 }], total_bytes: 9_437_184 }]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("changes nothing when the user declines a question", async () => {
    const transport = transportFor();
    handle(transport, "scaler.set_opti_name", () => {
      throw api.makeRpcError("needs_confirmation", { next: { kind: "anti_cheat", vendors: ["easy_anti_cheat"] } });
    });
    const { onChanged } = renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = await pick(/version.dll/);
    await u.click(screen.getByRole("button", { name: "Use this name" }));
    const dialog = await screen.findByRole("alertdialog", { name: /Lantern Drift uses anti-cheat \(Easy Anti-Cheat\)/ });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await u.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(paramsOf(transport, "scaler.set_opti_name")).toHaveLength(1);
    expect(screen.queryByTestId("details-opti-done")).toBeNull();
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("goes back to the automatic name", async () => {
    const game = gameOf(plainGame.id);
    game.optiscaler_name = "winmm.dll";
    const transport = transportFor();
    handle(transport, "scaler.opti_names", () => ({
      current: "winmm.dll",
      chosen: "winmm.dll",
      auto: { name: "dxgi.dll", reason: "default" },
      options: ["dxgi.dll", "winmm.dll"],
    }));
    const { transport: used } = renderPanel(DetailsPanel, game, { transport });
    const u = await pick(/Automatic \(dxgi.dll\)/);
    await u.click(screen.getByRole("button", { name: "Use this name" }));
    await screen.findByTestId("details-opti-done");
    expect((paramsOf(used, "scaler.set_opti_name")[0] as { name: string | null }).name).toBeNull();
  });
});

describe("HelixSR settings", () => {
  it("edits the settings, counts the changes and writes only what changed; default means no line", async () => {
    const { transport, onChanged } = renderPanel(DetailsPanel, gameOf(helixGame.id));
    const u = user();
    const section = await screen.findByTestId("details-helix");
    // The sharpener starts as rcas (from the ini); set it to default and Wave size to 32.
    await u.click(await within(section).findByRole("button", { name: /Sharpening: RCAS/ }));
    await u.click(await screen.findByRole("option", { name: "Default" }));
    await u.click(within(section).getByRole("button", { name: /Wave size/ }));
    await u.click(await screen.findByRole("option", { name: "32" }));
    expect(await screen.findByText("2 changes are not applied yet")).toBeInTheDocument();
    await u.click(screen.getByRole("button", { name: "Apply" }));
    expect(await within(section).findByText("The settings were saved.")).toBeInTheDocument();
    expect(paramsOf(transport, "scaler.hx_set_settings")).toEqual([
      { id: helixGame.id, values: { "Sharpening.Sharpener": null, "Compatibility.WaveSize": "32" } },
    ]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("discards changes and disables a setting the installed HelixSR does not read", async () => {
    renderPanel(DetailsPanel, gameOf(helixGame.id));
    const u = user();
    const section = await screen.findByTestId("details-helix");
    expect(await within(section).findByText("The installed HelixSR does not read this setting.")).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: /Network resolution/ })).toBeDisabled();
    await u.click(within(section).getByRole("button", { name: /int8 network/ }));
    await u.click(await screen.findByRole("option", { name: "On" }));
    expect(await screen.findByText("1 change is not applied yet")).toBeInTheDocument();
    await u.click(screen.getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(screen.queryByText("1 change is not applied yet")).toBeNull());
  });

  it("labels the settings of a HelixSR newer than the tested versions as unverified", async () => {
    const transport = transportFor();
    handle(transport, "scaler.info", (params) => ({
      game: params.id, backend: null, proxy_dll: null, version: "3.5.0", issues: [], update: null, hx_upscaler: null,
      hx_upscalers: [], frame_generation: null, unverified: true, anr_model_size: null,
    }));
    renderPanel(DetailsPanel, gameOf(helixGame.id), { transport });
    expect(await screen.findByTestId("details-helix-unverified")).toHaveTextContent("Unverified");
  });

  it("offers WaveSize = 64 when the log says wave32 on an RDNA 3 or newer GPU", async () => {
    const { transport } = renderPanel(DetailsPanel, gameOf(helixGame.id));
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Set WaveSize = 64" }));
    await waitFor(() => expect(paramsOf(transport, "scaler.hx_set_settings")).toEqual([{ id: helixGame.id, values: { "Compatibility.WaveSize": "64" } }]));
  });
});

describe("frame recording", () => {
  it("switches the mode and shows the explanation of the one chosen", async () => {
    const { transport } = renderPanel(DetailsPanel, gameOf(plainGame.id));
    const u = user();
    const section = await screen.findByTestId("details-recording");
    await u.click(await within(section).findByRole("radio", { name: "Burst" }));
    await waitFor(() => expect(paramsOf(transport, "recording.set")).toEqual([{ id: plainGame.id, mode: "burst" }]));
    expect(await within(section).findByText(/Frame generation pauses/)).toBeInTheDocument();
    await u.click(within(section).getByRole("radio", { name: "Off" }));
    await waitFor(() => expect(paramsOf(transport, "recording.set")[1]).toEqual({ id: plainGame.id, mode: null }));
  });
});

describe("another tool's install", () => {
  it("takes over after a confirmation and shows the manual steps with a copy button", async () => {
    const transport = transportFor();
    handle(transport, "tools.takeover", ({ id }) => ({
      game: id,
      tool: "decky_framegen",
      moved: [["/g/winmm.dll", "/g/backup/winmm.dll"]],
      ini_restored: [],
      launch_removed: [],
      manual_steps: [{ kind: "remove_launch_fragment", text: "~/fgmod/fgmod %command%" }],
      left_in_place: ["/g/extra.dll"],
      suggested: "fsr4:lite_lossy",
    }));
    const { onChanged } = renderPanel(DetailsPanel, gameOf(foreignGame.id), { transport });
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Take over" }));
    const dialog = await screen.findByRole("dialog", { name: "Take over Decky Framegen's install?" });
    expect(within(dialog).getByRole("button", { name: "Take over" })).toHaveFocus();
    await u.click(within(dialog).getByRole("button", { name: "Take over" }));
    const manual = await screen.findByTestId("details-takeover-manual");
    expect(within(manual).getByText("~/fgmod/fgmod %command%")).toBeInTheDocument();
    expect(within(manual).getByRole("button", { name: "Copy" })).toBeInTheDocument();
    expect(screen.getByTestId("details-takeover-result")).toHaveTextContent("1 file moved into the backup folder");
    expect(screen.getByText("/g/extra.dll")).toBeInTheDocument();
    expect(paramsOf(transport, "tools.takeover")).toEqual([{ id: foreignGame.id }]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("does nothing when the user says not now, and shows a refusal", async () => {
    const transport = transportFor();
    handle(transport, "tools.takeover", () => {
      throw api.makeRpcError("nothing_to_take_over", {});
    });
    renderPanel(DetailsPanel, gameOf(foreignGame.id), { transport });
    const u = user();
    await u.click(await screen.findByRole("button", { name: "Take over" }));
    await u.click(await screen.findByRole("button", { name: "Not now" }));
    expect(paramsOf(transport, "tools.takeover")).toHaveLength(0);
    await u.click(screen.getByRole("button", { name: "Take over" }));
    const dialog = await screen.findByRole("dialog", { name: /Take over/ });
    await u.click(within(dialog).getByRole("button", { name: "Take over" }));
    expect(await screen.findByText(/cannot be taken over automatically/)).toBeInTheDocument();
  });
});

describe("leftovers", () => {
  const items: api.ResultOf<"tools.leftovers"> = [
    { path: "/g/a.b", tool: "decky_framegen", safe_to_delete: true, kind: "stale_backup", original: null },
    { path: "/g/big", tool: "decky_framegen", safe_to_delete: true, kind: "empty_folder", original: null },
    { path: "/g/dxgi.dll", tool: "unknown", safe_to_delete: false, kind: "orphaned_proxy", original: null },
  ];

  it("moves the safe ones to the trash and reports an item too large to trash as left in place", async () => {
    const transport = transportFor();
    handle(transport, "tools.leftovers", () => items);
    handle(transport, "tools.remove_leftovers", ({ paths }) => ({ removed: paths.filter((path) => path !== "/g/big"), skipped: [], too_large: ["/g/big"] }));
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const section = await screen.findByTestId("details-leftovers");
    expect(await within(section).findByText("Not removed automatically")).toBeInTheDocument();
    expect(within(section).getAllByRole("checkbox")).toHaveLength(2);
    await u.click(within(section).getByRole("button", { name: "Move 2 files to the trash" }));
    const result = await within(section).findByTestId("details-leftovers-result");
    expect(result).toHaveTextContent("1 file was moved to the trash.");
    expect(within(result).getByTestId("details-leftovers-too-large")).toHaveTextContent("/g/big");
    expect(within(result).getByTestId("details-leftovers-too-large")).toHaveTextContent("still in place");
    expect(paramsOf(transport, "tools.remove_leftovers")).toEqual([{ id: plainGame.id, paths: ["/g/a.b", "/g/big"] }]);
  });

  it("sends only what is still ticked", async () => {
    const transport = transportFor();
    handle(transport, "tools.leftovers", () => items);
    handle(transport, "tools.remove_leftovers", ({ paths }) => ({ removed: paths, skipped: [], too_large: [] }));
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const section = await screen.findByTestId("details-leftovers");
    await u.click(await within(section).findByRole("checkbox", { name: /\/g\/big/ }));
    await u.click(within(section).getByRole("button", { name: "Move 1 file to the trash" }));
    await within(section).findByTestId("details-leftovers-result");
    expect(paramsOf(transport, "tools.remove_leftovers")).toEqual([{ id: plainGame.id, paths: ["/g/a.b"] }]);
  });
});

describe("remove all settings", () => {
  const uninstalled = (id: string): api.ResultOf<"scaler.uninstall"> => ({
    game: id, backend: "fsr4:lite_lossy", restored: ["a.dll", "b.dll"], left_in_place: [], launch: [], steam_restarted: false,
  });

  async function openAndConfirm(u: ReturnType<typeof user>) {
    await u.click(await screen.findByRole("button", { name: "Remove all settings for this game" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove from Lantern Drift" });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    return dialog;
  }

  it("runs the upscaler uninstall and then MAKO off, reporting each step", async () => {
    const transport = transportFor();
    handle(transport, "scaler.uninstall", ({ id }) => uninstalled(id));
    handle(transport, "mako.disable", ({ id }) => ({ game: id, launch: [], profile_removed: null }));
    const { onChanged } = renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const dialog = await openAndConfirm(u);
    expect(within(dialog).getByRole("checkbox", { name: /Also remove the MAKO profile/ })).not.toBeChecked();
    await u.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText("All the settings you chose were removed.")).toBeInTheDocument();
    const steps = screen.getByTestId("details-danger-steps");
    expect(steps).toHaveTextContent("2 files put back");
    expect(steps).toHaveTextContent("The MAKO wrapper was taken out of the launch options.");
    expect(paramsOf(transport, "scaler.uninstall")).toEqual([expect.objectContaining({ id: plainGame.id, remove_settings: true, confirmations: [] })]);
    expect(paramsOf(transport, "mako.disable")).toEqual([{ id: plainGame.id, remove_profile: false }]);
    expect(onChanged).toHaveBeenCalled();
  });

  it("removes the MAKO profile too when asked", async () => {
    const transport = transportFor();
    handle(transport, "scaler.uninstall", ({ id }) => uninstalled(id));
    handle(transport, "mako.disable", ({ id }) => ({ game: id, launch: [], profile_removed: "lantern-drift" }));
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const dialog = await openAndConfirm(u);
    await u.click(within(dialog).getByRole("checkbox", { name: /Also remove the MAKO profile/ }));
    await u.click(within(dialog).getByRole("button", { name: "Remove" }));
    await screen.findByText("All the settings you chose were removed.");
    expect(paramsOf(transport, "mako.disable")).toEqual([{ id: plainGame.id, remove_profile: true }]);
    expect(screen.getByTestId("details-danger-steps")).toHaveTextContent("profile lantern-drift was removed");
  });

  it("stops at the first failure and says that nothing was done and what was not done", async () => {
    const transport = transportFor();
    handle(transport, "scaler.uninstall", () => {
      throw api.makeRpcError("game_running", { game: "x" });
    });
    handle(transport, "mako.disable", ({ id }) => ({ game: id, launch: [], profile_removed: null }));
    const { onChanged } = renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const dialog = await openAndConfirm(u);
    await u.click(within(dialog).getByRole("button", { name: "Remove" }));
    const failed = await screen.findByTestId("details-danger-failed");
    expect(failed).toHaveTextContent("The removal stopped at a failed step.");
    expect(failed).toHaveTextContent("Nothing was changed.");
    expect(failed).toHaveTextContent("Not done: Remove the upscaler, Switch MAKO off.");
    expect(paramsOf(transport, "mako.disable")).toHaveLength(0);
    expect(onChanged).not.toHaveBeenCalled();
  });

  it("tells what was done when a later step fails", async () => {
    const transport = transportFor();
    handle(transport, "scaler.uninstall", ({ id }) => uninstalled(id));
    handle(transport, "mako.disable", () => {
      throw api.makeRpcError("mako_config_missing", { path: "/x" });
    });
    const { onChanged } = renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const dialog = await openAndConfirm(u);
    await u.click(within(dialog).getByRole("button", { name: "Remove" }));
    const failed = await screen.findByTestId("details-danger-failed");
    expect(failed).toHaveTextContent("Done: Remove the upscaler.");
    expect(failed).toHaveTextContent("Not done: Switch MAKO off.");
    expect(screen.getByTestId("details-danger-steps")).toHaveTextContent("MAKO's configuration file was not found.");
    expect(onChanged).toHaveBeenCalled();
  });

  it("leaves the upscaler alone while the game runs, but still switches MAKO off", async () => {
    const transport = transportFor();
    handle(transport, "scaler.uninstall", ({ id }) => uninstalled(id));
    handle(transport, "mako.disable", ({ id }) => ({ game: id, launch: [], profile_removed: null }));
    const game = gameOf(plainGame.id);
    game.running = true;
    renderPanel(DetailsPanel, game, { transport });
    const u = user();
    const dialog = await openAndConfirm(u);
    expect(within(dialog).getByRole("checkbox", { name: /^Upscaler/ })).toBeDisabled();
    await u.click(within(dialog).getByRole("button", { name: "Remove" }));
    await screen.findByText("All the settings you chose were removed.");
    expect(paramsOf(transport, "scaler.uninstall")).toHaveLength(0);
    expect(paramsOf(transport, "mako.disable")).toHaveLength(1);
  });

  it("is a keyboard flow: the button opens the dialog and Escape closes it without changes", async () => {
    const transport = transportFor();
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const u = user();
    const button = await screen.findByRole("button", { name: "Remove all settings for this game" });
    button.focus();
    await u.keyboard("{Enter}");
    await screen.findByRole("alertdialog");
    await u.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(paramsOf(transport, "scaler.uninstall")).toHaveLength(0);
    expect(paramsOf(transport, "mako.disable")).toHaveLength(0);
  });

  it("is disabled with its reason when this tool set nothing up", async () => {
    const game = gameOf(heroicGame.id);
    renderPanel(DetailsPanel, game);
    const button = await screen.findByRole("button", { name: "Remove all settings for this game" });
    expect(button).toHaveAttribute("aria-disabled", "true");
  });
});

describe("languages", () => {
  const ids = [plainGame.id, mergedGame.id, helixGame.id, foreignGame.id, noFolderGame.id, heroicGame.id];
  it.each(["en", "zh-TW"] as const)("renders every game without a missing message key in %s", async (language) => {
    const missing = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    for (const id of ids) {
      const transport = transportFor();
      handle(transport, "tools.leftovers", () => [{ path: "/g/a", tool: "decky_framegen", safe_to_delete: true, kind: "stale_backup", original: null }]);
      const { container, unmount } = renderPanel(DetailsPanel, gameOf(id), { language, transport });
      await screen.findByTestId("details-facts");
      await waitFor(() => expect(container.textContent).not.toMatch(/Loading|載入/));
      await new Promise((resolve) => setTimeout(resolve, 30));
      expect(container.textContent).not.toMatch(/\b(details|logs|launcher|foreign|dialog|action)\.[A-Za-z_]+/);
      if (language === "zh-TW") expect(screen.getByRole("heading", { name: "這款遊戲" })).toBeInTheDocument();
      unmount();
    }
    expect(missing).not.toHaveBeenCalled();
  });
});

describe("repeated %command%", () => {
  it("shows the problem and the fixed text, and the fix calls launch.fix_command", async () => {
    const transport = transportFor();
    const doubled = 'WINEDLLOVERRIDES="xinput1_4=n,b" %command% ~/.local/bin/mako-launch %command%';
    const fixed = 'WINEDLLOVERRIDES="xinput1_4=n,b" ~/.local/bin/mako-launch %command%';
    let current = doubled;
    handle(transport, "launch.view", () => ({
      has_mako_wrapper: true,
      dll_overrides: { xinput1_4: "n,b" },
      raw: current,
      command_fix: current === doubled ? fixed : null,
    }));
    handle(transport, "launch.fix_command", ({ id }) => {
      current = fixed;
      transport.emit({ type: "game_changed", id });
      return { target: id, launch: "steam_launch_options", outcome: "added", route: "file", options: fixed };
    });
    renderPanel(DetailsPanel, gameOf(plainGame.id), { transport });
    const block = await screen.findByTestId("details-command-fix");
    expect(within(block).getByText(/more than once/)).toBeInTheDocument();
    expect(within(block).getByText(fixed)).toBeInTheDocument();
    await user().click(within(block).getByRole("button", { name: "Fix launch options" }));
    await waitFor(() => expect(paramsOf(transport, "launch.fix_command")).toEqual([{ id: plainGame.id }]));
    await waitFor(() => expect(has("details-command-fix")).toBe(false));
  });

  it("shows nothing for options with a single %command%", async () => {
    renderPanel(DetailsPanel, gameOf(plainGame.id));
    expect(await screen.findByText(/WINEDLLOVERRIDES/)).toBeInTheDocument();
    expect(has("details-command-fix")).toBe(false);
  });
});
