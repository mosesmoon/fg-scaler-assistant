import type { HTMLAttributes } from "react";
import { useI18n, type TranslationKey } from "../i18n";
import type { IconName } from "./Icon";
import { StatusChip, type ChipTone } from "./StatusChip";

/** Every status a card or a component row can show. Each has its own icon, text and border style. */
export const statusKinds = [
  "notSetUp",
  "setUp",
  "running",
  "updateAvailable",
  "needsRepair",
  "foreignInstall",
  "working",
  "libraryOffline",
  "noProfile",
  "profileOnly",
  "unavailable",
  "upToDate",
  "notDownloaded",
  "downloading",
  "building",
  "ready",
  "managedBySystem",
  "offline",
  "verifyFailed",
  "upstreamNewer",
] as const;

export type StatusKind = (typeof statusKinds)[number];

interface StatusSpec {
  icon: IconName;
  tone: ChipTone;
  dashed?: boolean;
  live?: boolean;
  key: TranslationKey;
}

/** icon + tone + text per status (UIUX 4.3 / 4.7): never colour alone. */
export const statusSpecs: Readonly<Record<StatusKind, StatusSpec>> = {
  notSetUp: { icon: "circle", tone: "idle", dashed: true, key: "status.notSetUp" },
  setUp: { icon: "check", tone: "ok", key: "status.setUp" },
  running: { icon: "play", tone: "ok", live: true, key: "status.running" },
  updateAvailable: { icon: "up", tone: "warn", key: "status.updateAvailable" },
  needsRepair: { icon: "warn", tone: "danger", dashed: true, key: "status.needsRepair" },
  foreignInstall: { icon: "swap", tone: "info", key: "status.foreignInstall" },
  working: { icon: "clock", tone: "sr", key: "status.working" },
  libraryOffline: { icon: "ban", tone: "idle", key: "status.libraryOffline" },
  noProfile: { icon: "warn", tone: "warn", key: "status.noProfile" },
  profileOnly: { icon: "folder", tone: "idle", dashed: true, key: "status.profileOnly" },
  unavailable: { icon: "ban", tone: "idle", dashed: true, key: "status.unavailable" },
  upToDate: { icon: "check-c", tone: "ok", key: "status.upToDate" },
  notDownloaded: { icon: "download", tone: "idle", dashed: true, key: "status.notDownloaded" },
  downloading: { icon: "download", tone: "sr", key: "status.downloading" },
  building: { icon: "tool", tone: "sr", key: "status.building" },
  ready: { icon: "box", tone: "ok", key: "status.ready" },
  managedBySystem: { icon: "lock", tone: "info", key: "status.managedBySystem" },
  offline: { icon: "globe", tone: "idle", key: "status.offline" },
  verifyFailed: { icon: "x", tone: "danger", key: "status.verifyFailed" },
  upstreamNewer: { icon: "info", tone: "info", key: "status.upstreamNewer" },
};

export interface StatusPillProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  status: StatusKind;
  /** `foreignInstall`: name of the other tool. */
  tool?: string;
  /** `working`: the operation text ("Installing"); `percent` is optional. */
  operation?: string;
  /** `working`, `downloading`: 0 to 100. */
  percent?: number;
  /** `upstreamNewer`: the upstream version. */
  version?: string;
  /** Replaces the text (the icon and tone stay). */
  label?: string;
}

/**
 * The status label of a card or component row: an icon and a text for every status (and a dashed, solid or
 * pulsing shape), so no status is told apart by colour alone.
 */
export function StatusPill({ status, tool, operation, percent, version, label, ...rest }: StatusPillProps) {
  const { t } = useI18n();
  const spec = statusSpecs[status];
  let text = label;
  if (text === undefined) {
    if (status === "working") {
      text =
        percent === undefined
          ? t("status.workingNoPercent", { operation: operation ?? "" })
          : t("status.working", { operation: operation ?? "", percent: Math.round(percent) });
    } else {
      text = t(spec.key, { tool: tool ?? "", percent: Math.round(percent ?? 0), version: version ?? "" });
    }
  }
  return (
    <StatusChip {...rest} tone={spec.tone} icon={spec.icon} live={spec.live} dashed={spec.dashed} data-status={status}>
      {text}
    </StatusChip>
  );
}
