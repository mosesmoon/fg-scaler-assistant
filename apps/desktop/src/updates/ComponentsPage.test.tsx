import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { ComponentsPage } from "../pages/ComponentsPage";
import { deferred, methodsCalled } from "../test/helpers";
import { outdatedGames, renderPage, setMakoScenario, transportFor, updatesDev } from "./testkit";
import type { MakoScenario } from "../dev-fixtures/updates";
import { fgShaderTiming } from "./FgShaders";

const picker = vi.hoisted(() => ({ pickFolder: vi.fn(async (): Promise<string | null> => null), canPickFolder: vi.fn(() => false) }));
vi.mock("../platform", async (importOriginal) => ({ ...(await importOriginal<typeof import("../platform")>()), ...picker }));

beforeEach(() => {
  window.location.hash = "";
  picker.pickFolder.mockReset().mockResolvedValue(null);
  picker.canPickFolder.mockReset().mockReturnValue(false);
});
afterEach(() => vi.restoreAllMocks());

async function open(transport = transportFor(), language: "en" | "zh-TW" = "en", hash = "#/updates") {
  renderPage(<ComponentsPage />, transport, { language, hash });
  await screen.findByRole("heading", { name: language === "en" ? "Components & updates" : "元件與更新" });
  // the page is ready when the blocks that come from their own calls are there
  await screen.findByTestId("mako-extra", {}, { timeout: 3000 });
  await screen.findByTestId("helixsr-extra", {}, { timeout: 3000 });
  return transport;
}

/** The MAKO Renderer row (a `group` named like the component). */
const makoRow = () => screen.getByRole("group", { name: "MAKO Renderer" });
const names = (container: HTMLElement) => within(container).queryAllByRole("button").map((button) => button.textContent?.trim());

async function makoIn(scenario: MakoScenario) {
  const transport = transportFor();
  setMakoScenario(transport, scenario);
  await open(transport);
  return transport;
}

describe("MAKO Renderer: the action each policy allows", () => {
  it("not installed, can install: Install, and nothing to uninstall", async () => {
    await makoIn("can_install");
    expect(names(makoRow())).toEqual(["Install"]);
    expect(within(makoRow()).getByText("Not downloaded")).toBeInTheDocument();
  });

  it("not installed and no build in the list: Install is disabled with the reason", async () => {
    await makoIn("no_build");
    const install = within(makoRow()).getByRole("button", { name: "Install" });
    expect(install).toHaveAttribute("aria-disabled", "true");
    expect(install).toHaveAccessibleDescription(/no build of MAKO Renderer/);
  });

  it("installed with a newer manifest version: Update (with the target version) and Uninstall", async () => {
    await makoIn("can_update");
    expect(names(makoRow())).toEqual(["Update", "Uninstall"]);
    expect(within(makoRow()).getByText("4.6.2")).toBeInTheDocument();
    expect(within(makoRow()).getByText("5.0.0")).toBeInTheDocument();
  });

  it("up to date: no install or update action, Uninstall remains", async () => {
    await makoIn("up_to_date");
    expect(names(makoRow())).toEqual(["Uninstall"]);
    expect(within(makoRow()).getByText("Up to date")).toBeInTheDocument();
  });

  it("a newer upstream version is information only, with no action to install it", async () => {
    await makoIn("newer_upstream");
    expect(names(makoRow())).toEqual(["Uninstall"]);
    expect(within(makoRow()).getByTestId("mako-upstream")).toHaveTextContent("Upstream has 5.1.0, waiting for the list");
    expect(within(makoRow()).getByTestId("mako-upstream")).toHaveTextContent("Information only");
  });

  it("managed by a system package: names the package, says to update it there, offers no action", async () => {
    await makoIn("system_package");
    expect(names(makoRow())).toEqual([]);
    expect(within(makoRow()).getByTestId("mako-owner")).toHaveTextContent("mako-renderer-bin 5.0.0");
    expect(within(makoRow()).getByTestId("mako-owner")).toHaveTextContent("Update it there");
    expect(within(makoRow()).getByText("Managed by system")).toBeInTheDocument();
  });

  it("managed by a Decky plugin: names the plugin and offers no action", async () => {
    await makoIn("decky");
    expect(names(makoRow())).toEqual([]);
    expect(within(makoRow()).getByTestId("mako-owner")).toHaveTextContent("MAKO Decky");
    expect(within(makoRow()).getByText("Managed by Decky plugin")).toBeInTheDocument();
    expect(within(makoRow()).queryByText("Managed by system")).toBeNull();
  });

  it("a Decky plugin without its own Renderer: Install is offered, with a note about the plugin", async () => {
    await makoIn("idle_plugin");
    expect(names(makoRow())).toContain("Install");
    expect(within(makoRow()).queryByTestId("mako-owner")).toBeNull();
    expect(within(makoRow()).getByTestId("mako-idle-plugin")).toHaveTextContent("has not installed a Renderer");
    expect(within(makoRow()).getByText(/its Renderer is not installed/)).toBeInTheDocument();
  });

  it("an install of this tool next to a Decky plugin: shows the conflict warning and offers no action", async () => {
    await makoIn("conflict");
    expect(names(makoRow())).toEqual([]);
    expect(within(makoRow()).getByRole("status", { name: "" })).toBeDefined();
    expect(within(makoRow()).getByText(/Both an install of this tool and MAKO Decky exist/)).toBeInTheDocument();
  });

  it("an install of unknown origin is only used", async () => {
    await makoIn("unknown_owner");
    expect(names(makoRow())).toEqual([]);
    expect(within(makoRow()).getByTestId("mako-owner")).toHaveTextContent("did not make");
  });

  it("a missing configuration is reported with the fix: create it", async () => {
    const transport = transportFor();
    updatesDev(transport).makoConfig = "missing";
    await open(transport);
    const create = await within(await screen.findByRole("group", { name: "MAKO Renderer" })).findByRole("button", { name: "Create configuration" });
    expect(create).toBeEnabled();
  });
});

