import { useMessages } from "../messages";
import { DiagnosticsSection } from "../tools/DiagnosticsSection";
import { FlatpakSection } from "../tools/FlatpakSection";
import { ForeignSection } from "../tools/ForeignSection";
import { InterruptedSection } from "../tools/InterruptedSection";
import { LeftoversSection } from "../tools/LeftoversSection";
import { RemotePlaySection } from "../tools/RemotePlaySection";

/** The tools tab (`#/tools`): collapsible sections for Flatpak apps, Remote Play, diagnostics, other tools' installs, leftovers and interrupted installs. */
export function ToolsPage() {
  const msg = useMessages();
  return (
    <div className="fgsa-tools-page" data-testid="page-page.tools">
      <h2 className="fgsa-tools-title">{msg("tools.page.title")}</h2>
      <FlatpakSection />
      <RemotePlaySection />
      <DiagnosticsSection />
      <ForeignSection />
      <LeftoversSection />
      <InterruptedSection />
    </div>
  );
}
