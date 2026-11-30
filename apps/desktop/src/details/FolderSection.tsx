// The game folder: choose it when it could not be determined, or correct it. "Choose game
// folder…" opens the system's folder picker (inside the desktop shell); the typed path field stays
// as the fallback and for pasting, and the backend checks whatever is chosen.

import { useState } from "react";
import { api, Button, Panel, ProgressBar } from "@fgsa/ui";
import { useClient } from "../client";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { canPickFolder, pickFolder } from "../platform";
import { Actions, Help, Note, TextInput, useDetailsError } from "./common";

export function FolderSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const [editing, setEditing] = useState(false);
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"set" | "forget" | null>(null);
  const [percent, setPercent] = useState<number | undefined>(undefined);
  const [done, setDone] = useState<"set" | "forget" | null>(null);

  const unknown = game.folder === null;
  const manual = game.folder_origin === "manual";

  async function browse() {
    setError(null);
    const picked = await pickFolder({ title: msg("details.folder.pickTitle", { game: game.display_title }), startPath: game.folder ?? path });
    if (picked === null) return;
    setPath(picked);
    await apply(picked);
  }

  function choose() {
    setEditing(true);
    if (canPickFolder()) void browse();
  }

  async function apply(folder: string | null) {
    const kind = folder === null ? "forget" : "set";
    if (folder !== null) {
      const trimmed = folder.trim();
      if (trimmed === "") return setError(msg("details.folder.empty"));
      if (!trimmed.startsWith("/") && !trimmed.startsWith("~")) return setError(msg("details.folder.notAbsolute"));
    }
    setError(null);
    setDone(null);
    setBusy(kind);
    setPercent(undefined);
    try {
      await client.call("games.set_manual_folder", { id: game.id, folder: folder === null ? null : folder.trim() });
      await client.task("games.scan", {}, (progress) => {
        setPercent(progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : undefined);
      });
      setEditing(false);
      setPath("");
      setDone(kind);
      onChanged();
    } catch (failure) {
      setError(
        api.isErrorCode(failure, "folder_missing")
          ? msg("details.error.folder_missing", { path: failure.params.path })
          : errorText(failure),
      );
    } finally {
      setBusy(null);
    }
  }

  return (
    <Panel title={msg("details.section.folder")} icon="folder" data-testid="details-folder">
      {unknown ? (
        <Note tone="warn" testId="details-folder-unknown">
          {msg("details.folder.unknownBody")}
        </Note>
      ) : (
        <p className="fgsa-det-path fgsa-mono">{game.folder}</p>
      )}
      {done === "set" ? <Note tone="ok">{msg("details.folder.saved")}</Note> : null}
      {done === "forget" ? <Note tone="ok">{msg("details.folder.forgotten")}</Note> : null}
      {editing ? (
        <form
          className="fgsa-det-form"
          onSubmit={(event) => {
            event.preventDefault();
            void apply(path);
          }}
        >
          <TextInput
            label={msg("details.folder.pathLabel")}
            hint={msg("details.folder.pathHint")}
            placeholder="/home/…/game"
            value={path}
            onChange={(value) => {
              setPath(value);
              setError(null);
            }}
            error={error}
            disabled={busy !== null}
            autoFocus
          />
          {busy === "set" ? <ProgressBar value={percent} label={msg("details.folder.checking")} /> : null}
          <Actions>
            <Button type="submit" variant="install" size="sm" loading={busy === "set"}>
              {msg("details.folder.use")}
            </Button>
            <Button size="sm" icon="folder" disabled={busy !== null} onClick={() => void browse()}>
              {msg("action.browse")}
            </Button>
            <Button
              size="sm"
              disabled={busy !== null}
              onClick={() => {
                setEditing(false);
                setError(null);
              }}
            >
              {msg("action.cancel")}
            </Button>
          </Actions>
        </form>
      ) : (
        <>
          {error ? <Note tone="error">{error}</Note> : null}
          <Actions>
            <Button size="sm" icon="folder" variant={unknown ? "install" : "neutral"} onClick={choose}>
              {msg("action.chooseFolder")}
            </Button>
            {manual ? (
              <Button size="sm" loading={busy === "forget"} onClick={() => void apply(null)}>
                {msg("details.folder.forget")}
              </Button>
            ) : null}
          </Actions>
        </>
      )}
      <Help>{msg("details.folder.help")}</Help>
    </Panel>
  );
}
