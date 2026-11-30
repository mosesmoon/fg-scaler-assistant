// What the running game has actually loaded (design principle 2: say what is loaded, not only what
// is set): the headline and lines of the upscaler's card status as `LiveStatus` items, the
// "choose X in the game" hint, and the notes (wave size, problems of the install and the log).

import { LiveStatus, type LiveItem, type api } from "@fgsa/ui";
import { useMessages, type MessageFunction } from "../messages";
import { backendName, issueText } from "./names";

type View = api.EventOf<"runtime">["upscaler"][number];
type Status = api.ScalerCardStatus;

const HELIX_WAYS: Record<api.ScalerHelixSrWay, string> = {
  scaler: "helixsr:scaler",
  opti_scaler: "helixsr:optiscaler",
  dlss: "helixsr:dlss",
  direct: "helixsr:direct",
};

/** The name of the upscaler a status line is about. */
export function upscalerLabel(msg: MessageFunction, label: api.ScalerUpscalerLabel): string {
  if (label.kind === "helix_sr") {
    const name = backendName(msg, HELIX_WAYS[label.way]);
    return label.version ? `${name} ${label.version}` : name;
  }
  const choice = label.choice;
  if (choice === "Fsr3") return backendName(msg, "fsr3");
  if (choice === "OptiHelix") return backendName(msg, "opti_helix");
  return backendName(msg, `fsr4:${choice.Fsr4}`);
}

function hintOf(msg: MessageFunction, select: api.ScalerInGameOption): string {
  if (select === "dlss") return msg("upscale.hint.selectDlss");
  if (select === "amd_fsr") return msg("upscale.hint.selectFsr");
  return msg("upscale.hint.selectInGame");
}

const LOG_PROBLEMS: Record<api.ScalerLogProblem["kind"], string> = {
  error: "upscale.live.log.error",
  failed: "upscale.live.log.failed",
  not_running: "upscale.live.log.not_running",
  red_frame: "upscale.live.log.red_frame",
};

/** The live items of a status, in order. */
export function liveItems(msg: MessageFunction, status: Status): LiveItem[] {
  const items: LiveItem[] = [];
  const headline = status.headline;
  switch (headline.kind) {
    case "loaded":
      items.push({ concept: "sr", result: "loaded", text: msg("upscale.live.loaded", { name: upscalerLabel(msg, headline.upscaler) }) });
      break;
    case "not_loaded_yet":
      items.push({
        concept: "sr",
        result: "waiting",
        text: msg("upscale.live.notLoadedYet", { name: upscalerLabel(msg, headline.upscaler) }),
        hint: hintOf(msg, headline.select),
      });
      break;
    case "running_without":
      items.push({ concept: "sr", result: "notLoaded", text: msg("upscale.live.runningWithout") });
      break;
    case "installed":
      items.push({ concept: "sr", result: "waiting", text: msg("upscale.live.installed", { name: upscalerLabel(msg, headline.upscaler) }) });
      break;
    case "not_installed":
      break;
  }
  for (const line of status.lines) {
    const kind = line.kind;
    if (kind.kind === "opti_scaler") {
      const text = kind.name ? msg("upscale.live.optiscalerNamed", { name: kind.name }) : msg("upscale.live.optiscaler");
      items.push({ concept: "sr", result: line.active ? "loaded" : "waiting", text });
    } else if (kind.kind === "helix_sr_scaler") {
      const text = kind.name ? msg("upscale.live.helixScalerNamed", { name: kind.name }) : msg("upscale.live.helixScaler");
      items.push({ concept: "sr", result: line.active ? "loaded" : "waiting", text });
    } else if (kind.kind === "dlss_loader") {
      items.push({ concept: "sr", result: line.active ? "loaded" : "waiting", text: msg("upscale.live.dlssLoader") });
    }
  }
  return items;
}

/** The notes under the live items. */
export function liveNotes(msg: MessageFunction, status: Status): string[] {
  const notes: string[] = [];
  for (const line of status.lines) {
    if (line.kind.kind === "wave_size") notes.push(msg("upscale.live.waveSize", { lanes: line.kind.lanes }));
  }
  for (const note of status.notes) {
    if (note.kind === "issue") notes.push(issueText(msg, note.issue));
    else if (note.kind === "wave32") notes.push(msg("upscale.live.wave32", { size: note.suggest_wave_size }));
    else notes.push(`${msg(LOG_PROBLEMS[note.problem.kind])} ${note.problem.line}`.trim());
  }
  return notes;
}

/** The live block; renders nothing when the game is not running or there is nothing to say. */
export function LiveBlock({ view }: { view: View | undefined }) {
  const msg = useMessages();
  if (!view) return null;
  const items = liveItems(msg, view.status);
  const notes = liveNotes(msg, view.status);
  if (items.length === 0 && notes.length === 0) return null;
  return (
    <div className="upscale-live" data-testid="upscale-live">
      {items.length > 0 ? <LiveStatus items={items} layout="stack" /> : null}
      {notes.length > 0 ? (
        <ul className="upscale-list upscale-live__notes" aria-label={msg("upscale.live.notes")}>
          {notes.map((note, index) => (
            <li key={`${index}-${note}`}>{note}</li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
