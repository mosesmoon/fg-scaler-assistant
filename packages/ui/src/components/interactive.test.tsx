import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Button } from "./Button";
import { FilterGroup } from "./FilterChips";
import { GameCard, GameCardList } from "./GameCard";
import { IconButton } from "./IconButton";
import { Menu } from "./Menu";
import { SearchField } from "./SearchField";
import { Segmented } from "./Segmented";
import { Select } from "./Select";
import { Slider } from "./Slider";
import { Switch } from "./Switch";
import { TabPanel, Tabs } from "./Tabs";
import { nextIndex } from "./util";

describe("Switch", () => {
  it("toggles with Space and Enter and reports its state", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Switch label="Use MAKO" onChange={onChange} />);
    const sw = screen.getByRole("switch", { name: "Use MAKO" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    await user.tab();
    expect(sw).toHaveFocus();
    await user.keyboard(" ");
    expect(sw).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{Enter}");
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(onChange.mock.calls).toEqual([[true], [false]]);
  });

  it("works controlled and does not toggle when disabled", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { rerender } = render(<Switch label="x" checked onChange={onChange} />);
    await user.click(screen.getByRole("switch"));
    expect(onChange).toHaveBeenCalledWith(false);
    expect(screen.getByRole("switch")).toHaveAttribute("aria-checked", "true"); // parent decides
    rerender(<Switch label="x" checked disabled onChange={onChange} />);
    await user.click(screen.getByRole("switch"));
    expect(onChange).toHaveBeenCalledTimes(1);
  });
});

