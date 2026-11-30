import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";
import { setClient, setPythonCall } from "../backend/client";
import { languagePreferenceStore, steamLanguageStore } from "../i18n";
import { resetChoice } from "../selection";
import { tabStore } from "../panel/Panel";
import { resetScan } from "../store/scan";
import { resetTasks, setTaskNotifier, stopTaskEvents } from "../store/tasks";
import { resetDeckyApi } from "./fake-decky-api";
import { resetRouter } from "./fake-decky-ui";

beforeEach(() => {
  try {
    localStorage.clear();
  } catch {
    // jsdom without storage
  }
  languagePreferenceStore.set("en");
  steamLanguageStore.set("en");
});

afterEach(() => {
  cleanup();
  for (const node of Array.from(document.querySelectorAll("[data-modal]"))) node.remove();
  stopTaskEvents();
  resetTasks();
  resetScan();
  resetChoice();
  resetRouter();
  resetDeckyApi();
  setTaskNotifier(null);
  setClient(null);
  setPythonCall(null);
  tabStore.set("games");
  delete (globalThis as { SteamClient?: unknown }).SteamClient;
});
