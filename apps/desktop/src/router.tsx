// A tiny hash router: `#/games`, `#/updates`, `#/tools`, `#/settings` and `#/first-run`, with an
// optional query (`#/updates?action=update-all`). No dependency, and it works the same in the
// Tauri webview and in a browser tab.

import { createContext, useCallback, useContext, useMemo, useSyncExternalStore, type ReactNode } from "react";

/** The screens of the app. The first four are the tabs of the top bar. */
export type RouteId = "games" | "updates" | "tools" | "settings" | "first-run";

/** The routes shown as tabs, in order. */
export const tabRoutes = ["games", "updates", "tools", "settings"] as const;
export type TabRoute = (typeof tabRoutes)[number];

const ROUTES: ReadonlySet<string> = new Set<RouteId>(["games", "updates", "tools", "settings", "first-run"]);

/** The route a location hash names (`null` when it names none) and its query. */
export function parseHash(hash: string): { route: RouteId | null; params: URLSearchParams } {
  const text = hash.replace(/^#\/?/, "");
  const [path = "", query = ""] = text.split("?", 2);
  const name = path.replace(/\/+$/, "");
  return { route: ROUTES.has(name) ? (name as RouteId) : null, params: new URLSearchParams(query) };
}

/** The hash for a route: `hashFor("updates", { action: "update-all" })` is `#/updates?action=update-all`. */
export function hashFor(route: RouteId, params?: Record<string, string>): string {
  const query = params && Object.keys(params).length > 0 ? `?${new URLSearchParams(params).toString()}` : "";
  return `#/${route}${query}`;
}

/**
 * Which route to show for a hash: the one it names; the games page for an empty or unknown hash;
 * the first-run guide instead of the games page while `firstRun` is set.
 */
export function resolveRoute(hash: string, firstRun: boolean): { route: RouteId; params: URLSearchParams } {
  const { route, params } = parseHash(hash);
  if (route) return { route, params };
  return { route: firstRun ? "first-run" : "games", params };
}

/** What `useRouter()` returns. */
export interface Router {
  /** The route on screen. */
  route: RouteId;
  /** The query of the hash. */
  params: URLSearchParams;
  /** Goes to a route (adds a history entry). */
  navigate: (route: RouteId, params?: Record<string, string>) => void;
}

const RouterContext = createContext<Router | null>(null);

function subscribe(listener: () => void): () => void {
  window.addEventListener("hashchange", listener);
  return () => window.removeEventListener("hashchange", listener);
}

const currentHash = () => window.location.hash;

/** Provides the router. `firstRun` makes an empty hash open the first-run guide. */
export function RouterProvider({ firstRun, children }: { firstRun: boolean; children: ReactNode }) {
  const hash = useSyncExternalStore(subscribe, currentHash, () => "");
  const navigate = useCallback((route: RouteId, params?: Record<string, string>) => {
    window.location.hash = hashFor(route, params);
  }, []);
  const value = useMemo<Router>(() => ({ ...resolveRoute(hash, firstRun), navigate }), [hash, firstRun, navigate]);
  return <RouterContext.Provider value={value}>{children}</RouterContext.Provider>;
}

/** The current route and `navigate`. */
export function useRouter(): Router {
  const router = useContext(RouterContext);
  if (!router) throw new Error("useRouter() needs a <RouterProvider>");
  return router;
}
