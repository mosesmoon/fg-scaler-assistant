// Modal dialogs built on Decky's own `ConfirmModal`, which carries Steam's gamepad focus handling
// (A confirms, B cancels). `openDialog` turns one into a promise.

import { ConfirmModal, showModal } from "@decky/ui";
import type { ReactNode } from "react";
import { translate } from "../i18n";

export type DialogChoice = "ok" | "cancel" | "middle";

export interface DialogSpec {
  title: ReactNode;
  body: ReactNode;
  okText: string;
  cancelText?: string;
  /** A third button (for example "Use Exact instead"). */
  middleText?: string;
  /** Default focus on Cancel and a warning-coloured OK (the design's risky dialogs). */
  safeDefault?: boolean;
  /** Only an OK button. */
  alert?: boolean;
}

interface ModalProps {
  spec: DialogSpec;
  answer: (choice: DialogChoice) => void;
  closeModal?: () => void;
}

function DialogModal({ spec, answer, closeModal }: ModalProps) {
  return (
    <ConfirmModal
      strTitle={spec.title}
      strOKButtonText={spec.okText}
      strCancelButtonText={spec.cancelText ?? translate("action.cancel")}
      strMiddleButtonText={spec.middleText}
      bAlertDialog={spec.alert}
      bDestructiveWarning={spec.safeDefault}
      onOK={() => answer("ok")}
      onCancel={() => answer("cancel")}
      onMiddleButton={spec.middleText ? () => answer("middle") : undefined}
      closeModal={() => {
        answer("cancel"); // closed with B or by tapping outside, when nothing was answered yet
        closeModal?.();
      }}
    >
      <div style={{ whiteSpace: "pre-wrap", maxHeight: "48vh", overflowY: "auto", overflowWrap: "anywhere" }}>{spec.body}</div>
    </ConfirmModal>
  );
}

/** Shows a dialog; resolves with the button the user pressed (`cancel` when it was dismissed). */
export function openDialog(spec: DialogSpec): Promise<DialogChoice> {
  return new Promise((resolve) => {
    let answered = false;
    const answer = (choice: DialogChoice) => {
      if (answered) return;
      answered = true;
      resolve(choice);
    };
    showModal(<DialogModal spec={spec} answer={answer} />);
  });
}

/** An information dialog with one button. */
export async function openAlert(title: ReactNode, body: ReactNode): Promise<void> {
  await openDialog({ title, body, okText: translate("decky.ok"), alert: true });
}

/**
 * Shows any content in a modal of its own (a list the user picks from, a waiting dialog). `render`
 * gets the function that closes it; the promise resolves when it is closed, however that happens.
 */
export function openCustom(render: (close: () => void) => ReactNode): Promise<void> {
  return new Promise((resolve) => {
    let close: () => void = () => undefined;
    function Holder({ closeModal }: { closeModal?: () => void }) {
      close = () => closeModal?.();
      return <>{render(() => close())}</>;
    }
    showModal(<Holder />, undefined, { fnOnClose: () => resolve() });
  });
}