describe("MAKO FG shaders (MAKO Renderer 5.5 and later)", () => {
  const original = { ...fgShaderTiming };
  afterEach(() => Object.assign(fgShaderTiming, original));
  const fgLine = () => within(makoRow()).queryByTestId("mako-fg-shaders");

  it("is not shown without a Renderer or below generation 5.5", async () => {
    for (const scenario of ["can_install", "can_update", "up_to_date", "system_package"] as const) {
      const transport = await makoIn(scenario);
      expect(fgLine(), scenario).toBeNull();
      expect(methodsCalled(transport)).not.toContain("mako.fg_shaders");
      cleanup();
    }
  });

  it("says Not prepared with a Prepare button, starts the preparation and follows it to Ready", async () => {
    fgShaderTiming.pollMs = 20;
    const user = userEvent.setup();
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgAdvance = true;
    await open(transport);
    const line = await within(makoRow()).findByTestId("mako-fg-shaders");
    expect(line).toHaveTextContent("MAKO FG shaders: Not prepared");
    await user.click(within(line).getByRole("button", { name: "Prepare" }));
    expect(transport.calls.filter((call) => call.method === "mako.prepare_fg_shaders")).toHaveLength(1);
    await waitFor(() => expect(fgLine()).toHaveTextContent(/MAKO FG shaders: Preparing \(\d of 4\)/));
    expect(within(fgLine() as HTMLElement).queryByRole("button")).toBeNull();
    await waitFor(() => expect(fgLine()).toHaveTextContent("MAKO FG shaders: Ready"));
  });

  it("shows the reason of a failure with Retry, and Retry starts it again", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgShaders = { state: "failed", completed_steps: 1, total_steps: 4, seconds: 2.5, finished_at: 5, error: "device lost" };
    await open(transport);
    const line = await within(makoRow()).findByTestId("mako-fg-shaders");
    expect(line).toHaveTextContent("MAKO FG shaders: Failed (device lost)");
    await user.click(within(line).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(fgLine()).toHaveTextContent("Preparing (0 of 4)"));
  });

  it("shows the progress of a preparation that is already running, without a button", async () => {
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgShaders = { state: "preparing", completed_steps: 2, total_steps: 4, seconds: null, finished_at: null, error: null };
    await open(transport);
    const line = await within(makoRow()).findByTestId("mako-fg-shaders");
    expect(line).toHaveTextContent("MAKO FG shaders: Preparing (2 of 4)");
    expect(within(line).queryByRole("button")).toBeNull();
  });

  it("offers Prepare when ready and nothing when this build has no MAKO FG", async () => {
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgShaders = { state: "ready", completed_steps: 4, total_steps: 4, seconds: 3, finished_at: 9, error: null };
    await open(transport);
    expect(await within(makoRow()).findByTestId("mako-fg-shaders")).toHaveTextContent("MAKO FG shaders: Ready");
    expect(within(fgLine() as HTMLElement).getByRole("button", { name: "Prepare" })).toBeEnabled();
    cleanup();
    const other = transportFor();
    setMakoScenario(other, "current");
    updatesDev(other).fgShaders = { state: "unavailable", completed_steps: 0, total_steps: 0, seconds: null, finished_at: null, error: "no MAKO FG support" };
    await open(other);
    expect(await within(makoRow()).findByTestId("mako-fg-shaders")).toHaveTextContent("Not supported by this build of MAKO Renderer");
  });

  it("says when the preparation could not be started", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgPrepareFails = true;
    await open(transport);
    const line = await within(makoRow()).findByTestId("mako-fg-shaders");
    await user.click(within(line).getByRole("button", { name: "Prepare" }));
    expect(await within(makoRow()).findByRole("alert")).toHaveTextContent("could not be started");
    cleanup();
    const refused = transportFor();
    setMakoScenario(refused, "current");
    updatesDev(refused).fgPrepare = "needs_newer_renderer";
    await open(refused);
    await user.click(within(await within(makoRow()).findByTestId("mako-fg-shaders")).getByRole("button", { name: "Prepare" }));
    expect(await within(makoRow()).findByTestId("mako-fg-shaders")).toHaveTextContent("could not be started");
  });

  it("is worded in Traditional Chinese", async () => {
    const transport = transportFor();
    setMakoScenario(transport, "current");
    updatesDev(transport).fgShaders = { state: "preparing", completed_steps: 1, total_steps: 4, seconds: null, finished_at: null, error: null };
    await open(transport, "zh-TW");
    expect(await within(makoRow()).findByTestId("mako-fg-shaders")).toHaveTextContent("MAKO 補幀著色器：準備中（1／4）");
  });
});

