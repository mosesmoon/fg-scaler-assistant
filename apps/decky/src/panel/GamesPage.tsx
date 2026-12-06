// Page 1: the selected game with its two slots (frame generation, upscaling), what the running game
// has loaded, what needs attention (repair, update), and the two controls: "Use MAKO" and the
// upscaler. Everything changes at once; the upscaler goes through the plan and the confirmations.

import { ButtonItem, DropdownItem, PanelSection, PanelSectionRow, ToggleField } from "@decky/ui";
import { LiveStatus, StatusPill } from "@fgsa/ui";
import { useMemo, useState } from "react";
import { chooseUpscaler, disableMako, enableMako, fixGame, fixLaunchCommand, removeUpscaler } from "../flows/actions";
import { openAlert } from "../ui/dialogs";
import { GAME_EVENTS, useRpc } from "../hooks/useRpc";
import { useMakoSettings } from "../hooks/useMakoSettings";
import { useMsg, type Msg } from "../i18n";
import { backendName, familyOf, issueText, optionReason, srSlot } from "../labels";
import { liveOf } from "../live";
import { chooseGame, type Selection } from "../selection";
import { useTask } from "../store/tasks";
import type { BackendOption, GameDto } from "../types";
import { ErrorNote, Note, useAction } from "./common";
import { GameHeader, GameList, GameSlots, openPicker } from "./GameHeader";
import { MakoFieldControl, shownField } from "./MakoFields";
import { TaskProgressRow } from "./TaskProgress";

export interface GamesPageProps {
  games: ReadonlyArray<GameDto>;
  gamesError: unknown;
  gamesLoading: boolean;
  reloadGames: () => void;
  selection: Selection | null;
  steamName: string | null;
  overridden: boolean;
  goToMako: () => void;
}

