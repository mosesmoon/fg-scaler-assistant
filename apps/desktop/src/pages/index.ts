import type { ComponentType } from "react";
import type { RouteId } from "../router";
import { ComponentsPage } from "./ComponentsPage";
import { FirstRunPage } from "./FirstRunPage";
import { GamesPage } from "./GamesPage";
import { SettingsPage } from "./SettingsPage";
import { ToolsPage } from "./ToolsPage";

/** The page component of every route. */
export const PAGES: Record<RouteId, ComponentType> = {
  games: GamesPage,
  updates: ComponentsPage,
  tools: ToolsPage,
  settings: SettingsPage,
  "first-run": FirstRunPage,
};

export { ComponentsPage, FirstRunPage, GamesPage, SettingsPage, ToolsPage };
