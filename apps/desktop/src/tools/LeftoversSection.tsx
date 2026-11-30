import { useRef, useState } from "react";
import { Banner, Button, Checkbox, ProgressBar, StatusChip, api } from "@fgsa/ui";
import { useClient } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { openPath } from "../platform";
import { ErrorBanner, ToolSection, dirnameOf } from "./parts";
import { useToolError } from "./toolErrors";
import type { LeftoverDto, LeftoverRemoval } from "./types";

/** The leftovers found in one game. */
export interface LeftoverGroup {
  game: string;
  title: string;
  items: LeftoverDto[];
}

function itemText(item: LeftoverDto, msg: MessageFunction): string {
  const reason = msg(`tools.leftovers.kind.${item.kind}`);
  const tool = msg(`foreign.${item.tool}`);
  return item.original ? msg("tools.leftovers.itemWithOriginal", { reason, tool, original: item.original }) : msg("tools.leftovers.item", { reason, tool });
}

function ReportView({ title, game, report }: { title: string; game: string; report: LeftoverRemoval }) {
  const msg = useMessages();
  return (
    <div className="fgsa-tools-body" data-testid={`leftovers-report-${game}`}>
      <Banner
        tone="info"
        icon="check"
        title={msg("tools.leftovers.moved", { count: report.removed.length, game: title })}
        body={report.skipped.length > 0 ? msg("tools.leftovers.skipped", { count: report.skipped.length }) : undefined}
      />
      {report.too_large.length > 0 ? (
        <Banner
          tone="warn"
          title={msg("tools.leftovers.tooLarge", { count: report.too_large.length })}
          body={
            <>
              {msg("tools.leftovers.tooLargeBody")}
              <ul className="fgsa-tools-list">
                {report.too_large.map((path) => (
                  <li key={path} className="fgsa-tools-code">
                    <code>{path}</code>
                    <Button size="sm" variant="ghost" icon="folder" onClick={() => void openPath(dirnameOf(path))}>
                      {msg("tools.leftovers.openLocation")}
                    </Button>
                  </li>
                ))}
              </ul>
            </>
          }
        />
      ) : null}
    </div>
  );
}

