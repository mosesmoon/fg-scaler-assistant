import { useState } from "react";
import { api, Banner, Button, useT } from "@fgsa/ui";
import { useMessages } from "../messages";

export interface GameBannersProps {
  summary: api.ScanSummaryDto | null;
  /** The list could not be read. */
  listError: string | null;
  titleOf: (id: string) => string | undefined;
  onRetryList: () => void;
  onRescan: () => void;
  /** "View" of the banner for installs by other tools: narrows the list to them. */
  onViewForeign: () => void;
  /** "View" of the interrupted-install banner: opens that game's details. */
  onViewGame: (id: string) => void;
  onInstallMako: () => void;
}

const MAX_WARNING_BANNERS = 3;

/** The banners above the list (UIUX 4.2): problems of the scan, interrupted installs, other tools' installs, MAKO missing. */
export function GameBanners({ summary, listError, titleOf, onRetryList, onRescan, onViewForeign, onViewGame, onInstallMako }: GameBannersProps) {
  const t = useT();
  const msg = useMessages();
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(new Set());
  const dismiss = (key: string) => setDismissed((current) => new Set(current).add(key));
  const banners: React.ReactNode[] = [];

  if (listError) {
    banners.push(
      <Banner
        key="list-error"
        tone="danger"
        title={msg("games.banner.listError")}
        body={listError}
        action={
          <Button size="sm" onClick={onRetryList}>
            {t("action.retry")}
          </Button>
        }
      />,
    );
  }

  if (summary) {
    // Problems of the scan: one banner per kind and launcher (UIUX 4.2 "a launcher could not be read").
    const interrupted = summary.warnings.filter((warning) => warning.code === "interrupted_install");
    const problems = new Map<string, api.ScanSummaryDto["warnings"][number]>();
    for (const warning of summary.warnings) {
      if (warning.code === "interrupted_install") continue;
      const key = `${warning.code}|${warning.launcher ?? ""}`;
      if (!problems.has(key) && !dismissed.has(key)) problems.set(key, warning);
    }
    const shown = [...problems.entries()].slice(0, MAX_WARNING_BANNERS);
    for (const [key, warning] of shown) {
      const text = t(`warning.${warning.code}` as Parameters<typeof t>[0]);
      banners.push(
        <Banner
          key={`warning-${key}`}
          tone="warn"
          title={warning.launcher ? msg("games.banner.warning", { launcher: t(`launcher.${warning.launcher}`), text }) : msg("games.banner.warningNoLauncher", { text })}
          dismissible
          onDismiss={() => dismiss(key)}
          action={
            <Button size="sm" onClick={onRescan}>
              {t("action.retry")}
            </Button>
          }
        />,
      );
    }
    if (problems.size > shown.length) {
      banners.push(<Banner key="more-warnings" tone="warn" title={msg("games.banner.moreWarnings", { count: problems.size - shown.length })} />);
    }

    if (interrupted.length > 0 && !dismissed.has("interrupted")) {
      const first = interrupted[0]?.game ?? null;
      banners.push(
        <Banner
          key="interrupted"
          tone="warn"
          title={
            interrupted.length === 1 && first
              ? msg("games.banner.interrupted.one", { title: titleOf(first) ?? first })
              : msg("games.banner.interrupted.many", { count: interrupted.length })
          }
          body={msg("games.banner.interrupted.body")}
          dismissible
          onDismiss={() => dismiss("interrupted")}
          action={
            first ? (
              <Button size="sm" onClick={() => onViewGame(first)}>
                {t("action.view")}
              </Button>
            ) : undefined
          }
        />,
      );
    }

    if (summary.foreign_games > 0 && !dismissed.has("foreign")) {
      banners.push(
        <Banner
          key="foreign"
          tone="info"
          icon="swap"
          title={t("banner.foreign", { count: summary.foreign_games })}
          dismissible
          onDismiss={() => dismiss("foreign")}
          action={
            <Button size="sm" onClick={onViewForeign}>
              {t("action.view")}
            </Button>
          }
        />,
      );
    }

    // A launcher that is not installed is only worth a line when another one is (otherwise the list is empty and says so).
    if (summary.launchers.some((launcher) => launcher.found)) {
      for (const launcher of summary.launchers) {
        if (launcher.found || dismissed.has(`missing-${launcher.launcher}`)) continue;
        banners.push(
          <Banner
            key={`missing-${launcher.launcher}`}
            tone="info"
            title={msg("games.banner.launcherMissing", { launcher: t(`launcher.${launcher.launcher}`) })}
            dismissible
            onDismiss={() => dismiss(`missing-${launcher.launcher}`)}
          />,
        );
      }
    }

    if (summary.scanned && !summary.mako_installed && !dismissed.has("mako")) {
      banners.push(
        <Banner
          key="mako"
          tone="info"
          title={t("banner.makoMissing")}
          body={msg("games.banner.makoMissing.body")}
          dismissible
          onDismiss={() => dismiss("mako")}
          action={
            <Button size="sm" variant="install" onClick={onInstallMako}>
              {t("action.install")}
            </Button>
          }
        />,
      );
    }
  }

  return banners.length > 0 ? <div className="games-banners">{banners}</div> : null;
}
