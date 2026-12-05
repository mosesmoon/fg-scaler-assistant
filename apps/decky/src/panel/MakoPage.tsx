// Page 2: the selected game's MAKO settings, compact by default, every change applied at once.
// Shaders are on or off here; their parameters are a desktop feature (UIUX 7.3).

import { ButtonItem, DialogButton, Focusable, PanelSection, PanelSectionRow, ToggleField } from "@decky/ui";
import { api } from "@fgsa/ui";
import { useEffect, useState } from "react";
import { getClient } from "../backend/client";
import { openDialog } from "../ui/dialogs";
import { enableMako } from "../flows/actions";
import { showError } from "../flows/confirmations";
import { useMakoSettings } from "../hooks/useMakoSettings";
import { useRpc } from "../hooks/useRpc";
import { useMsg } from "../i18n";
import type { Selection } from "../selection";
import { readStored, writeStored } from "../store/createStore";
import type { GameDto, GameId, PowerSet } from "../types";
import { ErrorNote, Note, useAction } from "./common";
import { GameHeader, GameList } from "./GameHeader";
import { chooseGame } from "../selection";
import { COMPACT_FIELDS, COMPACT_SCALING_FIELDS, MakoFieldControl, shownField, visibleFields } from "./MakoFields";

/** `DialogButton` types no ARIA props but passes them on to its element. */
const a11y = (attributes: Record<string, string | boolean>): object => attributes;

const SHOW_ALL_KEY = "fgsa:makoShowAll";

export interface MakoPageProps {
  games: ReadonlyArray<GameDto>;
  selection: Selection | null;
  steamName: string | null;
  overridden: boolean;
  reloadGames: () => void;
}

export function MakoPage({ games, selection, steamName, overridden, reloadGames }: MakoPageProps) {
  const msg = useMsg();
  if (!selection) return <GameList games={games} onPick={(game) => chooseGame(game.id)} />;
  const game = selection.game;
  return (
    <>
      <GameHeader selection={selection} steamName={steamName} games={games} showBack={overridden} />
      {game ? (
        game.frame_generation.kind === "mako" ? (
          <MakoSettings game={game} />
        ) : (
          <NotUsingMako game={game} reloadGames={reloadGames} />
        )
      ) : (
        <PanelSection>
          <Note tone="warn">{msg("decky.game.notInList", { name: steamName ?? msg("decky.game.unknown") })}</Note>
        </PanelSection>
      )}
    </>
  );
}

/** "This game does not use MAKO" with the switch to turn it on (UIUX 7.1 page 2). */
function NotUsingMako({ game, reloadGames }: { game: GameDto; reloadGames: () => void }) {
  const msg = useMsg();
  const { busy, run } = useAction();
  return (
    <PanelSection>
      <Note>{msg("decky.mako.notUsed")}</Note>
      <PanelSectionRow>
        <ToggleField
          label={msg("mako.useInGame")}
          checked={false}
          disabled={busy}
          onChange={() =>
            void run(async () => {
              await enableMako(game);
              reloadGames();
            })
          }
        />
      </PanelSectionRow>
    </PanelSection>
  );
}

const POWER_KEY: Record<PowerSet, string> = { base: "power.base", handheld: "power.handheld", docked: "power.docked" };

