import { useState, type ReactNode } from "react";
import { Checkbox, ConfirmDialog, DownloadTable } from "@fgsa/ui";
import { useMessages } from "../messages";
import { formatSize, sumBytes } from "./format";

/** One download the consent dialog lists. */
export interface ConsentItem {
  key: string;
  name: string;
  source: string;
  /** 0 when the size is not known beforehand. */
  bytes: number;
}

export interface DownloadConsentProps {
  open: boolean;
  items: ReadonlyArray<ConsentItem>;
  /** Replaces the title ("Update everything?"). */
  title?: string;
  /** Replaces the first paragraph. */
  intro?: ReactNode;
  /** Extra content under the table (what else the confirmation covers). */
  children?: ReactNode;
  /** The AMD software licence applies to one of the items: the confirm button waits for a tick. */
  amdLicense?: boolean;
  confirmLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
}

/** The text of the total: the sum, and a note when some size is not known beforehand. */
export function totalText(items: ReadonlyArray<ConsentItem>, msg: ReturnType<typeof useMessages>): string {
  const known = formatSize(sumBytes(items.map((item) => item.bytes)));
  const unknown = items.some((item) => item.bytes <= 0);
  if (known && unknown) return msg("updates.consent.totalPlus", { size: known });
  if (known) return known;
  return msg("updates.consent.totalUnknown");
}

/**
 * Dialog (1) of the design: what will be downloaded, from where, how big. Cancel is the safe
 * default. There is no "don't ask again": every download asks (UIUX decision 9), and a batch
 * ("Update all", the first-run guide) asks once.
 */
export function DownloadConsent({ open, items, title, intro, children, amdLicense = false, confirmLabel, onConfirm, onCancel }: DownloadConsentProps) {
  const msg = useMessages();
  const [licenseAccepted, setLicenseAccepted] = useState(false);
  const needsLicense = amdLicense && !licenseAccepted;
  return (
    <ConfirmDialog
      open={open}
      onClose={onCancel}
      width="lg"
      tone="consent"
      icon="download"
      title={title ?? msg("dialog.download.title", { count: items.length })}
      actions={[
        { label: msg("action.cancel"), default: true, onClick: onCancel },
        {
          label: confirmLabel ?? msg("dialog.download.confirm"),
          variant: "primary",
          disabled: needsLicense,
          disabledReason: needsLicense ? msg("updates.consent.licenseFirst") : undefined,
          onClick: onConfirm,
        },
      ]}
    >
      <p>{intro ?? msg("updates.consent.intro")}</p>
      <DownloadTable
        label={msg("updates.consent.tableLabel")}
        items={items.map((item) => ({
          name: item.name,
          source: item.source,
          size: formatSize(item.bytes) ?? msg("updates.sizeUnknown"),
        }))}
        total={totalText(items, msg)}
      />
      {children}
      {amdLicense ? (
        <Checkbox
          checked={licenseAccepted}
          onChange={setLicenseAccepted}
          label={msg("updates.consent.amdLicense")}
          description={msg("updates.consent.amdLicenseHelp")}
        />
      ) : null}
      <p className="fgsa-muted fgsa-small">{msg("updates.consent.noRemember")}</p>
    </ConfirmDialog>
  );
}
