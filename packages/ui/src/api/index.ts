// The backend RPC client: `import { api } from "@fgsa/ui"` then `api.createClient(transport)`.

export * from "./client";
export { createLineTransport, type LineTransport } from "./jsonrpc";
export { methodInfo, type MethodInfo } from "./methods.generated";
export { LOG_KEYS, PROGRESS_KEYS, type LogKey, type ProgressKey } from "./message-keys.generated";
export type * from "./runtime-types";
export { FG_SHADERS_MIN_GENERATION, fgShadersAction, fgShadersAvailable, fgShadersText, type FgShadersGate } from "./fg-shaders";

// Types of the generated bindings that the methods use are re-exported from here so apps do not
// reach into `generated/` for the common ones.
export type { GameDto } from "../generated/GameDto";
export type { GameFilter } from "../generated/GameFilter";
export type { GameId } from "../generated/GameId";
export type { ScanSummaryDto } from "../generated/ScanSummaryDto";
export type { SettingsDto } from "../generated/SettingsDto";
export type { Confirmation } from "../generated/Confirmation";
export type { ChoicePlan } from "../generated/ChoicePlan";
export type { ApplyResult } from "../generated/ApplyResult";
