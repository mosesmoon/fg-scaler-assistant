import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../i18n";
import { ThemeProvider } from "../theme";
import { Button } from "./Button";
import { ConfirmDialog, Dialog } from "./Dialog";

function Harness({ onClose, busy = false }: { onClose?: () => void; busy?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <ThemeProvider theme="dark">
      <Button onClick={() => setOpen(true)}>Open</Button>
      <p>after</p>
      <ConfirmDialog
        open={open}
        busy={busy}
        onClose={() => {
          onClose?.();
          setOpen(false);
        }}
        title="ANR FG is experimental"
        tone="warning"
        actions={[
          { label: "Cancel", default: true, onClick: () => setOpen(false) },
          { label: "I understand, install ANR FG", variant: "danger", onClick: () => setOpen(false) },
        ]}
      >
        <p>It may crash the game. Remove it from the card to undo.</p>
      </ConfirmDialog>
    </ThemeProvider>
  );
}

describe("Dialog", () => {
  it("is labelled by its title, described by its body and modal", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("button", { name: "Open" }));
    const dialog = screen.getByRole("dialog", { name: "ANR FG is experimental" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveAccessibleDescription(/may crash the game/);
  });

  it("puts focus on the safe default button and gives it back to the opener when closed", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const opener = screen.getByRole("button", { name: "Open" });
    await user.click(opener);
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opener).toHaveFocus();
  });

  it("traps Tab and Shift+Tab inside the dialog", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole("button", { name: "Open" }));
    const cancel = screen.getByRole("button", { name: "Cancel" });
    const confirm = screen.getByRole("button", { name: "I understand, install ANR FG" });
    const close = screen.getByRole("button", { name: "Close" });
    expect(cancel).toHaveFocus();
    await user.tab();
    expect(confirm).toHaveFocus();
    await user.tab();
    expect(close).toHaveFocus();
    await user.tab(); // wraps to the first focusable element, never to the page behind
    expect(cancel).toHaveFocus();
    await user.tab({ shift: true });
    expect(close).toHaveFocus();
    expect(screen.getByRole("button", { name: "Open" })).not.toHaveFocus();
  });

  it("calls onClose for Escape and does so only once", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Harness onClose={onClose} />);
    await user.click(screen.getByRole("button", { name: "Open" }));
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("ignores Escape and disables the close button while busy", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Harness onClose={onClose} busy />);
    await user.click(screen.getByRole("button", { name: "Open" }));
    await user.keyboard("{Escape}");
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Close" })).toBeDisabled();
  });

  it("does not close on a backdrop click unless asked", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const { rerender } = render(
      <Dialog open onClose={onClose} title="T">
        body
      </Dialog>,
    );
    const scrim = document.querySelector(".fgsa-scrim") as HTMLElement;
    await user.click(scrim);
    expect(onClose).not.toHaveBeenCalled();
    rerender(
      <Dialog open onClose={onClose} title="T" closeOnScrim>
        body
      </Dialog>,
    );
    await user.click(document.querySelector(".fgsa-scrim") as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("uses alertdialog for the danger tone", () => {
    render(
      <Dialog open onClose={() => {}} title="Remove" tone="danger">
        x
      </Dialog>,
    );
    expect(screen.getByRole("alertdialog", { name: "Remove" })).toBeInTheDocument();
  });

  it("translates its close button", () => {
    render(
      <I18nProvider language="zh-TW">
        <Dialog open onClose={() => {}} title="標題">
          內容
        </Dialog>
      </I18nProvider>,
    );
    expect(screen.getByRole("button", { name: "關閉" })).toBeInTheDocument();
  });

  it("renders nothing when closed", () => {
    render(
      <Dialog open={false} onClose={() => {}} title="T">
        x
      </Dialog>,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
