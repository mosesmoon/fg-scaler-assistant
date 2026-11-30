// The refusals of the tools page in words. The backend's `error.*` texts of these codes are not in
// the shared dictionaries yet, and the cases the design names (stream running, managed by a Decky
// plugin, Steam replaced the client) need a "what to do" sentence, so the page words them itself.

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

/** Turns an error of the tools page into text; other errors read as the shell's `error.*` text. */
export function toolErrorText(error: unknown, msg: MessageFunction, fallback: (error: unknown) => string): string {
  if (api.isErrorCode(error, "remote_play_failed")) {
    const params = error.params as { reason: string; pids?: number[]; plugin?: string; unsupported?: string };
    const reason = REMOTE_PLAY_REASONS.has(params.reason) ? params.reason : "other";
    return msg(`tools.error.remotePlay.${reason}`, {
      count: params.pids?.length ?? 0,
      plugin: pluginName(params.plugin, msg),
      why: params.unsupported ? msg(`tools.remotePlay.unsupported.${params.unsupported}`) : "",
      reason: params.reason,
    });
  }
  if (api.isErrorCode(error, "flatpak_failed")) {
    const params = error.params as { reason: string };
    const reason = FLATPAK_REASONS.has(params.reason) ? params.reason : "other";
    return msg(`tools.error.flatpak.${reason}`, { reason: params.reason });
  }
  if (api.isErrorCode(error, "flatpak_missing")) return msg("tools.error.flatpakMissing");
  if (api.isErrorCode(error, "no_matching_flatpak_bundle")) {
    const params = error.params as { installed: string; pinned: string };
    return msg("tools.error.noBundle", { installed: params.installed, pinned: params.pinned });
  }
  if (api.isErrorCode(error, "no_flatpak_record")) return msg("tools.error.noFlatpakRecord");
  if (api.isErrorCode(error, "no_remote_play_record")) return msg("tools.error.noRemotePlayRecord");
  if (api.isErrorCode(error, "diagnostics_failed")) {
    const params = error.params as { reason: string };
    const reason = DIAGNOSTICS_REASONS.has(params.reason) ? params.reason : "other";
    return msg(`tools.error.diagnostics.${reason}`, { reason: params.reason });
  }
  if (api.isErrorCode(error, "lossless_scaling_not_found")) return msg("tools.error.losslessNotFound");
  return fallback(error);
}

/** `const text = useToolError(); text(error)`. */
export function useToolError(): (error: unknown) => string {
  const msg = useMessages();
  const fallback = useErrorMessage();
  return (error) => toolErrorText(error, msg, fallback);
}
