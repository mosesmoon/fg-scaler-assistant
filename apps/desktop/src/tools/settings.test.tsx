import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { act, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api, en as uiEn, zhTW as uiZh } from "@fgsa/ui";
import { fixtureSettings } from "../dev-fixture";
import { dictionaryOf } from "../i18n";
import { SettingsPage } from "../pages/SettingsPage";
import { renderPage, transportWith } from "./testUtils";
import { SHOW_UNAVAILABLE_KEY, resetShowUnavailable, useShowUnavailable } from "./useShowUnavailable";

const openPath = vi.hoisted(() => vi.fn(async () => undefined));
const overlayTest = vi.hoisted(() => vi.fn(async () => ({ shown: true, reason: null as string | null })));
const pickFolder = vi.hoisted(() => vi.fn(async (): Promise<string | null> => null));
vi.mock("../platform", async (importOriginal) => ({ ...(await importOriginal<typeof import("../platform")>()), openPath, overlayTest, pickFolder }));

beforeEach(() => {
  pickFolder.mockReset().mockResolvedValue(null);
  openPath.mockClear();
  overlayTest.mockClear();
  window.localStorage.clear();
  resetShowUnavailable();
  window.location.hash = "";
});

const card = (id: string) => within(screen.getByTestId(`settings-${id}`));
const setCalls = (transport: api.MockTransport) => transport.calls.filter((call) => call.method === "settings.set").map((call) => call.params);

