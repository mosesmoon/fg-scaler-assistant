// The facts of the game as a key/value list, and the current launch options.

import { api, Button, KeyValueList, LauncherBadge, Panel, type KeyValueRow } from "@fgsa/ui";
import { useState } from "react";
import { useChangeFlow } from "../changeFlow";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { openPath } from "../platform";
import type { GameDto } from "../panels/types";
import { gameTriggers, Actions, Note, useDetailsError } from "./common";
import { overridesText } from "./format";

const UPSCALER_NAMES: Record<GameDto["builtin_upscalers"][number], string> = {
  dlss: "DLSS",
  xess: "XeSS",
  fsr2: "FSR 2",
  fsr3: "FSR 3",
  fsr31: "FSR 3.1",
};

type Details = api.ResultOf<"games.details">;
type Source = Details["sources"][number];

/** The details the card does not carry (`games.details`): executable, Wine prefix, sources, MAKO profile. */
function useGameDetails(game: GameDto) {
  return useRpc("games.details", { id: game.id }, { refetchOn: gameTriggers(game.id) });
}

/**
 * What the game's own record says: sources, folder, executable, Wine prefix, API, built-in
 * upscalers, anti-cheat, platform, MAKO profile, installer.
 */
export function FactsSection({ game }: { game: GameDto }) {
  const msg = useMessages();
  const details = useGameDetails(game).data;
  const rows: KeyValueRow[] = [];

  rows.push({ key: msg("details.gameId"), value: game.id, mono: true, copy: true });
  for (const badge of game.badges) {
    rows.push({
      key: msg("details.launchEntry"),
      value: (
        <span className="fgsa-det-entry">
          <LauncherBadge kind={badge.kind} writeTarget={badge.write_target} />
          <span className="fgsa-mono">{badge.source}</span>
          {badge.flatpak ? <span className="fgsa-det-muted">{msg("details.flatpak")}</span> : null}
        </span>
      ),
      copy: true,
      copyText: badge.source,
    });
  }
  rows.push({
    key: msg("details.folder"),
    value: game.folder ?? msg("details.folderUnknown"),
    mono: game.folder !== null,
    copy: game.folder !== null,
  });
  rows.push({ key: msg("details.folderOrigin"), value: msg(`details.folderOrigin.${game.folder_origin}`) });
  if (details) {
    rows.push({
      key: msg("details.exeDir"),
      value: details.exe_dir ?? msg("details.exeUnknown"),
      mono: details.exe_dir !== null,
      copy: details.exe_dir !== null,
    });
    if (details.exe) rows.push({ key: msg("details.exe"), value: details.exe, mono: true, copy: true });
    if (game.platform === "windows") {
      rows.push({
        key: msg("details.winePrefix"),
        value: details.wine_prefix ?? msg("details.winePrefixUnknown"),
        mono: details.wine_prefix !== null,
        copy: details.wine_prefix !== null,
      });
    }
  }
  rows.push({ key: msg("details.api"), value: game.api ? msg(`details.apiName.${game.api}`) : msg("details.apiUnknown") });
  rows.push({
    key: msg("details.builtinUpscaler"),
    value: game.builtin_upscalers.length > 0 ? game.builtin_upscalers.map((name) => UPSCALER_NAMES[name]).join(msg("common.listSeparator")) : msg("common.none"),
  });
  rows.push({ key: msg("details.dlssFg"), value: game.dlss_frame_generation ? msg("common.yes") : msg("common.no") });
  rows.push({
    key: msg("details.antiCheat"),
    value: game.anti_cheat.length > 0 ? game.anti_cheat.map((vendor) => msg(`details.anticheat.${vendor}`)).join(msg("common.listSeparator")) : msg("common.none"),
  });
  rows.push({ key: msg("details.platform"), value: msg(`details.platformName.${game.platform}`) });
  const makoProfile =
    details?.mako?.profile ??
    (game.frame_generation.kind === "mako" || game.frame_generation.kind === "profile_only" ? game.frame_generation.profile : null);
  if (makoProfile !== null) {
    rows.push({ key: msg("details.makoProfile"), value: makoProfile, mono: true, copy: true });
  }
  if (details?.mako && details.mako.executables.length > 0) {
    rows.push({ key: msg("details.makoMatches"), value: details.mako.executables.join(", "), mono: true });
  }
  const foreignTool =
    game.status.kind === "foreign_install" ? game.status.tool : game.upscaling.kind === "foreign" ? game.upscaling.tool : null;
  rows.push({
    key: msg("details.installedBy"),
    value: foreignTool !== null ? msg(`foreign.${foreignTool}`) : msg("details.thisTool"),
  });

  return (
    <Panel title={msg("details.section.facts")} icon="info" data-testid="details-facts">
      <KeyValueList rows={rows} />
      <Actions>
        <Button
          icon="folder"
          size="sm"
          disabled={game.folder === null}
          disabledReason={game.folder === null ? msg("details.folderUnknown") : undefined}
          onClick={() => game.folder !== null && void openPath(game.folder)}
        >
          {msg("action.openFolder")}
        </Button>
      </Actions>
    </Panel>
  );
}

