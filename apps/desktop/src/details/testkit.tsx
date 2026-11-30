// Helpers of the tests of the details and logs panels.

import { render } from "@testing-library/react";
import { vi } from "vitest";
import { api } from "@fgsa/ui";
import { clientWrapper, testTransport } from "../test/helpers";
import type { PanelProps } from "../panels/types";
import { devGames } from "./devGames";

/** A fresh copy of one of the invented games. */
export function gameOf(id: string): PanelProps["game"] {
  const game = devGames.find((candidate) => candidate.id === id);
  if (!game) throw new Error(`no dev game ${id}`);
  return structuredClone(game);
}

/** A dev transport whose games are fresh copies of the invented ones, with stand-ins for the methods other areas own. */
export function transportFor(): api.MockTransport {
  const transport = testTransport({ games: structuredClone(devGames) });
  const handlers = transport.handlers as Record<string, (params: never) => unknown>;
  handlers["tools.leftovers"] = (() => []) as never;
  handlers["scaler.info"] = ((params: { id: string }) => ({
    game: params.id,
    backend: null,
    proxy_dll: null,
    version: "3.4.1",
    issues: [],
    update: null,
    hx_upscaler: null,
    hx_upscalers: [],
    frame_generation: null,
    unverified: false,
    anr_model_size: null,
  })) as never;
  return transport;
}

/** Renders a panel for a game with the client and the language around it. */
export function renderPanel(
  Panel: (props: PanelProps) => React.JSX.Element,
  game: PanelProps["game"],
  options: { transport?: api.MockTransport; language?: "en" | "zh-TW"; onChanged?: () => void } = {},
) {
  const transport = options.transport ?? transportFor();
  const onChanged = options.onChanged ?? vi.fn();
  const Wrapper = clientWrapper(transport, options.language ?? "en");
  const view = render(
    <Wrapper>
      <Panel game={game} onChanged={onChanged} />
    </Wrapper>,
  );
  return { ...view, transport, onChanged: onChanged as ReturnType<typeof vi.fn>, Wrapper };
}

/** The params of the calls to a method, in order. */
export function paramsOf(transport: api.MockTransport, method: string): unknown[] {
  return transport.calls.filter((call) => call.method === method).map((call) => call.params);
}

/** Replaces a handler on the transport. */
export function handle<M extends api.MethodName>(
  transport: api.MockTransport,
  method: M,
  handler: (params: api.ParamsOf<M>) => api.ResultOf<M> | Promise<api.ResultOf<M>>,
): void {
  (transport.handlers as Record<string, unknown>)[method] = handler;
}
