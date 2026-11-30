import { api } from "@fgsa/ui";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { tasksStore } from "../store/tasks";
import { applyResult, callsTo, component, defaultOptions, installBackend, makeGame, makePlan, makoGame, makoStatus } from "../test/fixtures";
import type { Confirmation } from "../types";
import { buildHelixSr, chooseUpscaler, disableMako, enableMako, fixGame, outdatedComponents, removeUpscaler, saferAlternative, updateAll, updateCount } from "./actions";
import { runConfirmed } from "./confirmations";

const user = userEvent.setup();

const question = {
  download: { kind: "download", components: [{ key: "fsr4-dll:rx7000", component: "fsr4-dll", version: "dll-2026-11-05", size: 9_437_184 }], total_bytes: 9_437_184 } as Confirmation,
  lossy: { kind: "one_time_warning", key: "fsr4_lossy_r2", text_source: null } as Confirmation,
  antiCheat: { kind: "anti_cheat", vendors: ["easy_anti_cheat"] } as Confirmation,
};

/** `scaler.apply` that asks the given questions in order and succeeds once all were answered. */
function asking(questions: Confirmation[], onSuccess = () => applyResult()) {
  return (params: api.ParamsOf<"scaler.apply">) => {
    const next = questions[params.confirmations.length];
    if (next) throw api.makeRpcError("needs_confirmation", { next });
    return onSuccess();
  };
}

const dialog = () => screen.findByRole("dialog");
const press = async (name: string | RegExp) => user.click(await screen.findByRole("button", { name }));

