import { useState } from "react";
import { Banner, backendLabel, Button, ConfirmDialog, StatusChip, api, useI18n } from "@fgsa/ui";
import { useClient, useRpc } from "../hooks";
import { useMessages } from "../messages";
import { useRouter } from "../router";
import { CopyTextButton, ErrorBanner, Loading, ToolSection } from "./parts";
import { useToolError } from "./toolErrors";
import { useAction } from "./useAction";
import type { TakeoverResult, ForeignSummary } from "./types";

const ALL: api.GameFilter = { status: "all", launchers: [], query: "" };
const GAME_EVENTS = ["games_rescanned", "game_changed"] as const;

/** One recognised install of another tool in a game. */
export interface ForeignEntry {
  game: api.GameDto;
  foreign: ForeignSummary;
}

/** The games where another tool's install was found, one entry per tool and game. */
export function foreignEntries(games: ReadonlyArray<api.GameDto>): ForeignEntry[] {
  return games.flatMap((game) => game.foreign.map((foreign) => ({ game, foreign })));
}

function TakeoverResultView({ result, title }: { result: TakeoverResult; title: string }) {
  const msg = useMessages();
  const i18n = useI18n();
  const { navigate } = useRouter();
  const moved = result.moved.length;
  return (
    <div className="fgsa-tools-group" data-testid={`takeover-result-${result.game}`}>
      <Banner
        tone="info"
        icon="check"
        title={msg("tools.foreign.done", { game: title, tool: msg(`foreign.${result.tool}`) })}
        body={msg("tools.foreign.doneBody", { moved, ini: result.ini_restored.length, launch: result.launch_removed.length })}
      />
      {result.left_in_place.length > 0 ? (
        <p className="fgsa-tools-small">{msg("tools.foreign.leftInPlace", { count: result.left_in_place.length })}</p>
      ) : null}
      {result.manual_steps.length > 0 ? (
        <div>
          <p className="fgsa-tools-quiet">{msg("tools.foreign.manualTitle")}</p>
          <ol className="fgsa-tools-steps">
            {result.manual_steps.map((step, index) => (
              <li key={index}>
                <span>{msg("tools.foreign.removeFragment")}</span>
                <span className="fgsa-tools-code">
                  <code>{step.text}</code>
                  <CopyTextButton text={step.text} label={msg("tools.foreign.copyText")} copiedLabel={msg("tools.foreign.copied")} />
                </span>
              </li>
            ))}
          </ol>
        </div>
      ) : null}
      {result.suggested ? (
        <div className="fgsa-tools-toolbar">
          <span>{msg("tools.foreign.suggested", { backend: backendLabel(i18n.td, i18n.has, result.suggested) })}</span>
          <Button size="sm" variant="primary" onClick={() => navigate("games", { game: result.game, tab: "upscale" })}>
            {msg("tools.foreign.openCard")}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

function ForeignRow({ entry, onDone }: { entry: ForeignEntry; onDone: (result: TakeoverResult, title: string) => void }) {
  const msg = useMessages();
  const errorText = useToolError();
  const client = useClient();
  const takeover = useAction<TakeoverResult>();
  const [asking, setAsking] = useState(false);
  const { game, foreign } = entry;
  const toolName = msg(`foreign.${foreign.tool}`);
  const manual = foreign.confidence === "low";

  const confirm = async () => {
    setAsking(false);
    const done = await takeover.run(() => client.call("tools.takeover", { id: game.id }));
    if (done) onDone(done, game.display_title);
  };

  return (
    <li className={manual ? "fgsa-tools-row fgsa-tools-row--manual" : "fgsa-tools-row"} data-testid={`foreign-${game.id}-${foreign.tool}`}>
      <div className="fgsa-tools-row__main">
        <span className="fgsa-tools-row__name">{game.display_title}</span>
        <div className="fgsa-tools-row__chips">
          <StatusChip tone="info">{toolName}</StatusChip>
          <span className="fgsa-tools-small">{msg(`tools.foreign.kind.${foreign.install}`)}</span>
          <StatusChip tone={manual ? "warn" : "ok"} dashed={manual}>
            {manual ? msg("tools.foreign.confidence.low") : msg("tools.foreign.confidence.high")}
          </StatusChip>
        </div>
        <span className="fgsa-tools-small fgsa-tools-mono">{foreign.dir}</span>
      </div>
      <div className="fgsa-tools-row__actions">
        {manual ? (
          <StatusChip tone="idle" dashed>{msg("tools.foreign.manual")}</StatusChip>
        ) : (
          <Button size="sm" variant="update" loading={takeover.busy} disabled={game.running} disabledReason={game.running ? msg("tools.foreign.gameRunning") : undefined} onClick={() => setAsking(true)}>
            {msg("tools.foreign.takeOver")}
          </Button>
        )}
      </div>
      {manual ? (
        <div className="fgsa-tools-row__extra">
          <p className="fgsa-tools-small">{msg("tools.foreign.manualReason", { tool: toolName })}</p>
        </div>
      ) : null}
      {takeover.error ? (
        <div className="fgsa-tools-row__extra">
          <Banner tone="danger" title={errorText(takeover.error)} />
        </div>
      ) : null}
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        tone="warning"
        title={msg("tools.foreign.confirmTitle", { tool: toolName })}
        actions={[
          { label: msg("tools.foreign.notNow"), default: true, onClick: () => setAsking(false) },
          { label: msg("tools.foreign.confirm"), variant: "update", onClick: () => void confirm() },
        ]}
      >
        <p>{msg("tools.foreign.confirmBody1", { game: game.display_title, tool: toolName })}</p>
        <p>{msg("tools.foreign.confirmBody2")}</p>
      </ConfirmDialog>
    </li>
  );
}

/** Other tools' installs: the games where one was recognised, with "take over" per game. */
export function ForeignSection() {
  const msg = useMessages();
  const games = useRpc("games.list", { filter: ALL }, { refetchOn: GAME_EVENTS });
  const entries = foreignEntries(games.data ?? []);
  // The result outlives the row: once the game is taken over it no longer lists a foreign install.
  const [results, setResults] = useState<Array<{ result: TakeoverResult; title: string }>>([]);
  return (
    <ToolSection
      id="foreign"
      title={msg("tools.foreign.title")}
      summary={entries.length > 0 ? msg("tools.foreign.summary", { count: entries.length }) : undefined}
      description={msg("tools.foreign.desc")}
    >
      {games.loading ? <Loading /> : null}
      {games.error && !games.data ? <ErrorBanner error={games.error} onRetry={() => void games.refetch()} /> : null}
      {games.data && entries.length === 0 && results.length === 0 ? <p className="fgsa-tools-quiet">{msg("tools.foreign.none")}</p> : null}
      {results.map((item) => (
        <TakeoverResultView key={item.result.game} result={item.result} title={item.title} />
      ))}
      {entries.length > 0 ? (
        <ul className="fgsa-tools-list" aria-label={msg("tools.foreign.listLabel")}>
          {entries.map((entry) => (
            <ForeignRow
              key={`${entry.game.id}:${entry.foreign.tool}`}
              entry={entry}
              onDone={(result, title) => {
                setResults((current) => [{ result, title }, ...current.filter((item) => item.result.game !== result.game)]);
                void games.refetch();
              }}
            />
          ))}
        </ul>
      ) : null}
    </ToolSection>
  );
}
