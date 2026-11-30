// What the page knows about each component of the store besides the numbers the backend sends:
// its name, purpose, which group it belongs to and where it is downloaded from. Keys the table does
// not know are shown under their own key (a newer backend may list more).

import type { api } from "@fgsa/ui";

export type Group = "fg" | "sr";

export interface ComponentMeta {
  /** Message key of the display name (or the plain key for an unknown component). */
  name: string;
  /** Message key of the one-line purpose; empty for an unknown component. */
  desc: string;
  group: Group;
  /** Where it is downloaded from (the host and project, as the manifest lists it). */
  source: string;
  /** Message key of a hint tag ("for OptiScaler + HelixSR"). */
  hint?: string;
}

export type ComponentDto = api.ResultOf<"components.status">[number];

const FSR4_SOURCE = "github.com/zgauthier2000/fsr4-shader-performance-overrides";
const BLEEDING = "github.com/xXJSONDeruloXx/OptiScaler-Bleeding-Edge";

/** The four FSR 4 packs (store key suffixes). */
export const FSR4_PACKS = ["rx7000", "rx6000", "igpu-rdna3", "igpu-rdna2"] as const;
export type Fsr4Pack = (typeof FSR4_PACKS)[number];

const PACK_NAME: Record<Fsr4Pack, string> = {
  rx7000: "updates.pack.rx7000",
  rx6000: "updates.pack.rx6000",
  "igpu-rdna3": "updates.pack.igpuRdna3",
  "igpu-rdna2": "updates.pack.igpuRdna2",
};

/** The pack a store key names (`fsr4-rx7000`), or `null`. */
export function packOfKey(key: string): Fsr4Pack | null {
  const suffix = key.startsWith("fsr4-") ? key.slice(5) : null;
  return FSR4_PACKS.find((pack) => pack === suffix) ?? null;
}

/** The backend writes packs with an underscore (`igpu_rdna2`), the store keys with a hyphen. */
export function normalizePack(name: string | null | undefined): Fsr4Pack | null {
  if (!name) return null;
  const hyphen = name.replace(/_/g, "-");
  return FSR4_PACKS.find((pack) => pack === hyphen) ?? null;
}

const TABLE: Record<string, ComponentMeta> = {
  optiscaler: { name: "updates.comp.optiscaler.name", desc: "updates.comp.optiscaler.desc", group: "sr", source: "github.com/optiscaler/OptiScaler" },
  "fsr4-valve-deck": { name: "updates.comp.valveDeck.name", desc: "updates.comp.valveDeck.desc", group: "sr", source: BLEEDING },
  "optiscaler-nightly": { name: "updates.comp.nightly.name", desc: "updates.comp.nightly.desc", group: "sr", source: "github.com/optiscaler/OptiScaler-nightly" },
  optipatcher: { name: "updates.comp.optipatcher.name", desc: "updates.comp.optipatcher.desc", group: "sr", source: BLEEDING },
  "amd-fsr4-lite": { name: "updates.comp.amdLite.name", desc: "updates.comp.amdLite.desc", group: "sr", source: "amd.com" },
  "helixsr-legacy": {
    name: "updates.comp.helixLegacy.name",
    desc: "updates.comp.helixLegacy.desc",
    group: "sr",
    source: "github.com/lonewolf0622/HelixSR",
    hint: "updates.hint.helixLegacy",
  },
  "anr-fg": { name: "updates.comp.anr.name", desc: "updates.comp.anr.desc", group: "fg", source: "github.com/apex-compute/ANR" },
};

/** The order of the rows within the upscaling group. */
const ORDER = ["optiscaler", "fsr4-", "fsr4-valve-deck", "optiscaler-nightly", "optipatcher", "amd-fsr4-lite", "helixsr-legacy"];

export function orderOf(key: string): number {
  const exact = ORDER.indexOf(key);
  if (exact >= 0) return exact;
  return packOfKey(key) ? ORDER.indexOf("fsr4-") : ORDER.length;
}

/** Metadata of a store key. */
export function metaOf(key: string): ComponentMeta {
  const known = TABLE[key];
  if (known) return known;
  if (packOfKey(key)) return { name: "updates.comp.fsr4.name", desc: "updates.comp.fsr4.desc", group: "sr", source: FSR4_SOURCE };
  return { name: key, desc: "", group: "sr", source: "" };
}

/** Message key of the pack's name (`updates.pack.rx7000`). */
export function packNameKey(pack: Fsr4Pack): string {
  return PACK_NAME[pack];
}

/** The pack chosen for this PC: the settings' override, else the one that fits the main GPU. */
export function chosenPack(
  settings: Pick<api.SettingsDto, "fsr4_pack"> | null,
  gpu: api.ResultOf<"app.gpu"> | undefined,
): { pack: Fsr4Pack | null; reason: "settings" | "gpu" | "none" } {
  const override = settings && settings.fsr4_pack !== "auto" ? normalizePack(settings.fsr4_pack) : null;
  if (override) return { pack: override, reason: "settings" };
  const fitted = normalizePack(gpu?.main?.fsr4_pack);
  return fitted ? { pack: fitted, reason: "gpu" } : { pack: null, reason: "none" };
}

/** Components with a newer manifest version (the ones "Update all" downloads). */
export function updatable(components: ReadonlyArray<ComponentDto>): ComponentDto[] {
  return components.filter((component) => component.state === "update_available");
}

/** Sorted for display: upscaling group order, FSR 4 packs together. */
export function sorted(components: ReadonlyArray<ComponentDto>): ComponentDto[] {
  return [...components].sort((a, b) => orderOf(a.key) - orderOf(b.key));
}
