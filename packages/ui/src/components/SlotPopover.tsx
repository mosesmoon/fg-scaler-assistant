import { useRef, type ReactNode } from "react";
import "./Menu.css";
import "./SlotPopover.css";
import { SlotChip, type SlotChipProps } from "./SlotChip";
import { cx, useControllable, useDismiss, useFocusTrap, useId } from "./util";

export interface SlotPopoverProps {
  /** The slot chip that opens the popover (its `onOpen` is managed here). */
  chip: Omit<SlotChipProps, "onOpen" | "expanded">;
  /** Accessible name of the popover; defaults to the chip's concept label via the chip's own name. */
  label: string;
  /** The content: for frame generation a switch, a model and a mode; for upscaling a compact option list. */
  children: ReactNode;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  align?: "start" | "end";
  className?: string;
}

/**
 * Compact popover under a slot chip (UIUX 4.3): the chip opens a small panel with the quick choices for that
 * slot. Focus moves into the panel, Escape closes it and returns focus to the chip, outside clicks close it.
 */
export function SlotPopover({ chip, label, children, open, defaultOpen = false, onOpenChange, align = "start", className }: SlotPopoverProps) {
  const [isOpen, setOpen] = useControllable(open, defaultOpen, onOpenChange);
  const host = useRef<HTMLSpanElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const id = useId();
  useDismiss(isOpen, () => setOpen(false), [host]);
  useFocusTrap(panel, isOpen);

  return (
    <span ref={host} className={cx("fgsa-menu-host", className)}>
      <SlotChip {...chip} expanded={isOpen} aria-controls={isOpen ? id : undefined} onOpen={() => setOpen(!isOpen)} />
      {isOpen ? (
        <div
          ref={panel}
          id={id}
          role="dialog"
          aria-label={label}
          className={cx("fgsa-popup", "fgsa-slot-popover", align === "end" && "fgsa-popup--end")}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              setOpen(false);
            }
          }}
        >
          {children}
        </div>
      ) : null}
    </span>
  );
}
