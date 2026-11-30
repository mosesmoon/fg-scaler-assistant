// Which game the panel is about (UIUX 7.2), in this order:
//   1. a game is running            -> that game        (source "running")
//   2. the library shows a game page -> that game        (source "library")
//   3. the last manual choice        -> that game        (source "chosen")
//   4. none: the panel shows the game list.
// A manual choice made while 1 or 2 applies stays until a game starts or the user taps "back to the
// current game".

import { useEffect, useState } from "react";
import type { api } from "@fgsa/ui";
import { createStore, readStored, useStore, writeStored } from "./store/createStore";
import { readLibraryAppId, readRunningApp, steamGameId, type RunningApp } from "./steam/steam";

export type SelectionSource = "running" | "library" | "chosen";

export interface Selection {
  source: SelectionSource;
  /** The game in the list; `null` for a Steam app the list does not have. */
  game: api.GameDto | null;
  /** Steam's name for it (a running app the list does not have). */
  steamName: string | null;
}

/** A manual choice that overrides the automatic one until another game starts. */
export interface ChoiceOverride {
  gameId: api.GameId;
  /** The running app (or `null`) when the choice was made. */
  runningAppId: number | null;
}

export interface SelectionInput {
  running: RunningApp | null;
  libraryAppId: number | null;
  picked: api.GameId | null;
  override: ChoiceOverride | null;
  games: ReadonlyArray<api.GameDto>;
}

/** The game that stands for a game id: its own id, or one of the entry points it merges. */
export function findGame(games: ReadonlyArray<api.GameDto>, id: api.GameId): api.GameDto | null {
  return games.find((game) => game.id === id) ?? games.find((game) => game.badges.some((badge) => badge.source === id)) ?? null;
}

/** Whether `candidate` is this game under any of its ids. */
export function isGame(game: api.GameDto, candidate: api.GameId): boolean {
  return game.id === candidate || game.badges.some((badge) => badge.source === candidate);
}

/** The override still in force: it ends when the running app is no longer the one it was made under. */
export function activeOverride(override: ChoiceOverride | null, running: RunningApp | null): ChoiceOverride | null {
  if (!override) return null;
  return override.runningAppId === (running?.appId ?? null) ? override : null;
}

/** The pure rule above. */
export function resolveSelection(input: SelectionInput): Selection | null {
  const override = activeOverride(input.override, input.running);
  if (override) {
    const game = findGame(input.games, override.gameId);
    if (game) return { source: "chosen", game, steamName: null };
  }
  if (input.running) {
    const game = findGame(input.games, steamGameId(input.running.appId));
    return { source: "running", game, steamName: input.running.name };
  }
  if (input.libraryAppId !== null) {
    const game = findGame(input.games, steamGameId(input.libraryAppId));
    if (game) return { source: "library", game, steamName: null };
  }
  if (input.picked) {
    const game = findGame(input.games, input.picked);
    if (game) return { source: "chosen", game, steamName: null };
  }
  return null;
}

// ---- the user's choice -------------------------------------------------------------------------

const PICKED_KEY = "fgsa:picked";

interface ChoiceState {
  picked: api.GameId | null;
  override: ChoiceOverride | null;
}

export const choiceStore = createStore<ChoiceState>({ picked: readStored(PICKED_KEY), override: null });

/** The user chose a game from the list: it is remembered and wins until a game starts. */
export function chooseGame(id: api.GameId): void {
  writeStored(PICKED_KEY, id);
  choiceStore.set({ picked: id, override: { gameId: id, runningAppId: readRunningApp()?.appId ?? null } });
}

/** "Back to the current game": the automatic choice applies again. */
export function clearOverride(): void {
  choiceStore.set((state) => ({ ...state, override: null }));
}

/** Forgets everything (tests). */
export function resetChoice(): void {
  writeStored(PICKED_KEY, null);
  choiceStore.set({ picked: null, override: null });
}

// ---- the hook ----------------------------------------------------------------------------------

/** Steam is asked every 2 seconds (UIUX 7.2). */
export const SELECTION_POLL_MS = 2000;

interface Detected {
  running: RunningApp | null;
  libraryAppId: number | null;
}

function detect(): Detected {
  return { running: readRunningApp(), libraryAppId: readLibraryAppId() };
}

function sameDetected(a: Detected, b: Detected): boolean {
  return a.running?.appId === b.running?.appId && a.running?.name === b.running?.name && a.libraryAppId === b.libraryAppId;
}

/** What Steam is doing now (running app, library page), checked every 2 seconds while mounted. */
export function useDetected(): Detected {
  const [detected, setDetected] = useState<Detected>(detect);
  useEffect(() => {
    const check = () => {
      const next = detect();
      setDetected((previous) => (sameDetected(previous, next) ? previous : next));
    };
    check();
    const timer = setInterval(check, SELECTION_POLL_MS);
    return () => clearInterval(timer);
  }, []);
  return detected;
}

/** The game the panel is about, `null` when the user has to pick one. */
export function useSelection(games: ReadonlyArray<api.GameDto>): { selection: Selection | null; detected: Detected; override: ChoiceOverride | null } {
  const detected = useDetected();
  const choice = useStore(choiceStore);
  const override = activeOverride(choice.override, detected.running);
  const selection = resolveSelection({ ...detected, picked: choice.picked, override: choice.override, games });
  return { selection, detected, override };
}