function Group({
  group,
  onRescan,
  onReport,
}: {
  group: LeftoverGroup;
  onRescan: (game: string, title: string) => Promise<void>;
  onReport: (game: string, title: string, report: LeftoverRemoval) => void;
}) {
  const msg = useMessages();
  const errorText = useToolError();
  const client = useClient();
  const safe = group.items.filter((item) => item.safe_to_delete);
  const [off, setOff] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const chosen = safe.filter((item) => !off.has(item.path));

  const trash = async () => {
    setBusy(true);
    setError(null);
    try {
      const done = await client.call("tools.remove_leftovers", { id: group.game, paths: chosen.map((item) => item.path) });
      onReport(group.game, group.title, done);
      await onRescan(group.game, group.title);
    } catch (failure) {
      setError(failure);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="fgsa-tools-group" aria-label={group.title} data-testid={`leftovers-${group.game}`}>
      <div className="fgsa-tools-group__head">
        <h5>{group.title}</h5>
        <span className="fgsa-tools-small">{msg("tools.leftovers.count", { count: group.items.length })}</span>
        <Button
          size="sm"
          variant="remove"
          icon="trash"
          loading={busy}
          disabled={chosen.length === 0}
          disabledReason={chosen.length === 0 ? msg("tools.leftovers.noneChosen") : undefined}
          onClick={() => void trash()}
        >
          {msg("tools.leftovers.trash", { count: chosen.length })}
        </Button>
      </div>
      {group.items.map((item) =>
        item.safe_to_delete ? (
          <Checkbox
            key={item.path}
            checked={!off.has(item.path)}
            onChange={(checked) =>
              setOff((current) => {
                const next = new Set(current);
                if (checked) next.delete(item.path);
                else next.add(item.path);
                return next;
              })
            }
            label={<span className="fgsa-tools-mono">{item.path}</span>}
            description={itemText(item, msg)}
          />
        ) : (
          <div key={item.path} className="fgsa-tools-check">
            <StatusChip tone="idle" dashed>{msg("tools.leftovers.byHand")}</StatusChip>
            <span>
              <span className="fgsa-tools-mono">{item.path}</span>
              <span className="fgsa-tools-small">{itemText(item, msg)}</span>
              <Button size="sm" variant="ghost" icon="folder" onClick={() => void openPath(item.path, true)}>
                {msg("tools.leftovers.openLocation")}
              </Button>
            </span>
          </div>
        ),
      )}
      {error ? <Banner tone="danger" title={errorText(error)} /> : null}
    </section>
  );
}

/** Leftover files other tools left in games: scan, group by game, move the safe ones to the trash. */
export function LeftoversSection() {
  const msg = useMessages();
  const client = useClient();
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [groups, setGroups] = useState<LeftoverGroup[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  // Reports outlive their group: once everything is moved the game lists nothing any more.
  const [reports, setReports] = useState<Array<{ game: string; title: string; report: LeftoverRemoval }>>([]);
  const cancelled = useRef(false);

  const scanOne = async (game: string, title: string): Promise<LeftoverGroup | null> => {
    const items = await client.call("tools.leftovers", { id: game });
    return items.length > 0 ? { game, title, items } : null;
  };

  const scan = async () => {
    cancelled.current = false;
    setScanning(true);
    setError(null);
    setGroups([]);
    setReports([]);
    try {
      const games = await client.call("games.list", { filter: { status: "all", launchers: [], query: "" } });
      const found: LeftoverGroup[] = [];
      for (const [index, game] of games.entries()) {
        setProgress({ done: index, total: games.length });
        if (cancelled.current) break;
        let group: LeftoverGroup | null = null;
        try {
          group = await scanOne(game.id, game.display_title);
        } catch (failure) {
          // a game that is gone or unavailable has nothing to list; any other failure stops the scan
          if (!api.isErrorCode(failure, "not_found")) throw failure;
        }
        if (group) {
          found.push(group);
          setGroups([...found]);
        }
      }
      setProgress({ done: games.length, total: games.length });
    } catch (failure) {
      setError(failure);
    } finally {
      setScanning(false);
    }
  };

  const rescanGame = async (game: string, title: string) => {
    const group = await scanOne(game, title);
    setGroups((current) => {
      const rest = (current ?? []).filter((item) => item.game !== game);
      return group ? [...rest, group].sort((a, b) => a.title.localeCompare(b.title)) : rest;
    });
  };

  const total = groups?.reduce((sum, group) => sum + group.items.length, 0) ?? 0;

  return (
    <ToolSection
      id="leftovers"
      title={msg("tools.leftovers.title")}
      summary={groups && !scanning ? msg("tools.leftovers.summary", { count: total }) : undefined}
      description={msg("tools.leftovers.desc")}
    >
      <div className="fgsa-tools-toolbar">
        <Button variant="neutral" icon="search" loading={scanning} onClick={() => void scan()}>
          {groups ? msg("tools.leftovers.scanAgain") : msg("tools.leftovers.scan")}
        </Button>
        {scanning && progress ? (
          <span className="fgsa-tools-small" role="status">
            {msg("tools.leftovers.progress", { done: progress.done, total: progress.total })}
          </span>
        ) : null}
        {scanning ? (
          <Button size="sm" variant="ghost" onClick={() => (cancelled.current = true)}>
            {msg("tools.leftovers.stop")}
          </Button>
        ) : null}
      </div>
      {scanning && progress && progress.total > 0 ? (
        <ProgressBar value={Math.round((progress.done / progress.total) * 100)} label={msg("tools.leftovers.scanning")} />
      ) : null}
      {error ? <ErrorBanner error={error} onRetry={() => void scan()} /> : null}
      {groups && !scanning && groups.length === 0 && !error ? <p className="fgsa-tools-quiet">{msg("tools.leftovers.none")}</p> : null}
      {reports.map((item) => (
        <ReportView key={item.game} game={item.game} title={item.title} report={item.report} />
      ))}
      {groups?.map((group) => (
        <Group
          key={group.game}
          group={group}
          onRescan={rescanGame}
          onReport={(game, title, report) => setReports((current) => [{ game, title, report }, ...current.filter((item) => item.game !== game)])}
        />
      ))}
      <p className="fgsa-tools-small">{msg("tools.leftovers.trashNote")}</p>
    </ToolSection>
  );
}
