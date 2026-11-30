import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FirstRunPage } from "../pages/FirstRunPage";
import { methodsCalled } from "../test/helpers";
import { renderPage, setMakoScenario, transportFor, updatesDev } from "./testkit";

beforeEach(() => {
  window.location.hash = "";
});

async function openGuide(options: { language?: "en" | "zh-TW"; scenario?: Parameters<typeof setMakoScenario>[1]; ready?: boolean; complete?: () => void } = {}) {
  const user = userEvent.setup();
  const transport = transportFor();
  setMakoScenario(transport, options.scenario ?? "can_install");
  const dev = updatesDev(transport);
  for (const component of dev.components) {
    if (options.ready) {
      if (component.state !== "not_installed") component.state = "ready";
    }
  }
  if (options.ready) {
    for (const key of ["optiscaler", "fsr4-rx7000"]) {
      const component = dev.components.find((candidate) => candidate.key === key);
      if (component) {
        component.state = "ready";
        component.installed = [component.manifest_version ?? ""];
      }
    }
  }
  const completeFirstRun = options.complete ?? vi.fn();
  renderPage(<FirstRunPage />, transport, { language: options.language ?? "en", hash: "#/first-run", shell: { completeFirstRun } });
  await screen.findByRole("heading", { name: options.language === "zh-TW" ? "歡迎使用 FG-Scaler 助手" : "Welcome to FG-Scaler Assistant" });
  return { user, transport, completeFirstRun: completeFirstRun as ReturnType<typeof vi.fn> };
}

const next = (user: ReturnType<typeof userEvent.setup>) => user.click(screen.getByRole("button", { name: "Next" }));