describe("language and theme", () => {
  it("patches the language and the theme and shows the new choice", async () => {
    const user = userEvent.setup();
    const transport = transportWith({});
    renderPage(<SettingsPage />, { transport });
    const appearance = card("appearance");
    const language = await appearance.findByRole("radiogroup", { name: "Language" });
    expect(within(language).getByRole("radio", { name: "Follow the system" })).toBeChecked();
    await user.click(within(language).getByRole("radio", { name: "台灣正體中文" }));
    await waitFor(() => expect(within(language).getByRole("radio", { name: "台灣正體中文" })).toBeChecked());
    await user.click(within(appearance.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Light" }));
    await user.click(within(language).getByRole("radio", { name: "Follow the system" }));
    expect(setCalls(transport)).toEqual([{ language: "zh-TW" }, { theme: "light" }, { language: "" }]);
  });

  it("works from the keyboard (arrow keys move the choice)", async () => {
    const user = userEvent.setup();
    const transport = transportWith({});
    renderPage(<SettingsPage />, { transport });
    const theme = await card("appearance").findByRole("radiogroup", { name: "Theme" });
    within(theme).getByRole("radio", { name: "Auto" }).focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(setCalls(transport)).toEqual([{ theme: "dark" }]));
  });

  it("shows a failed change", async () => {
    const user = userEvent.setup();
    const transport = transportWith({
      "settings.set": () => {
        throw api.makeRpcError("state_error", {} as never);
      },
    });
    renderPage(<SettingsPage />, { transport });
    const theme = await card("appearance").findByRole("radiogroup", { name: "Theme" });
    await user.click(within(theme).getByRole("radio", { name: "Light" }));
    expect(await card("appearance").findByText("The saved state could not be read or written.")).toBeInTheDocument();
  });
});

describe("game-start overlay", () => {
  it("toggles the overlay setting and shows a test overlay", async () => {
    const user = userEvent.setup();
    const transport = transportWith({});
    renderPage(<SettingsPage />, { transport, status: { overlay: { state: "supported", xwayland: true }, overlay_supported: true } });
    const overlay = card("overlay");
    const toggle = await overlay.findByRole("switch", { name: "Show a toast when a game starts" });
    expect(toggle).toBeChecked();
    await user.click(toggle);
    await waitFor(() => expect(setCalls(transport)).toEqual([{ overlay: false }]));
    await user.click(overlay.getByRole("button", { name: "Show a test notice" }));
    expect(overlayTest).toHaveBeenCalledTimes(1);
    expect(await overlay.findByText("A test notice was shown.")).toBeInTheDocument();
    expect(overlay.getByText(/runs through XWayland/)).toHaveTextContent("FGSA_NATIVE_WAYLAND=1");
  });

  it("says why the overlay is unavailable and disables the controls", async () => {
    const user = userEvent.setup();
    const transport = transportWith({});
    renderPage(<SettingsPage />, { transport, status: { overlay: { state: "unsupported", reason: "native_wayland" }, overlay_supported: false } });
    const overlay = card("overlay");
    const toggle = await overlay.findByRole("switch", { name: "Show a toast when a game starts" });
    expect(toggle).toBeDisabled();
    expect(toggle).not.toBeChecked();
    expect(overlay.getAllByText(/native Wayland mode/).length).toBeGreaterThan(0);
    const test = overlay.getByRole("button", { name: "Show a test notice" });
    expect(test).toHaveAttribute("aria-disabled", "true");
    await user.click(test);
    expect(overlayTest).not.toHaveBeenCalled();
  });

  it("explains Game Mode", async () => {
    renderPage(<SettingsPage />, { status: { overlay: { state: "unsupported", reason: "gamescope" }, overlay_supported: false } });
    expect((await card("overlay").findAllByText(/Game Mode \(Gamescope\)/)).length).toBeGreaterThan(0);
  });
});

describe("FSR 4 build", () => {
  it("shows the detected GPU and what automatic does", async () => {
    renderPage(<SettingsPage />);
    expect(await card("fsr4").findByText("Detected: Radeon RX 7800 XT (AMD RDNA 3)")).toBeInTheDocument();
    expect(card("fsr4").getByText("For Radeon RX 7800 XT (AMD RDNA 3), this uses the Radeon RX 7000 build.")).toBeInTheDocument();
    expect(card("fsr4").getByText(/try the integrated one/)).toBeInTheDocument();
  });

  it("changes the build with settings.set", async () => {
    const user = userEvent.setup();
    const transport = transportWith({});
    renderPage(<SettingsPage />, { transport });
    const group = await card("fsr4").findByRole("radiogroup", { name: "FSR 4.1 DLL build" });
    await user.click(within(group).getByRole("radio", { name: /Radeon RX 6000 build/ }));
    await user.click(within(group).getByRole("radio", { name: /Integrated graphics build/ }));
    await waitFor(() => expect(setCalls(transport)).toEqual([{ fsr4_pack: "rx6000" }, { fsr4_pack: "igpu" }]));
  });

  it("lists AMD's own build as unavailable with its reason, and hides it when unavailable options are hidden", async () => {
    const user = userEvent.setup();
    renderPage(<SettingsPage />);
    const fsr = card("fsr4");
    await fsr.findByText(/Detected:/);
    expect(fsr.getByText(/Only for Radeon RX 9000 \(RDNA 4\); this PC's graphics card does not support it/)).toBeInTheDocument();
    await user.click(card("unavailable").getByRole("switch", { name: "Show unavailable options" }));
    expect(fsr.queryByText(/Only for Radeon RX 9000/)).not.toBeInTheDocument();
    expect(window.localStorage.getItem(SHOW_UNAVAILABLE_KEY)).toBe("false");
  });

  it("always uses AMD's own on RDNA 4", async () => {
    const transport = transportWith({
      "app.gpu": () => ({
        gpus: [{ vendor: "amd", family: "rdna4", name: "Radeon RX 9070", apu: false, fsr4_pack: null }],
        main: { vendor: "amd", family: "rdna4", name: "Radeon RX 9070", apu: false, fsr4_pack: null },
      }),
    });
    renderPage(<SettingsPage />, { transport });
    expect(await card("fsr4").findByText("This graphics card always uses AMD's own FSR 4")).toBeInTheDocument();
    expect(card("fsr4").getByRole("radio", { name: /AMD's own FSR 4 \(RX 9000\)/ })).toBeChecked();
    expect(card("fsr4").getAllByText(/always uses AMD's own FSR 4/).length).toBeGreaterThan(1);
    expect(setCalls(transport)).toEqual([]);
  });

  it("shows the stored manual choice as the selected one", async () => {
    const transport = transportWith({ "settings.get": () => ({ ...fixtureSettings, fsr4_pack: "rx6000" }) });
    renderPage(<SettingsPage />, { transport });
    expect(await card("fsr4").findByRole("radio", { name: /Radeon RX 6000 build/ })).toBeChecked();
    expect(card("fsr4").getByRole("radio", { name: /Automatic \(by graphics card\)/ })).not.toBeChecked();
  });
});

describe("HelixSR folder", () => {
  it("shows the folder in use and its origin", async () => {
    const transport = transportWith({
      "helixsr.status": () => ({ folder: "/opt/HelixSR", version: "3.4.1", problem: null }) as never,
    });
    renderPage(<SettingsPage />, { transport });
    expect(await card("helixsr").findByText("/opt/HelixSR")).toBeInTheDocument();
    expect(card("helixsr").getByText("found automatically")).toBeInTheDocument();
    expect(card("helixsr").getByText("3.4.1")).toBeInTheDocument();
  });

  it("chooses a folder, and clears it again", async () => {
    const user = userEvent.setup();
    const transport = transportWith({
      "helixsr.status": () => ({ folder: null, version: null, problem: null }) as never,
      "helixsr.set_folder": (params) => {
        chosen.value = params.path;
        return { folder: params.path, version: "3.4.1", problem: null } as never;
      },
      "settings.get": () => ({ ...fixtureSettings, helixsr_folder: chosen.value }),
      "settings.set": (patch) => {
        if (patch.helixsr_folder !== undefined) chosen.value = patch.helixsr_folder === "" ? null : patch.helixsr_folder;
        return { ...fixtureSettings, helixsr_folder: chosen.value };
      },
    });
    const chosen: { value: string | null } = { value: null };
    renderPage(<SettingsPage />, { transport });
    const helix = card("helixsr");
    expect(await helix.findByText("No HelixSR folder found")).toBeInTheDocument();
    await user.type(helix.getByRole("textbox", { name: "HelixSR folder path" }), "/home/me/HelixSR");
    await user.click(helix.getByRole("button", { name: "Use this folder" }));
    expect(transport.calls.find((call) => call.method === "helixsr.set_folder")?.params).toEqual({ path: "/home/me/HelixSR" });
    expect(await helix.findByText("you")).toBeInTheDocument();
    await user.click(helix.getByRole("button", { name: "Forget it" }));
    await waitFor(() => expect(setCalls(transport)).toContainEqual({ helixsr_folder: "" }));
  });

  it("chooses the folder with the system folder picker", async () => {
    const user = userEvent.setup();
    pickFolder.mockResolvedValueOnce(null).mockResolvedValueOnce("/srv/HelixSR-3.4.1");
    const transport = transportWith({
      "helixsr.status": () => ({ folder: null, version: null, problem: null }) as never,
      "helixsr.set_folder": (params) => ({ folder: params.path, version: "3.4.1", problem: null }) as never,
    });
    renderPage(<SettingsPage />, { transport });
    const helix = card("helixsr");
    expect(await helix.findByText("No HelixSR folder found")).toBeInTheDocument();
    // cancelled: nothing is sent
    await user.click(helix.getByRole("button", { name: "Browse…" }));
    expect(pickFolder).toHaveBeenCalledWith(expect.objectContaining({ title: "Choose an existing HelixSR folder" }));
    expect(transport.calls.some((call) => call.method === "helixsr.set_folder")).toBe(false);
    await user.click(helix.getByRole("button", { name: "Browse…" }));
    await waitFor(() => expect(transport.calls.find((call) => call.method === "helixsr.set_folder")?.params).toEqual({ path: "/srv/HelixSR-3.4.1" }));
  });

  it("shows a refusal and links to the components page", async () => {
    const user = userEvent.setup();
    const transport = transportWith({
      "helixsr.status": () => ({ folder: null, version: null, problem: null }) as never,
      "helixsr.set_folder": () => {
        throw api.makeRpcError("invalid_params", { field: "path" } as never);
      },
    });
    renderPage(<SettingsPage />, { transport });
    const helix = card("helixsr");
    await user.type(await helix.findByRole("textbox", { name: "HelixSR folder path" }), "/nope{Enter}");
    expect(await helix.findByText("The request was not valid.")).toBeInTheDocument();
    await user.click(helix.getByRole("button", { name: "Download and build HelixSR" }));
    expect(window.location.hash).toBe("#/updates");
  });
});

describe("Lossless Scaling", () => {
  it("configures MAKO and notes it is never downloaded", async () => {
    const user = userEvent.setup();
    const { transport } = renderPage(<SettingsPage />);
    const box = card("lossless");
    expect(await box.findByText("Found in Steam")).toBeInTheDocument();
    expect(box.getByText(/only for the LSFG frame-generation models and for LS1 scaling/)).toBeInTheDocument();
    expect(box.getByText(/never downloads Lossless Scaling/)).toBeInTheDocument();
    await user.click(box.getByRole("button", { name: "Set up in MAKO" }));
    expect(await box.findByText("MAKO now uses this file")).toBeInTheDocument();
    expect(transport.calls.some((call) => call.method === "lossless.configure")).toBe(true);
    expect(await box.findByText("MAKO uses it")).toBeInTheDocument();
  });

  it("is blocked when Lossless Scaling is not installed", async () => {
    const transport = transportWith({ "lossless.status": () => ({ found: null, configured_in_mako: false }) });
    renderPage(<SettingsPage />, { transport });
    const box = card("lossless");
    expect(await box.findByText("Not found")).toBeInTheDocument();
    expect(box.getByRole("button", { name: "Set up in MAKO" })).toHaveAttribute("aria-disabled", "true");
  });

  it("words the backend refusal", async () => {
    const user = userEvent.setup();
    const transport = transportWith({
      "lossless.configure": () => {
        throw api.makeRpcError("lossless_scaling_not_found", {});
      },
    });
    renderPage(<SettingsPage />, { transport });
    await user.click(await card("lossless").findByRole("button", { name: "Set up in MAKO" }));
    expect(await card("lossless").findByText("Lossless Scaling was not found in your Steam libraries.")).toBeInTheDocument();
  });
});

describe("launchers", () => {
  it("lists what was found with the running state and the write mode, and explains the modes", async () => {
    renderPage(<SettingsPage />);
    const steam = await screen.findByTestId("launcher-steam");
    expect(within(steam).getByText("running")).toBeInTheDocument();
    expect(within(steam).getByText("live writes")).toBeInTheDocument();
    const heroic = screen.getByTestId("launcher-heroic");
    expect(within(heroic).getByText("not running")).toBeInTheDocument();
    expect(within(heroic).getByText("file writes")).toBeInTheDocument();
    const legend = within(card("launchers").getByRole("list", { name: "How launch options are written" }));
    expect(legend.getByText(/this app never closes it for you/)).toBeInTheDocument();
  });

  it("shows a launcher that must be closed", async () => {
    const transport = transportWith({
      "launch.launchers": () => [{ launcher: "lutris", found: true, flatpak: true, running: true, write_mode: "must_close", games: 3 }],
    });
    renderPage(<SettingsPage />, { transport });
    const lutris = await screen.findByTestId("launcher-lutris");
    expect(within(lutris).getByText("must be closed to write")).toBeInTheDocument();
    expect(within(lutris).getByText("Lutris (Flatpak)")).toBeInTheDocument();
  });
});

describe("data and about", () => {
  it("shows where settings are, the version, the licence, the credits and the unofficial statement", async () => {
    const user = userEvent.setup();
    const rerun = vi.fn();
    renderPage(<SettingsPage />, { rerunFirstRun: rerun });
    const about = card("about");
    expect(await about.findByText("/dev/null/state.json")).toBeInTheDocument();
    expect(about.getByTestId("app-version")).toHaveTextContent("test (backend dev)");
    expect(about.getByText("GPL-3.0-or-later")).toBeInTheDocument();
    expect(about.getByText(/independent, unofficial tool/)).toBeInTheDocument();
    const credits = within(about.getByRole("list", { name: "Credits" }));
    expect(credits.getAllByRole("listitem").length).toBe(9);
    expect(credits.getByText("OptiScaler")).toBeInTheDocument();
    await user.click(about.getByRole("button", { name: "Open location" }));
    expect(openPath).toHaveBeenCalledWith("/dev/null");
    await user.click(about.getByRole("button", { name: "Run first-time setup again" }));
    expect(rerun).toHaveBeenCalledTimes(1);
  });

  it("shows what was imported from the old tools, and what was not", async () => {
    renderPage(<SettingsPage />);
    const migration = await screen.findByTestId("migration");
    expect(within(migration).getByText("3 items were imported and 1 skipped.")).toBeInTheDocument();
    expect(within(migration).getByText("MAKO Assistant: HelixSR folder (the folder no longer exists)")).toBeInTheDocument();
    expect(within(migration).getByText(/scaler-assistant\/state\.json/).closest("li")).toHaveTextContent("(not found)");
  });

  it("says when nothing was imported", async () => {
    const transport = transportWith({ "app.migration": () => null });
    renderPage(<SettingsPage />, { transport });
    expect(await card("about").findByText("Nothing was imported from MAKO Assistant or Scaler Assistant.")).toBeInTheDocument();
  });
});

describe("show unavailable options", () => {
  it("defaults to on, persists under an fgsa. key and is shared between users of the hook", () => {
    const first = renderHook(() => useShowUnavailable());
    const second = renderHook(() => useShowUnavailable());
    expect(first.result.current[0]).toBe(true);
    act(() => first.result.current[1](false));
    expect(first.result.current[0]).toBe(false);
    expect(second.result.current[0]).toBe(false);
    expect(window.localStorage.getItem("fgsa.showUnavailable")).toBe("false");
    resetShowUnavailable();
    expect(renderHook(() => useShowUnavailable()).result.current[0]).toBe(false);
  });

  it("reads a stored choice", () => {
    window.localStorage.setItem(SHOW_UNAVAILABLE_KEY, "false");
    resetShowUnavailable();
    renderPage(<SettingsPage />);
    expect(screen.getByRole("switch", { name: "Show unavailable options" })).not.toBeChecked();
  });
});

describe("both languages", () => {
  it("renders the page in zh-TW and English with every text defined", async () => {
    for (const language of ["zh-TW", "en"] as const) {
      const { container, unmount } = renderPage(<SettingsPage />, { language });
      await waitFor(() => expect(screen.queryByText(/Loading|載入中/)).not.toBeInTheDocument());
      await waitFor(() => expect(screen.getByTestId("migration")).toBeInTheDocument());
      expect(container.textContent).not.toMatch(/\b(settings|tools|launcher|theme|gpu)\.[A-Za-z_]+(\.[A-Za-z_0-9]+)*\b(?!-)/);
      if (language === "zh-TW") {
        expect(screen.getByRole("heading", { name: "設定" })).toBeInTheDocument();
        expect(screen.getByRole("radiogroup", { name: "語言" })).toBeInTheDocument();
      }
      unmount();
    }
  });
});

describe("the texts of the two pages", () => {
  const dir = join(__dirname);
  const sources = readdirSync(dir)
    .filter((file) => /\.tsx?$/.test(file) && !/\.test\.|testUtils/.test(file))
    .map((file) => readFileSync(join(dir, file), "utf8"))
    .concat(readFileSync(join(dir, "..", "pages", "ToolsPage.tsx"), "utf8"), readFileSync(join(dir, "..", "pages", "SettingsPage.tsx"), "utf8"));

  it("defines every literal key the code asks for in both languages", () => {
    const keys = new Set<string>();
    for (const source of sources) for (const match of source.matchAll(/msg\(\s*"([A-Za-z0-9_.]+)"/g)) keys.add(match[1] ?? "");
    expect(keys.size).toBeGreaterThan(100);
    const missing = (own: Record<string, string>, ui: Record<string, unknown>) => [...keys].filter((key) => !(key in ui) && own[key] === undefined);
    expect(missing(dictionaryOf.en, uiEn)).toEqual([]);
    expect(missing(dictionaryOf["zh-TW"], uiZh)).toEqual([]);
  });
});