/** The launch options of one launcher entry as key/value rows (Steam: the raw options; Heroic, Lutris: the entries of this tool). */
function launchRows(msg: MessageFunction, raw: boolean, view: Source["launch"]): KeyValueRow[] {
  if (raw) {
    const text = view.raw && view.raw.trim() !== "" ? view.raw : null;
    return [{ key: msg("details.launchOptions"), value: text ?? msg("details.launchEmpty"), mono: text !== null, copy: text !== null, copyText: view.raw ?? "" }];
  }
  const overrides = overridesText(view.dll_overrides);
  return [
    { key: msg("details.launchMakoWrapper"), value: view.has_mako_wrapper ? msg("common.yes") : msg("common.no") },
    { key: msg("details.launchOverrides"), value: overrides === "" ? msg("common.none") : overrides, mono: overrides !== "", copy: overrides !== "", copyText: overrides },
  ];
}

const RAW_BADGES = new Set<string>(["steam", "shortcut"]);

/** Each entry of a merged game: its folder and its own launch options, the one written to marked. */
function SourcesList({ sources }: { sources: ReadonlyArray<Source> }) {
  const msg = useMessages();
  return (
    <ul className="fgsa-det-sources" aria-label={msg("details.sources")} data-testid="details-sources">
      {sources.map((source) => (
        <li key={source.id} className="fgsa-det-source">
          <div className="fgsa-det-entry">
            <LauncherBadge kind={source.badge} writeTarget={source.write_target} />
            <span className="fgsa-mono">{source.id}</span>
            {source.flatpak ? <span className="fgsa-det-muted">{msg("details.flatpak")}</span> : null}
          </div>
          <KeyValueList
            rows={[
              { key: msg("details.sourceFolder"), value: source.folder ?? msg("details.folderUnknown"), mono: source.folder !== null, copy: source.folder !== null },
              ...launchRows(msg, RAW_BADGES.has(source.badge), source.launch),
            ]}
          />
        </li>
      ))}
    </ul>
  );
}

/**
 * The launch options of the write target as they are now (`launch.view`); for a merged game
 * every entry with its folder and its own launch options (`games.details`).
 */
export function LaunchSection({ game }: { game: GameDto }) {
  const msg = useMessages();
  const errorText = useDetailsError();
  const details = useGameDetails(game).data;
  const merged = details !== undefined && details.sources.length > 1;
  const view = useRpc("launch.view", { id: game.id }, { enabled: game.write_target !== null, refetchOn: gameTriggers(game.id) });
  const target = game.write_target;

  const rows: KeyValueRow[] = [];
  if (target) {
    rows.push({ key: msg("details.launchWrittenTo"), value: msg(`details.launchKind.${target.launch}`) });
  }
  if (view.data && !merged) {
    const steam = target?.launch === "steam_launch_options" || target?.launch === "shortcut_launch_options";
    rows.push(...launchRows(msg, steam, view.data));
  }

  return (
    <Panel title={msg("details.section.launch")} icon="sliders" data-testid="details-launch">
      {target === null ? (
        <Note tone="info">{msg("details.launchNoTarget")}</Note>
      ) : view.error ? (
        <Note tone="error">{errorText(view.error)}</Note>
      ) : view.loading ? (
        <p className="fgsa-det-muted">{msg("common.loading")}</p>
      ) : (
        <>
          <KeyValueList rows={rows} />
          {view.data?.command_fix ? <CommandFix game={game} fixed={view.data.command_fix} /> : null}
          {merged ? <SourcesList sources={details.sources} /> : null}
          {target.launch === "heroic_config" || target.launch === "lutris_config" ? (
            <p className="fgsa-det-help">{msg("details.launchEntriesOnly")}</p>
          ) : null}
        </>
      )}
    </Panel>
  );
}

/** Steam options naming `%command%` more than once: the problem, the fixed text and the fix. */
function CommandFix({ game, fixed }: { game: GameDto; fixed: string }) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function fix() {
    setBusy(true);
    setError(null);
    try {
      await flow.guard(() => client.call("launch.fix_command", { id: game.id }));
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div data-testid="details-command-fix">
      <Note tone="warn">{msg("status.commandRepeated")}</Note>
      <KeyValueList rows={[{ key: msg("details.launchFixedText"), value: fixed, mono: true, copy: true }]} />
      {error ? <Note tone="error">{error}</Note> : null}
      <Actions>
        <Button icon="wrench" size="sm" variant="install" loading={busy} onClick={() => void fix()}>
          {msg("action.fixLaunchCommand")}
        </Button>
      </Actions>
      {flow.dialog}
    </div>
  );
}
