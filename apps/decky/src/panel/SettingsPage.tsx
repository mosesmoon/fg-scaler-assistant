// Page 4: game-start notification, language, FSR 4.1 build, Remote Play for MAKO, the HelixSR folder, the
// versions, and the list of what to do in the desktop app (UIUX 7.3).

import { ButtonItem, DropdownItem, PanelSection, PanelSectionRow, ToggleField } from "@decky/ui";
import { openFilePicker, type FileSelectionType } from "@decky/api";
import { ExplainBox, type api } from "@fgsa/ui";
import { useEffect, useState } from "react";
import { backendInfo, getClient, type BackendInfo } from "../backend/client";
import { showError } from "../flows/confirmations";
import { useRpc } from "../hooks/useRpc";
import { languagePreferenceStore, setLanguagePreference, useMsg, type LanguagePreference } from "../i18n";
import { useStore } from "../store/createStore";
import type { Fsr4Pack } from "../types";
import { ErrorNote, Note, useAction } from "./common";

declare const __FGSA_VERSION__: string;

const FSR4_PACKS: ReadonlyArray<Fsr4Pack> = ["auto", "rx7000", "rx6000", "igpu_rdna2", "igpu_rdna3", "native", "dgpu", "igpu"];
const LANGUAGES: ReadonlyArray<LanguagePreference> = ["steam", "zh-TW", "en"];

/** The version of this plugin build. */
export function pluginVersion(): string {
  return typeof __FGSA_VERSION__ === "string" ? __FGSA_VERSION__ : "";
}

export function SettingsPage() {
  const msg = useMsg();
  const { busy, run } = useAction();
  const settings = useRpc("settings.get", {});
  const gpu = useRpc("app.gpu", {});
  const remote = useRpc("remote_play.status", {}, { refetchOn: ["task_finished"] });
  const helix = useRpc("helixsr.status", {}, { refetchOn: ["task_finished"] });
  const language = useStore(languagePreferenceStore);
  const [info, setInfo] = useState<BackendInfo | null>(null);

  useEffect(() => {
    let alive = true;
    void backendInfo().then((result) => {
      if (alive) setInfo(result);
    });
    return () => {
      alive = false;
    };
  }, []);

  const set = (patch: api.ParamsOf<"settings.set">) =>
    run(async () => {
      try {
        await getClient().call("settings.set", patch);
      } catch (error) {
        await showError(error);
      }
      await settings.refetch();
    });

  const pickHelixFolder = () =>
    run(async () => {
      try {
        const start = helix.data?.folder ?? settings.data?.helixsr_folder ?? "/home";
        const picked = await openFilePicker(1 as FileSelectionType, start, false, true);
        const path = picked.realpath || picked.path;
        await getClient().call("helixsr.set_folder", { path });
      } catch (error) {
        // The picker rejects when it is closed without a choice; a backend error is shown.
        if (error instanceof Error && error.name === "RpcCallError") await showError(error);
        else if (typeof error === "object" && error !== null && "code" in error) await showError(error);
      }
      await helix.refetch();
      await settings.refetch();
    });

  const toggleRemotePlay = (on: boolean) =>
    run(async () => {
      try {
        if (on) await getClient().call("remote_play.enable");
        else await getClient().call("remote_play.disable");
      } catch (error) {
        await showError(error);
      }
      await remote.refetch();
    });

  const reapplyRemotePlay = () =>
    run(async () => {
      try {
        await getClient().call("remote_play.reapply");
      } catch (error) {
        await showError(error);
      }
      await remote.refetch();
    });

  const main = gpu.data?.main;
  const rp = remote.data;
  // Steam's newer streaming client (MAKO 5.5): the override can follow it, when this app made it.
  const rpReapply = Boolean(rp?.recorded && (rp.steam_updated || rp.newer_client));
  const rpOn = Boolean(rp?.installed);
  const rpBlocked = rp ? !rp.available && !rp.installed : false;

  return (
    <>
      <PanelSection>
        {settings.error && !settings.data ? <ErrorNote error={settings.error} onRetry={() => void settings.refetch()} /> : null}
        <PanelSectionRow>
          <ToggleField
            label={msg("decky.settings.notify")}
            description={msg("decky.settings.notifyHelp")}
            checked={settings.data?.overlay ?? true}
            disabled={busy || !settings.data}
            onChange={(on) => void set({ overlay: on })}
          />
        </PanelSectionRow>
        <PanelSectionRow>
          <DropdownItem
            label={msg("settings.language")}
            rgOptions={LANGUAGES.map((option) => ({ data: option, label: msg(`decky.language.${option}`) }))}
            selectedOption={language}
            onChange={(option) => setLanguagePreference(option.data as LanguagePreference)}
          />
        </PanelSectionRow>
        <PanelSectionRow>
          <DropdownItem
            label={msg("settings.fsr4Build")}
            description={main ? `${msg("tag.autoByGpu")}: ${main.name}` : undefined}
            disabled={busy || !settings.data}
            rgOptions={FSR4_PACKS.map((pack) => ({ data: pack, label: msg(`decky.fsr4pack.${pack}`) }))}
            selectedOption={settings.data?.fsr4_pack ?? "auto"}
            onChange={(option) => void set({ fsr4_pack: option.data as Fsr4Pack })}
          />
        </PanelSectionRow>
      </PanelSection>

      <PanelSection title={msg("decky.settings.remotePlay")}>
        {remote.error && !remote.data ? <ErrorNote error={remote.error} onRetry={() => void remote.refetch()} /> : null}
        {rp ? (
          <PanelSectionRow>
            <ToggleField
              label={msg("decky.settings.remotePlayLabel")}
              description={rpBlocked ? remotePlayReason(msg, rp) : msg("decky.settings.remotePlayHelp")}
              checked={rpOn}
              disabled={busy || rpBlocked || (rpOn && !rp.managed)}
              onChange={(on) => void toggleRemotePlay(on)}
            />
          </PanelSectionRow>
        ) : null}
        {rp?.conflict && !rpReapply ? <Note tone="warn">{msg("decky.settings.remotePlayConflict")}</Note> : null}
        {rpReapply ? (
          <>
            <Note tone="warn">{msg(rp?.steam_updated ? "decky.settings.remotePlaySteamUpdated" : "decky.settings.remotePlayNewerClient")}</Note>
            <PanelSectionRow>
              <ButtonItem layout="below" disabled={busy || (rp?.running.length ?? 0) > 0} onClick={() => void reapplyRemotePlay()}>
                {msg("decky.settings.remotePlayReapply")}
              </ButtonItem>
            </PanelSectionRow>
          </>
        ) : null}
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={busy} onClick={() => void pickHelixFolder()} description={helix.data?.folder ?? settings.data?.helixsr_folder ?? undefined}>
            {msg("settings.helixFolder")}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>

      <PanelSection>
        <PanelSectionRow>
          <ExplainBox icon="info">{msg("decky.settings.desktopOnly")}</ExplainBox>
        </PanelSectionRow>
        <Note>
          {`FG-Scaler Assistant ${pluginVersion()}`.trim()} ·{" "}
          {info?.ok ? msg("decky.settings.backendVersion", { version: info.version }) : msg("decky.settings.backendMissing")}
        </Note>
      </PanelSection>
    </>
  );
}

function remotePlayReason(msg: ReturnType<typeof useMsg>, status: { unsupported: string | null; conflict: boolean }): string {
  if (status.unsupported) return msg(`decky.remotePlay.${status.unsupported}`);
  if (status.conflict) return msg("decky.settings.remotePlayConflict");
  return msg("decky.settings.remotePlayHelp");
}