describe("choosing an upscaler: plan, confirmations in the backend's order, apply", () => {
  it("shows the plan, asks each question and sends the answers it was given", async () => {
    const game = makeGame({ anti_cheat: ["easy_anti_cheat"] });
    const transport = installBackend({
      "scaler.plan": () => makePlan({ backend: "fsr4:lossy" }),
      "scaler.apply": asking([question.download, question.lossy, question.antiCheat]),
    });
    const done = chooseUpscaler(game, "fsr4:lossy");

    expect(await dialog()).toHaveAccessibleName("Install FSR 4.1 Lossy?");
    expect(screen.getByText(/Download 1 file \(9 MB\)/)).toBeInTheDocument();
    await press("Install FSR 4.1 Lossy");

    expect(await screen.findByRole("dialog", { name: "Need to download 1 file" })).toBeInTheDocument();
    expect(screen.getByText(/FSR 4.1 DLL dll-2026-11-05 \(9 MB\)/)).toBeInTheDocument();
    await press("Download and continue");

    expect(await screen.findByRole("dialog", { name: "Before you use FSR 4.1 Lossy" })).toBeInTheDocument();
    await press("I understand, continue");

    expect(await screen.findByRole("dialog", { name: "Test Game uses anti-cheat (Easy Anti-Cheat)" })).toBeInTheDocument();
    await press("I understand the risk, install anyway");

    expect(await done).toBe("done");
    const applies = callsTo(transport, "scaler.apply") as Array<{ confirmations: Confirmation[]; id: string; backend: string }>;
    expect(applies).toHaveLength(4);
    expect(applies[3]).toMatchObject({ id: "steam:1001", backend: "fsr4:lossy", confirmations: [question.download, question.lossy, question.antiCheat] });
    expect(applies.every((call) => typeof (call as { task_id?: string }).task_id === "string")).toBe(true);
  });

  it("uses the risky dialogs' safe default (the Cancel button has the focus)", async () => {
    installBackend({ "scaler.plan": () => makePlan(), "scaler.apply": asking([question.antiCheat]) });
    void chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Install FSR 4.1 Exact");
    expect(await screen.findByRole("dialog", { name: /uses anti-cheat/ })).toHaveAttribute("data-destructive", "true");
  });

  it("changes nothing when the user declines a question", async () => {
    const transport = installBackend({
      "scaler.plan": () => makePlan(),
      "scaler.apply": asking([question.download, question.antiCheat]),
    });
    const done = chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Install FSR 4.1 Exact");
    await press("Download and continue");
    await screen.findByRole("dialog", { name: /uses anti-cheat/ });
    await press("Cancel");
    expect(await done).toBe("cancelled");
    // The two questions were put to the backend, whose answer never became a success.
    expect(callsTo(transport, "scaler.apply")).toHaveLength(2);
    expect(callsTo(transport, "scaler.uninstall")).toHaveLength(0);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("does not call apply when the user declines the plan", async () => {
    const transport = installBackend({ "scaler.plan": () => makePlan(), "scaler.apply": () => applyResult() });
    const done = chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Cancel");
    expect(await done).toBe("cancelled");
    expect(callsTo(transport, "scaler.apply")).toHaveLength(0);
  });

  it("offers the safer variant for a lossy warning and installs that instead", async () => {
    const transport = installBackend({
      "scaler.plan": (params) => makePlan({ backend: params.backend }),
      "scaler.apply": (params) => {
        if (params.backend === "fsr4:lossy" && params.confirmations.length === 0) throw api.makeRpcError("needs_confirmation", { next: question.lossy });
        return applyResult("steam:1001", params.backend);
      },
    });
    const done = chooseUpscaler(makeGame(), "fsr4:lossy");
    await press("Install FSR 4.1 Lossy");
    await press("Use Exact instead");
    await press("Install FSR 4.1 Exact");
    expect(await done).toBe("done");
    expect((callsTo(transport, "scaler.apply") as Array<{ backend: string }>).map((call) => call.backend)).toEqual(["fsr4:lossy", "fsr4:exact"]);
    expect(saferAlternative("fsr4:lite_lossy")).toBe("fsr4:lite");
    expect(saferAlternative("fsr4:exact")).toBeNull();
  });

  it("never offers to close Steam: a change that needs it points to the desktop app and changes nothing", async () => {
    const transport = installBackend({
      "scaler.plan": () => makePlan(),
      "scaler.apply": () => {
        throw api.makeRpcError("steam_must_close", {});
      },
    });
    const done = chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Install FSR 4.1 Exact");
    expect(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).toBeInTheDocument();
    expect(screen.getByText(/not possible in Game Mode/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /close steam/i })).toBeNull();
    await press("OK");
    expect(await done).toBe("blocked");
    expect(callsTo(transport, "scaler.apply")).toHaveLength(1);
  });

  it("treats a close_steam question and a close_steam plan step the same way", async () => {
    installBackend({
      "scaler.plan": () => makePlan({ steps: [{ kind: "close_steam" }] }),
    });
    const planned = chooseUpscaler(makeGame(), "fsr4:exact");
    expect(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).toBeInTheDocument();
    await press("OK");
    expect(await planned).toBe("blocked");

    installBackend({
      "scaler.plan": () => makePlan(),
      "scaler.apply": () => {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "close_steam" } });
      },
    });
    const asked = chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Install FSR 4.1 Exact");
    expect(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /close steam/i })).toBeNull();
    await press("OK");
    expect(await asked).toBe("blocked");
  });

  it("explains why a running game cannot be changed, and why an option is blocked", async () => {
    const transport = installBackend({ "scaler.plan": () => makePlan({ running: true }) });
    const running = chooseUpscaler(makeGame(), "fsr4:exact");
    expect(await screen.findByText(/Upscaling can't be switched while the game is running/)).toBeInTheDocument();
    await press("OK");
    expect(await running).toBe("blocked");

    installBackend({ "scaler.plan": () => makePlan({ block: { kind: "wrong_api", needs: ["dx12"], game: "vulkan" } }) });
    const blocked = chooseUpscaler(makeGame(), "fsr4:exact");
    expect(await screen.findByText("Needs DirectX 12 (this game uses Vulkan)")).toBeInTheDocument();
    await press("OK");
    expect(await blocked).toBe("blocked");
    expect(callsTo(transport, "scaler.apply")).toHaveLength(0);
  });

  it("shows an error from the backend in a dialog", async () => {
    installBackend({
      "scaler.plan": () => makePlan(),
      "scaler.apply": () => {
        throw api.makeRpcError("rolled_back", { cause: { code: "download_failed", params: {}, message_key: "error.download_failed" }, restored: true });
      },
    });
    const done = chooseUpscaler(makeGame(), "fsr4:exact");
    await press("Install FSR 4.1 Exact");
    expect(await screen.findByText("The change failed and was undone. The game is as it was.")).toBeInTheDocument();
    await press("OK");
    expect(await done).toBe("failed");
  });

  it("waits for a launcher to close (5-b) and goes on by itself", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let launcherRunning = true;
      installBackend({
        "scaler.plan": () => makePlan(),
        "launch.launchers": () => [{ launcher: "heroic", found: true, flatpak: false, running: launcherRunning, write_mode: "must_close", games: 3 }],
        "scaler.apply": (params) => {
          if (params.confirmations.length === 0) throw api.makeRpcError("needs_confirmation", { next: { kind: "close_launcher", launcher: "heroic" } });
          return applyResult();
        },
      });
      const done = chooseUpscaler(makeGame(), "fsr4:exact");
      await press("Install FSR 4.1 Exact");
      expect(await screen.findByText("Please close Heroic first")).toBeInTheDocument();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2100);
      });
      expect(screen.getByText("Please close Heroic first")).toBeInTheDocument(); // still running
      launcherRunning = false;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2100);
      });
      expect(await done).toBe("done");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("repair, update and removal", () => {
  it("repairs without a question of its own, and asks the download question when the backend does", async () => {
    const transport = installBackend({
      "scaler.repair": (params) => {
        if (params.confirmations.length === 0) throw api.makeRpcError("needs_confirmation", { next: question.download });
        return applyResult();
      },
    });
    const done = fixGame(makeGame(), "scaler.repair");
    await press("Download and continue");
    expect(await done).toBe("done");
    expect((callsTo(transport, "scaler.repair") as Array<{ confirmations: unknown[] }>).map((call) => call.confirmations.length)).toEqual([0, 1]);
  });

  it("updates with scaler.update", async () => {
    const transport = installBackend({ "scaler.update": () => applyResult() });
    expect(await fixGame(makeGame(), "scaler.update")).toBe("done");
    expect(callsTo(transport, "scaler.update")).toHaveLength(1);
  });

  it("removes only after the confirmation (6), and not when cancelled", async () => {
    const transport = installBackend({ "scaler.uninstall": () => ({ game: "steam:1001", backend: "fsr4:exact", restored: [], left_in_place: [], launch: [], steam_restarted: false }) });
    const cancelled = removeUpscaler(makeGame(), "FSR 4.1 Exact");
    expect(await screen.findByRole("dialog", { name: "Remove from FSR 4.1 Exact" })).toBeInTheDocument();
    await press("Cancel");
    expect(await cancelled).toBe("cancelled");
    expect(callsTo(transport, "scaler.uninstall")).toHaveLength(0);

    const done = removeUpscaler(makeGame(), "FSR 4.1 Exact");
    await press("Remove");
    expect(await done).toBe("done");
    expect(callsTo(transport, "scaler.uninstall")[0]).toMatchObject({ id: "steam:1001", remove_settings: false, confirmations: [] });
  });
});