function MakoSettings({ game }: { game: GameDto }) {
  const msg = useMsg();
  const [powerSet, setPowerSet] = useState<PowerSet | null>(null);
  const [showAll, setShowAllState] = useState(() => readStored(SHOW_ALL_KEY) === "1");
  const [resets, setResets] = useState(0);
  const state = useMakoSettings(game.id, powerSet);
  const { view, values } = state;

  const setShowAll = (value: boolean) => {
    writeStored(SHOW_ALL_KEY, value ? "1" : null);
    setShowAllState(value);
  };

  /** Asks, then resets the profile; the shader switch below reads its state again afterwards. */
  const resetProfile = async () => {
    const profile = state.view?.profile ?? "";
    const choice = await openDialog({
      title: msg("mako.reset.title", { profile }),
      body: msg("mako.reset.body", { profile }),
      okText: msg("mako.reset.confirm"),
      safeDefault: true,
    });
    if (choice !== "ok") return;
    await state.reset();
    setResets((count) => count + 1);
  };

  if (state.error && !view) {
    return (
      <PanelSection>
        <ErrorNote error={state.error} onRetry={() => void state.refetch()} />
      </PanelSection>
    );
  }
  if (!view) {
    return (
      <PanelSection>
        <Note>{msg("common.loading")}</Note>
      </PanelSection>
    );
  }

  const compactIds = (ids: ReadonlyArray<string>) =>
    ids.map((id) => shownField(view, id, values)).filter((field): field is NonNullable<typeof field> => field !== undefined);

  return (
    <>
      <PanelSection title={msg("decky.mako.profile", { profile: view.profile })}>
        {view.power_sets.length > 1 ? (
          <>
            <PanelSectionRow>
              <Focusable
                flow-children="horizontal"
                style={{ display: "flex", gap: "4px", width: "100%" }}
                role="radiogroup"
                aria-label={msg("power.aria")}
              >
                {view.power_sets.map((set) => (
                  <DialogButton
                    key={set}
                    {...a11y({ role: "radio", "aria-checked": view.power_set === set })}
                    disabled={state.writing}
                    onClick={() => setPowerSet(set)}
                    style={{
                      minWidth: 0,
                      flex: 1,
                      padding: "8px 4px",
                      fontSize: "12px",
                      fontWeight: view.power_set === set ? 700 : 400,
                      outline: view.power_set === set ? "2px solid #5cc8ff" : undefined,
                    }}
                  >
                    {msg(POWER_KEY[set])}
                  </DialogButton>
                ))}
              </Focusable>
            </PanelSectionRow>
            <Note>{msg("power.using", { mode: msg(POWER_KEY[view.active_power]) })}</Note>
          </>
        ) : null}
        {state.needsRestart ? <Note tone="warn">{msg("decky.mako.restartNote")}</Note> : null}
      </PanelSection>

      <PanelSection>
        {showAll
          ? view.sections.map((section) => {
              const fields = visibleFields(view, section.id, values);
              return fields.length ? (
                <SectionFields key={section.id} title={msg(section.label_key)}>
                  {fields.map((field) => (
                    <MakoFieldControl key={field.id} field={field} values={values} onChange={state.change} />
                  ))}
                </SectionFields>
              ) : null;
            })
          : compactIds(COMPACT_FIELDS).map((field) => <MakoFieldControl key={field.id} field={field} values={values} onChange={state.change} />)}
      </PanelSection>

      {showAll ? null : (
        <PanelSection title={msg("decky.mako.scalingAndShaders")}>
          {compactIds(COMPACT_SCALING_FIELDS).map((field) => (
            <MakoFieldControl key={field.id} field={field} values={values} onChange={state.change} />
          ))}
        </PanelSection>
      )}
      <ShadersToggle key={resets} gameId={game.id} />

      <FgShadersSection />

      <PanelSection>
        <PanelSectionRow>
          <ToggleField label={msg("decky.mako.showAll")} checked={showAll} onChange={setShowAll} />
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={state.writing} onClick={() => void resetProfile()}>
            {msg("mako.reset.action")}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    </>
  );
}

// ---- MAKO FG shader preparation (Renderer 5.5+) -----------------------------------------------------------

/** How often the saved preparation is read while one runs (and just after one was started). */
export const FG_SHADERS_POLL_MS = 2000;
const FG_SHADERS_GRACE_READS = 5;