export function GamesPage({ games, gamesError, gamesLoading, reloadGames, selection, steamName, overridden, goToMako }: GamesPageProps) {
  const msg = useMsg();
  if (gamesError && games.length === 0) {
    return (
      <PanelSection>
        <ErrorNote error={gamesError} onRetry={reloadGames} />
      </PanelSection>
    );
  }
  if (!selection) {
    if (gamesLoading && games.length === 0) {
      return (
        <PanelSection>
          <Note>{msg("common.loading")}</Note>
        </PanelSection>
      );
    }
    return <GameList games={games} onPick={(game) => chooseGame(game.id)} />;
  }
  return (
    <>
      <GameHeader selection={selection} steamName={steamName} games={games} showBack={overridden} />
      {selection.game ? (
        <GameView game={selection.game} games={games} goToMako={goToMako} onChanged={reloadGames} />
      ) : (
        <PanelSection>
          <Note tone="warn">{msg("decky.game.notInList", { name: steamName ?? msg("decky.game.unknown") })}</Note>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={() => void openPicker(games)}>
              {msg("decky.picker.other")}
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}
    </>
  );
}

// ---- one game --------------------------------------------------------------------------------------------

interface FamilyEntry {
  family: string;
  options: BackendOption[];
  available: boolean;
  recommended: boolean;
  experimental: boolean;
}

/** The upscaling options of a game grouped by family (FSR 4.1, FSR 3, HelixSR, ...). */
export function groupFamilies(options: ReadonlyArray<BackendOption>): FamilyEntry[] {
  const order: string[] = [];
  const byFamily = new Map<string, BackendOption[]>();
  for (const option of options) {
    if (option.id === "mako") continue;
    const family = familyOf(option.id);
    if (!byFamily.has(family)) {
      byFamily.set(family, []);
      order.push(family);
    }
    byFamily.get(family)?.push(option);
  }
  return order.map((family) => {
    const members = byFamily.get(family) ?? [];
    return {
      family,
      options: members,
      available: members.some((option) => option.availability.kind !== "unavailable"),
      recommended: members.some((option) => option.availability.kind === "recommended"),
      experimental: members.every((option) => option.experimental),
    };
  });
}

/** The option to install when a family is picked: the recommended one, else the first that can be used. */
export function defaultOption(entry: FamilyEntry): BackendOption | undefined {
  return entry.options.find((option) => option.availability.kind === "recommended") ?? entry.options.find((option) => option.availability.kind === "available");
}

function optionLabel(msg: Msg, option: BackendOption): string {
  const tags = [
    option.availability.kind === "recommended" ? msg("tag.recommended") : null,
    option.experimental ? msg("tag.experimental") : null,
    option.availability.kind === "unavailable" ? msg("decky.option.unavailable") : null,
    !option.verified ? msg("decky.option.unverified") : null,
  ].filter(Boolean);
  const name = backendName(msg, option.id);
  return tags.length ? `${name} · ${tags.join(" · ")}` : name;
}

function familyLabel(msg: Msg, entry: FamilyEntry): string {
  const key = `decky.family.${entry.family}`;
  const name = msg.has(key) ? msg(key) : entry.family;
  const tags = [
    entry.recommended ? msg("tag.recommended") : null,
    entry.experimental ? msg("tag.experimental") : null,
    !entry.available ? msg("decky.option.unavailable") : null,
  ].filter(Boolean);
  return tags.length ? `${name} · ${tags.join(" · ")}` : name;
}

function GameView({ game, games, goToMako, onChanged }: { game: GameDto; games: ReadonlyArray<GameDto>; goToMako: () => void; onChanged: () => void }) {
  const msg = useMsg();
  const { busy, run } = useAction();
  const task = useTask("game");
  // Turning MAKO on is one write, not a task: its card text is named here, while the call runs.
  const [step, setStep] = useState<string | null>(null);
  const working = busy || task?.status === "running" || game.status.kind === "working";
  const isMako = game.frame_generation.kind === "mako";
  const running = game.running;

  const options = useRpc("scaler.options", { id: game.id }, { refetchOn: GAME_EVENTS });
  const poll = useRpc("runtime.poll", running ? {} : null, { pollMs: 3000 });
  const live = useMemo(() => (running ? liveOf(msg, game, poll.data) : null), [msg, game, poll.data, running]);

  const families = useMemo(() => groupFamilies(options.data ?? []), [options.data]);
  const current = (options.data ?? []).find((option) => option.current && option.id !== "mako");
  const currentFamily = current ? familyOf(current.id) : "none";
  const family = families.find((entry) => entry.family === currentFamily);

  const after = () => {
    onChanged();
    void options.refetch();
  };

  const onFamily = (value: string) =>
    void run(async () => {
      if (value === currentFamily) return;
      if (value === "none") {
        await removeUpscaler(game, current ? backendName(msg, current.id) : "");
        return after();
      }
      const entry = families.find((candidate) => candidate.family === value);
      if (!entry) return;
      const option = defaultOption(entry);
      if (!option) {
        const first = entry.options[0];
        await openAlert(msg(`decky.family.${entry.family}`), first ? (optionReason(msg, first) ?? "") : "");
        return;
      }
      await chooseUpscaler(game, option.id);
      after();
    });

  const onVersion = (id: string) =>
    void run(async () => {
      const option = (options.data ?? []).find((candidate) => candidate.id === id);
      if (!option || option.current) return;
      if (option.availability.kind === "unavailable") {
        await openAlert(backendName(msg, option.id), optionReason(msg, option) ?? "");
        return;
      }
      await chooseUpscaler(game, option.id);
      after();
    });

  const status = game.status;
  const runningReason = running ? msg("concept.disabledBecauseRunning") : undefined;

  return (
    <>
      <PanelSection>
        <GameSlots game={game} />
        {live && (live.fg || live.sr) ? (
          <PanelSectionRow>
            <LiveStatus
              layout="stack"
              items={[live.fg, live.sr].filter((item): item is NonNullable<typeof item> => item !== null).map((item) => ({ ...item }))}
            />
          </PanelSectionRow>
        ) : null}
        <TaskProgressRow kind="game" />
        {step ? <Note>{msg(step)}</Note> : null}
        <Attention game={game} disabled={working || running} reason={runningReason} onFix={(method) => void run(async () => { await fixGame(game, method); after(); })} />
        {game.launch_command_repeated ? (
          <>
            <Note tone="warn">{msg("status.commandRepeated")}</Note>
            <PanelSectionRow>
              <ButtonItem layout="below" disabled={working} onClick={() => void run(async () => { await fixLaunchCommand(game); after(); })}>
                {msg("action.fixLaunchCommand")}
              </ButtonItem>
            </PanelSectionRow>
          </>
        ) : null}
        {status.kind === "working" ? (
          <PanelSectionRow>
            <StatusPill status="working" operation={msg(`work.${status.operation}`)} percent={status.progress ?? undefined} />
          </PanelSectionRow>
        ) : null}
      </PanelSection>

      <PanelSection title={msg("slot.fgFull")}>
        <PanelSectionRow>
          <ToggleField
            label={msg("mako.useInGame")}
            description={isMako ? undefined : msg("concept.fgOffHint")}
            checked={isMako}
            disabled={working}
            onChange={(on) =>
              void run(async () => {
                if (on) setStep("progress.mako.enable.start");
                try {
                  await (on ? enableMako(game) : disableMako(game));
                } finally {
                  setStep(null);
                }
                after();
              })
            }
          />
        </PanelSectionRow>
        {isMako ? <QuickMakoControl game={game} disabled={working} goToMako={goToMako} /> : null}
      </PanelSection>

      <PanelSection title={msg("slot.srFull")}>
        {options.error && !options.data ? <ErrorNote error={options.error} onRetry={() => void options.refetch()} /> : null}
        {options.data ? (
          <>
            <PanelSectionRow>
              <DropdownItem
                label={msg("decky.upscale.method")}
                description={runningReason ?? srDescription(msg, game)}
                disabled={working || running || game.upscaling.kind === "unavailable"}
                rgOptions={[
                  { data: "none", label: msg("decky.upscale.none") },
                  ...families.map((entry) => ({ data: entry.family, label: familyLabel(msg, entry) })),
                ]}
                selectedOption={currentFamily}
                onChange={(option) => onFamily(String(option.data))}
              />
            </PanelSectionRow>
            {family && family.options.length > 1 ? (
              <PanelSectionRow>
                <DropdownItem
                  label={msg("decky.upscale.version")}
                  disabled={working || running}
                  rgOptions={family.options.map((option) => ({ data: option.id, label: optionLabel(msg, option) }))}
                  selectedOption={current?.id}
                  onChange={(option) => onVersion(String(option.data))}
                />
              </PanelSectionRow>
            ) : null}
            {current && current.one_time_warning ? <Note tone="warn">{msg("decky.upscale.lossyNote")}</Note> : null}
            {current ? <Note>{msg("upscale.hint.selectInGame")}</Note> : null}
            {current?.combo_warning === "two_frame_generators" ? <Note tone="warn">{msg("decky.combo.twoFrameGenerators")}</Note> : null}
          </>
        ) : null}
      </PanelSection>

      <PanelSection>
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={() => void openPicker(games)}>
            {msg("decky.picker.other")}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    </>
  );
}

function srDescription(msg: Msg, game: GameDto): string | undefined {
  const slot = srSlot(msg, game);
  return slot.state === "unavailable" ? slot.reason : slot.state === "external" ? msg("slot.externalInstall") : undefined;
}

/** Repair and update: the primary action of a game that needs it, first in the focus order. */
function Attention({ game, disabled, reason, onFix }: { game: GameDto; disabled: boolean; reason: string | undefined; onFix: (method: "scaler.repair" | "scaler.update") => void }) {
  const msg = useMsg();
  const status = game.status;
  if (status.kind === "needs_repair") {
    return (
      <>
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={disabled} onClick={() => onFix("scaler.repair")} description={reason}>
            {msg("action.repair")}
          </ButtonItem>
        </PanelSectionRow>
        <Note tone="warn">{game.issues.length ? game.issues.map((issue) => issueText(msg, issue)).join("\n") : msg("status.needsRepair")}</Note>
      </>
    );
  }
  if (status.kind === "update_available") {
    return (
      <>
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={disabled} onClick={() => onFix("scaler.update")} description={reason}>
            {msg("action.update")}
          </ButtonItem>
        </PanelSectionRow>
        <Note>{msg(`updateReason.${status.reason}`)}</Note>
      </>
    );
  }
  if (status.kind === "foreign_install") {
    return <Note tone="warn">{msg("decky.foreign.useDesktop", { tool: msg(`foreign.${status.tool}`) })}</Note>;
  }
  if (status.kind === "unavailable") {
    return <Note tone="warn">{msg(`unavailable.${status.reason}`)}</Note>;
  }
  if (game.frame_generation.kind === "wrapper_without_profile") {
    return <Note tone="warn">{msg("decky.mako.importInDesktop")}</Note>;
  }
  return null;
}

/** The multiplier (fixed mode) or the target FPS (adaptive mode) right under "Use MAKO". */
function QuickMakoControl({ game, disabled, goToMako }: { game: GameDto; disabled: boolean; goToMako: () => void }) {
  const msg = useMsg();
  const state = useMakoSettings(game.id, null);
  const { view, values } = state;
  if (state.error && !view) return <ErrorNote error={state.error} onRetry={() => void state.refetch()} />;
  if (!view) return null;
  const adaptive = values.adaptive === true;
  const field = shownField(view, adaptive ? "target_fps" : "multiplier", values);
  return (
    <>
      {field ? <MakoFieldControl field={field} values={values} disabled={disabled} onChange={state.change} /> : null}
      <PanelSectionRow>
        <ButtonItem layout="below" onClick={goToMako}>
          {msg("mako.allSettings")}
        </ButtonItem>
      </PanelSectionRow>
    </>
  );
}
