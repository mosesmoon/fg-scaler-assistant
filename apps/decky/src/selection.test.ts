import { describe, expect, it } from "vitest";
import { activeOverride, chooseGame, choiceStore, clearOverride, findGame, resolveSelection, type SelectionInput } from "./selection";
import { makeGame } from "./test/fixtures";
import { Router } from "./test/fake-decky-ui";

const alpha = makeGame({ id: "steam:100", display_title: "Alpha" });
const beta = makeGame({ id: "steam:200", display_title: "Beta" });
const mergedHeroic = makeGame({
  id: "heroic:legendary:Emberdeep",
  display_title: "Merged",
  badges: [
    { kind: "heroic_epic", source: "heroic:legendary:Emberdeep", write_target: false, flatpak: false },
    { kind: "shortcut", source: "shortcut:2147483650", write_target: true, flatpak: false },
  ],
});
const games = [alpha, beta, mergedHeroic];

const input = (overrides: Partial<SelectionInput> = {}): SelectionInput => ({
  running: null,
  libraryAppId: null,
  picked: null,
  override: null,
  games,
  ...overrides,
});

describe("which game the panel is about", () => {
  it("is the running game first, even with a library page open and a game picked before", () => {
    const selection = resolveSelection(input({ running: { appId: 100, name: "Alpha" }, libraryAppId: 200, picked: "steam:200" }));
    expect(selection).toMatchObject({ source: "running", game: alpha });
  });

  it("is the game page open in the library when nothing runs", () => {
    expect(resolveSelection(input({ libraryAppId: 200, picked: "steam:100" }))).toMatchObject({ source: "library", game: beta });
  });

  it("is the last manual choice when there is no running game and no library page", () => {
    expect(resolveSelection(input({ picked: "steam:200" }))).toMatchObject({ source: "chosen", game: beta });
  });

  it("is nothing (the list is shown) when nothing applies", () => {
    expect(resolveSelection(input())).toBeNull();
    expect(resolveSelection(input({ picked: "steam:999" }))).toBeNull();
  });

  it("skips a library page of a game that is not in the list", () => {
    expect(resolveSelection(input({ libraryAppId: 555, picked: "steam:100" }))).toMatchObject({ source: "chosen", game: alpha });
  });

  it("keeps a running app that the list does not have, with Steam's name", () => {
    const selection = resolveSelection(input({ running: { appId: 555, name: "Mystery" }, picked: "steam:100" }));
    expect(selection).toEqual({ source: "running", game: null, steamName: "Mystery" });
  });

  it("maps a Steam shortcut id to the merged game that has it as an entry point", () => {
    expect(resolveSelection(input({ running: { appId: 2147483650, name: "Merged" } }))).toMatchObject({ source: "running", game: mergedHeroic });
    expect(findGame(games, "shortcut:2147483650")).toBe(mergedHeroic);
    expect(findGame(games, "heroic:legendary:Emberdeep")).toBe(mergedHeroic);
  });
});

describe("a manual choice made while another source applies", () => {
  it("wins over the running game until a different game starts", () => {
    const override = { gameId: "steam:200", runningAppId: 100 };
    expect(resolveSelection(input({ running: { appId: 100, name: "Alpha" }, override }))).toMatchObject({ source: "chosen", game: beta });
    expect(resolveSelection(input({ running: { appId: 100, name: "Alpha" }, override, libraryAppId: 100 }))).toMatchObject({ source: "chosen", game: beta });
    // another game starts: the automatic choice is back
    expect(resolveSelection(input({ running: { appId: 200, name: "Beta" }, override: { gameId: "steam:100", runningAppId: 100 } }))).toMatchObject({ source: "running", game: beta });
  });

  it("wins over the library page until a game starts", () => {
    const override = { gameId: "steam:200", runningAppId: null };
    expect(resolveSelection(input({ libraryAppId: 100, override }))).toMatchObject({ source: "chosen", game: beta });
    expect(resolveSelection(input({ running: { appId: 100, name: "Alpha" }, libraryAppId: 100, override }))).toMatchObject({ source: "running", game: alpha });
  });

  it("ends when the user taps back to the current game", () => {
    Router.MainRunningApp = { appid: 100, display_name: "Alpha" };
    chooseGame("steam:200");
    expect(choiceStore.get().override).toEqual({ gameId: "steam:200", runningAppId: 100 });
    clearOverride();
    expect(choiceStore.get().override).toBeNull();
    expect(choiceStore.get().picked).toBe("steam:200"); // still the last manual choice
  });

  it("is not in force once the running app is not the one it was made under", () => {
    expect(activeOverride({ gameId: "steam:1", runningAppId: 5 }, { appId: 6, name: null })).toBeNull();
    expect(activeOverride({ gameId: "steam:1", runningAppId: null }, null)).not.toBeNull();
  });
});

describe("the remembered choice", () => {
  it("is kept in local storage", () => {
    chooseGame("steam:200");
    expect(localStorage.getItem("fgsa:picked")).toBe("steam:200");
  });
});
