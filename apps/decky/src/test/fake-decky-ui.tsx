// A minimal fake of `@decky/ui` for tests: the components the panel uses, as plain HTML with the same
// props, so tests can click and read them. Steam's focus handling is not simulated (nothing in the
// panel depends on it beyond what Decky provides).

import { act } from "@testing-library/react";
import { cloneElement, isValidElement, useId, type ReactElement, type ReactNode } from "react";
import { createRoot } from "react-dom/client";

export const staticClasses = { Title: "fake-title" };

export const GamepadButton = { OK: 1, CANCEL: 2, BUMPER_LEFT: 5, BUMPER_RIGHT: 6 } as const;

/** What `Router` answers; tests set the fields. */
export const Router: {
  MainRunningApp: { appid: number; display_name?: string } | undefined;
  WindowStore: { GamepadUIMainWindowInstance: { m_history: { location: { pathname: string } } } };
} = {
  MainRunningApp: undefined,
  WindowStore: { GamepadUIMainWindowInstance: { m_history: { location: { pathname: "/library/home" } } } },
};

export function resetRouter(): void {
  Router.MainRunningApp = undefined;
  Router.WindowStore.GamepadUIMainWindowInstance.m_history.location.pathname = "/library/home";
}

export function PanelSection({ title, children }: { title?: string; children?: ReactNode }) {
  return (
    <section aria-label={title}>
      {title ? <h3>{title}</h3> : null}
      {children}
    </section>
  );
}

export function PanelSectionRow({ children }: { children?: ReactNode }) {
  return <div className="row">{children}</div>;
}

interface ItemProps {
  label?: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
}

export function ToggleField({
  label,
  description,
  checked,
  disabled,
  onChange,
}: ItemProps & { checked: boolean; disabled?: boolean; onChange?: (checked: boolean) => void }) {
  const id = useId();
  return (
    <div>
      <label htmlFor={id}>{label}</label>
      <input id={id} type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={(event) => onChange?.(event.target.checked)} />
      {description ? <div>{description}</div> : null}
    </div>
  );
}

export function SliderField({
  label,
  description,
  value,
  min,
  max,
  step,
  disabled,
  onChange,
}: ItemProps & { value: number; min?: number; max?: number; step?: number; disabled?: boolean; onChange?: (value: number) => void }) {
  const id = useId();
  return (
    <div>
      <label htmlFor={id}>{label}</label>
      <input id={id} type="range" value={value} min={min} max={max} step={step} disabled={disabled} onChange={(event) => onChange?.(Number(event.target.value))} />
      {description ? <div>{description}</div> : null}
    </div>
  );
}

interface Option {
  data: unknown;
  label: ReactNode;
}

export function DropdownItem({
  label,
  description,
  rgOptions,
  selectedOption,
  disabled,
  onChange,
}: ItemProps & { rgOptions: Option[]; selectedOption: unknown; disabled?: boolean; onChange?: (option: Option) => void }) {
  const id = useId();
  const index = rgOptions.findIndex((option) => Object.is(option.data, selectedOption));
  return (
    <div>
      <label htmlFor={id}>{label}</label>
      <select id={id} value={index < 0 ? "" : String(index)} disabled={disabled} onChange={(event) => { const option = rgOptions[Number(event.target.value)]; if (option) onChange?.(option); }}>
        {index < 0 ? <option value="">—</option> : null}
        {rgOptions.map((option, position) => (
          <option key={position} value={String(position)}>
            {option.label}
          </option>
        ))}
      </select>
      {description ? <div>{description}</div> : null}
    </div>
  );
}

export function ButtonItem({
  label,
  description,
  children,
  disabled,
  onClick,
}: ItemProps & { disabled?: boolean; onClick?: (event: unknown) => void }) {
  return (
    <div>
      {label ? <div>{label}</div> : null}
      <button type="button" disabled={disabled} onClick={(event) => onClick?.(event)}>
        {children}
      </button>
      {description ? <div>{description}</div> : null}
    </div>
  );
}

