import { useState } from "react";
import { Banner, Button, ProgressBar, api } from "@fgsa/ui";
import { useRpc, useTask } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { openPath, pickFolder } from "../platform";
import { CopyTextButton, ErrorBanner, ToolSection, dirnameOf } from "./parts";
import { useToolError } from "./toolErrors";
import type { DiagnosticFinding } from "./types";

/** One line of the findings summary. */
export interface FindingRow {
  key: string;
  label: string;
  value: string;
}

/** The typed findings of a report as labelled lines: install kind, layer owner, config check, GPU, Vulkan loader. */
export function summariseFindings(findings: ReadonlyArray<DiagnosticFinding>, msg: MessageFunction): FindingRow[] {
  const rows: FindingRow[] = [];
  const add = (key: string, value: string) => rows.push({ key, label: msg(`tools.diag.row.${key}`), value });
  for (const finding of findings) {
    switch (finding.kind) {
      case "not_installed":
        add("install", msg("tools.diag.install.none"));
        break;
      case "native_install":
        add(
          "install",
          msg(finding.complete ? "tools.diag.install.native" : "tools.diag.install.nativeIncomplete", {
            version: finding.version ?? msg("tools.diag.unknownVersion"),
            managed: finding.managed ? msg("tools.diag.managed") : msg("tools.diag.unmanaged"),
          }),
        );
        break;
      case "system_install":
        add("install", msg("tools.diag.install.system", { version: finding.version ?? msg("tools.diag.unknownVersion") }));
        break;
      case "decky_install":
        add("install", msg("tools.diag.install.decky", { version: finding.version ?? msg("tools.diag.unknownVersion"), payload: finding.payload_present ? msg("tools.diag.payloadPresent") : msg("tools.diag.payloadMissing") }));
        break;
      case "active_layer_owner":
        add("layer", finding.owner ? msg(`tools.diag.owner.${finding.owner}`) : msg("tools.diag.owner.none"));
        break;
      case "config":
        add("config", msg(`tools.diag.config.${finding.check.kind}`));
        break;
      case "gpu":
        add(
          "gpu",
          msg("tools.diag.gpu", { name: finding.name || msg(`tools.diag.vendor.${finding.vendor}`), vendor: msg(`tools.diag.vendor.${finding.vendor}`) }),
        );
        break;
      case "no_gpu":
        add("gpu", msg("tools.diag.noGpu"));
        break;
      case "vulkan_loader":
        add("vulkan", finding.found ? msg("tools.diag.found") : msg("tools.diag.notFound"));
        break;
      case "diagnostics_helper":
        add("helper", finding.installed ? msg("tools.diag.helperInstalled") : msg("tools.diag.helperMissing"));
        break;
      case "architecture":
        add("arch", msg(`tools.diag.arch.${finding.arch}`));
        break;
      case "log_source":
        add("log", finding.path);
        break;
      case "no_log_found":
        add("log", msg("tools.diag.noLog"));
        break;
      default:
        break;
    }
  }
  return rows;
}

/** Diagnostics: write MAKO's report to a folder and summarise what it found. */
export function DiagnosticsSection() {
  const msg = useMessages();
  const errorText = useToolError();
  const info = useRpc("app.info", {});
  const run = useTask("diagnostics.run");
  const report = run.status === "success" ? run.result : undefined;
  const defaultDir = info.data ? `${dirnameOf(info.data.state_path)}/diagnostics` : undefined;
  // Another folder: picked with the system's folder picker, or typed / pasted.
  const [typedDir, setTypedDir] = useState("");
  const typed = typedDir.trim();
  const typedInvalid = typed !== "" && !typed.startsWith("/");
  const outDir = typedInvalid ? undefined : typed || defaultDir;
  const browse = async () => {
    const picked = await pickFolder({ title: msg("tools.diag.pickTitle"), startPath: typed || defaultDir });
    if (picked !== null) setTypedDir(picked);
  };
  const rows = report ? summariseFindings(report.findings, msg) : [];

  return (
    <ToolSection id="diagnostics" title={msg("tools.diag.title")} description={msg("tools.diag.desc")}>
      <div className="fgsa-tools-toolbar">
        <Button
          variant="neutral"
          icon="wrench"
          loading={run.status === "running"}
          disabled={!outDir}
          onClick={() => {
            if (!outDir) return;
            void run.start({ out_dir: outDir }).catch(() => undefined);
          }}
        >
          {report ? msg("tools.diag.runAgain") : msg("tools.diag.run")}
        </Button>
        {outDir ? <span className="fgsa-tools-small">{msg("tools.diag.target", { folder: outDir })}</span> : null}
      </div>
      <div className="fgsa-tools-path">
        <input
          className="fgsa-tools-input"
          type="text"
          value={typedDir}
          aria-label={msg("tools.diag.folderLabel")}
          aria-invalid={typedInvalid || undefined}
          placeholder={defaultDir ?? ""}
          spellCheck={false}
          onChange={(event) => setTypedDir(event.target.value)}
        />
        <Button size="sm" icon="folder" disabled={run.status === "running"} onClick={() => void browse()}>
          {msg("action.browse")}
        </Button>
      </div>
      {typedInvalid ? <p className="fgsa-tools-small" role="alert">{msg("tools.diag.notAbsolute")}</p> : null}
      {info.error && !info.data ? <ErrorBanner error={info.error} /> : null}
      {run.status === "running" ? <ProgressBar value={run.percent} label={msg("tools.diag.running")} /> : null}
      {run.status === "error" && run.error ? <Banner tone="danger" title={errorText(run.error)} /> : null}
      {report ? (
        <div className="fgsa-tools-body" data-testid="diagnostics-result">
          {report.may_contain_paths ? (
            <Banner tone="warn" icon="shield" title={msg("tools.diag.privacyTitle")} body={msg("tools.diag.privacyBody")} data-testid="diagnostics-notice" />
          ) : null}
          {report.report_file ? (
            <>
              <p className="fgsa-tools-small">{msg("tools.diag.written")}</p>
              <p className="fgsa-tools-mono">{report.report_file}</p>
              <div className="fgsa-tools-toolbar">
                <Button size="sm" icon="folder" onClick={() => void openPath(report.report_file ?? "", true)}>
                  {msg("tools.diag.openLocation")}
                </Button>
                <CopyTextButton text={report.report_file} label={msg("tools.diag.copyPath")} copiedLabel={msg("tools.diag.copied")} />
              </div>
            </>
          ) : (
            <p className="fgsa-tools-quiet">{msg("tools.diag.noFile")}</p>
          )}
          {report.source === "basic" ? <p className="fgsa-tools-small">{msg("tools.diag.basic")}</p> : null}
          {rows.length > 0 ? (
            <dl className="fgsa-tools-kv" aria-label={msg("tools.diag.findings")}>
              {rows.map((row, index) => (
                <div key={`${row.key}-${index}`} style={{ display: "contents" }}>
                  <dt>{row.label}</dt>
                  <dd>{row.value}</dd>
                </div>
              ))}
            </dl>
          ) : null}
        </div>
      ) : null}
    </ToolSection>
  );
}
