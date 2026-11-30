import { ConfirmDialog } from "@fgsa/ui";
import { useMessages } from "../messages";
import type { UnverifiedFile } from "./useDownloads";

export interface UnverifiedDialogProps {
  /** The file waiting for a decision; the dialog is open while it is set. */
  file: UnverifiedFile | null;
  /** Keep (true) or discard (false); Escape and the close button discard. */
  onDecide: (accept: boolean) => void;
}

/**
 * The AMD Lite file the backend could not check against a published hash: it shows the SHA-256 it
 * computed and what keeping the file means. Discard is the default (and Escape).
 */
export function UnverifiedDialog({ file, onDecide }: UnverifiedDialogProps) {
  const msg = useMessages();
  return (
    <ConfirmDialog
      open={file !== null}
      onClose={() => onDecide(false)}
      tone="warning"
      icon="shield"
      title={msg("updates.unverified.title")}
      actions={[
        { label: msg("updates.unverified.discard"), default: true, onClick: () => onDecide(false) },
        { label: msg("updates.unverified.accept"), variant: "danger", onClick: () => onDecide(true) },
      ]}
    >
      <p>{msg("updates.unverified.body")}</p>
      <p>
        <span className="fgsa-muted fgsa-small">{msg("updates.unverified.hash")}</span>
        <br />
        <code className="fgsa-mono" data-testid="unverified-hash">
          {file?.sha256}
        </code>
      </p>
      <p className="fgsa-muted fgsa-small">{msg("updates.unverified.default")}</p>
    </ConfirmDialog>
  );
}