describe("MAKO on and off", () => {
  it("turns MAKO on with mako.enable when it is installed", async () => {
    const transport = installBackend({
      "mako.status": () => makoStatus(),
      "mako.enable": () => ({ game: "steam:1001", profile: "test", profile_created: true, processes: [], executables: [], warnings: [], launch: {} as never, combo_warning: null }),
    });
    expect(await enableMako(makeGame())).toBe("done");
    expect(callsTo(transport, "mako.enable")).toEqual([{ id: "steam:1001" }]);
  });

  it("asks to download MAKO Renderer first when it is missing, then enables", async () => {
    const transport = installBackend({
      "mako.status": () => makoStatus({ installed: false, version: null, update: { kind: "not_installed", can_install: true } }),
      "components.status": () => [component({ key: "mako-renderer:5.0.0", component: "mako-renderer", installed: [], manifest_version: "5.0.0", state: "not_installed", size: 40_000_000 })],
      "mako.install": () => ({ from: null, to: "5.0.0", config: {} as never }),
      "mako.enable": () => ({ game: "steam:1001", profile: "test", profile_created: true, processes: [], executables: [], warnings: [], launch: {} as never, combo_warning: null }),
    });
    const done = enableMako(makeGame());
    expect(await screen.findByRole("dialog", { name: "Need to download 1 file" })).toBeInTheDocument();
    expect(screen.getByText(/MAKO Renderer 5.0.0 \(38 MB\)/)).toBeInTheDocument();
    await press("Download and continue");
    expect(await done).toBe("done");
    expect(callsTo(transport, "mako.install")).toHaveLength(1);
    expect(callsTo(transport, "mako.enable")).toHaveLength(1);
    expect(tasksStore.get().mako_install?.status).toBe("done");
  });

  it("does not enable MAKO when the download is declined", async () => {
    const transport = installBackend({
      "mako.status": () => makoStatus({ installed: false, update: { kind: "not_installed", can_install: true } }),
      "components.status": () => [],
      "mako.install": () => ({ from: null, to: "5.0.0", config: {} as never }),
      "mako.enable": () => ({}) as never,
    });
    const done = enableMako(makeGame());
    await press("Cancel");
    expect(await done).toBe("cancelled");
    expect(callsTo(transport, "mako.install")).toHaveLength(0);
    expect(callsTo(transport, "mako.enable")).toHaveLength(0);
  });

  it("says so when MAKO Renderer is managed elsewhere and not installed", async () => {
    installBackend({ "mako.status": () => makoStatus({ installed: false, update: { kind: "blocked", policy: { kind: "unknown_owner" } } }) });
    const done = enableMako(makeGame());
    expect(await screen.findByText(/cannot be installed from here/)).toBeInTheDocument();
    await press("OK");
    expect(await done).toBe("blocked");
  });

  it("points to the desktop app when writing the launch options needs Steam closed", async () => {
    installBackend({
      "mako.status": () => makoStatus(),
      "mako.enable": () => {
        throw api.makeRpcError("steam_must_close", {});
      },
    });
    const done = enableMako(makeGame());
    expect(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).toBeInTheDocument();
    await press("OK");
    expect(await done).toBe("failed");
  });

  it("turns MAKO off with mako.disable and keeps the profile", async () => {
    const transport = installBackend({ "mako.disable": () => ({ game: "steam:1001", launch: [], profile_removed: null }) });
    expect(await disableMako(makoGame())).toBe("done");
    expect(callsTo(transport, "mako.disable")).toEqual([{ id: "steam:1001", remove_profile: false }]);
  });
});

