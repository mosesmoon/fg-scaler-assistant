// Small pieces shared by the pages.

import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { ButtonItem, PanelSectionRow } from "@decky/ui";
import { useErrorMessage, useMsg } from "../i18n";

const noteStyle: CSSProperties = { fontSize: "12px", lineHeight: "18px", whiteSpace: "pre-wrap", overflowWrap: "anywhere", opacity: 0.8, width: "100%" };

/** A line of explanation in the panel (text that wraps, never a fixed-height box). */
export function Note({ children, tone }: { children: ReactNode; tone?: "warn" | "danger" | "ok" }) {
  const colour = tone === "warn" ? "var(--warn, #f2c14e)" : tone === "danger" ? "var(--danger, #ff8a87)" : tone === "ok" ? "var(--ok, #27d4b3)" : undefined;
  return (
    <PanelSectionRow>
      <div style={{ ...noteStyle, ...(colour ? { color: colour, opacity: 1 } : {}) }}>{children}</div>
    </PanelSectionRow>
  );
}

/** A failed read: the error as a sentence and a button to try again. */
export function ErrorNote({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  const message = useErrorMessage();
  const msg = useMsg();
  return (
    <>
      <Note tone="danger">{message(error)}</Note>
      {onRetry ? (
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={onRetry}>
            {msg("action.retry")}
          </ButtonItem>
        </PanelSectionRow>
      ) : null}
    </>
  );
}

/**
 * Runs one action at a time and says whether one is running (to disable the controls meanwhile).
 * An action that is still running when the page goes away is not cut off, only forgotten.
 */
export function useAction(): { busy: boolean; run: <T>(work: () => Promise<T>) => Promise<T | undefined> } {
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const running = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const run = useCallback(async <T,>(work: () => Promise<T>) => {
    if (running.current) return undefined;
    running.current = true;
    setBusy(true);
    try {
      return await work();
    } finally {
      running.current = false;
      if (mounted.current) setBusy(false);
    }
  }, []);
  return { busy, run };
}

/** The progress line of a task: its text and a bar. */
export const barStyle: CSSProperties = { width: "100%", display: "flex", flexDirection: "column", gap: "6px" };