describe("the first-run guide", () => {
  it("walks welcome, scan result, what is missing, one consent with the installs, and the finish", async () => {
    const { user, transport, completeFirstRun } = await openGuide();
    // 1 welcome: the two concepts
    expect(screen.getByRole("region", { name: "Frame generation" })).toBeDefined();
    expect(screen.getByText("Renders at a lower resolution, then enlarges it with a better technique")).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "First-time setup" }).querySelector('[aria-current="step"]')).toHaveTextContent("Welcome");
    await next(user);

    // 2 scan result
    expect(await screen.findByText("Found 128 games")).toBeInTheDocument();
    expect(screen.getByText(/Steam 96 · Heroic 24 · Lutris 8/)).toBeInTheDocument();
    expect(screen.getByText(/Graphics card: Radeon RX 7800 XT/)).toBeInTheDocument();
    expect(screen.getByTestId("scan-foreign")).toHaveTextContent("1 game has another tool's install");
    expect(screen.getByTestId("scan-migration")).toHaveTextContent("Nothing to import");
    await next(user);

    // 3 what is missing: MAKO Renderer and OptiScaler + the pack for this GPU are ticked, optional ones are not
    expect(await screen.findByRole("heading", { name: "What is missing" })).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: /MAKO Renderer/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /OptiScaler \+ FSR 4\.1 DLL · RDNA 3/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /AMD FSR 4\.1\.2 Lite/ })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: /ANR FG/ })).not.toBeChecked();
    expect(screen.getByText("Experimental")).toBeInTheDocument();
    // Lossless Scaling is only detected, never downloaded
    expect(screen.getByRole("checkbox", { name: /Lossless Scaling/ })).toBeDisabled();
    expect(screen.getByText(/Only detected, never downloaded/)).toBeInTheDocument();
    await next(user);

    // 4 ONE consent for the batch: names, sizes and a total (the Renderer's size from mako.status); nothing has been downloaded yet
    const table = await screen.findByRole("table", { name: "Files to download" });
    expect(within(table).getByText("MAKO Renderer")).toBeInTheDocument();
    expect(within(table).getByText(/FSR 4\.1 DLL/)).toBeInTheDocument();
    expect(within(table).getByRole("row", { name: /Total/ })).toHaveTextContent("51 MB");
    expect(methodsCalled(transport)).not.toContain("components.download");
    expect(methodsCalled(transport)).not.toContain("mako.install");
    await user.click(screen.getByRole("button", { name: /Download and install \(51 MB\)/ }));

    // the installs run in sequence with per-item results
    const list = await screen.findByRole("list", { name: "Progress per component" });
    await waitFor(() => expect(within(list).getAllByText("done")).toHaveLength(2));
    expect(screen.getByText("Everything you selected is installed")).toBeInTheDocument();
    // the finished rows keep the names of what was installed (not the ids)
    expect(within(list).getByText("MAKO Renderer")).toBeInTheDocument();
    expect(within(list).queryByText("mako")).toBeNull();
    const methods = methodsCalled(transport);
    expect(methods.filter((method) => method === "mako.install")).toHaveLength(1);
    expect(transport.calls.filter((entry) => entry.method === "components.download").map((entry) => (entry.params as { keys: string[] }).keys)).toEqual([["fsr4-rx7000"]]);
    await next(user);

    // 5 finish: the overlay switch is on by default
    expect(await screen.findByRole("heading", { name: "All set" })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Show a card when a game starts" })).toBeChecked();
    expect(screen.getByText("Frame generation: ready")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Get started" }));
    expect(completeFirstRun).toHaveBeenCalledTimes(1);
    expect(window.location.hash).toBe("#/games");
  });

  it("Later completes the guide at every step", async () => {
    for (const steps of [0, 1, 2]) {
      const { user, completeFirstRun } = await openGuide();
      for (let index = 0; index < steps; index += 1) await next(user);
      await user.click(screen.getByRole("button", { name: "Later" }));
      expect(completeFirstRun).toHaveBeenCalledTimes(1);
      document.body.innerHTML = "";
    }
  });

  it("skips from the consent step without downloading anything", async () => {
    const { user, transport, completeFirstRun } = await openGuide();
    await next(user);
    await next(user);
    await next(user);
    await screen.findByRole("table", { name: "Files to download" });
    await user.click(screen.getByRole("button", { name: "Later" }));
    expect(completeFirstRun).toHaveBeenCalled();
    expect(methodsCalled(transport)).not.toContain("components.download");
    expect(methodsCalled(transport)).not.toContain("mako.install");
  });

  it("downloads only what is still ticked", async () => {
    const { user, transport } = await openGuide();
    await next(user);
    await next(user);
    await user.click(await screen.findByRole("checkbox", { name: /MAKO Renderer/ }));
    await next(user);
    const table = await screen.findByRole("table", { name: "Files to download" });
    expect(within(table).queryByText("MAKO Renderer")).toBeNull();
    await user.click(screen.getByRole("button", { name: /Download and install \(9 MB\)/ }));
    await screen.findByText("Everything you selected is installed");
    expect(methodsCalled(transport)).not.toContain("mako.install");
  });

  it("goes on after an item fails and lists it with 'retry later on the components page'", async () => {
    const { user, transport } = await openGuide();
    updatesDev(transport).makoInstallFails = true;
    await next(user);
    await next(user);
    await next(user);
    await user.click(await screen.findByRole("button", { name: /Download and install/ }));
    const list = await screen.findByRole("list", { name: "Progress per component" });
    await waitFor(() => expect(within(list).getByText("failed")).toBeInTheDocument());
    // the rest still ran
    await waitFor(() => expect(within(list).getByText("done")).toBeInTheDocument());
    expect(within(list).getByText(/retry later on the components page/)).toBeInTheDocument();
    expect(screen.getByText("1 item failed")).toBeInTheDocument();
    expect(methodsCalled(transport)).toContain("components.download");
    // it can still be finished
    await next(user);
    expect(await screen.findByRole("heading", { name: "All set" })).toBeInTheDocument();
    expect(screen.getByText("Frame generation: set up later")).toBeInTheDocument();
  });

  it("shows what is already installed as done and has nothing to download", async () => {
    const { user, transport, completeFirstRun } = await openGuide({ scenario: "up_to_date", ready: true });
    await next(user);
    await next(user);
    await screen.findByRole("heading", { name: "What is missing" });
    expect(await screen.findByTestId("item-mako")).toHaveTextContent("Installed (5.0.0)");
    expect(screen.getByTestId("item-fsr")).toHaveTextContent("Downloaded");
    expect(screen.getByText(/Nothing recommended is missing/)).toBeInTheDocument();
    await next(user);
    expect(await screen.findByText("Nothing selected")).toBeInTheDocument();
    await next(user);
    expect(screen.getByText("Frame generation: ready")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Get started" }));
    expect(completeFirstRun).toHaveBeenCalled();
    expect(methodsCalled(transport)).not.toContain("components.download");
  });

  it("uses a MAKO that a package manager owns without offering to install it", async () => {
    const { user } = await openGuide({ scenario: "system_package" });
    await next(user);
    await next(user);
    expect(await screen.findByTestId("item-mako")).toHaveTextContent("Installed by your package manager (5.0.0): used, never overwritten");
    expect(screen.queryByRole("checkbox", { name: /MAKO Renderer/ })).toBeNull();
  });

  it("offers the AMD Lite licence with the batch when it is ticked", async () => {
    const { user } = await openGuide();
    await next(user);
    await next(user);
    await user.click(await screen.findByRole("checkbox", { name: /AMD FSR 4\.1\.2 Lite/ }));
    await next(user);
    const button = await screen.findByRole("button", { name: /Download and install/ });
    expect(button).toBeDisabled();
    await user.click(screen.getByRole("checkbox", { name: /AMD's software licence/ }));
    expect(screen.getByRole("button", { name: /Download and install/ })).toBeEnabled();
  });

  it("shows the import and what it found in the scan step", async () => {
    const user = userEvent.setup();
    const transport = transportFor();
    transport.handlers["app.migration"] = () => ({
      already_done: false,
      sources: [{ tool: "mako_assistant", path: "/home/user/.config/mako-assistant/state.json", status: "imported" as never }],
      imported: [
        { tool: "mako_assistant", item: { kind: "language" } },
        { tool: "mako_assistant", item: { kind: "mako_game", game: "steam:910001" } },
        { tool: "mako_assistant", item: { kind: "mako_game", game: "steam:910002" } },
      ],
      skipped: [{ tool: "scaler_assistant", item: { kind: "theme" }, reason: { kind: "already_set" } }],
    });
    renderPage(<FirstRunPage />, transport, { hash: "#/first-run" });
    await screen.findByRole("heading", { name: "Welcome to FG-Scaler Assistant" });
    await user.click(screen.getByRole("button", { name: "Next" }));
    const card = await screen.findByTestId("scan-migration");
    await waitFor(() => expect(card).toHaveTextContent("Imported 3 items (2 games)"));
    expect(card).toHaveTextContent("From MAKO Assistant");
    expect(card).toHaveTextContent("1 item was not imported");
  });

  it("says so when the scan found no launcher and offers a rescan", async () => {
    const user = userEvent.setup();
    const rescan = vi.fn(async () => undefined);
    const transport = transportFor();
    renderPage(<FirstRunPage />, transport, {
      hash: "#/first-run",
      shell: { rescan, summary: { ...(await import("./testkit")).shellValue().summary!, launchers: [{ launcher: "steam", found: false, games: 0 }], counts: { all: 0, configured: 0, not_configured: 0, needs_attention: 0, running: 0, steam: 0, heroic: 0, lutris: 0 } } },
    });
    await user.click(await screen.findByRole("button", { name: "Next" }));
    expect(await screen.findByText("No Steam, Heroic or Lutris found")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Rescan" }));
    expect(rescan).toHaveBeenCalled();
  });

  it("can be operated from the keyboard", async () => {
    const { user } = await openGuide();
    screen.getByRole("button", { name: "Next" }).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Found 128 games")).toBeInTheDocument();
    await user.keyboard("{Enter}");
    const mako = await screen.findByRole("checkbox", { name: /MAKO Renderer/ });
    mako.focus();
    await user.keyboard(" ");
    expect(mako).not.toBeChecked();
  });

  it("works in Traditional Chinese", async () => {
    const { user } = await openGuide({ language: "zh-TW" });
    expect(screen.getByRole("region", { name: "補幀" })).toBeDefined();
    await user.click(screen.getByRole("button", { name: "下一步" }));
    expect(await screen.findByText("找到 128 款遊戲")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "下一步" }));
    expect(await screen.findByRole("checkbox", { name: /MAKO Renderer/ })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "下一步" }));
    expect(await screen.findByRole("table", { name: "要下載的檔案" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /下載並安裝（/ })).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/\b(updates|firstrun)\.[a-zA-Z]+/);
  });
});
