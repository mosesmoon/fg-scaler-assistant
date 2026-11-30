// What the first-run guide offers: from the MAKO status, the component list, the GPU and the
// settings, decide which items exist, which are already there and which are ticked at the start.

import type { api } from "@fgsa/ui";
import { chosenPack, packNameKey, type ComponentDto } from "./catalog";
import { formatSize, sumBytes } from "./format";
import type { ConsentItem } from "./DownloadConsent";
import type { MessageFunction } from "../messages";
import { consentItem } from "./useComponentRows";

export type ItemId = "mako" | "fsr" | "amd-lite" | "anr-fg";

/** Why an item cannot be installed from the guide, or why nothing is needed. */
export type ItemState =
  /** Something to download or install. */
  | "todo"
  /** Already there: shown as done. */
  | "done"
  /** Cannot be offered (managed elsewhere, no build in the list, ...). */
  | "unavailable";

export interface PlanItem {
  id: ItemId;
  concept: "fg" | "sr";
  state: ItemState;
  /** `mako`: what installing means. */
  mako?: "install" | "update";
  /** Store keys downloaded for it (`components.download`); empty for MAKO (`mako.install`). */
  keys: string[];
  /** Size in bytes of what is still missing (0: not known beforehand). */
  bytes: number;
  recommended: boolean;
  experimental: boolean;
  /** Ticked when the guide opens. */
  preselected: boolean;
  /** Message key of the note shown for `done` / `unavailable`. */
  noteKey: string | null;
  /** Params of the name and the note. */
  params: Record<string, string>;
  /** The AMD software licence applies. */
  amdLicense: boolean;
}

export interface PlanInput {
  mako: api.ResultOf<"mako.status"> | undefined;
  components: ReadonlyArray<ComponentDto> | undefined;
  gpu: api.ResultOf<"app.gpu"> | undefined;
  settings: api.SettingsDto | null;
  msg: MessageFunction;
}

function makoItem(mako: api.ResultOf<"mako.status">, size: number): PlanItem {
  const base: PlanItem = { id: "mako", concept: "fg", state: "todo", keys: [], bytes: size, recommended: true, experimental: false, preselected: false, noteKey: null, params: {}, amdLicense: false };
  const { policy, update } = mako;
  switch (policy.kind) {
    case "can_install":
      if (update.kind === "not_installed" && !update.can_install) return { ...base, state: "unavailable", bytes: 0, noteKey: "firstrun.mako.noBuild" };
      return { ...base, mako: "install", preselected: true };
    case "can_update":
      if (update.kind === "update_available") return { ...base, mako: "update", preselected: true };
      return { ...base, state: "done", bytes: 0, noteKey: "firstrun.mako.installed", params: { version: mako.version ?? "" } };
    case "managed_by_system_package":
      return { ...base, state: "done", bytes: 0, noteKey: "firstrun.mako.system", params: { version: policy.version ?? "" } };
    case "managed_by_decky":
      return { ...base, state: "done", bytes: 0, noteKey: "firstrun.mako.decky", params: { plugin: policy.plugin } };
    case "conflict":
      return { ...base, state: "unavailable", bytes: 0, noteKey: "firstrun.mako.conflict", params: { plugin: policy.plugin } };
    case "unknown_owner":
      return { ...base, state: "unavailable", bytes: 0, noteKey: "firstrun.mako.unknownOwner" };
  }
}

/** The items of the download step, in display order. Missing data (not loaded yet) gives fewer items. */
export function planItems({ mako, components, gpu, settings, msg }: PlanInput): PlanItem[] {
  const items: PlanItem[] = [];
  const list = components ?? [];
  const byKey = new Map(list.map((component) => [component.key, component] as const));
  if (mako) items.push(makoItem(mako, mako.download_size ?? byKey.get("mako-renderer")?.size ?? 0));

  const pack = chosenPack(settings, gpu).pack;
  const fsrKeys = ["optiscaler", ...(pack ? [`fsr4-${pack}`] : [])].filter((key) => byKey.has(key));
  if (fsrKeys.length > 0) {
    const missing = fsrKeys.map((key) => byKey.get(key)).filter((component): component is ComponentDto => component !== undefined && component.state !== "ready");
    items.push({
      id: "fsr",
      concept: "sr",
      state: missing.length === 0 ? "done" : "todo",
      keys: missing.map((component) => component.key),
      bytes: sumBytes(missing.map((component) => component.size)),
      recommended: true,
      experimental: false,
      preselected: missing.length > 0,
      noteKey: missing.length === 0 ? "firstrun.fsr.ready" : null,
      params: { pack: pack ? `· ${msg(packNameKey(pack))}` : "" },
      amdLicense: false,
    });
  }

  for (const [id, key, experimental] of [["amd-lite", "amd-fsr4-lite", false], ["anr-fg", "anr-fg", true]] as const) {
    const component = byKey.get(key);
    if (!component) continue;
    const ready = component.state === "ready";
    items.push({
      id,
      concept: id === "anr-fg" ? "fg" : "sr",
      state: ready ? "done" : "todo",
      keys: ready ? [] : [key],
      bytes: ready ? 0 : component.size,
      recommended: false,
      experimental,
      preselected: false,
      noteKey: ready ? "firstrun.optional.ready" : null,
      params: {},
      amdLicense: id === "amd-lite",
    });
  }
  return items;
}

/** The rows of the consent table for the selected items. */
export function consentRows(items: ReadonlyArray<PlanItem>, components: ReadonlyArray<ComponentDto>, msg: MessageFunction): ConsentItem[] {
  const rows: ConsentItem[] = [];
  for (const item of items) {
    if (item.id === "mako") {
      rows.push({ key: "mako-renderer", name: msg("updates.comp.mako.name"), source: "github.com/eugeniosegala/MAKO", bytes: item.bytes });
      continue;
    }
    for (const key of item.keys) {
      const component = components.find((candidate) => candidate.key === key);
      if (component) rows.push(consentItem(component, msg));
    }
  }
  return rows;
}

/** `92 MB`-style total of the selected items; `null` when no size is known. */
export function totalSize(items: ReadonlyArray<PlanItem>): string | null {
  return formatSize(sumBytes(items.map((item) => item.bytes)));
}
