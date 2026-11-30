// Names of backends and the typed reasons behind unavailable options, as text. Every string comes
// from the message files (`upscale.*` or `@fgsa/ui`); the tables keep the keys literal so a test
// can check that each one exists.

import type { api } from "@fgsa/ui";
import type { MessageFunction } from "../messages";
import type { AntiCheatVendor, BackendBlock, ForeignToolKind, GraphicsApi, HxFgBlock, HxUpscalerBlock, HxUpscalerName, IssueKind } from "./types";

/** The id of the "do not use" choice (the game's own upscaling). */
export const NONE = "none";
/** Ids of the two group parents of the list. */
export const FSR4_GROUP = "fsr4";
export const HELIXSR_GROUP = "helixsr";

/** FSR 4.1 variants in the order the design lists them. */
export const FSR4_ORDER = [
  "fsr4:lite_lossy",
  "fsr4:lite",
  "fsr4:exact",
  "fsr4:lossy",
  "fsr4:valve_deck",
  "fsr4:amd_lite",
  "fsr4:native",
] as const;

/** The ways of HelixSR in the order of the list. */
export const HELIXSR_ORDER = ["helixsr:scaler", "helixsr:direct", "helixsr:optiscaler", "helixsr:dlss"] as const;

/** The legacy ways: listed only when usable or in use. */
export const HELIXSR_LEGACY = new Set<string>(["helixsr:optiscaler", "helixsr:dlss"]);

const SHORT_KEYS: Record<string, string> = {
  "fsr4:lite_lossy": "upscale.sr.name.fsr4LiteLossy",
  "fsr4:lite": "upscale.sr.name.fsr4Lite",
  "fsr4:exact": "upscale.sr.name.fsr4Exact",
  "fsr4:lossy": "upscale.sr.name.fsr4Lossy",
  "fsr4:valve_deck": "upscale.sr.name.fsr4Deck",
  "fsr4:amd_lite": "upscale.sr.name.fsr4AmdLite",
  "fsr4:native": "upscale.sr.name.fsr4Native",
  fsr3: "upscale.sr.name.fsr3",
  opti_helix: "upscale.sr.name.optiHelix",
  "helixsr:scaler": "upscale.sr.name.helixScaler",
  "helixsr:direct": "upscale.sr.name.helixDirect",
  "helixsr:optiscaler": "upscale.sr.name.helixOptiScaler",
  "helixsr:dlss": "upscale.sr.name.helixDlss",
  anr_fg: "upscale.sr.name.anrFg",
  [FSR4_GROUP]: "upscale.sr.name.fsr4",
  [HELIXSR_GROUP]: "upscale.sr.name.helixsr",
};

/** The name of a backend as a sentence part: "FSR 4.1 Lite Lossy", "HelixSR Scaler", "ANR FG". */
export function backendName(msg: MessageFunction, id: string): string {
  if (id === NONE) return msg("upscale.none");
  const key = SHORT_KEYS[id];
  return key ? msg(key) : id;
}

const API_KEYS: Record<GraphicsApi, string> = {
  dx12: "upscale.api.dx12",
  dx11: "upscale.api.dx11",
  vulkan: "upscale.api.vulkan",
};

/** A graphics API as text. */
export function apiName(msg: MessageFunction, value: GraphicsApi): string {
  return msg(API_KEYS[value]);
}

const ANTI_CHEAT_KEYS: Record<AntiCheatVendor, string> = {
  easy_anti_cheat: "upscale.anticheat.easy_anti_cheat",
  battl_eye: "upscale.anticheat.battl_eye",
  game_guard: "upscale.anticheat.game_guard",
  xigncode3: "upscale.anticheat.xigncode3",
  equ8: "upscale.anticheat.equ8",
  anti_cheat_expert: "upscale.anticheat.anti_cheat_expert",
  ea_javelin: "upscale.anticheat.ea_javelin",
  punk_buster: "upscale.anticheat.punk_buster",
  denuvo_anti_cheat: "upscale.anticheat.denuvo_anti_cheat",
  mhyprot: "upscale.anticheat.mhyprot",
  net_ease: "upscale.anticheat.net_ease",
};

/** The vendors of an anti-cheat list as one text: "Easy Anti-Cheat, BattlEye". */
export function vendorList(msg: MessageFunction, vendors: ReadonlyArray<AntiCheatVendor>): string {
  return vendors.map((vendor) => msg(ANTI_CHEAT_KEYS[vendor])).join(", ");
}

const FOREIGN_KEYS: Record<ForeignToolKind, string> = {
  decky_framegen: "foreign.decky_framegen",
  helix_sr_manager: "foreign.helix_sr_manager",
  helix_sr_setup: "foreign.helix_sr_setup",
  decky_multi_frame_gen: "foreign.decky_multi_frame_gen",
  scaler_assistant: "foreign.scaler_assistant",
  unknown: "foreign.unknown",
};

/** The name of another tool (`@fgsa/ui` has them). */
export function foreignName(msg: MessageFunction, tool: ForeignToolKind): string {
  return msg(FOREIGN_KEYS[tool]);
}

/** What a reason points the user to, so the list can add a link. */
export type ReasonLink = "updates" | null;

