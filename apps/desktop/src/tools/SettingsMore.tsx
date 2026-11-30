// The second group of settings cards: Lossless Scaling, launchers, and data and about.

import { Banner, Button, StatusChip, api } from "@fgsa/ui";
import { useClient, useRpc } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { openPath } from "../platform";
import { useShell } from "../shell/ShellContext";
import { ErrorBanner, Loading, dirnameOf } from "./parts";
import { Card } from "./SettingsCards";
import type { LosslessScalingStatus, MigrationReport } from "./types";
import { useAction } from "./useAction";
import { useToolError } from "./toolErrors";

// ---- Lossless Scaling ------------------------------------------------------------------------------

export function LosslessCard() {
  const msg = useMessages();
  const text = useToolError();
  const client = useClient();
  const status = useRpc("lossless.status", {});
  const configure = useAction<api.ResultOf<"lossless.configure">>();
  const data: LosslessScalingStatus | undefined = status.data;

  const run = async () => {
    const done = await configure.run(() => client.call("lossless.configure", {}));
    if (done) await status.refetch();
  };

  return (
    <Card id="lossless" title={msg("settings.card.lossless")}>
      <p className="fgsa-tools-quiet">{msg("settings.lossless.intro")}</p>
      {status.loading ? <Loading /> : null}
      {status.error && !data ? <ErrorBanner error={status.error} onRetry={() => void status.refetch()} /> : null}
      {data ? (
        <>
          <div className="fgsa-tools-row__chips">
            {data.found ? (
              <StatusChip tone="ok" icon="check">{msg("settings.lossless.found")}</StatusChip>
            ) : (
              <StatusChip tone="idle" dashed>{msg("settings.lossless.notFound")}</StatusChip>
            )}
            {data.found ? (
              data.configured_in_mako ? (
                <StatusChip tone="ok" icon="check">{msg("settings.lossless.configured")}</StatusChip>
              ) : (
                <StatusChip tone="warn" dashed>{msg("settings.lossless.notConfigured")}</StatusChip>
              )
            ) : null}
          </div>
          {data.found ? <p className="fgsa-tools-small fgsa-tools-mono">{data.found}</p> : null}
          <div className="fgsa-tools-toolbar">
            <Button
              size="sm"
              variant="install"
              loading={configure.busy}
              disabled={!data.found}
              disabledReason={data.found ? undefined : msg("settings.lossless.needsInstall")}
              onClick={() => void run()}
            >
              {data.configured_in_mako ? msg("settings.lossless.configureAgain") : msg("settings.lossless.configure")}
            </Button>
          </div>
        </>
      ) : null}
      {configure.error ? <Banner tone="danger" title={text(configure.error)} /> : null}
      {configure.result ? (
        <Banner
          tone="info"
          icon="check"
          title={configure.result.changed ? msg("settings.lossless.done") : msg("settings.lossless.alreadyDone")}
          body={configure.result.dll}
        />
      ) : null}
      <p className="fgsa-tools-small">{msg("settings.lossless.note")}</p>
    </Card>
  );
}

// ---- launchers -------------------------------------------------------------------------------------

const MODE_LABELS: Record<api.ResultOf<"launch.launchers">[number]["write_mode"], string> = {
  live: "launcher.mode.live",
  file: "launcher.mode.file",
  must_close: "launcher.mode.mustClose",
  not_applicable: "settings.launchers.mode.notApplicable",
};

export function LaunchersCard() {
  const msg = useMessages();
  const launchers = useRpc("launch.launchers", {}, { refetchOn: ["games_rescanned"] });
  return (
    <Card id="launchers" title={msg("settings.card.launchers")}>
      <p className="fgsa-tools-quiet">{msg("settings.launchers.intro")}</p>
      {launchers.loading ? <Loading /> : null}
      {launchers.error && !launchers.data ? <ErrorBanner error={launchers.error} onRetry={() => void launchers.refetch()} /> : null}
      {launchers.data ? (
        <ul className="fgsa-tools-list" aria-label={msg("settings.card.launchers")}>
          {launchers.data.map((launcher) => (
            <li key={launcher.launcher} className="fgsa-tools-row" data-testid={`launcher-${launcher.launcher}`}>
              <div className="fgsa-tools-row__main">
                <span className="fgsa-tools-row__name">
                  {msg(`launcher.${launcher.launcher}`)}
                  {launcher.flatpak ? ` (${msg("settings.launchers.flatpak")})` : ""}
                </span>
                <div className="fgsa-tools-row__chips">
                  {launcher.found ? (
                    <StatusChip tone="ok" icon="check">{msg("settings.launchers.found")}</StatusChip>
                  ) : (
                    <StatusChip tone="idle" dashed>{msg("settings.launchers.notFound")}</StatusChip>
                  )}
                  {launcher.found ? (
                    launcher.running ? (
                      <StatusChip tone="info" live>{msg("launcher.state.running")}</StatusChip>
                    ) : (
                      <StatusChip tone="idle">{msg("launcher.state.notRunning")}</StatusChip>
                    )
                  ) : null}
                  {launcher.found ? (
                    <StatusChip tone={launcher.write_mode === "must_close" ? "warn" : "sr"} dashed={launcher.write_mode === "file"}>
                      {msg(MODE_LABELS[launcher.write_mode])}
                    </StatusChip>
                  ) : null}
                </div>
              </div>
              <div className="fgsa-tools-row__actions">
                <span className="fgsa-tools-small">{msg("settings.launchers.games", { count: launcher.games })}</span>
              </div>
            </li>
          ))}
        </ul>
      ) : null}
      <ul className="fgsa-settings-legend" aria-label={msg("settings.launchers.legend")}>
        {(["live", "file", "must_close"] as const).map((mode) => (
          <li key={mode} className="fgsa-tools-small">
            <strong>{msg("common.valueOf", { label: msg(MODE_LABELS[mode]), value: "" })}</strong>
            {msg(`settings.launchers.explain.${mode}`)}
          </li>
        ))}
      </ul>
    </Card>
  );
}

