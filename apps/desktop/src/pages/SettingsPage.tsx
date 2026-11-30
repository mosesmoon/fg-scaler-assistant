import { useMessages } from "../messages";
import { AppearanceCard, Fsr4Card, HelixCard, OverlayCard, UnavailableCard } from "../tools/SettingsCards";
import { DataAboutCard, LaunchersCard, LosslessCard } from "../tools/SettingsMore";

/** The settings tab (`#/settings`): language and theme, overlay, FSR 4 pack, HelixSR folder, unavailable options, Lossless Scaling, launchers, data and about. */
export function SettingsPage() {
  const msg = useMessages();
  return (
    <div className="fgsa-tools-page" data-testid="page-page.settings">
      <h2 className="fgsa-tools-title">{msg("settings.page.title")}</h2>
      <AppearanceCard />
      <OverlayCard />
      <Fsr4Card />
      <HelixCard />
      <UnavailableCard />
      <LosslessCard />
      <LaunchersCard />
      <DataAboutCard />
    </div>
  );
}
