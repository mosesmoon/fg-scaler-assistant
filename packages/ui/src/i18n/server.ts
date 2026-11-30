// Turning what the backend sends as data into words, the same way in both apps: progress events,
// backend ids and component keys. The texts are in errors.*.ts, tasks.*.ts and labels.*.ts.

import type { Params } from "./translate";

/** What the helpers need of a translator: a look-up and whether a key exists. */
export interface Lookup {
  (key: string, params?: Params): string;
}

/** The name of a backend id (`fsr4:lite_lossy` → "FSR 4.1 Lite Lossy"); the id itself when unknown. */
export function backendLabel(t: Lookup, has: (key: string) => boolean, id: string): string {
  const key = `backend.${id}`;
  return has(key) ? t(key) : id;
}

/** The name of a component key (`mako-renderer` → "MAKO Renderer"); the key itself when unknown. */
export function componentLabel(t: Lookup, has: (key: string) => boolean, key: string): string {
  const label = `component.${key}`;
  return has(label) ? t(label) : key;
}

/** The part of a `progress` event the text comes from. */
export interface ProgressLike {
  text_key?: string | null;
  item?: string | null;
}

/**
 * The text of a progress event: "Installing…", "Repairing…", "Downloading MAKO Renderer…". The
 * event's `item` (a component key) is given as the component's name; a key this build does not
 * know, or no event yet, reads "Working…".
 */
export function progressText(t: Lookup, has: (key: string) => boolean, progress: ProgressLike | null | undefined): string {
  const key = progress?.text_key;
  if (!key || !has(key)) return t("progress.generic");
  const item = progress?.item ? componentLabel(t, has, progress.item) : "";
  return t(key, { item });
}