// ---- data and about ---------------------------------------------------------------------------------

/** The upstream projects of `CREDITS.md`. */
export const CREDITS: ReadonlyArray<{ name: string; url: string }> = [
  { name: "MAKO", url: "github.com/eugeniosegala/MAKO" },
  { name: "OptiScaler", url: "github.com/optiscaler/OptiScaler" },
  { name: "HelixSR", url: "github.com/lonewolf0622/HelixSR" },
  { name: "fsr4-shader-performance-overrides", url: "github.com/zgauthier2000/fsr4-shader-performance-overrides" },
  { name: "Decky MultiFrameGen", url: "github.com/MWGIH/DeckyMultiFrameGen" },
  { name: "Decky Framegen", url: "github.com/xXJSONDeruloXx/Decky-Framegen" },
  { name: "Apex Neural Rendering (ANR)", url: "github.com/apex-compute/ANR" },
  { name: "mako-assistant", url: "github.com/mosesmoon/mako-assistant" },
  { name: "scaler-assistant", url: "github.com/mosesmoon/scaler-assistant" },
];

function migrationLines(report: MigrationReport, msg: MessageFunction): string[] {
  const tool = (name: string) => msg(`settings.migration.tool.${name}`);
  return report.skipped.map((entry) =>
    msg("settings.migration.skippedLine", {
      tool: tool(entry.tool),
      item: msg(`settings.migration.item.${entry.item.kind}`),
      reason: msg(`settings.migration.reason.${entry.reason.kind}`),
    }),
  );
}

export function DataAboutCard() {
  const msg = useMessages();
  const shell = useShell();
  const info = useRpc("app.info", {});
  const migration = useRpc("app.migration", {});
  const report = migration.data ?? null;
  const folder = info.data ? dirnameOf(info.data.state_path) : null;

  return (
    <Card id="about" title={msg("settings.card.data")}>
      <dl className="fgsa-tools-kv">
        <dt>{msg("settings.data.location")}</dt>
        <dd className="fgsa-tools-mono" data-testid="data-location">{info.data?.state_path ?? msg("tools.loading")}</dd>
        <dt>{msg("settings.data.version")}</dt>
        <dd data-testid="app-version">{shell.status.version}{info.data && info.data.version !== shell.status.version ? ` (${msg("settings.data.backend", { version: info.data.version })})` : ""}</dd>
        <dt>{msg("settings.data.license")}</dt>
        <dd>GPL-3.0-or-later</dd>
      </dl>
      {info.error && !info.data ? <ErrorBanner error={info.error} onRetry={() => void info.refetch()} /> : null}
      <div className="fgsa-tools-toolbar">
        <Button size="sm" icon="folder" disabled={!folder} onClick={() => folder && void openPath(folder)}>
          {msg("settings.data.openLocation")}
        </Button>
        <Button size="sm" icon="refresh" onClick={shell.rerunFirstRun}>
          {msg("settings.rerunSetup")}
        </Button>
      </div>

      <h4 className="fgsa-tools-row__name">{msg("settings.migration.title")}</h4>
      {!report ? (
        <p className="fgsa-tools-quiet">{msg("settings.migration.none")}</p>
      ) : (
        <div className="fgsa-tools-body" data-testid="migration">
          <p className="fgsa-tools-quiet">
            {msg("settings.migration.summary", { imported: report.imported.length, skipped: report.skipped.length })}
          </p>
          <ul className="fgsa-tools-list">
            {report.sources.map((source) => (
              <li key={source.path} className="fgsa-tools-small">
                {msg("common.valueOf", { label: msg(`settings.migration.tool.${source.tool}`), value: "" })}
                <span className="fgsa-tools-mono">{source.path}</span> ({msg(`settings.migration.status.${source.status}`)})
              </li>
            ))}
          </ul>
          {report.skipped.length > 0 ? (
            <ul className="fgsa-tools-list" aria-label={msg("settings.migration.skippedTitle")}>
              {migrationLines(report, msg).map((line, index) => (
                <li key={index} className="fgsa-tools-small">{line}</li>
              ))}
            </ul>
          ) : null}
        </div>
      )}

      <h4 className="fgsa-tools-row__name">{msg("settings.about")}</h4>
      <p className="fgsa-tools-quiet">{msg("settings.about.independent")}</p>
      <p className="fgsa-tools-small">{msg("settings.about.credits")}</p>
      <ul className="fgsa-settings-credits" aria-label={msg("settings.about.creditsLabel")}>
        {CREDITS.map((credit) => (
          <li key={credit.name} className="fgsa-tools-small">
            <strong>{credit.name}</strong> <span className="fgsa-tools-mono">{credit.url}</span>
          </li>
        ))}
      </ul>
    </Card>
  );
}
