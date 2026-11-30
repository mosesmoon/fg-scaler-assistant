// Small pieces both pages share: a titled, collapsible section, an error banner and a copy button.

import { useId, useState, type ReactNode } from "react";
import { Banner, Button, CollapsibleSection, Spinner, Switch } from "@fgsa/ui";
import { useMessages } from "../messages";
import { useToolError } from "./toolErrors";
import "./tools.css";

/** A collapsible panel that says in a sentence or two what it is for. */
export function ToolSection({
  id,
  title,
  summary,
  description,
  defaultOpen = true,
  children,
}: {
  id: string;
  title: string;
  summary?: ReactNode;
  description: ReactNode;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="fgsa-tools-section" data-testid={`section-${id}`}>
      <CollapsibleSection title={title} summary={summary} defaultOpen={defaultOpen}>
        <p className="fgsa-tools-desc">{description}</p>
        <div className="fgsa-tools-body">{children}</div>
      </CollapsibleSection>
    </div>
  );
}

/** An RPC error as a banner (and a retry button when given). */
export function ErrorBanner({ error, onRetry, title }: { error: unknown; onRetry?: () => void; title?: string }) {
  const msg = useMessages();
  const text = useToolError();
  return (
    <Banner
      tone="danger"
      title={title ?? text(error)}
      body={title ? text(error) : undefined}
      action={onRetry ? <Button size="sm" onClick={onRetry}>{msg("tools.retry")}</Button> : undefined}
    />
  );
}

/** A line with a spinner for a first load. */
export function Loading() {
  const msg = useMessages();
  return (
    <p className="fgsa-tools-loading" role="status">
      <Spinner size="sm" decorative /> {msg("tools.loading")}
    </p>
  );
}

/** Copies a text to the clipboard and says so for a moment. */
export function CopyTextButton({ text, label, copiedLabel }: { text: string; label: string; copiedLabel: string }) {
  const [done, setDone] = useState(false);
  return (
    <Button
      size="sm"
      icon={done ? "check" : "copy"}
      onClick={() => {
        void navigator.clipboard?.writeText(text).then(
          () => {
            setDone(true);
            setTimeout(() => setDone(false), 1500);
          },
          () => undefined,
        );
      }}
    >
      {done ? copiedLabel : label}
    </Button>
  );
}

/** The folder part of a path. */
export function dirnameOf(path: string): string {
  const cut = path.replace(/[\\/]+$/, "").lastIndexOf("/");
  return cut > 0 ? path.slice(0, cut) : cut === 0 ? "/" : path;
}

/** A switch with its visible label, which is also its accessible name. */
export function SwitchRow({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  const id = useId();
  return (
    <span className="fgsa-tools-toolbar">
      <Switch labelledBy={id} checked={checked} onChange={onChange} disabled={disabled} />
      <span id={id}>{label}</span>
    </span>
  );
}