describe("MAKO Renderer: install, update and uninstall", () => {
  it("asks for the download first; declining installs nothing", async () => {
    const user = userEvent.setup();
    const transport = await makoIn("can_install");
    await user.click(within(makoRow()).getByRole("button", { name: "Install" }));
    const dialog = await screen.findByRole("dialog", { name: "Need to download 1 file" });
    expect(within(dialog).getByText("MAKO Renderer")).toBeInTheDocument();
    expect(within(dialog).getByText("github.com/eugeniosegala/MAKO")).toBeInTheDocument();
    // the size comes from mako.status (download_size), the store has no row for the Renderer
    expect(within(dialog).getAllByText(/^4[0-2] MB$/).length).toBeGreaterThan(0);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(methodsCalled(transport)).not.toContain("mako.install");
  });

  it("installs with progress through download, install and configure, then reports the result", async () => {
    const user = userEvent.setup();
    const transport = await makoIn("can_install");
    const gate = deferred();
    const run = transport.handlers["mako.install"];
    const stages: string[] = [];
    transport.handlers["mako.install"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "download", done: 40, total: 100, text_key: "progress.mako.install.download" });
      stages.push("download");
      await gate.promise;
      transport.emit({ type: "progress", task_id: params.task_id, stage: "install", done: 0, total: 0, text_key: "progress.mako.install.install" });
      return run!(params);
    };
    await user.click(within(makoRow()).getByRole("button", { name: "Install" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    expect(await within(makoRow()).findByText("Downloading 40%")).toBeInTheDocument();
    expect(within(makoRow()).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "40");
    gate.resolve();
    expect(await within(makoRow()).findByText("MAKO Renderer 5.0.0 is installed")).toBeInTheDocument();
    expect(within(makoRow()).getByText("The initial configuration was created.")).toBeInTheDocument();
    expect(methodsCalled(transport)).toContain("mako.install");
    expect(stages).toEqual(["download"]);
  });

  it("shows the error and Retry when the install fails", async () => {
    const user = userEvent.setup();
    const transport = await makoIn("can_update");
    updatesDev(transport).makoInstallFails = true;
    await user.click(within(makoRow()).getByRole("button", { name: "Update" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    expect(await within(makoRow()).findByText("MAKO Renderer could not be installed")).toBeInTheDocument();
    expect(within(makoRow()).getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("uninstalls without removing the configuration by default", async () => {
    const user = userEvent.setup();
    const transport = await makoIn("up_to_date");
    await user.click(within(makoRow()).getByRole("button", { name: "Uninstall" }));
    const dialog = await screen.findByRole("dialog", { name: "Uninstall MAKO Renderer" });
    const purge = within(dialog).getByRole("checkbox", { name: /Also remove MAKO's configuration/ });
    expect(purge).not.toBeChecked();
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }));
    expect(await within(makoRow()).findByText("MAKO Renderer was uninstalled")).toBeInTheDocument();
    const call = transport.calls.find((entry) => entry.method === "mako.uninstall");
    expect(call?.params).toMatchObject({ purge_configuration: false });
    expect(within(makoRow()).getByText(/Its configuration was kept/)).toBeInTheDocument();
  });

  it("removes the configuration too when asked", async () => {
    const user = userEvent.setup();
    const transport = await makoIn("up_to_date");
    await user.click(within(makoRow()).getByRole("button", { name: "Uninstall" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("checkbox", { name: /Also remove MAKO's configuration/ }));
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }));
    await within(makoRow()).findByText("MAKO Renderer was uninstalled");
    expect(transport.calls.find((entry) => entry.method === "mako.uninstall")?.params).toMatchObject({ purge_configuration: true });
  });
});

describe("Lossless Scaling", () => {
  it("not found: says it is only needed for LSFG models and LS1 scaling", async () => {
    const transport = transportFor();
    transport.handlers["lossless.status"] = () => ({ found: null, configured_in_mako: false });
    await open(transport);
    expect(await screen.findByTestId("mako-lossless")).toHaveTextContent(/not found/);
    expect(screen.getByTestId("mako-lossless")).toHaveTextContent(/LSFG models and LS1 scaling/);
  });

  it("found but not set in MAKO: offers to configure it", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    transport.handlers["lossless.status"] = () => ({ found: "/steam/Lossless.dll", configured_in_mako: false });
    transport.handlers["lossless.configure"] = () => ({ dll: "/steam/Lossless.dll", changed: true });
    await open(transport);
    await user.click(await screen.findByRole("button", { name: "Set it up in MAKO" }));
    expect(await screen.findByText("MAKO now uses your Lossless Scaling")).toBeInTheDocument();
    expect(methodsCalled(transport)).toContain("lossless.configure");
  });
});

describe("component rows and the download consent", () => {
  it("lists every component with version, state, size and what is experimental", async () => {
    await open();
    const valve = screen.getByRole("group", { name: /Valve FSR 4.1.1/ });
    expect(within(valve).getByText("Not downloaded")).toBeInTheDocument();
    expect(within(valve).getByText(/Download: about 3 MB/)).toBeInTheDocument();
    const fsr = screen.getByRole("group", { name: /FSR 4.1 DLL · RDNA 3/ });
    expect(within(fsr).getByText("Update available")).toBeInTheDocument();
    expect(within(fsr).getByText("dll-2026-10-29")).toBeInTheDocument();
    expect(within(fsr).getByText("Chosen for your graphics card")).toBeInTheDocument();
    expect(within(fsr).getByText(/Chosen because of your graphics card \(Radeon RX 7800 XT\)/)).toBeInTheDocument();
    expect(within(fsr).getByText(/2 games use it/)).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "ANR FG" })).getByText("Experimental")).toBeInTheDocument();
  });

  it("lists names, sources and the total before downloading; declining downloads nothing", async () => {
    const user = userEvent.setup();
    const transport = await open();
    await user.click(screen.getByRole("button", { name: /Download Valve FSR/ }));
    const dialog = await screen.findByRole("dialog", { name: "Need to download 1 file" });
    expect(within(dialog).getByText(/Valve FSR 4.1.1/)).toBeInTheDocument();
    expect(within(dialog).getAllByText("3 MB")).toHaveLength(2);
    expect(within(dialog).getByRole("row", { name: /Total/ })).toHaveTextContent("3 MB");
    expect(within(dialog).queryByText(/don't ask again/i)).toBeNull();
    expect(dialog).toHaveTextContent("never remembered");
    // Cancel is the safe default.
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(methodsCalled(transport)).not.toContain("components.download");
  });

  it("closes the consent with Escape and downloads nothing", async () => {
    const user = userEvent.setup();
    const transport = await open();
    await user.click(screen.getByRole("button", { name: /Download Valve FSR/ }));
    await screen.findByRole("dialog");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(methodsCalled(transport)).not.toContain("components.download");
  });

  it("downloads with per-key progress after the consent and shows the row as ready", async () => {
    const user = userEvent.setup();
    const transport = await open();
    const gate = deferred();
    const real = transport.handlers["components.download"]!;
    transport.handlers["components.download"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "download", done: 1_550_000, total: 3_100_000, text_key: "progress.download", item: "fsr4-valve-deck" });
      await gate.promise;
      return real(params);
    };
    await user.click(screen.getByRole("button", { name: /Download Valve FSR/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    const row = screen.getByRole("group", { name: /Valve FSR 4.1.1/ });
    expect(await within(row).findByText("Downloading 50%")).toBeInTheDocument();
    gate.resolve();
    await waitFor(() => expect(within(screen.getByRole("group", { name: /Valve FSR 4.1.1/ })).getByText("Up to date")).toBeInTheDocument());
    expect(transport.calls.find((entry) => entry.method === "components.download")?.params).toMatchObject({ keys: ["fsr4-valve-deck"] });
  });

  it("shows the failure and installs nothing when a download fails", async () => {
    const user = userEvent.setup();
    const transport = await open();
    updatesDev(transport).failKeys.add("optipatcher");
    await user.click(screen.getByRole("button", { name: /Download OptiPatcher/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    expect(await screen.findByText("The download failed. Nothing was installed.")).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "OptiPatcher" })).getByText("Not downloaded")).toBeInTheDocument();
  });

  it("asks before removing a download and says that games keep their copies", async () => {
    const user = userEvent.setup();
    const transport = await open();
    await user.click(screen.getByRole("button", { name: "Remove the download of OptiScaler" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove the download of OptiScaler" });
    expect(dialog).toHaveTextContent("Games that already have it keep their copies");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(methodsCalled(transport)).not.toContain("components.remove");
    await user.click(screen.getByRole("button", { name: "Remove the download of OptiScaler" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(transport.calls.find((entry) => entry.method === "components.remove")?.params).toMatchObject({ keys: ["optiscaler"] }));
    await waitFor(() => expect(within(screen.getByRole("group", { name: "OptiScaler" })).getByText("Not downloaded")).toBeInTheDocument());
  });

  it("removes unused downloads and lists what was removed", async () => {
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole("button", { name: "Remove unused downloads" }));
    expect(await screen.findByText("2 unused downloads were removed")).toBeInTheDocument();
    expect(screen.getByText("/home/user/.local/share/fgsa/components/optiscaler-0.9.3")).toBeInTheDocument();
  });
});

describe("the AMD Lite file that could not be verified", () => {
  async function download() {
    const user = userEvent.setup();
    const transport = await open();
    updatesDev(transport).amdUnverified = true;
    await user.click(screen.getByRole("button", { name: /Download AMD FSR 4.1.2 Lite/ }));
    const consent = await screen.findByRole("dialog");
    // AMD's software licence has to be accepted first.
    expect(within(consent).getByRole("button", { name: "Download and continue" })).toHaveAttribute("aria-disabled", "true");
    await user.click(within(consent).getByRole("checkbox", { name: /AMD's software licence/ }));
    await user.click(within(consent).getByRole("button", { name: "Download and continue" }));
    return { user, transport };
  }

  it("shows the computed hash with discard as the default, and discards on Escape", async () => {
    const { user, transport } = await download();
    const dialog = await screen.findByRole("dialog", { name: "Keep a file that could not be verified?" });
    expect(within(dialog).getByTestId("unverified-hash")).toHaveTextContent("9f2c61b7e4a85d03");
    expect(within(dialog).getByRole("button", { name: "Discard the file" })).toHaveFocus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(transport.calls.find((entry) => entry.method === "components.decide_unverified")?.params).toMatchObject({ key: "amd-fsr4-lite", accept: false }));
    await waitFor(() => expect(within(screen.getByRole("group", { name: /AMD FSR 4.1.2 Lite/ })).getByText("Not downloaded")).toBeInTheDocument());
  });

  it("keeps the file only when the user says so", async () => {
    const { user, transport } = await download();
    await user.click(await screen.findByRole("button", { name: "I trust it, keep the file" }));
    await waitFor(() => expect(transport.calls.find((entry) => entry.method === "components.decide_unverified")?.params).toMatchObject({ accept: true }));
    await waitFor(() => expect(within(screen.getByRole("group", { name: /AMD FSR 4.1.2 Lite/ })).getByText("Up to date")).toBeInTheDocument());
  });
});

describe("the version list", () => {
  it("shows its source and date and the check-for-updates button refreshes it", async () => {
    const user = userEvent.setup();
    const transport = await open();
    expect(screen.getByTestId("manifest-pill")).toHaveTextContent("Version list 2026-11-27 · online");
    await user.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(screen.getByTestId("manifest-pill")).toHaveTextContent("2026-11-30"));
    expect(methodsCalled(transport)).toContain("components.refresh_manifests");
  });

  it("explains the offline state when the list is the built-in one", async () => {
    const transport = transportFor();
    updatesDev(transport).manifestSource = "bundled";
    await open(transport);
    expect(await screen.findByText("Offline")).toBeInTheDocument();
    expect(screen.getByText(/the list built into the app \(2026-11-27\) is used/)).toBeInTheDocument();
    expect(screen.getByTestId("manifest-pill")).toHaveTextContent("built in");
  });

  it("shows a failed check with Retry", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    updatesDev(transport).manifestSource = "cache";
    updatesDev(transport).refreshFails = true;
    await open(transport);
    await user.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("Could not check for updates")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});

describe("states of the page", () => {
  it("shows the loading state, then the error with Retry when the list cannot be read", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    let fail = true;
    transport.handlers["components.status"] = () => {
      if (fail) throw api.makeRpcError("state_error", {});
      return [];
    };
    renderPage(<ComponentsPage />, transport, { hash: "#/updates" });
    expect(await screen.findByText("The component list could not be read")).toBeInTheDocument();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(screen.queryByText("The component list could not be read")).toBeNull());
  });
});

describe("the page works in Traditional Chinese", () => {
  it("renders the page and its dialogs without a missing text", async () => {
    const user = userEvent.setup();
    await open(transportFor(), "zh-TW");
    expect(screen.getByRole("group", { name: "MAKO Renderer" })).toBeInTheDocument();
    expect(screen.getByText(/全部更新（/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /下載 Valve FSR/ }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("需要下載 1 個檔案");
    expect(document.body.textContent).not.toMatch(/\b(updates|firstrun)\.[a-zA-Z]+\./);
  });
});

describe("Update all", () => {
  async function withGames() {
    const transport = transportFor({ games: outdatedGames() });
    await open(transport);
    return transport;
  }

  it("counts the components and games in the button and asks ONCE for the whole batch", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    const button = await screen.findByRole("button", { name: /Update all \(2 components, 3 games\)/ });
    await user.click(button);
    const dialog = await screen.findByRole("dialog", { name: "Update everything?" });
    expect(within(dialog).getByText("MAKO Renderer")).toBeInTheDocument();
    expect(within(dialog).getByText(/FSR 4.1 DLL/)).toBeInTheDocument();
    expect(within(dialog).getByTestId("update-all-games")).toHaveTextContent("3 games will be updated");
    expect(within(dialog).getByTestId("update-all-games")).toHaveTextContent("Aurora Drift");
    expect(within(dialog).getByRole("row", { name: /Total/ })).toHaveTextContent("9 MB and more of unknown size");
    expect(methodsCalled(transport)).not.toContain("scaler.update_all");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(methodsCalled(transport)).not.toContain("components.download");
    expect(methodsCalled(transport)).not.toContain("scaler.update_all");
  });

  it("downloads, updates games one by one and lists a mixed result with the reasons", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    const dev = updatesDev(transport);
    dev.updateAll.skipRunning = ["steam:2"];
    dev.updateAll.fail = ["heroic:epic:3"];
    await user.click(await screen.findByRole("button", { name: /Update all/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and update" }));
    const summary = await screen.findByTestId("update-all-summary");
    expect(within(summary).getByText("Updated 1 · skipped 1 · failed 1")).toBeInTheDocument();
    const results = within(summary).getByRole("list", { name: "Result per game" });
    expect(within(results).getByText(/Aurora Drift/).closest("li")).toHaveTextContent("updated");
    expect(within(results).getByText(/Brightwater/).closest("li")).toHaveTextContent("skipped: close the game, then update it");
    expect(within(results).getByText(/Cinder Vale/).closest("li")).toHaveTextContent("failed: a download failed");
    expect(within(summary).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    // one batch: the component downloads came first, `scaler.update_all` ran once, and nothing asked again
    const methods = methodsCalled(transport);
    expect(methods.filter((method) => method === "scaler.update_all")).toHaveLength(1);
    expect(methods.indexOf("components.download")).toBeLessThan(methods.indexOf("scaler.update_all"));
    expect(methods).toContain("mako.install");
  });

  it("shows each game as its game_changed event arrives", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    const gate = deferred();
    const real = transport.handlers["scaler.update_all"]!;
    transport.handlers["scaler.update_all"] = async (params) => {
      transport.emit({ type: "game_changed", id: "steam:1" });
      await gate.promise;
      return real(params);
    };
    await user.click(await screen.findByRole("button", { name: /Update all/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and update" }));
    const live = await screen.findByTestId("update-all-running");
    expect(await within(live).findByText("Aurora Drift")).toBeInTheDocument();
    expect(within(live).queryByText("Cinder Vale")).toBeNull();
    gate.resolve();
    await screen.findByTestId("update-all-summary");
  });

  it("continues after a component fails and lists it", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    updatesDev(transport).failKeys.add("fsr4-rx7000");
    await user.click(await screen.findByRole("button", { name: /Update all/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and update" }));
    const summary = await screen.findByTestId("update-all-summary");
    expect(within(summary).getByRole("list", { name: "Components that failed" })).toHaveTextContent("FSR 4.1 DLL");
    expect(methodsCalled(transport)).toContain("scaler.update_all");
  });

  it("asks to close Steam once, only when a game needs it, and stops when that is declined", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    updatesDev(transport).updateAll.askSteam = true;
    await user.click(await screen.findByRole("button", { name: /Update all/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and update" }));
    const steam = await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    await user.click(within(steam).getByRole("button", { name: "Cancel" }));
    expect(await screen.findByText("Nothing was changed")).toBeInTheDocument();
    expect(transport.calls.filter((entry) => entry.method === "scaler.update_all")).toHaveLength(1);
  });

  it("goes on after Steam is closed with the answer in the second call", async () => {
    const user = userEvent.setup();
    const transport = await withGames();
    updatesDev(transport).updateAll.askSteam = true;
    await user.click(await screen.findByRole("button", { name: /Update all/ }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and update" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).getByRole("button", { name: "Close Steam and apply" }));
    await screen.findByTestId("update-all-summary");
    const calls = transport.calls.filter((entry) => entry.method === "scaler.update_all");
    expect(calls).toHaveLength(2);
    expect((calls[1]?.params as { confirmations: unknown[] }).confirmations).toEqual([{ kind: "close_steam" }]);
  });

  it("starts the batch's consent directly when opened with action=update-all", async () => {
    const transport = transportFor({ games: outdatedGames() });
    renderPage(<ComponentsPage />, transport, { hash: "#/updates?action=update-all" });
    expect(await screen.findByRole("dialog", { name: "Update everything?" })).toBeInTheDocument();
    // the parameter is dropped once the dialog is closed, so the top bar's button can open it again
    expect(window.location.hash).toBe("#/updates?action=update-all");
    const user = userEvent.setup();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(window.location.hash).toBe("#/updates"));
    expect(methodsCalled(transport)).not.toContain("components.download");
  });

  it("is disabled with a reason when everything is current", async () => {
    const transport = transportFor({ games: [] });
    for (const component of updatesDev(transport).components) component.state = component.state === "update_available" ? "ready" : component.state;
    setMakoScenario(transport, "up_to_date");
    await open(transport);
    const button = await screen.findByRole("button", { name: /Update all \(0 components, 0 games\)/ });
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).toHaveAccessibleDescription("Everything is up to date");
  });
});

describe("HelixSR", () => {
  const block = () => screen.getByTestId("helixsr-extra");

  it("shows the folder in use, the version and which parts are built", async () => {
    await open();
    const extra = await screen.findByTestId("helixsr-extra");
    expect(extra).toHaveTextContent("/home/user/.local/share/fgsa/helixsr/HelixSR-3.3.0");
    expect(extra).toHaveTextContent("3.3.0 · current layout");
    expect(extra).toHaveTextContent("network ✓");
    expect(extra).toHaveTextContent("Preset K ✗");
  });

  it("marks the 3.4.x release as unverified and shows the cost note of the build options", async () => {
    const user = userEvent.setup();
    await open();
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: /^Release:/ }));
    expect(await screen.findByRole("option", { name: /3\.4\.1.*Unverified/ })).toBeInTheDocument();
    await user.click(screen.getByRole("option", { name: /3\.4\.1/ }));
    expect(await within(block()).findByTestId("release-unverified")).toBeInTheDocument();
    expect(within(block()).getByText(/newer than what has been verified/)).toBeInTheDocument();
    expect(within(block()).getAllByText("Takes much longer to build.")).toHaveLength(2);
  });

  it("asks for the third-party downloads the build names, says the release was fetched already, and builds after consent", async () => {
    const user = userEvent.setup();
    const transport = await open();
    updatesDev(transport).helix.downloads = { nvidia_dlss: true, nvidia_frame_generation: false, dxc_2607: true, dxc_2609: true, amd_driver: true, dxc_2609_linux_vulkan: false };
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Download and build HelixSR" }));
    const dialog = await screen.findByRole("dialog", { name: "Download third-party files to build HelixSR" });
    expect(dialog).toHaveTextContent("already been downloaded and unpacked");
    const list = within(dialog).getByRole("list", { name: "Third-party downloads of the build" });
    expect(within(list).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "NVIDIA's DLSS DLL NVIDIA",
      "Microsoft's DirectX shader compiler 1.9.2607 Microsoft",
      "Microsoft's DirectX shader compiler 1.9.2609 (HLX FSR 4 shaders) Microsoft",
      "AMD's FSR 4 driver package AMD",
    ]);
    await user.click(within(dialog).getByRole("button", { name: "Download and continue" }));
    expect(await within(block()).findByText("HelixSR 3.3.0 was built")).toBeInTheDocument();
    const calls = transport.calls.filter((entry) => entry.method === "helixsr.build");
    expect(calls).toHaveLength(2);
    expect((calls[1]?.params as { confirmations: Array<{ kind: string }> }).confirmations.map((given) => given.kind)).toEqual(["third_party_downloads"]);
  });

  it("builds nothing more when the third-party consent is declined", async () => {
    const user = userEvent.setup();
    const transport = await open();
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Download and build HelixSR" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(await within(block()).findByText("Nothing was built")).toBeInTheDocument();
    expect(transport.calls.filter((entry) => entry.method === "helixsr.build")).toHaveLength(1);
  });

  it("shows HelixSR's own status line verbatim, labelled as its output, while it builds", async () => {
    const user = userEvent.setup();
    const transport = await open();
    const gate = deferred();
    const real = transport.handlers["helixsr.build"]!;
    transport.handlers["helixsr.build"] = async (params) => {
      if (params.confirmations.length > 0) {
        transport.emit({ type: "progress", task_id: params.task_id, stage: "build", done: 2, total: 4, text_key: "progress.build", item: "[2/4] Preparing the DirectX shader compiler (DXC through Proton)" });
        await gate.promise;
      }
      return real(params);
    };
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Download and build HelixSR" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    const line = await screen.findByTestId("helixsr-line");
    expect(line).toHaveTextContent("[2/4] Preparing the DirectX shader compiler (DXC through Proton)");
    expect(line.tagName).toBe("CODE");
    expect(screen.getByText("HelixSR's own output (English, shown as it is)")).toBeInTheDocument();
    expect(within(block()).getByText(/Build on this PC/).closest("li")).toHaveAttribute("aria-current", "step");
    expect(within(block()).getByText("You can leave this page; we notify you when it finishes or needs an answer.")).toBeInTheDocument();
    gate.resolve();
    await within(block()).findByText("HelixSR 3.3.0 was built");
  });

  it("reports a build that finished except for one part", async () => {
    const user = userEvent.setup();
    const transport = await open();
    updatesDev(transport).helix.outcome = "hlx_not_built";
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Download and build HelixSR" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    expect(await within(block()).findByText("HelixSR 3.3.0 was built, except HLX FSR 4")).toBeInTheDocument();
  });

  it("uses another HelixSR folder and reports one that cannot be used", async () => {
    const user = userEvent.setup();
    const transport = await open();
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Choose folder…" }));
    const dialog = await screen.findByRole("dialog", { name: "Use a HelixSR folder" });
    await user.type(within(dialog).getByRole("textbox"), "/games/not-it");
    await user.click(within(dialog).getByRole("button", { name: "Use this folder" }));
    expect(await within(dialog).findByText("That folder cannot be used")).toBeInTheDocument();
    await user.clear(within(dialog).getByRole("textbox"));
    await user.type(within(dialog).getByRole("textbox"), "/opt/HelixSR-3.2.1");
    await user.click(within(dialog).getByRole("button", { name: "Use this folder" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(transport.calls.filter((entry) => entry.method === "helixsr.set_folder")).toHaveLength(2);
  });

  it("opens the system folder picker first and keeps the typed field when it is cancelled", async () => {
    const user = userEvent.setup();
    picker.canPickFolder.mockReturnValue(true);
    picker.pickFolder.mockResolvedValueOnce(null).mockResolvedValueOnce("/opt/HelixSR-3.2.1");
    const transport = await open();
    await screen.findByTestId("helixsr-extra");
    await user.click(within(block()).getByRole("button", { name: "Choose folder…" }));
    const dialog = await screen.findByRole("dialog", { name: "Use a HelixSR folder" });
    expect(picker.pickFolder).toHaveBeenCalledWith(expect.objectContaining({ title: "Use a HelixSR folder" }));
    expect(transport.calls.some((entry) => entry.method === "helixsr.set_folder")).toBe(false);
    await user.click(within(dialog).getByRole("button", { name: "Browse…" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(transport.calls.find((entry) => entry.method === "helixsr.set_folder")?.params).toEqual({ path: "/opt/HelixSR-3.2.1" });
  });
});
