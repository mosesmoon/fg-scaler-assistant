// The facts of the game as a key/value list, and the current launch settings.

import { Button, KeyValueList, LauncherBadge, Panel, type KeyValueRow } from "@fgsa/ui";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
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

/** What the game's own record says: sources, folder, API, built-in upscalers, anti-cheat, platform, installer. */
export function FactsSection({ game }: { game: GameDto }) {
  const msg = useMessages();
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
  rows.push({ key: msg("details.api"), value: game.api ? msg(`details.apiName.${game.api}`) : msg("details.apiUnknown") });
  rows.push({
    key: msg("details.builtinUpscaler"),
    value: game.builtin_upscalers.length > 0 ? game.builtin_upscalers.map((name) => UPSCALER_NAMES[name]).join(", ") : msg("common.none"),
  });
  rows.push({ key: msg("details.dlssFg"), value: game.dlss_frame_generation ? msg("common.yes") : msg("common.no") });
  rows.push({
    key: msg("details.antiCheat"),
    value: game.anti_cheat.length > 0 ? game.anti_cheat.map((vendor) => msg(`details.anticheat.${vendor}`)).join(", ") : msg("common.none"),
  });
  rows.push({ key: msg("details.platform"), value: msg(`details.platformName.${game.platform}`) });
  const makoProfile =
    game.frame_generation.kind === "mako" || game.frame_generation.kind === "profile_only" ? game.frame_generation.profile : null;
  if (makoProfile !== null) {
    rows.push({ key: msg("details.makoProfile"), value: makoProfile, mono: true, copy: true });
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

/** The launch settings of the write target as they are now (`launch.view`). */
export function LaunchSection({ game }: { game: GameDto }) {
  const msg = useMessages();
  const errorText = useDetailsError();
  const view = useRpc("launch.view", { id: game.id }, { enabled: game.write_target !== null, refetchOn: gameTriggers(game.id) });
  const target = game.write_target;

  const rows: KeyValueRow[] = [];
  if (target) {
    rows.push({ key: msg("details.launchWrittenTo"), value: msg(`details.launchKind.${target.launch}`) });
  }
  if (view.data) {
    const steam = target?.launch === "steam_launch_options" || target?.launch === "shortcut_launch_options";
    if (steam) {
      rows.push({
        key: msg("details.launchOptions"),
        value: view.data.raw && view.data.raw.trim() !== "" ? view.data.raw : msg("details.launchEmpty"),
        mono: Boolean(view.data.raw && view.data.raw.trim() !== ""),
        copy: Boolean(view.data.raw && view.data.raw.trim() !== ""),
        copyText: view.data.raw ?? "",
      });
    } else {
      rows.push({ key: msg("details.launchMakoWrapper"), value: view.data.has_mako_wrapper ? msg("common.yes") : msg("common.no") });
      const overrides = overridesText(view.data.dll_overrides);
      rows.push({
        key: msg("details.launchOverrides"),
        value: overrides === "" ? msg("common.none") : overrides,
        mono: overrides !== "",
        copy: overrides !== "",
        copyText: overrides,
      });
    }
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
          {target.launch === "heroic_config" || target.launch === "lutris_config" ? (
            <p className="fgsa-det-help">{msg("details.launchEntriesOnly")}</p>
          ) : null}
        </>
      )}
    </Panel>
  );
}
