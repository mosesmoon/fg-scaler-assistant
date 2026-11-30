import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { NumberField } from "./NumberField";

function Controlled({ initial, external }: { initial: number; external?: { set?: (value: number) => void } }) {
  const [value, setValue] = useState(initial);
  if (external) external.set = setValue;
  return (
    <>
      <NumberField label="Frames" value={value} min={1} max={5} onChange={setValue} />
      <output>{value}</output>
    </>
  );
}

describe("NumberField", () => {
  it("keeps what the user typed when the parent echoes it back, even out of range", async () => {
    const user = userEvent.setup();
    render(<Controlled initial={5} />);
    const field = screen.getByRole("spinbutton", { name: "Frames" });
    await user.clear(field);
    await user.type(field, "9");
    expect(field).toHaveValue(9);
    expect(screen.getByRole("status")).toHaveTextContent("9");
    expect(field).toHaveAttribute("aria-invalid", "true");
  });

  it("shows a new value the parent sets, and the parent's value again after leaving an empty field", async () => {
    const user = userEvent.setup();
    const external: { set?: (value: number) => void } = {};
    render(<Controlled initial={2} external={external} />);
    const field = screen.getByRole("spinbutton", { name: "Frames" });
    act(() => external.set?.(4));
    expect(field).toHaveValue(4);
    await user.clear(field);
    await user.tab();
    expect(field).toHaveValue(4);
  });
});