/** An unavailable option's reason as text, and whether it comes with a link to the components page. */
export interface ReasonText {
  text: string;
  link: ReasonLink;
}

/** The typed reason of an unavailable option, translated. */
export function reasonOf(msg: MessageFunction, block: BackendBlock, gameApi: GraphicsApi | null): ReasonText {
  const plain = (text: string): ReasonText => ({ text, link: null });
  switch (block.kind) {
    case "game_unavailable":
      return plain(msg("upscaleBlock.game_unavailable"));
    case "folder_unknown":
      return plain(msg("upscaleBlock.folder_unknown"));
    case "native_linux":
      return plain(msg("upscaleBlock.native_linux"));
    case "no_executable":
      return plain(msg("upscaleBlock.no_executable"));
    case "wrong_api": {
      const needs = block.needs.map((value) => apiName(msg, value)).join(" / ");
      const current = block.game ?? gameApi;
      return plain(
        current ? msg("reason.needsApi", { api: needs, current: apiName(msg, current) }) : msg("upscale.reason.needsApiOnly", { api: needs }),
      );
    }
    case "no_upscaler_to_take_over":
      return plain(msg("reason.noUpscalerInGame"));
    case "no_fsr31":
      return plain(msg("upscale.reason.noFsr31"));
    case "no_dlss_frame_generation":
      return plain(msg("reason.noDlssFg"));
    case "gpu_not_supported":
      switch (block.why) {
        case "rdna1_no_fsr4":
          return plain(msg("reason.rdna1"));
        case "rdna4_uses_amd_native":
          return plain(msg("upscale.reason.rdna4UsesNative"));
        case "needs_rdna4":
          return plain(msg("reason.gpuUnsupported"));
        case "needs_rdna2":
          return plain(msg("upscale.reason.needsRdna2"));
        case "needs_amd_gpu":
          return plain(msg("upscale.reason.needsAmdGpu"));
      }
      return plain(msg("reason.gpuUnsupported"));
    case "needs_helix_sr":
      return { text: msg("upscale.reason.needsHelixSr"), link: "updates" };
    case "needs_helix_sr_legacy":
      return { text: msg("upscale.reason.needsHelixSrLegacy"), link: "updates" };
    case "needs_helix_sr_build":
      return { text: msg("reason.needsBuild"), link: "updates" };
    case "helix_sr_way_missing":
      return plain(msg("upscale.reason.helixWayMissing"));
    case "dlss_needs_nvidia":
      return plain(msg("upscale.reason.dlssNeedsNvidia"));
    case "hidden_by_compat": {
      const note = block.notes_key ? msg(block.notes_key) : null;
      return plain(note && note !== block.notes_key ? msg("reason.knownBad", { note }) : msg("upscale.reason.hiddenByCompat"));
    }
    case "foreign_install":
      return plain(msg("upscale.reason.foreignInstall", { tool: foreignName(msg, block.tool) }));
  }
}

const HX_BLOCK_KEYS: Record<HxFgBlock, string> = {
  no_folder: "upscale.hxfg.block.no_folder",
  not_installed: "upscale.hxfg.block.not_installed",
  no_dlss_frame_gen: "upscale.hxfg.block.no_dlss_frame_gen",
  not_built: "upscale.hxfg.block.not_built",
  files_missing: "upscale.hxfg.block.files_missing",
};

/** Why HelixSR's frame generation cannot be switched. */
export function hxBlockText(msg: MessageFunction, block: HxFgBlock): string {
  return msg(HX_BLOCK_KEYS[block]);
}

const HX_UPSCALER_KEYS: Record<HxUpscalerName, string> = {
  dlss_e: "upscale.hxup.dlss_e",
  dlss_k: "upscale.hxup.dlss_k",
  fsr4: "upscale.hxup.fsr4",
  fsr4_full: "upscale.hxup.fsr4_full",
};

/** The name of a HelixSR Scaler upscaler. */
export function hxUpscalerName(msg: MessageFunction, name: HxUpscalerName): string {
  return msg(HX_UPSCALER_KEYS[name]);
}

const HX_UPSCALER_BLOCK_KEYS: Record<HxUpscalerBlock, string> = {
  preset_k_not_built: "upscale.hxup.block.preset_k_not_built",
  full_missing: "upscale.hxup.block.full_missing",
  full_needs_dx12: "upscale.hxup.block.full_needs_dx12",
  full_gpu: "upscale.hxup.block.full_gpu",
};

/** Why a HelixSR Scaler upscaler cannot be picked. */
export function hxUpscalerBlockText(msg: MessageFunction, block: HxUpscalerBlock): string {
  return msg(HX_UPSCALER_BLOCK_KEYS[block]);
}

const ISSUE_KEYS: Record<IssueKind, string> = {
  files_replaced: "issue.files_replaced",
  game_updated: "issue.game_updated",
  no_backup: "issue.no_backup",
  outdated: "issue.outdated",
  launch_option_missing: "issue.launch_option_missing",
};

/** A problem of an install (`@fgsa/ui` has the texts). */
export function issueText(msg: MessageFunction, issue: IssueKind): string {
  return msg(ISSUE_KEYS[issue]);
}