describe("Segmented", () => {
  const options = [
    { value: "a", label: "Alpha" },
    { value: "b", label: "Beta", disabled: true, reason: "Not now" },
    { value: "c", label: "Gamma" },
  ];

  function Harness({ onChange }: { onChange?: (v: string) => void }) {
    const [value, setValue] = useState("a");
    return (
      <Segmented
        label="Mode"
        options={options}
        value={value}
        onChange={(v) => {
          setValue(v);
          onChange?.(v);
        }}
      />
    );
  }

  it("is a radiogroup with roving tab stop on the selected segment", () => {
    render(<Harness />);
    expect(screen.getByRole("radiogroup", { name: "Mode" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Alpha" })).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("radio", { name: /Gamma/ })).toHaveAttribute("tabindex", "-1");
  });

  it("moves with the arrow keys, wraps and skips disabled segments", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await user.tab();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("radio", { name: /Gamma/ })).toHaveFocus();
    expect(screen.getByRole("radio", { name: /Gamma/ })).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("radio", { name: "Alpha" })).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("radio", { name: /Gamma/ })).toHaveFocus();
    await user.keyboard("{Home}");
    expect(screen.getByRole("radio", { name: "Alpha" })).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{End}");
    expect(screen.getByRole("radio", { name: /Gamma/ })).toHaveAttribute("aria-checked", "true");
    expect(onChange.mock.calls.map((c) => c[0])).toEqual(["c", "a", "c", "a", "c"]);
  });

  it("does not select a disabled segment and exposes its reason", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const beta = screen.getByRole("radio", { name: /Beta/ });
    expect(beta).toHaveAttribute("aria-disabled", "true");
    expect(beta).toHaveAttribute("title", "Not now");
    await user.click(beta);
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe("nextIndex", () => {
  it("skips disabled entries and wraps", () => {
    expect(nextIndex("ArrowRight", 0, [false, true, false])).toBe(2);
    expect(nextIndex("ArrowRight", 2, [false, true, false])).toBe(0);
    expect(nextIndex("ArrowLeft", 0, [false, true, false])).toBe(2);
    expect(nextIndex("ArrowDown", 0, [false, false], "vertical")).toBe(1);
    expect(nextIndex("ArrowDown", 0, [false, false], "horizontal")).toBeUndefined();
    expect(nextIndex("x", 0, [false])).toBeUndefined();
  });
});

describe("Tabs", () => {
  const items = [
    { id: "one", label: "One" },
    { id: "two", label: "Two", badge: 3 },
    { id: "three", label: "Three" },
  ];

  function Harness() {
    const [active, setActive] = useState("one");
    return (
      <>
        <Tabs label="Sections" idBase="t" items={items} active={active} onChange={setActive} />
        {items.map((i) => (
          <TabPanel key={i.id} idBase="t" id={i.id} active={active === i.id}>
            panel-{i.id}
          </TabPanel>
        ))}
      </>
    );
  }

  it("activates tabs with the arrow keys and keeps one tab stop", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    expect(screen.getByRole("tablist", { name: "Sections" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "One" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: /Two/ })).toHaveAttribute("tabindex", "-1");
    await user.tab();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: /Two/ })).toHaveFocus();
    expect(screen.getByRole("tab", { name: /Two/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("panel-two");
    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Three" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "One" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "One" })).toHaveAttribute("aria-controls", "t-panel-one");
  });

  it("reads the badge after the label", () => {
    render(<Harness />);
    expect(screen.getByRole("tab", { name: "Two 3" })).toBeInTheDocument();
  });
});

describe("Menu", () => {
  function Harness({ onSelect }: { onSelect: (id: string) => void }) {
    return (
      <Menu
        label="More"
        trigger={<IconButton icon="dots" label="More actions" />}
        items={[
          { id: "folder", label: "Open game folder", onSelect: () => onSelect("folder") },
          { id: "sep", separator: true },
          { id: "log", label: "View log", disabled: true, reason: "No log yet", onSelect: () => onSelect("log") },
          { id: "remove", label: "Remove everything", tone: "danger", onSelect: () => onSelect("remove") },
        ]}
      />
    );
  }

  it("opens, focuses the first item and closes with Escape returning focus to the trigger", async () => {
    const user = userEvent.setup();
    render(<Harness onSelect={() => {}} />);
    const trigger = screen.getByRole("button", { name: "More actions" });
    expect(trigger).toHaveAttribute("aria-haspopup", "menu");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await user.click(trigger);
    expect(trigger).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("menu", { name: "More" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Open game folder" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it("moves with the arrow keys, skips the disabled item and selects with Enter", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(<Harness onSelect={onSelect} />);
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitem", { name: /Remove everything/ })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitem", { name: "Open game folder" })).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    await user.keyboard("{Enter}");
    expect(onSelect).toHaveBeenCalledWith("remove");
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("does not run a disabled item and announces its reason", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(<Harness onSelect={onSelect} />);
    await user.click(screen.getByRole("button", { name: "More actions" }));
    const disabled = screen.getByRole("menuitem", { name: /View log/ });
    expect(disabled).toHaveAttribute("aria-disabled", "true");
    expect(disabled).toHaveAccessibleDescription("No log yet");
    await user.click(disabled);
    expect(onSelect).not.toHaveBeenCalled();
    expect(screen.getByRole("menu")).toBeInTheDocument();
  });

  it("closes on an outside click", async () => {
    const user = userEvent.setup();
    render(
      <div>
        <Harness onSelect={() => {}} />
        <p>outside</p>
      </div>,
    );
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.click(screen.getByText("outside"));
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("Select", () => {
  const options = [
    { value: "attention", label: "Needs attention first" },
    { value: "name", label: "Name" },
    { value: "soon", label: "Soon", disabled: true, reason: "Not yet" },
  ];

  function Harness({ onChange }: { onChange?: (v: string) => void }) {
    const [value, setValue] = useState("attention");
    return (
      <Select
        label="Sort"
        prefix="Sort:"
        options={options}
        value={value}
        onChange={(v) => {
          setValue(v);
          onChange?.(v);
        }}
      />
    );
  }

  it("opens a listbox, moves with the keys and chooses with Enter", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const button = screen.getByRole("button", { name: /Sort: Needs attention first/ });
    expect(button).toHaveAttribute("aria-expanded", "false");
    await user.click(button);
    const list = screen.getByRole("listbox", { name: "Sort" });
    expect(within(list).getByRole("option", { name: "Needs attention first" })).toHaveAttribute("aria-selected", "true");
    expect(within(list).getByRole("option", { name: "Needs attention first" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(within(list).getByRole("option", { name: "Name" })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(onChange).toHaveBeenCalledWith("name");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: /Sort: Name/ })).toHaveFocus();
  });

  it("opens with ArrowDown on the button and closes with Escape keeping the value", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await user.tab();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("listbox")).toBeInTheDocument();
    await user.keyboard("{ArrowDown}{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: /Needs attention first/ })).toHaveFocus();
  });

  it("does not choose a disabled option and shows its reason", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    await user.click(screen.getByRole("button", { name: /Sort:/ }));
    const soon = screen.getByRole("option", { name: /Soon/ });
    expect(soon).toHaveAttribute("aria-disabled", "true");
    expect(soon).toHaveTextContent("Not yet");
    await user.click(soon);
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByRole("listbox")).toBeInTheDocument();
  });
});

describe("Button", () => {
  it("keeps a disabled button with a reason focusable, ignores clicks and describes the reason", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(
      <Button disabled disabledReason="Close the game first" onClick={onClick}>
        Switch
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Switch" });
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).not.toBeDisabled();
    await user.tab();
    expect(button).toHaveFocus();
    expect(button).toHaveAccessibleDescription("Close the game first");
    await user.keyboard("{Enter}");
    expect(onClick).not.toHaveBeenCalled();
  });

  it("is busy while loading and does not fire", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(
      <Button loading onClick={onClick}>
        Apply
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Apply" });
    expect(button).toHaveAttribute("aria-busy", "true");
    await user.click(button);
    expect(onClick).not.toHaveBeenCalled();
  });

  it.each(["neutral", "primary", "install", "switch", "update", "remove", "danger", "ghost", "running"] as const)("renders the %s variant", (variant) => {
    render(<Button variant={variant}>x</Button>);
    expect(screen.getByRole("button")).toHaveClass("fgsa-btn");
  });

  it("IconButton uses its label as the accessible name", () => {
    render(<IconButton icon="refresh" label="Rescan games" />);
    expect(screen.getByRole("button", { name: "Rescan games" })).toBeInTheDocument();
  });
});

describe("FilterGroup and SearchField", () => {
  it("toggles multi-select chips but never empties the group", async () => {
    const user = userEvent.setup();
    function Harness() {
      const [sel, setSel] = useState<string[]>(["steam", "heroic"]);
      return (
        <FilterGroup
          label="Launchers"
          multi
          selected={sel}
          onChange={setSel}
          options={[
            { id: "steam", label: "Steam", count: 96 },
            { id: "heroic", label: "Heroic", count: 24 },
          ]}
        />
      );
    }
    render(<Harness />);
    const steam = screen.getByRole("button", { name: /Steam/ });
    const heroic = screen.getByRole("button", { name: /Heroic/ });
    expect(steam).toHaveAttribute("aria-pressed", "true");
    await user.click(steam);
    expect(steam).toHaveAttribute("aria-pressed", "false");
    await user.click(heroic);
    expect(heroic).toHaveAttribute("aria-pressed", "true"); // last one stays on
  });

  it("clears the search with the button and with Escape", async () => {
    const user = userEvent.setup();
    function Harness() {
      const [v, setV] = useState("zel");
      return <SearchField value={v} onChange={setV} />;
    }
    render(<Harness />);
    const input = screen.getByRole("searchbox", { name: "Search games" });
    expect(input).toHaveValue("zel");
    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(input).toHaveValue("");
    await user.type(input, "ab{Escape}");
    expect(input).toHaveValue("");
  });
});

describe("Slider", () => {
  it("reads out its value and is a native range input", () => {
    function Harness() {
      const [v, setV] = useState(2);
      return <Slider label="Multiplier" min={2} max={5} value={v} onChange={setV} format={(n) => `${n}x`} />;
    }
    render(<Harness />);
    const slider = screen.getByRole("slider", { name: "Multiplier" });
    expect(slider).toHaveAttribute("aria-valuetext", "2x");
    expect(screen.getByText("2x")).toBeInTheDocument();
    expect(slider).toHaveAttribute("type", "range"); // arrow/Home/End keys are the browser's own for range inputs
    fireEvent.change(slider, { target: { value: "3" } });
    expect(screen.getByText("3x")).toBeInTheDocument();
    expect(slider).toHaveAttribute("aria-valuetext", "3x");
  });
});

describe("GameCard", () => {
  function Cards({ onToggle }: { onToggle: (n: string) => void }) {
    return (
      <GameCardList label="Games">
        {["Alpha", "Beta", "Gamma"].map((name) => (
          <GameCard key={name} title={name} onToggle={() => onToggle(name)} actions={<Button>Launch {name}</Button>} />
        ))}
      </GameCardList>
    );
  }

  it("is an article named by the game, with a roving tab stop", async () => {
    const user = userEvent.setup();
    render(<Cards onToggle={() => {}} />);
    expect(screen.getByRole("article", { name: "Alpha" })).toBeInTheDocument();
    expect(screen.getByRole("article", { name: "Alpha" })).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("article", { name: "Beta" })).toHaveAttribute("tabindex", "-1");
    await user.tab();
    expect(screen.getByRole("article", { name: "Alpha" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("article", { name: "Beta" })).toHaveFocus();
    expect(screen.getByRole("article", { name: "Beta" })).toHaveAttribute("tabindex", "0");
    expect(screen.getByRole("article", { name: "Alpha" })).toHaveAttribute("tabindex", "-1");
    await user.keyboard("{ArrowUp}{ArrowUp}");
    expect(screen.getByRole("article", { name: "Alpha" })).toHaveFocus();
  });

  it("expands with Enter or Space, enters the controls with Right and returns with Escape", async () => {
    const user = userEvent.setup();
    const onToggle = vi.fn();
    render(<Cards onToggle={onToggle} />);
    await user.tab();
    await user.keyboard("{Enter}");
    await user.keyboard(" ");
    expect(onToggle.mock.calls).toEqual([["Alpha"], ["Alpha"]]);
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("button", { name: "Launch Alpha" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("article", { name: "Alpha" })).toHaveFocus();
  });

  it("has an expand button with aria-expanded that controls the body", () => {
    render(
      <GameCard title="Alpha" expanded onToggle={() => {}}>
        <p>body</p>
      </GameCard>,
    );
    const toggle = screen.getByRole("button", { name: "Collapse" });
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(document.getElementById(toggle.getAttribute("aria-controls") as string)).toHaveTextContent("body");
  });
});
