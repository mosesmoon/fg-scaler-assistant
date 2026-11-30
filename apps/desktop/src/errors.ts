// Turning an error the backend sent into words. The texts of every `error.<code>` are in
// `@fgsa/ui` (shared with the Decky plugin); a screen adds its own wording only where it is
// deliberately more specific (see `upscale/errors.ts`).

import { useCallback } from "react";
import { api, backendLabel, componentLabel, useI18n, type Language, type Params, type Translator } from "@fgsa/ui";
import { lookupMessage } from "./messages";

type TranslatorLike = Pick<Translator, "td" | "has" | "language">;

/**
 * Placeholder values from an error's `params`: scalars as they are (a launcher, a backend id and a
 * component key as their names), lists joined, objects left out.
 */
export function errorParams(params: Record<string, unknown>, i18n: TranslatorLike): Record<string, string | number | boolean> {
  const flat: Record<string, string | number | boolean> = {};
  for (const [key, value] of Object.entries(params)) {
    if (typeof value === "string") {
      if (key === "launcher" && i18n.has(`launcher.${value}`)) flat[key] = i18n.td(`launcher.${value}`);
      else if (key === "backend") flat[key] = backendLabel(i18n.td, i18n.has, value);
      else if (key === "component") flat[key] = componentLabel(i18n.td, i18n.has, value);
      else flat[key] = value;
    } else if (typeof value === "number" || typeof value === "boolean") {
      flat[key] = value;
    } else if (Array.isArray(value) && value.every((item) => typeof item === "string" || typeof item === "number")) {
      flat[key] = value.join(", ");
    }
  }
  return flat;
}

/**
 * The text for an error: the translation of its `message_key` with its `params` as placeholders,
 * from the shared dictionary first, then the app's own files; an error with no translation
 * anywhere reads "Something went wrong (<code>)", so the code is never lost. Accepts an
 * `RpcCallError`, a bare `RpcError` and anything else a call may reject with.
 */
export function errorMessage(error: unknown, i18n: TranslatorLike): string {
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  const language: Language = i18n.language;
  // Steam has to close but cannot be closed from here (the backend's "Steam cannot be closed"
  // mode): never suggest closing it; say what the Decky plugin says instead.
  if (rpc.code === "steam_must_close" && (rpc.params as { can_close?: boolean }).can_close === false) {
    return lookupMessage(language, "confirm.steam.cannotClose") ?? i18n.td(rpc.message_key);
  }
  const params = errorParams(rpc.params, i18n) satisfies Params;
  if (i18n.has(rpc.message_key)) return i18n.td(rpc.message_key, params);
  return lookupMessage(language, rpc.message_key, params) ?? i18n.td("error.fallback", { code: rpc.code });
}

/** `const message = useErrorMessage(); message(error)`: an error as text in the current language. */
export function useErrorMessage(): (error: unknown) => string {
  const i18n = useI18n();
  return useCallback((error: unknown) => errorMessage(error, i18n), [i18n]);
}
