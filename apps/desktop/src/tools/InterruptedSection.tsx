import { Button, StatusChip } from "@fgsa/ui";
import { useMessages } from "../messages";
import { openPath } from "../platform";
import { useShell } from "../shell/ShellContext";
import { ToolSection } from "./parts";

/** Interrupted installs: games whose install stopped half-way; the folder is shown, nothing is deleted. */
export function InterruptedSection() {
  const msg = useMessages();
  const { summary, titleOf } = useShell();
  const warnings = (summary?.warnings ?? []).filter((warning) => warning.code === "interrupted_install");
  return (
    <ToolSection
      id="interrupted"
      title={msg("tools.interrupted.title")}
      summary={warnings.length > 0 ? msg("tools.interrupted.summary", { count: warnings.length }) : undefined}
      description={msg("tools.interrupted.desc")}
    >
      {warnings.length === 0 ? (
        <p className="fgsa-tools-quiet">{msg("tools.interrupted.none")}</p>
      ) : (
        <ul className="fgsa-tools-list" aria-label={msg("tools.interrupted.listLabel")}>
          {warnings.map((warning, index) => (
            <li key={`${warning.game ?? "?"}-${index}`} className="fgsa-tools-row" data-testid="interrupted-row">
              <div className="fgsa-tools-row__main">
                <span className="fgsa-tools-row__name">{(warning.game && titleOf(warning.game)) || warning.game || msg("tools.interrupted.unknownGame")}</span>
                <div className="fgsa-tools-row__chips">
                  <StatusChip tone="warn" icon="warn">{msg("tools.interrupted.chip")}</StatusChip>
                </div>
                {warning.path ? <span className="fgsa-tools-small fgsa-tools-mono">{warning.path}</span> : null}
              </div>
              <div className="fgsa-tools-row__actions">
                {warning.path ? (
                  <Button size="sm" icon="folder" onClick={() => void openPath(warning.path ?? "")}>
                    {msg("tools.interrupted.openLocation")}
                  </Button>
                ) : null}
              </div>
              <div className="fgsa-tools-row__extra">
                <p className="fgsa-tools-small">{msg("tools.interrupted.meaning")}</p>
              </div>
            </li>
          ))}
        </ul>
      )}
    </ToolSection>
  );
}
