// The overlay card's rows from the payload the Rust side sends (`src-tauri/src/overlay.rs`).
// The payload is key-based: `kind` picks the sentence and `params` fills it in.

import type { LiveItem } from "@fgsa/ui";
import { lookupMessage, type MessageKey } from "../messages";
import type { Language } from "@fgsa/ui";

/** The concept of a row; the same words as `Concept` of `@fgsa/ui`. */
export type OverlayConcept = "fg" | "sr";

/** One row of the card. */
export interface OverlayLine {
  concept: OverlayConcept;
  result: "loaded" | "waiting" | "notLoaded";
  kind:
    | "mako_loaded"
    | "mako_waiting"
    | "mako_not_loaded"
    | "upscaler_loaded"
    | "upscaler_waiting"
    | "upscaler_not_loaded";
  params: Record<string, unknown>;
}

/** What the overlay window shows. */
export interface OverlayPayload {
  game: string;
  title: string;
  tone: "normal" | "warning";
  lines: OverlayLine[];
  seconds: number;
}

const FSR4: Record<string, string> = {
  exact: "FSR 4.1 Exact",
  lossy: "FSR 4.1 Lossy",
  lite: "FSR 4.1 Lite",
  lite_lossy: "FSR 4.1 Lite Lossy",
  native: "FSR 4.1 (AMD native)",
  valve_deck: "FSR 4.1 (Steam Deck)",
  amd_lite: "FSR 4.1 AMD Lite",
};

/** The upscaler's name from the backend's label (`ScalerUpscalerLabel`); product names are not translated. */
export function upscalerName(label: unknown): string | undefined {
  if (typeof label !== "object" || label === null) return undefined;
  const { kind, choice, version } = label as { kind?: unknown; choice?: unknown; version?: unknown };
  if (kind === "helix_sr") return typeof version === "string" && version ? `HelixSR ${version}` : "HelixSR";
  if (kind !== "fsr") return undefined;
  if (choice === "Fsr3") return "FSR 3";
  if (choice === "OptiHelix") return "HelixSR";
  if (typeof choice === "object" && choice !== null) {
    const variant = (choice as { Fsr4?: unknown }).Fsr4;
    if (typeof variant === "string") return FSR4[variant] ?? "FSR 4.1";
  }
  return undefined;
}

function number(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

/** How MAKO is running, from the `params` of a `mako_loaded` row. */
function makoText(params: Record<string, unknown>, say: (key: MessageKey, values?: Record<string, string | number>) => string): string {
  const max = number(params.max_multiplier);
  switch (params.mode) {
    case "fixed": {
      const multiplier = number(params.multiplier);
      return multiplier === undefined
        ? say("overlay.makoLoadedPlain")
        : say("overlay.makoLoaded", { detail: say("overlay.mode.fixed", { multiplier }) });
    }
    case "adaptive": {
      const target = number(params.target_fps);
      return target === undefined || max === undefined
        ? say("overlay.makoLoadedPlain")
        : say("overlay.makoLoaded", { detail: say("overlay.mode.adaptive", { target, max }) });
    }
    case "adaptive_refresh":
      return max === undefined
        ? say("overlay.makoLoadedPlain")
        : say("overlay.makoLoaded", { detail: say("overlay.mode.adaptiveRefresh", { max }) });
    case "inactive":
      return say("overlay.makoScalingOnly");
    default:
      return say("overlay.makoLoadedPlain");
  }
}

/** The rows of the card as `LiveItem`s of `@fgsa/ui`, in the given language. */
export function overlayItems(payload: OverlayPayload, language: Language): LiveItem[] {
  const say = (key: MessageKey, values?: Record<string, string | number>) => lookupMessage(language, key, values) ?? key;
  return payload.lines.map((line): LiveItem => {
    const name = upscalerName(line.params.upscaler) ?? say("overlay.upscalerNameless");
    const select = typeof line.params.select === "string" ? (`overlay.select.${line.params.select}` as MessageKey) : undefined;
    const base = { concept: line.concept, result: line.result } as const;
    switch (line.kind) {
      case "mako_loaded":
        return { ...base, text: makoText(line.params, say) };
      case "mako_waiting":
        return { ...base, text: say("overlay.makoWaiting") };
      case "mako_not_loaded":
        return { ...base, text: say("overlay.makoDidNotLoad"), hint: say("overlay.hintMakoNotLoaded") };
      case "upscaler_loaded":
        return { ...base, text: say("overlay.upscalerLoaded", { name }) };
      case "upscaler_waiting": {
        const hint = select && lookupMessage(language, select) ? say(select) : undefined;
        return { ...base, text: say("overlay.upscalerWaiting", { name }), ...(hint ? { hint } : {}) };
      }
      case "upscaler_not_loaded":
        return { ...base, text: say("overlay.upscalerNotLoaded", { name }), hint: say("overlay.hintUpscalerNotLoaded") };
    }
  });
}
