// The refusals of the tools page in words. Every code has its text in `@fgsa/ui`; the page words
// only the typed reasons of three codes itself, because the cases the design names (stream
// running, managed by a Decky plugin, Steam replaced the client, a Flatpak or diagnostics step)
// need a "what to do" sentence that the code alone cannot give.

import { api } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages, type MessageFunction } from "../messages";

const REMOTE_PLAY_REASONS = new Set([
  "stream_running",
  "managed_by_decky",
  "unsupported",
  "already_enabled",
  "existing_files",
  "client_changed",
  "client_ownership",
  "client_unavailable",
  "busy",
]);
const FLATPAK_REASONS = new Set(["command_failed", "unsupported_runtime", "unsupported_branch", "bundle_missing", "staging_not_empty", "app_mismatch", "extract", "io"]);
const DIAGNOSTICS_REASONS = new Set(["helper_missing", "timed_out", "helper_failed", "io"]);

/** The decky plugin's name for the sentence. */
export function pluginName(plugin: string | undefined, msg: MessageFunction): string {
  return msg(`tools.plugin.${plugin === "mako_decky" || plugin === "decky_multi_frame_gen" ? plugin : "unknown"}`);
}

/** Turns an error of the tools page into text; other errors read as the shared `error.*` text. */
export function toolErrorText(error: unknown, msg: MessageFunction, fallback: (error: unknown) => string): string {
  if (api.isErrorCode(error, "remote_play_failed")) {
    const params = error.params as { reason: string; pids?: number[]; plugin?: string; unsupported?: string };
    if (!REMOTE_PLAY_REASONS.has(params.reason)) return fallback(error);
    return msg(`tools.error.remotePlay.${params.reason}`, {
      count: params.pids?.length ?? 0,
      plugin: pluginName(params.plugin, msg),
      why: params.unsupported ? msg(`tools.remotePlay.unsupported.${params.unsupported}`) : "",
      reason: params.reason,
    });
  }
  if (api.isErrorCode(error, "flatpak_failed")) {
    const params = error.params as { reason: string };
    return FLATPAK_REASONS.has(params.reason) ? msg(`tools.error.flatpak.${params.reason}`) : fallback(error);
  }
  if (api.isErrorCode(error, "diagnostics_failed")) {
    const params = error.params as { reason: string };
    return DIAGNOSTICS_REASONS.has(params.reason) ? msg(`tools.error.diagnostics.${params.reason}`) : fallback(error);
  }
  return fallback(error);
}

/** `const text = useToolError(); text(error)`. */
export function useToolError(): (error: unknown) => string {
  const msg = useMessages();
  const fallback = useErrorMessage();
  return (error) => toolErrorText(error, msg, fallback);
}
