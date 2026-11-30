// Types of the backend that `@fgsa/ui`'s `api` namespace does not re-export, derived from the
// methods that carry them (so they stay in step with the generated bindings).

import type { api } from "@fgsa/ui";

export type UpscaleInfo = api.ResultOf<"scaler.info">;
export type BackendOption = api.ResultOf<"scaler.options">[number];
export type BackendBlock = Extract<BackendOption["availability"], { kind: "unavailable" }>["reason"];
export type GraphicsApi = NonNullable<api.GameDto["api"]>;
export type AntiCheatVendor = api.GameDto["anti_cheat"][number];
export type ForeignToolKind = Extract<BackendBlock, { kind: "foreign_install" }>["tool"];
export type IssueKind = UpscaleInfo["issues"][number];
export type HxUpscalerName = NonNullable<UpscaleInfo["hx_upscaler"]>;
export type HxUpscalerBlock = NonNullable<UpscaleInfo["hx_upscalers"][number]["block"]>;
export type AnrModelSize = NonNullable<api.ResultOf<"scaler.anr_model_size">>;
export type HxFrameGenDto = api.ResultOf<"scaler.hx_frame_generation">;
export type HxFgBlock = NonNullable<HxFrameGenDto["block"]>;
export type HxFgSetting = HxFrameGenDto["settings"][number];
export type HxFgConfig = NonNullable<HxFrameGenDto["config"]>;
export type ComboWarning = NonNullable<api.ResultOf<"scaler.hx_set_frame_generation">>;
export type HxFgCarryOver = NonNullable<api.ApplyResult["frame_generation"]>;
export type LaunchFailure = NonNullable<api.ChoicePlan["launch_failure"]>;
export type PlanStep = api.ChoicePlan["steps"][number];
export type OptiNameReason = Extract<PlanStep, { kind: "opti_scaler_name" }>["name"]["reason"];
export type LauncherGroup = Extract<api.Confirmation, { kind: "close_launcher" }>["launcher"];
export type HxDownloads = NonNullable<Extract<api.Confirmation, { kind: "third_party_downloads" }>["downloads"]>;
export type MakoStatus = api.ResultOf<"mako.status">;
export type MakoPolicy = MakoStatus["policy"];
export type MakoWarning = api.ResultOf<"mako.enable">["warnings"][number];
