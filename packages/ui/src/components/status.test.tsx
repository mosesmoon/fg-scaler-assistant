import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { I18nProvider } from "../i18n";
import { Banner } from "./Banner";
import { LauncherBadge, MergedLaunchers } from "./LauncherBadge";
import { LauncherStatusPill } from "./LauncherStatusPill";
import { LiveStatus } from "./LiveStatus";
import { PendingBar } from "./PendingBar";
import { PlanBar } from "./PlanBar";
import { ProgressBar } from "./ProgressBar";
import { SlotChip } from "./SlotChip";
import { StatusPill, statusKinds, statusSpecs } from "./StatusPill";
import { Tag } from "./Tag";

describe("StatusPill", () => {
  it.each(["en", "zh-TW"] as const)("renders an icon and a text for every status (%s)", (language) => {
    const seen = new Set<string>();
    for (const status of statusKinds) {
      const { container, unmount } = render(
        <I18nProvider language={language}>
          <StatusPill status={status} tool="Decky Framegen" operation="X" percent={62} version="1.2" />
        </I18nProvider>,
      );
      const pill = container.querySelector(`[data-status="${status}"]`) as HTMLElement;
      expect(pill, status).not.toBeNull();
      const icon = pill.querySelector("svg[data-icon]");
      expect(icon, `${status} icon`).not.toBeNull();
      expect(icon).toHaveAttribute("aria-hidden", "true");
      const text = pill.textContent?.trim() ?? "";
      expect(text.length, `${status} text`).toBeGreaterThan(0);
      expect(text, `${status} placeholder left in text`).not.toMatch(/[{}]/);
      seen.add(text);
      unmount();
    }
    // every status reads differently
    expect(seen.size).toBe(statusKinds.length);
  });

  it("has distinct text for all statuses", () => {
    const texts = statusKinds.map((status) => {
      const { container, unmount } = render(<StatusPill status={status} tool="T" operation="Op" percent={5} version="1" />);
      const text = container.textContent ?? "";
      unmount();
      return text;
    });
    // "working" with percent differs from "downloading"; "setUp"/"upToDate" differ in wording
    expect(new Set(texts).size).toBe(texts.length);
  });

  it("does not use one icon for two statuses that share a tone, except where the text differs and the shape differs", () => {
    // Same tone + same icon would leave only the text to tell them apart; allow only if one is dashed and the other is not.
    const key = (s: (typeof statusKinds)[number]) => `${statusSpecs[s].tone}/${statusSpecs[s].icon}`;
    const groups = new Map<string, Array<(typeof statusKinds)[number]>>();
    for (const s of statusKinds) groups.set(key(s), [...(groups.get(key(s)) ?? []), s]);
    for (const [k, members] of groups) {
      if (members.length > 1) {
        const dashed = new Set(members.map((m) => Boolean(statusSpecs[m].dashed)));
        expect(dashed.size, `${k}: ${members.join(", ")}`).toBe(members.length);
      }
    }
  });

  it("formats the percent and the other tool's name", () => {
    render(<StatusPill status="working" operation="Installing" percent={62.4} />);
    expect(screen.getByText("Installing 62%")).toBeInTheDocument();
    render(<StatusPill status="foreignInstall" tool="Decky Framegen" />);
    expect(screen.getByText("Installed by Decky Framegen")).toBeInTheDocument();
  });

  it("speaks Traditional Chinese", () => {
    render(
      <I18nProvider language="zh-TW">
        <StatusPill status="needsRepair" />
      </I18nProvider>,
    );
    expect(screen.getByText("需要修復")).toBeInTheDocument();
  });

  it("marks running with a pulsing dot that is hidden from assistive technology", () => {
    const { container } = render(<StatusPill status="running" />);
    expect(container.querySelector(".fgsa-chip__live")).toHaveAttribute("aria-hidden", "true");
  });
});