describe("updates", () => {
  const outdatedGame = makeGame({ id: "steam:2", status: { kind: "update_available", reason: "newer_component" } });
  const list = [component(), component({ key: "mako-renderer:5.0.1", component: "mako-renderer", state: "update_available" }), component({ key: "fsr4-dll:a", component: "fsr4-dll", state: "ready" })];

  it("counts components with a newer version and games on an older one (MAKO has its own entry)", () => {
    expect(outdatedComponents(list).map((entry) => entry.component)).toEqual(["optiscaler"]);
    expect(updateCount(list, [outdatedGame, makeGame()], false)).toBe(2);
    expect(updateCount(list, [outdatedGame], true)).toBe(3);
  });

  it("asks once for the whole batch, downloads, updates the games and reports", async () => {
    const transport = installBackend({
      "components.download": () => ({}) as never,
      "scaler.update_all": (params) => {
        if (params.confirmations.length === 0) throw api.makeRpcError("needs_confirmation", { next: question.download });
        return [{ game: "steam:2", update: { from: "0.9.3", to: "0.9.4", reason: "newer_component" }, outcome: { kind: "updated", result: applyResult("steam:2") } }];
      },
    });
    const done = updateAll(list, [outdatedGame], false);
    expect(await screen.findByRole("dialog", { name: "Update everything?" })).toBeInTheDocument();
    expect(screen.getByText(/OptiScaler 0.9.4/)).toBeInTheDocument();
    await press("Download and update");
    // the batch's one consent answers the download question: no second dialog for it
    expect(await screen.findByRole("dialog", { name: "Update finished" })).toBeInTheDocument();
    expect(screen.getByText(/Updated 1, skipped 0, failed 0/)).toBeInTheDocument();
    await press("OK");
    expect(await done).toBe("done");
    expect(callsTo(transport, "components.download")[0]).toMatchObject({ keys: ["optiscaler:0.9.4"] });
    expect(callsTo(transport, "scaler.update_all")).toHaveLength(2);
  });

  it("also updates MAKO Renderer, and does nothing when the batch is declined", async () => {
    const transport = installBackend({
      "scaler.update_all": () => [],
      "components.download": () => ({}) as never,
      "mako.install": () => ({ from: "5.0.0", to: "5.0.1", config: {} as never }),
    });
    const declined = updateAll(list, [], true);
    await press("Cancel");
    expect(await declined).toBe("cancelled");
    expect(transport.calls).toHaveLength(0);

    const done = updateAll(list, [], true);
    await press("Download and update");
    expect(await done).toBe("done");
    expect(callsTo(transport, "mako.install")).toHaveLength(1);
  });
});