export function DialogButton({ children, disabled, onClick, style: _style, ...rest }: { children?: ReactNode; disabled?: boolean; onClick?: () => void; style?: unknown } & Record<string, unknown>) {
  return (
    <button type="button" disabled={disabled} onClick={() => onClick?.()} {...(rest as object)}>
      {children}
    </button>
  );
}

export const Field = ({ label, description, children }: ItemProps) => (
  <div>
    <div>{label}</div>
    {children}
    {description ? <div>{description}</div> : null}
  </div>
);

/** Page Up / Page Down stand for L1 / R1 in tests. */
export function Focusable({
  children,
  onActivate,
  onClick,
  onButtonDown,
  style: _style,
  ...rest
}: {
  children?: ReactNode;
  onActivate?: (event: unknown) => void;
  onClick?: (event: unknown) => void;
  onButtonDown?: (event: { detail: { button: number } }) => void;
  style?: unknown;
} & Record<string, unknown>) {
  const { "flow-children": _flow, ...attributes } = rest;
  return (
    <div
      {...(attributes as object)}
      tabIndex={0}
      onClick={(event) => {
        onClick?.(event);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") onActivate?.(event);
        if (event.key === "PageUp") onButtonDown?.({ detail: { button: GamepadButton.BUMPER_LEFT } });
        if (event.key === "PageDown") onButtonDown?.({ detail: { button: GamepadButton.BUMPER_RIGHT } });
      }}
    >
      {children}
    </div>
  );
}

export function ProgressBar({ nProgress, indeterminate }: { nProgress?: number; indeterminate?: boolean }) {
  return <div role="progressbar" aria-valuenow={indeterminate ? undefined : nProgress} />;
}

interface ConfirmProps {
  strTitle?: ReactNode;
  strOKButtonText?: ReactNode;
  strCancelButtonText?: ReactNode;
  strMiddleButtonText?: ReactNode;
  bAlertDialog?: boolean;
  bDestructiveWarning?: boolean;
  onOK?: () => void;
  onCancel?: () => void;
  onMiddleButton?: () => void;
  closeModal?: () => void;
  children?: ReactNode;
}

/** Like Decky's: OK, Cancel and Middle call their handler and then close the modal. */
export function ConfirmModal({ strTitle, strOKButtonText, strCancelButtonText, strMiddleButtonText, bAlertDialog, bDestructiveWarning, onOK, onCancel, onMiddleButton, closeModal, children }: ConfirmProps) {
  return (
    <div role="dialog" aria-label={typeof strTitle === "string" ? strTitle : undefined} data-destructive={bDestructiveWarning ? "true" : undefined}>
      <h2>{strTitle}</h2>
      <div>{children}</div>
      <button type="button" onClick={() => { onOK?.(); closeModal?.(); }}>
        {strOKButtonText}
      </button>
      {strMiddleButtonText ? (
        <button type="button" onClick={() => { onMiddleButton?.(); closeModal?.(); }}>
          {strMiddleButtonText}
        </button>
      ) : null}
      {bAlertDialog ? null : (
        <button type="button" onClick={() => { onCancel?.(); closeModal?.(); }}>
          {strCancelButtonText}
        </button>
      )}
    </div>
  );
}

export function ModalRoot({ children, closeModal }: { children?: ReactNode; closeModal?: () => void }) {
  return (
    <div role="dialog" aria-label="modal">
      {children}
      <button type="button" onClick={() => closeModal?.()}>
        close-modal
      </button>
    </div>
  );
}

/** Modals open in their own container in `document.body`; `closeModal` is injected like Decky does. */
export function showModal(modal: ReactElement, _parent?: unknown, props?: { fnOnClose?: () => void }) {
  const container = document.createElement("div");
  container.setAttribute("data-modal", "true");
  document.body.appendChild(container);
  const root = createRoot(container);
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    act(() => root.unmount());
    container.remove();
    props?.fnOnClose?.();
  };
  const withClose = isValidElement(modal) ? cloneElement(modal as ReactElement<{ closeModal?: () => void }>, { closeModal: close }) : modal;
  act(() => root.render(withClose));
  return { Close: close, ClosedPromise: Promise.resolve(), Update: () => undefined };
}