describe("SlotChip", () => {
  it("reads as a button with the full accessible name when it opens something", () => {
    render(<SlotChip concept="fg" state="on" value="MAKO FG, adaptive 120 FPS" onOpen={() => {}} />);
    expect(screen.getByRole("button", { name: "Frame gen: MAKO FG, adaptive 120 FPS, press to change" })).toBeInTheDocument();
  });

  it("uses the Taiwan wording in Chinese", () => {
    render(
      <I18nProvider language="zh-TW">
        <SlotChip concept="sr" state="on" value="FSR 4.1 Lite Lossy" onOpen={() => {}} />
      </I18nProvider>,
    );
    expect(screen.getByRole("button", { name: "升頻：FSR 4.1 Lite Lossy，按下可變更" })).toBeInTheDocument();
  });

  it("shows the empty values: Off for frame generation, Game's own for upscaling", () => {
    render(
      <>
        <SlotChip concept="fg" state="off" />
        <SlotChip concept="sr" state="off" />
      </>,
    );
    expect(screen.getByText("Off")).toBeInTheDocument();
    expect(screen.getByText("Game's own")).toBeInTheDocument();
  });

  it("shows the reason of an unavailable slot, with a ban icon, and is not a button", () => {
    const { container } = render(<SlotChip concept="sr" state="unavailable" reason="The game has no upscaling technique to take over" onOpen={() => {}} />);
    expect(screen.queryByRole("button")).toBeNull();
    expect(screen.getByRole("group", { name: /Upscaling: unavailable\. The game has no upscaling/ })).toBeInTheDocument();
    expect(container.querySelector('svg[data-icon="ban"]')).not.toBeNull();
  });

  it("shows install progress and an external install in the slot text", () => {
    render(
      <>
        <SlotChip concept="sr" state="installing" value="FSR 4.1" progress={62} />
        <SlotChip concept="fg" state="external" value="Decky Framegen" />
      </>,
    );
    expect(screen.getByText("FSR 4.1 (installing 62%)")).toBeInTheDocument();
    expect(screen.getByText("Decky Framegen")).toBeInTheDocument();
  });
});

