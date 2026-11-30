import { useEffect, useRef, type ReactNode } from "react";
import { useT } from "../i18n";
import { Portal } from "../theme";
import { Button, type ButtonVariant } from "./Button";
import { Icon, type IconName } from "./Icon";
import "./Dialog.css";
import { cx, useFocusTrap, useId } from "./util";

export type DialogTone = "consent" | "warning" | "danger" | "experimental";

export interface DialogProps {
  open: boolean;
  /** Called for Escape (and the close button / scrim when allowed). */
  onClose: () => void;
  /** The heading; it is the accessible name. Say what happens; do not use the word "warning". */
  title: string;
  icon?: IconName;
  /** consent = info blue, warning = amber, danger = red, experimental = dashed concept colour. */
  tone?: DialogTone;
  /** Body text. Its first sentence says what will happen, the second how to undo it. */
  children?: ReactNode;
  /** The buttons (see `ConfirmDialog` for the usual set). */
  footer?: ReactNode;
  /** `md` 480 px, `lg` 580 px. */
  width?: "md" | "lg";
  /** Escape and the close button are ignored while true (an operation is running). */
  busy?: boolean;
  /** Clicking the dimmed backdrop closes the dialog (off by default: risky choices need a deliberate click). */
  closeOnScrim?: boolean;
  className?: string;
}

const DEFAULT_ICON: Record<DialogTone, IconName> = {
  consent: "info",
  warning: "warn",
  danger: "warn",
  experimental: "flask",
};

/**
 * Modal dialog: labelled by its title, described by its body, focus trapped, Escape closes. Focus starts on
 * the element marked `data-fgsa-autofocus` (the safe button) and returns to the opener when it closes.
 */
export function Dialog(props: DialogProps) {
  if (!props.open) return null;
  return (
    <Portal>
      <DialogSurface {...props} />
    </Portal>
  );
}

/** The dialog itself, mounted inside the portal so focus handling starts when its DOM exists. */
function DialogSurface({
  onClose,
  title,
  icon,
  tone = "consent",
  children,
  footer,
  width = "md",
  busy = false,
  closeOnScrim = false,
  className,
}: DialogProps) {
  const t = useT();
  const titleId = useId();
  const bodyId = useId();
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, true);

  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented && !busy) {
        event.preventDefault();
        onCloseRef.current();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [busy]);

  return (
    <div
      className="fgsa-scrim"
      onMouseDown={(event) => {
        if (closeOnScrim && !busy && event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={ref}
        role={tone === "danger" ? "alertdialog" : "dialog"}
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={children ? bodyId : undefined}
        aria-busy={busy || undefined}
        tabIndex={-1}
        className={cx("fgsa-dialog", `fgsa-dialog--${width}`, `fgsa-dialog--${tone}`, className)}
      >
        <h2 id={titleId} className="fgsa-dialog__title">
          <span className={cx("fgsa-dialog__icon", `fgsa-dialog__icon--${tone}`)} aria-hidden="true">
            <Icon name={icon ?? DEFAULT_ICON[tone]} size="lg" />
          </span>
          <span>{title}</span>
        </h2>
        {children ? (
          <div id={bodyId} className="fgsa-dialog__body">
            {children}
          </div>
        ) : null}
        {footer ? <div className="fgsa-dialog__actions">{footer}</div> : null}
        <button type="button" className="fgsa-dialog__close" aria-label={t("dialog.close")} disabled={busy} onClick={onClose}>
          <Icon name="x" />
        </button>
      </div>
    </div>
  );
}

export interface DialogAction {
  label: string;
  variant?: ButtonVariant;
  onClick: () => void;
  /** The safe choice that gets focus when the dialog opens. */
  default?: boolean;
  loading?: boolean;
  disabled?: boolean;
  disabledReason?: string;
}

export interface ConfirmDialogProps extends Omit<DialogProps, "footer"> {
  /** Buttons from right to left in reading order (as in UIUX 4.11: Cancel, then the action). Exactly one should be `default`. */
  actions: ReadonlyArray<DialogAction>;
  /** A button placed at the far left (e.g. "Close Steam myself"). */
  secondaryLeft?: DialogAction;
}

/** A `Dialog` with a button row; the default action takes focus, and Escape means cancel. */
export function ConfirmDialog({ actions, secondaryLeft, ...dialog }: ConfirmDialogProps) {
  const render = (action: DialogAction, extra?: string) => (
    <Button
      key={action.label}
      variant={action.variant ?? "neutral"}
      className={extra}
      loading={action.loading}
      disabled={action.disabled}
      disabledReason={action.disabledReason}
      data-fgsa-autofocus={action.default ? "" : undefined}
      onClick={action.onClick}
    >
      {action.label}
    </Button>
  );
  return (
    <Dialog
      {...dialog}
      footer={
        <>
          {secondaryLeft ? render(secondaryLeft, "fgsa-dialog__left") : null}
          {actions.map((action) => render(action))}
        </>
      }
    />
  );
}