/** "MAKO FG shaders: ..." with a Prepare / Retry button; nothing without a Renderer of generation 5.5 or later. */
function FgShadersSection() {
  const msg = useMsg();
  const status = useRpc("mako.status", {}, { refetchOn: ["task_finished"] });
  const available = status.data ? api.fgShadersAvailable(status.data) : false;
  const [pollOn, setPollOn] = useState(false);
  const shaders = useRpc("mako.fg_shaders", available ? {} : null, { refetchOn: ["task_finished"], pollMs: pollOn ? FG_SHADERS_POLL_MS : undefined });
  // A started preparation takes a moment to write its record: read a few times even if it still says "not prepared".
  const [grace, setGrace] = useState(0);
  const { busy, run } = useAction();
  const [refused, setRefused] = useState(false);
  const data = shaders.data;

  useEffect(() => setPollOn(data?.state === "preparing" || grace > 0), [data?.state, grace]);
  useEffect(() => {
    if (data) setGrace((left) => Math.max(0, left - 1));
  }, [data]);

  if (!available || !data) return null;
  const action = api.fgShadersAction(data.state);
  const start = () =>
    void run(async () => {
      try {
        const outcome = await getClient().call("mako.prepare_fg_shaders", {});
        setRefused(outcome.kind !== "started");
        setGrace(FG_SHADERS_GRACE_READS + 1);
      } catch (error) {
        await showError(error);
      }
      await shaders.refetch();
    });

  return (
    <PanelSection>
      <Note>{api.fgShadersText(data, msg)}</Note>
      {refused ? <Note tone="warn">{msg("mako.fgShaders.startFailed")}</Note> : null}
      {action ? (
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={busy} onClick={start}>
            {msg(action === "retry" ? "action.retry" : "mako.fgShaders.prepare")}
          </ButtonItem>
        </PanelSectionRow>
      ) : null}
    </PanelSection>
  );
}

function SectionFields({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <>
      <Note>
        <b>{title}</b>
      </Note>
      {children}
    </>
  );
}

// ---- shaders: on or off ---------------------------------------------------------------------------------

/** The effects that were on when the shaders were switched off, to bring back when they are switched on again. */
const remembered = {
  get(gameId: GameId): string[] | undefined {
    try {
      const parsed: unknown = JSON.parse(readStored(`fgsa:shaders:${gameId}`) ?? "null");
      return Array.isArray(parsed) ? parsed.filter((entry): entry is string => typeof entry === "string") : undefined;
    } catch {
      return undefined;
    }
  },
  set(gameId: GameId, list: string[]): void {
    writeStored(`fgsa:shaders:${gameId}`, JSON.stringify(list));
  },
};

function ShadersToggle({ gameId }: { gameId: GameId }) {
  const msg = useMsg();
  const shaders = useRpc("mako.shaders", { id: gameId }, { refetchOn: ["game_changed"], match: (event) => event.type === "game_changed" && event.id === gameId });
  const { busy, run } = useAction();
  const view = shaders.data;
  if (!view || !view.available) return null;
  const on = view.enabled.length > 0;
  const names = (ids: ReadonlyArray<string>) => ids.map((id) => msg(view.catalogue.find((entry) => entry.id === id)?.label_key ?? `shader.${id}.label`)).join(", ");
  const nothingToTurnOn = !on && (remembered.get(gameId)?.length ?? 0) === 0;

  const change = (next: boolean) =>
    void run(async () => {
      try {
        if (next) {
          const back = remembered.get(gameId) ?? [];
          if (back.length === 0) {
            return;
          }
          await getClient().call("mako.set_shaders", { id: gameId, enabled: back });
        } else {
          remembered.set(gameId, [...view.enabled]);
          await getClient().call("mako.set_shaders", { id: gameId, enabled: [] });
        }
      } catch (error) {
        await showError(error);
      }
      await shaders.refetch();
    });

  return (
    <PanelSection>
      <PanelSectionRow>
        <ToggleField
          label={msg("decky.shaders.label")}
          description={on ? `${names(view.enabled)} · ${msg("decky.shaders.paramsDesktop")}` : nothingToTurnOn ? msg("decky.shaders.chooseInDesktop") : `${names(remembered.get(gameId) ?? [])} · ${msg("decky.shaders.paramsDesktop")}`}
          checked={on}
          disabled={busy || nothingToTurnOn}
          onChange={change}
        />
      </PanelSectionRow>
    </PanelSection>
  );
}

