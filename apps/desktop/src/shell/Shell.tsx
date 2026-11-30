import { useMemo, useState } from "react";
import {
  AppShell,
  Banner,
  Button,
  IconButton,
  LauncherStatusPill,
  LogDrawer,
  Pill,
  ProgressBar,
  TabPanel,
  TopNav,
  useT,
  type LauncherState,
  type TabItem,
} from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages, type MessageFunction } from "../messages";
import type { GpuInfo } from "../platform";
import { PAGES } from "../pages";
import { tabRoutes, useRouter, type TabRoute } from "../router";
import { useShell } from "./ShellContext";
import { useActivityLog } from "./activity";

const NAV_ICONS = { games: "gamepad", updates: "download", tools: "tool", settings: "sliders" } as const;
const NAV_LABELS = { games: "nav.games", updates: "nav.updates", tools: "nav.tools", settings: "nav.settings" } as const;

/** The GPU's text for the pill: the driver's name, else vendor and generation. */
export function gpuLabel(gpu: GpuInfo | null, msg: MessageFunction): string {
  if (!gpu) return msg("gpu.unknown");
  if (gpu.name) return gpu.name;
  if (gpu.vendor === "amd") return msg(`gpu.amdFamily.${gpu.family ?? "other"}`);
  return msg(gpu.vendor === "nvidia" ? "gpu.nvidia" : "gpu.intel");
}

/**
 * The window of the app: top bar (brand, the four tabs, launcher pills, GPU, "Update all (N)",
 * rescan), the banners, the page of the current route and the activity drawer. It holds no page
 * logic: the pages live in `pages/`.
 */
export function Shell() {
  const t = useT();
  const msg = useMessages();
  const message = useErrorMessage();
  const { route, navigate } = useRouter();
  const shell = useShell();
  const { startup, summary, status, updateCounts } = shell;
  const entries = useActivityLog(shell.titleOf);
  const [drawerOpen, setDrawerOpen] = useState(false);

  const items = useMemo<TabItem<TabRoute>[]>(
    () =>
      tabRoutes.map((id) => ({
        id,
        label: t(NAV_LABELS[id]),
        icon: NAV_ICONS[id],
        ...(id === "updates" && updateCounts.total > 0 ? { badge: updateCounts.total } : {}),
      })),
    [t, updateCounts.total],
  );

  const launchers: LauncherState[] = (summary?.launchers ?? [])
    .filter((launcher) => launcher.found)
    .map((launcher) => ({ id: launcher.launcher, running: false }));

  const Page = PAGES[route];
  const isTab = (tabRoutes as ReadonlyArray<string>).includes(route);

  return (
    <AppShell
      nav={<TopNav items={items} active={isTab ? (route as TabRoute) : "games"} onChange={(id) => navigate(id)} idBase="fgsa-nav" />}
      statusSlot={
        <>
          {launchers.length > 0 ? <LauncherStatusPill launchers={launchers} /> : null}
          <Pill icon="gamepad" aria-label={t("topbar.gpu")} title={t("topbar.gpu")}>
            {gpuLabel(status.gpu, msg)}
          </Pill>
          {updateCounts.total > 0 ? (
            <Button
              variant="update"
              size="sm"
              icon="download"
              title={msg("topbar.updateAllTip", { components: updateCounts.components, games: updateCounts.games })}
              onClick={() => navigate("updates", { action: "update-all" })}
            >
              {t("topbar.updateAll", { count: updateCounts.total })}
            </Button>
          ) : null}
          <IconButton
            icon="refresh"
            label={startup.scanning ? t("topbar.rescanning") : t("topbar.rescan")}
            loading={startup.scanning}
            onClick={() => void shell.rescan()}
          />
        </>
      }
      banners={
        <>
          {startup.scanning ? (
            <ProgressBar
              label={msg(startup.phase === "sync" ? "startup.sync" : "startup.scan")}
              {...(startup.percent === undefined ? {} : { value: startup.percent })}
            />
          ) : null}
          {startup.scanError ? (
            <Banner
              tone="warn"
              title={message(startup.scanError)}
              action={
                <Button size="sm" onClick={() => void shell.rescan()}>
                  {t("action.retry")}
                </Button>
              }
            />
          ) : null}
        </>
      }
      drawer={<LogDrawer entries={entries} open={drawerOpen} onOpenChange={setDrawerOpen} />}
    >
      {isTab ? (
        <TabPanel idBase="fgsa-nav" id={route} active>
          <Page />
        </TabPanel>
      ) : (
        <Page />
      )}
    </AppShell>
  );
}

export type { MessageFunction };
