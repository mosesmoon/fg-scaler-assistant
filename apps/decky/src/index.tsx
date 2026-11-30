// FG-Scaler Assistant for Decky Loader: frame generation (MAKO) and upscaling (FSR 4.1, FSR 3, HelixSR, ...)
// per game from the Quick Access menu. The work is done by `fgsa-backend`, which `main.py` runs; this
// file is what runs when Decky loads the plugin: the panel, and the parts that must work with the panel
// closed (the game-start toast, the task events, the first scan).

import { definePlugin, toaster } from "@decky/api";
import { staticClasses } from "@decky/ui";
import { Icon } from "@fgsa/ui";
import { makeMsg, steamLanguageStore } from "./i18n";
import { startWatching, stopWatching } from "./notify/startToast";
import { Panel } from "./panel/Panel";
import { languageFromSteam, readSteamLanguage, watchAppLifetime } from "./steam/steam";
import { ensureScanned } from "./store/scan";
import { ensureTaskEvents, setTaskNotifier, type TaskKind } from "./store/tasks";

function taskToast(kind: TaskKind, ok: boolean): { title: string; body: string } | null {
  const msg = makeMsg();
  switch (kind) {
    case "helixsr_build":
      return { title: msg("decky.toast.helixsr.title"), body: msg(ok ? "decky.toast.helixsr.done" : "decky.toast.helixsr.failed") };
    case "mako_install":
      return { title: msg("decky.toast.mako.title"), body: msg(ok ? "decky.toast.mako.done" : "decky.toast.mako.failed") };
    case "update_all":
      return { title: msg("decky.toast.updateAll.title"), body: msg(ok ? "decky.toast.updateAll.done" : "decky.toast.updateAll.failed") };
    default:
      return null;
  }
}

export default definePlugin(() => {
  void readSteamLanguage().then((name) => steamLanguageStore.set(languageFromSteam(name)));
  ensureTaskEvents();
  void ensureScanned();
  setTaskNotifier((kind, ok) => {
    const toast = taskToast(kind, ok);
    if (toast) toaster.toast({ title: toast.title, body: toast.body });
  });

  const stopLifetime = watchAppLifetime(({ appId, running }) => {
    if (running) void startWatching(appId, (toast) => toaster.toast({ title: toast.title, body: toast.body }));
    else stopWatching(appId);
  });

  return {
    name: "FG-Scaler Assistant",
    titleView: <div className={staticClasses.Title}>FG-Scaler</div>,
    content: <Panel />,
    icon: <Icon name="fg" />,
    onDismount() {
      stopLifetime();
      setTaskNotifier(null);
    },
  };
});
