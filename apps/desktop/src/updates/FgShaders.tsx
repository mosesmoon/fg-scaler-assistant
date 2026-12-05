import { useEffect, useState } from "react";
import { api, Button, Spinner } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";

/** How often the status is read again while a preparation runs (and just after one was started). */
export const fgShaderTiming = { pollMs: 2000, graceReads: 5 };

const REFRESH = ["task_finished"] as const;

/**
 * The line "MAKO FG shaders: ..." of the MAKO Renderer row with its Prepare / Retry button. Reads the
 * saved preparation, and keeps reading it every two seconds while it runs; the button is not offered
 * then. The caller shows it only for a Renderer of generation 5.5 or later (`api.fgShadersAvailable`).
 */
export function FgShadersFact({ disabled }: { disabled?: boolean }) {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const status = useRpc("mako.fg_shaders", {}, { refetchOn: REFRESH });
  const [starting, setStarting] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [startRefused, setStartRefused] = useState(false);
  // A started preparation takes a moment to write its record: read a few times even when it still
  // says "not prepared" (also after an install, which starts one by itself).
  const [grace, setGrace] = useState(0);

  const data = status.data;
  const preparing = data?.state === "preparing";
  const { refetch } = status;
  useEffect(() => client.subscribe((event) => event.type === "task_finished" && setGrace(fgShaderTiming.graceReads)), [client]);
  useEffect(() => {
    if (!preparing && grace === 0) return undefined;
    const timer = setInterval(() => {
      void refetch();
      setGrace((left) => Math.max(0, left - 1));
    }, fgShaderTiming.pollMs);
    return () => clearInterval(timer);
  }, [preparing, grace, refetch]);

  if (!data) {
    return status.error ? null : (
      <li data-testid="mako-fg-shaders" role="status">
        <Spinner /> {msg("mako.loading")}
      </li>
    );
  }

  const action = api.fgShadersAction(data.state);
  const start = () => {
    setStarting(true);
    setFailure(null);
    setStartRefused(false);
    client
      .call("mako.prepare_fg_shaders", {})
      .then((outcome) => {
        setStartRefused(outcome.kind !== "started");
        setGrace(fgShaderTiming.graceReads);
      })
      .catch(setFailure)
      .finally(() => {
        setStarting(false);
        void refetch();
      });
  };

  return (
    <li data-testid="mako-fg-shaders">
      <span data-testid="mako-fg-shaders-text">{api.fgShadersText(data, msg)}</span>
      {action ? (
        <>
          {" "}
          <Button size="sm" disabled={disabled || starting} onClick={start}>
            {msg(action === "retry" ? "action.retry" : "mako.fgShaders.prepare")}
          </Button>
        </>
      ) : null}
      {startRefused ? <span className="fgsa-muted"> {msg("mako.fgShaders.startFailed")}</span> : null}
      {failure ? (
        <span className="fgsa-muted" role="alert">
          {" "}
          {msg("mako.fgShaders.startFailed")} {message(failure)}
        </span>
      ) : null}
    </li>
  );
}