describe("downloading and building HelixSR", () => {
  it("asks about the third-party downloads the backend names, and sends an answer without the list", async () => {
    const transport = installBackend({
      "helixsr.build": (params) => {
        if (params.confirmations.length === 0) {
          throw api.makeRpcError("needs_confirmation", { next: { kind: "third_party_downloads", downloads: { nvidia_dlss: true, nvidia_frame_generation: false, dxc_2607: true, dxc_2609: false, amd_driver: false, dxc_2609_linux_vulkan: false } } });
        }
        return { folder: "/h", version: "3.4.1", outcome: "built", fg: null, frame_gen: "none", vulkan: null, preset_k: null, pruned: [], lines: [] };
      },
    });
    const done = buildHelixSr();
    expect(await screen.findByRole("dialog", { name: "Download third-party files?" })).toBeInTheDocument();
    expect(screen.getByText(/NVIDIA's DLSS library/)).toBeInTheDocument();
    expect(screen.getByText(/DirectX Shader Compiler \(1.9.2607\)/)).toBeInTheDocument();
    await press("Download and build");
    expect(await done).toBe("done");
    const calls = callsTo(transport, "helixsr.build") as Array<{ confirmations: Confirmation[]; request: unknown }>;
    expect(calls[1]?.confirmations).toEqual([{ kind: "third_party_downloads" }]);
    expect(calls[0]?.request).toEqual({ version: null, preset_k: false, vulkan: false });
  });

  it("does not build when the downloads are declined", async () => {
    const transport = installBackend({
      "helixsr.build": () => {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "third_party_downloads" } });
      },
    });
    const done = buildHelixSr();
    await press("Cancel");
    expect(await done).toBe("cancelled");
    expect(callsTo(transport, "helixsr.build")).toHaveLength(1);
  });

  it("keeps its progress in the task store while it runs", async () => {
    let finish!: () => void;
    const gate = new Promise<void>((resolve) => (finish = resolve));
    const transport = installBackend({
      "helixsr.build": async (params) => {
        transport.emit({ type: "progress", task_id: params.task_id, stage: "build", done: 40, total: 100, text_key: "progress.helixsr.build", item: "Compiling 40%" });
        await gate;
        return { folder: "/h", version: "3.4.1", outcome: "built", fg: null, frame_gen: "none", vulkan: null, preset_k: null, pruned: [], lines: [] };
      },
    });
    const done = buildHelixSr();
    await waitFor(() => expect(tasksStore.get().helixsr_build?.progress?.done).toBe(40));
    expect(tasksStore.get().helixsr_build?.status).toBe("running");
    finish();
    expect(await done).toBe("done");
    expect(tasksStore.get().helixsr_build?.status).toBe("done");
  });
});

describe("the confirmation loop", () => {
  it("stops when the backend asks the same question again after it was answered", async () => {
    const asked: string[] = [];
    const attempt = async () => {
      throw api.makeRpcError("needs_confirmation", { next: question.download });
    };
    await expect(
      runConfirmed(attempt, { gameName: "" }, async (next) => {
        asked.push(next.kind);
        return "yes";
      }),
    ).rejects.toMatchObject({ code: "needs_confirmation" });
    expect(asked).toEqual(["download"]);
  });

  it("passes any other error on", async () => {
    const failure = api.makeRpcError("busy", { running: "games.scan" });
    await expect(runConfirmed(async () => Promise.reject(failure), { gameName: "" })).rejects.toBe(failure);
  });

  it("lists the options it knows (a smoke test of the fixtures the page tests use)", () => {
    expect(defaultOptions().some((option) => option.id === "fsr4:lossy" && option.one_time_warning)).toBe(true);
  });
});
