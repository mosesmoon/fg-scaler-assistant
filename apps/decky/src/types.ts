// Names for the backend types the panel uses. `@fgsa/ui` exports the client and a few types; the rest
// are taken from the method table (`api.ResultOf<"method">`), so nothing here can drift from the
// generated bindings.

import type { api } from "@fgsa/ui";

export type GameId = api.GameId;
export type GameDto = api.GameDto;
export type BackendOption = api.ResultOf<"scaler.options">[number];
export type BackendId = BackendOption["id"];
export type BackendBlock = Extract<BackendOption["availability"], { kind: "unavailable" }>["reason"];
export type ChoicePlan = api.ChoicePlan;
export type PlanStep = ChoicePlan["steps"][number];
export type Confirmation = api.Confirmation;
export type ApplyResult = api.ApplyResult;
export type IssueKind = GameDto["issues"][number];
export type FgSlot = GameDto["frame_generation"];
export type FgSummary = Extract<FgSlot, { kind: "mako" }>["summary"];
export type UpscaleSlot = GameDto["upscaling"];
export type ForeignToolKind = Extract<UpscaleSlot, { kind: "foreign" }>["tool"];
export type ComponentDto = api.ResultOf<"components.status">[number];
export type ComponentNeed = Extract<Confirmation, { kind: "download" }>["components"][number];
export type MakoStatus = api.ResultOf<"mako.status">;
export type MakoSettingsView = api.ResultOf<"mako.settings">;
export type MakoValues = MakoSettingsView["values"];
export type MakoSettingValue = MakoValues[string];
export type PowerSet = MakoSettingsView["power_set"];
export type ShadersView = api.ResultOf<"mako.shaders">;
export type HelixSrStatus = api.ResultOf<"helixsr.status">;
export type RemotePlayStatus = api.ResultOf<"remote_play.status">;
export type RuntimePoll = api.ResultOf<"runtime.poll">;
export type Settings = api.SettingsDto;
export type Fsr4Pack = Settings["fsr4_pack"];
export type LauncherStatus = api.ResultOf<"launch.launchers">[number];
export type MakoSection = MakoSettingsView["sections"][number];
export type MakoField = MakoSection["fields"][number];
export type HxDownloads = NonNullable<Extract<Confirmation, { kind: "third_party_downloads" }>["downloads"]>;
export type MakoRuntimeView = RuntimePoll["mako"][number];
export type ScalerRuntimeView = RuntimePoll["upscaler"][number];
