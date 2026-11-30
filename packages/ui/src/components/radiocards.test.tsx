import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { RadioCardList, type RadioCardOption } from "./RadioCardList";

const options: RadioCardOption[] = [
  { id: "none", name: "None (the game's own upscaler)", current: true },
  {
    id: "fsr41",
    name: "FSR 4.1 (via OptiScaler)",
    side: "Needs a 9 MB download",
    description: "In the game, select DLSS, FSR or XeSS.",
    children: [
      { id: "lite_lossy", name: "Lite Lossy", recommended: true, description: "The fastest FSR 4.1." },
      { id: "exact", name: "Exact" },
      { id: "native", name: "AMD native FSR 4.1", availability: "unavailable", reason: "Only for Radeon RX 9000" },
    ],
  },
  { id: "helixsr", name: "HelixSR", availability: "unavailable", reason: "Download and build HelixSR first.", reasonAction: <a href="#updates">Go to Updates</a> },
  { id: "anr", name: "ANR FG", experimental: true, conceptHint: "fg" },
];

function Harness({ onChange, initial = "none", disabled = false }: { onChange?: (id: string) => void; initial?: string; disabled?: boolean }) {
  const [value, setValue] = useState(initial);
  return (
    <RadioCardList
      label="Upscaling options"
      options={options}
      value={value}
      disabled={disabled}
      onChange={(id) => {
        setValue(id);
        onChange?.(id);
      }}
    />
  );
}

describe("RadioCardList", () => {
  it("is a radiogroup; the selected card is checked and is the tab stop", () => {
    render(<Harness />);
    expect(screen.getByRole("radiogroup", { name: "Upscaling options" })).toBeInTheDocument();
    const none = screen.getByRole("radio", { name: /None/ });
    expect(none).toHaveAttribute("aria-checked", "true");
    expect(none).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("radio", { name: "ANR FG" })).toHaveAttribute("tabindex", "-1");
  });

  it("selects an available option by click", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await user.click(screen.getByRole("radio", { name: "ANR FG" }));
    expect(onChange).toHaveBeenCalledWith("anr");
    expect(screen.getByRole("radio", { name: "ANR FG" })).toHaveAttribute("aria-checked", "true");
  });

  it("does not select an unavailable option but announces it with its reason, which is also printed", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const helix = screen.getByRole("radio", { name: "HelixSR" });
    expect(helix).toHaveAttribute("aria-disabled", "true");
    expect(helix).toHaveAccessibleDescription("Download and build HelixSR first. Go to Updates");
    expect(screen.getByText("Download and build HelixSR first.")).toBeVisible(); // text, not only a tooltip
    expect(screen.getByRole("link", { name: "Go to Updates" })).toBeInTheDocument();
    await user.click(helix);
    expect(onChange).not.toHaveBeenCalled();
    expect(helix).toHaveAttribute("aria-checked", "false");
  });

  it("moves with the arrow keys and selects available options; reaches unavailable ones without selecting them", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await user.tab();
    expect(screen.getByRole("radio", { name: /None/ })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("radio", { name: /FSR 4.1 \(via/ })).toHaveFocus();
    expect(onChange).toHaveBeenLastCalledWith("fsr41");
    await user.keyboard("{ArrowDown}");
    const helix = screen.getByRole("radio", { name: "HelixSR" });
    expect(helix).toHaveFocus();
    expect(helix).toHaveAttribute("aria-checked", "false");
    expect(onChange).toHaveBeenLastCalledWith("fsr41"); // unchanged
    await user.keyboard("{ArrowDown}");
    expect(onChange).toHaveBeenLastCalledWith("anr");
    await user.keyboard("{ArrowDown}"); // wraps
    expect(screen.getByRole("radio", { name: /None/ })).toHaveFocus();
    await user.keyboard("{End}");
    expect(screen.getByRole("radio", { name: "ANR FG" })).toHaveFocus();
  });

  it("shows the second level only under the selected parent, with its own radiogroup", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    expect(screen.queryByRole("radiogroup", { name: /FSR 4.1/ })).toBeNull();
    await user.click(screen.getByRole("radio", { name: /FSR 4.1 \(via/ }));
    const sub = screen.getByRole("radiogroup", { name: /FSR 4.1 \(via/ });
    expect(within(sub).getByRole("radio", { name: "Lite Lossy" })).toBeInTheDocument();
    await user.click(within(sub).getByRole("radio", { name: "Exact" }));
    expect(onChange).toHaveBeenLastCalledWith("exact");
    // the parent stays checked while one of its children is selected
    expect(screen.getByRole("radio", { name: /FSR 4.1 \(via/ })).toHaveAttribute("aria-checked", "true");
    const exact = within(sub).getByRole("radio", { name: "Exact" });
    expect(exact).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{ArrowUp}");
    expect(within(sub).getByRole("radio", { name: "Lite Lossy" })).toHaveFocus();
    expect(onChange).toHaveBeenLastCalledWith("lite_lossy");
  });

  it("keeps unavailable sub-options unselectable with their reason", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} initial="fsr41" />);
    const native = screen.getByRole("radio", { name: "AMD native FSR 4.1" });
    expect(native).toHaveAccessibleDescription("Only for Radeon RX 9000");
    await user.click(native);
    expect(onChange).not.toHaveBeenCalled();
  });

  it("shows the recommended, experimental, in-use and frame-generation tags as text", () => {
    render(<Harness initial="fsr41" />);
    expect(screen.getByText("In use")).toBeInTheDocument();
    expect(screen.getByText("Recommended")).toBeInTheDocument();
    expect(screen.getByText("Experimental")).toBeInTheDocument();
    expect(screen.getByText("Frame generation tech")).toBeInTheDocument();
  });

  it("selects nothing while the whole list is disabled", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} disabled />);
    await user.click(screen.getByRole("radio", { name: "ANR FG" }));
    expect(onChange).not.toHaveBeenCalled();
  });
});
