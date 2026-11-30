// Turning an error the backend sent into words.

import { useCallback } from "react";
import { api, useI18n, type Language, type Params, type Translator } from "@fgsa/ui";
import { lookupMessage } from "./messages";

type TranslatorLike = Pick<Translator, "td" | "has" | "language">;

/** Placeholder values from an error's `params`: scalars as they are, lists joined, objects left out. */
function flatten(params: Record<string, unknown>, i18n: TranslatorLike): Record<string, string | number | boolean> {
  const flat: Record<string, string | number | boolean> = {};
  for (const [key, value] of Object.entries(params)) {
    if (typeof value === "string") {
      // `launcher: "heroic"` reads as the launcher's name.
      const named = key === "launcher" && i18n.has(`launcher.${value}`) ? i18n.td(`launcher.${value}`) : value;
      flat[key] = named;
    } else if (typeof value === "number" || typeof value === "boolean") {
      flat[key] = value;
    } else if (Array.isArray(value) && value.every((item) => typeof item === "string" || typeof item === "number")) {
      flat[key] = value.join(", ");
    }
  }
  return flat;
}

/**
 * The text for an error: the translation of its `message_key` with its `params` as placeholders.
 * The shared dictionary is tried first, then the shell's own `error.*` fallbacks; an error with no
 * translation anywhere reads "Something went wrong (<code>)", so the code is never lost.
 * Accepts an `RpcCallError`, a bare `RpcError` and anything else a call may reject with.
 */
export function errorMessage(error: unknown, i18n: TranslatorLike): string {
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  const params = flatten(rpc.params, i18n) satisfies Params;
  if (i18n.has(rpc.message_key)) return i18n.td(rpc.message_key, params);
  const language: Language = i18n.language;
  return (
    lookupMessage(language, rpc.message_key, params) ??
    lookupMessage(language, "error.fallback", { code: rpc.code }) ??
    rpc.code
  );
}

/** `const message = useErrorMessage(); message(error)`: an error as text in the current language. */
export function useErrorMessage(): (error: unknown) => string {
  const i18n = useI18n();
  return useCallback((error: unknown) => errorMessage(error, i18n), [i18n]);
}
