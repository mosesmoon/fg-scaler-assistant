import { ConfirmDialog, useT, type DialogAction } from "@fgsa/ui";
import type { Confirmation } from "../hooks";
import { useMessages } from "../messages";

/** Megabytes with one decimal for the sizes the backend reports in bytes. */
function megabytes(bytes: number): string {
  const value = bytes / (1024 * 1024);
  return value >= 100 ? String(Math.round(value)) : String(Math.round(value * 10) / 10);
}

export interface ConfirmationDialogProps {
  /** The question the backend asked; the dialog is closed while `null`. */
  question: Confirmation | null;
  /** The game's title, for the questions that name it. */
  title: string;
  /** `true` goes on, `false` stops the run. */
  onAnswer: (accepted: boolean) => void;
  /** "Close Steam myself": stops the run and waits for Steam to close, then runs again. */
  onCloseSteamMyself: () => void;
  /** "Try again" after the user closed Heroic or Lutris. */
  onTryAgain: () => void;
}

/**
 * The dialog of one question of the confirmation loop (UIUX 4.11): the safe answer is the default
 * button, Escape means no. The question is always answered through `onAnswer`.
 */
export function ConfirmationDialog({ question, title, onAnswer, onCloseSteamMyself, onTryAgain }: ConfirmationDialogProps) {
  const t = useT();
  const msg = useMessages();
  if (!question) return null;
  const cancel: DialogAction = { label: t("action.cancel"), default: true, onClick: () => onAnswer(false) };
  const common = { open: true, onClose: () => onAnswer(false) } as const;

  switch (question.kind) {
    case "download":
      return (
        <ConfirmDialog
          {...common}
          title={t("dialog.download.title", { count: question.components.length })}
          icon="download"
          actions={[cancel, { label: t("dialog.download.confirm"), variant: "install", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.download.body")}</p>
          <ul>
            {question.components.map((component) => (
              <li key={component.key}>{msg("games.confirm.download.item", { key: component.key, version: component.version, size: megabytes(component.size) })}</li>
            ))}
          </ul>
          <p>
            <strong>{msg("games.confirm.download.total", { size: megabytes(question.total_bytes) })}</strong>
          </p>
        </ConfirmDialog>
      );
    case "one_time_warning":
      return (
        <ConfirmDialog
          {...common}
          tone="warning"
          title={msg("games.confirm.warning.title")}
          actions={[cancel, { label: t("dialog.lossy.confirm"), variant: "danger", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.warning.body")}</p>
          {question.text_source ? (
            <p>
              <code>{question.text_source}</code>
            </p>
          ) : null}
        </ConfirmDialog>
      );
    case "anti_cheat":
      return (
        <ConfirmDialog
          {...common}
          tone="warning"
          icon="shield"
          title={t("dialog.antiCheat.title", {
            name: title,
            anticheat: question.vendors.map((vendor) => msg(`games.ac.${vendor}`)).join(", "),
          })}
          actions={[cancel, { label: t("dialog.antiCheat.confirm"), variant: "danger", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.antiCheat.body")}</p>
        </ConfirmDialog>
      );
    case "experimental":
      return (
        <ConfirmDialog
          {...common}
          tone="experimental"
          title={t("dialog.experimental.title", { name: question.backend })}
          actions={[cancel, { label: t("dialog.experimental.confirm", { name: question.backend }), variant: "install", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.experimental.body")}</p>
        </ConfirmDialog>
      );
    case "third_party_downloads":
      return (
        <ConfirmDialog
          {...common}
          icon="download"
          title={msg("games.confirm.thirdParty.title")}
          actions={[cancel, { label: t("dialog.download.confirm"), variant: "install", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.thirdParty.body")}</p>
        </ConfirmDialog>
      );
    case "accept_unverified":
      return (
        <ConfirmDialog
          {...common}
          tone="warning"
          title={msg("games.confirm.unverified.title")}
          actions={[cancel, { label: msg("games.confirm.unverified.confirm"), variant: "danger", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("games.confirm.unverified.body", { key: question.key, sha256: question.sha256, size: question.size })}</p>
        </ConfirmDialog>
      );
    case "close_steam":
      // UIUX 4.11 ⑤: "Close Steam and apply" is the default focus.
      return (
        <ConfirmDialog
          {...common}
          title={t("dialog.steamClose.title")}
          actions={[
            { label: t("action.cancel"), onClick: () => onAnswer(false) },
            { label: t("dialog.steamClose.confirm"), variant: "install", default: true, onClick: () => onAnswer(true) },
          ]}
          secondaryLeft={{ label: t("dialog.steamClose.closeMyself"), onClick: onCloseSteamMyself }}
        >
          <p>{msg("games.confirm.steam.body")}</p>
        </ConfirmDialog>
      );
    case "close_launcher": {
      // UIUX 4.11 ⑤-b: we never close Heroic or Lutris for the user.
      const launcher = t(`launcher.${question.launcher}`);
      return (
        <ConfirmDialog
          {...common}
          title={t("dialog.launcherClose.title", { launcher })}
          actions={[
            { label: t("action.cancel"), default: true, onClick: () => onAnswer(false) },
            { label: msg("games.confirm.launcher.retry"), variant: "install", onClick: onTryAgain },
          ]}
        >
          <p>{msg("games.confirm.launcher.body", { launcher })}</p>
        </ConfirmDialog>
      );
    }
  }
}
