import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { useT } from "../i18n";
import { Icon } from "./Icon";
import "./SlotChip.css";
import { cx } from "./util";

export type Concept = "fg" | "sr";

export type SlotState =
  /** On: solid frame and concept-colour fill, `value` is the summary. */
  | "on"
  /** Off: dashed frame, muted text. */
  | "off"
  /** Unavailable: dashed frame, a ban icon and the reason. */
  | "unavailable"
  /** Installed by another tool (dotted blue frame, swap icon). */
  | "external"
  /** Installing: solid frame and "(installing 62%)". */
  | "installing";

export interface SlotChipProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children" | "value"> {
  concept: Concept;
  state: SlotState;
  /** Summary text: "MAKO FG · Adaptive 120 FPS", "FSR 4.1 Lite Lossy", the other tool's name for `external`. */
  value?: string;
  /** Why it is unavailable (`state="unavailable"`). */
  reason?: string;
  /** Install progress 0 to 100 (`state="installing"`). */
  progress?: number;
  /** Makes the chip a button that opens the slot's menu. Without it the chip is plain display. */
  onOpen?: () => void;
  /** For a chip that opens a popup: whether it is open. */
  expanded?: boolean;
}

export interface SlotRowProps {
  children: ReactNode;
  /** One slot per line (Decky panel). */
  stacked?: boolean;
  className?: string;
}

/** The pair of slots of a card, laid out in a row (or stacked). */
export function SlotRow({ children, stacked = false, className }: SlotRowProps) {
  const t = useT();
  return (
    <div role="group" aria-label={t("card.slots")} className={cx("fgsa-slots", stacked && "fgsa-slots--stacked", className)}>
      {children}
    </div>
  );
}

/**
 * One of the two fixed slots of a game: frame generation (purple, stacked frames) or upscaling (blue,
 * enlarging square). The accessible name reads "Frame gen: MAKO FG, adaptive 120 FPS, press to change".
 */
export const SlotChip = forwardRef<HTMLButtonElement, SlotChipProps>(function SlotChip(
  { concept, state, value, reason, progress, onOpen, expanded, className, disabled, ...rest },
  ref,
) {
  const t = useT();
  const label = t(concept === "fg" ? "slot.fg" : "slot.sr");
  const empty = concept === "fg" ? t("slot.off") : t("slot.gameOwn");
  let shown: string;
  switch (state) {
    case "off":
      shown = value ?? empty;
      break;
    case "unavailable":
      shown = reason ?? t("slot.unavailable");
      break;
    case "external":
      shown = value ?? t("slot.externalInstall");
      break;
    case "installing":
      shown = `${value ?? ""} ${progress === undefined ? t("slot.installing") : t("slot.installingPercent", { percent: Math.round(progress) })}`.trim();
      break;
    default:
      shown = value ?? "";
  }
  const interactive = Boolean(onOpen) && !disabled && state !== "unavailable" && state !== "installing";
  const accessible =
    state === "unavailable"
      ? t("slot.ariaUnavailable", { concept: label, reason: shown })
      : interactive
        ? t("slot.aria", { concept: label, value: shown })
        : t("slot.ariaStatic", { concept: label, value: shown });
  const icon =
    state === "unavailable" ? "ban" : state === "external" ? "swap" : state === "installing" ? "clock" : concept;
  const classes = cx("fgsa-slot", `fgsa-slot--${concept}`, `fgsa-slot--${state}`, interactive && "is-interactive", className);
  const content = (
    <>
      <Icon name={icon} />
      <b className="fgsa-slot__label">{label}</b>
      <span className="fgsa-slot__value">{shown}</span>
      {interactive ? <Icon name="chev" size="sm" className="fgsa-slot__caret" /> : null}
    </>
  );
  if (!interactive) {
    return (
      <span className={classes} title={shown} role="group" aria-label={accessible}>
        {content}
      </span>
    );
  }
  return (
    <button
      {...rest}
      ref={ref}
      type="button"
      className={classes}
      title={shown}
      aria-label={accessible}
      aria-haspopup="true"
      aria-expanded={expanded}
      onClick={(event) => {
        rest.onClick?.(event);
        if (!event.defaultPrevented) onOpen?.();
      }}
    >
      {content}
    </button>
  );
});