describe("Launcher components", () => {
  it("LauncherBadge shows a monogram and the source, never a logo, and marks the write target", () => {
    const { container } = render(<LauncherBadge kind="heroic_gog" writeTarget />);
    expect(container.querySelector(".fgsa-lb__mono")).toHaveTextContent("H");
    expect(screen.getByLabelText("Heroic · GOG · writes here")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
  });

  it("MergedLaunchers joins the badges with a plus sign", () => {
    const { container } = render(<MergedLaunchers entries={[{ kind: "heroic_epic", writeTarget: true }, { kind: "shortcut" }]} />);
    expect(screen.getByRole("group", { name: "Launch entries combined into one game" })).toBeInTheDocument();
    expect(container.querySelectorAll(".fgsa-lb")).toHaveLength(2);
    expect(container.querySelector(".fgsa-lb-merge__plus")).toHaveTextContent("+");
  });

  it("LauncherStatusPill reads the running state and write mode of each launcher", () => {
    render(
      <LauncherStatusPill
        launchers={[
          { id: "steam", running: true, writeMode: "live" },
          { id: "heroic", running: false },
          { id: "lutris", running: false, writeMode: "mustClose" },
        ]}
      />,
    );
    const group = screen.getByRole("group", { name: "Launcher write status" });
    expect(group).toHaveTextContent("Steam: live writes, running");
    expect(group).toHaveTextContent("Heroic, not running");
    expect(group).toHaveTextContent("Lutris: must be closed to write, not running");
  });
});

describe("Tag", () => {
  it("shows text for each kind and an icon for recommended, experimental and anti-cheat", () => {
    const { container } = render(
      <>
        <Tag kind="recommended" />
        <Tag kind="experimental" />
        <Tag kind="antiCheat" label="Anti-cheat EAC" />
        <Tag kind="restart" />
        <Tag kind="modified" />
      </>,
    );
    for (const text of ["Recommended", "Experimental", "Anti-cheat EAC", "Restart", "Modified"]) expect(screen.getByText(text)).toBeInTheDocument();
    for (const icon of ["star", "flask", "shield"]) expect(container.querySelector(`svg[data-icon="${icon}"]`), icon).not.toBeNull();
  });
});

describe("Banner, bars and live status", () => {
  it("Banner uses role alert only for danger", () => {
    const { rerender } = render(<Banner title="Offline" />);
    expect(screen.getByRole("status")).toBeInTheDocument();
    rerender(<Banner tone="danger" title="Could not read" />);
    expect(screen.getByRole("alert")).toBeInTheDocument();
  });

  it("PlanBar confirms, cancels, shows progress and an error with View log", () => {
    const calls: string[] = [];
    const { rerender } = render(<PlanBar summary="Replaces dxgi.dll" primaryLabel="Switch to FSR 4.1" onConfirm={() => calls.push("ok")} onCancel={() => calls.push("cancel")} />);
    screen.getByRole("button", { name: "Switch to FSR 4.1" }).click();
    screen.getByRole("button", { name: "Cancel" }).click();
    expect(calls).toEqual(["ok", "cancel"]);
    rerender(<PlanBar summary="x" primaryLabel="Go" onConfirm={() => {}} onCancel={() => {}} progress={40} progressLabel="Restoring" />);
    expect(screen.getByRole("progressbar", { name: "Restoring" })).toHaveAttribute("aria-valuenow", "40");
    expect(screen.queryByRole("button", { name: "Go" })).toBeNull();
    rerender(<PlanBar summary="x" primaryLabel="Go" onConfirm={() => {}} onCancel={() => {}} error="Disk full" onViewLog={() => {}} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Disk full");
    expect(screen.getByRole("button", { name: "View log" })).toBeInTheDocument();
  });

  it("PendingBar pluralises the count and hides at zero", () => {
    const { rerender, container } = render(<PendingBar count={1} onApply={() => {}} onDiscard={() => {}} />);
    expect(screen.getByText("1 change is not applied yet")).toBeInTheDocument();
    rerender(<PendingBar count={3} onApply={() => {}} onDiscard={() => {}} />);
    expect(screen.getByText("3 changes are not applied yet")).toBeInTheDocument();
    rerender(<PendingBar count={0} onApply={() => {}} onDiscard={() => {}} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<PendingBar count={0} error="range" onApply={() => {}} onDiscard={() => {}} />);
    expect(screen.getByRole("alert")).toHaveTextContent("rolled back");
  });

  it("ProgressBar exposes values and an indeterminate state", () => {
    const { rerender } = render(<ProgressBar value={62} label="Download" />);
    expect(screen.getByRole("progressbar", { name: "Download" })).toHaveAttribute("aria-valuenow", "62");
    rerender(<ProgressBar label="Download" />);
    expect(screen.getByRole("progressbar")).not.toHaveAttribute("aria-valuenow");
  });

  it("LiveStatus spells out each result next to its icon", () => {
    const { container } = render(
      <LiveStatus
        items={[
          { result: "loaded", text: "OptiScaler loaded (winmm.dll)" },
          { result: "waiting", text: "FSR 4.1 not loaded yet", hint: "Select DLSS in the game" },
          { result: "notLoaded", text: "MAKO not loaded" },
        ]}
      />,
    );
    expect(screen.getByRole("status")).toBeInTheDocument();
    expect(screen.getByText(/OptiScaler loaded/)).toHaveTextContent(": Loaded");
    expect(container.querySelectorAll('svg[data-icon="check"], svg[data-icon="clock"], svg[data-icon="x"]')).toHaveLength(3);
    expect(screen.getByText(/Select DLSS in the game/)).toBeInTheDocument();
  });
});
