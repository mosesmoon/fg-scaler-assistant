// Small pieces the sections of the details panel share.

import { useCallback, useId, type InputHTMLAttributes, type ReactNode } from "react";
import { api, Icon, type IconName } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages } from "../messages";
import "./details.css";

/** A line of feedback: what happened, with an icon so the tone never rests on colour alone. */
export function Note(props: { tone: "ok" | "error" | "info" | "warn"; children: ReactNode; icon?: IconName; testId?: string }) {
  const icon: IconName = props.icon ?? (props.tone === "ok" ? "check-c" : props.tone === "info" ? "info" : "warn");
  return (
    <p
      className={`fgsa-det-note fgsa-det-note--${props.tone}`}
      role={props.tone === "error" ? "alert" : "status"}
      data-testid={props.testId}
    >
      <Icon name={icon} size="sm" />
      <span>{props.children}</span>
    </p>
  );
}

/** A paragraph of explanation under a section's title. */
export function Help(props: { children: ReactNode }) {
  return <p className="fgsa-det-help">{props.children}</p>;
}

/** A row of buttons. */
export function Actions(props: { children: ReactNode }) {
  return <div className="fgsa-det-actions">{props.children}</div>;
}

/** A single-line text field with its label, hint and error wired together. */
export function TextInput(
  props: Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "value"> & {
    label: string;
    value: string;
    onChange(value: string): void;
    error?: string | null;
    hint?: string;
  },
) {
  const { label, value, onChange, error, hint, className, ...rest } = props;
  const id = useId();
  const describedBy = [error ? `${id}-error` : null, hint ? `${id}-hint` : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className="fgsa-det-input-wrap">
      <label htmlFor={id} className="fgsa-det-input-label">
        {label}
      </label>
      <input
        {...rest}
        id={id}
        type="text"
        spellCheck={false}
        autoComplete="off"
        className={`fgsa-det-input fgsa-mono${error ? " is-invalid" : ""}${className ? ` ${className}` : ""}`}
        value={value}
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy}
        onChange={(event) => onChange(event.target.value)}
      />
      {hint ? (
        <p id={`${id}-hint`} className="fgsa-det-help">
          {hint}
        </p>
      ) : null}
      {error ? (
        <p id={`${id}-error`} className="fgsa-det-note fgsa-det-note--error" role="alert">
          <Icon name="warn" size="sm" />
          <span>{error}</span>
        </p>
      ) : null}
    </div>
  );
}

/** Whether a message key has a text (a missing key reads as itself). */
export function useHas(): (key: string) => boolean {
  const msg = useMessages();
  return useCallback((key: string) => msg(key) !== key, [msg]);
}

function scalarParams(params: Record<string, unknown>): Record<string, string | number | boolean> {
  const flat: Record<string, string | number | boolean> = {};
  for (const [key, value] of Object.entries(params)) {
    if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") flat[key] = value;
    else if (Array.isArray(value) && value.every((item) => typeof item === "string" || typeof item === "number")) flat[key] = value.join(", ");
  }
  return flat;
}

/**
 * An error as text: the shared texts of `error.*` first; for a code the shared files do not know
 * yet, this area's own `details.error.<code>`; at last the generic "Something went wrong (code)".
 */
export function useDetailsError(): (error: unknown) => string {
  const msg = useMessages();
  const shared = useErrorMessage();
  return useCallback(
    (error: unknown) => {
      const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
      const params = scalarParams(rpc.params);
      if (msg(rpc.message_key, params) !== rpc.message_key) return shared(error);
      const own = `details.error.${rpc.code}`;
      return msg(own, params) !== own ? msg(own, params) : shared(error);
    },
    [msg, shared],
  );
}

/** Refetch triggers for `useRpc`: this game changed, or the list was scanned again. */
export function gameTriggers(id: string): Array<(event: api.Event) => boolean> {
  return [(event) => event.type === "games_rescanned" || (event.type === "game_changed" && event.id === id)];
}
