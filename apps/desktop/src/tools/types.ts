// Names for the backend types these pages use, derived from the typed methods (the api package
// re-exports only the common DTOs).

import type { api } from "@fgsa/ui";

export type FlatpakAppDto = api.ResultOf<"flatpak.status">["apps"][number];
export type FlatpakUndoReport = api.ResultOf<"flatpak.undo">;
export type RemotePlayDto = api.ResultOf<"remote_play.status">;
export type RemotePlayEnabled = api.ResultOf<"remote_play.enable">;
export type RemotePlayDisabled = api.ResultOf<"remote_play.disable">;
export type RemotePlayReapplied = api.ResultOf<"remote_play.reapply">;
export type DiagnosticsDto = api.ResultOf<"diagnostics.run">;
export type DiagnosticFinding = DiagnosticsDto["findings"][number];
export type TakeoverResult = api.ResultOf<"tools.takeover">;
export type ForeignSummary = api.GameDto["foreign"][number];
export type LeftoverDto = api.ResultOf<"tools.leftovers">[number];
export type LeftoverRemoval = api.ResultOf<"tools.remove_leftovers">;
export type LosslessScalingStatus = api.ResultOf<"lossless.status">;
export type MigrationReport = NonNullable<api.ResultOf<"app.migration">>;
export type LauncherStatusDto = api.ResultOf<"launch.launchers">[number];
export type GpuView = api.ResultOf<"app.gpu">["gpus"][number];
export type HelixSrStatus = api.ResultOf<"helixsr.status">;
