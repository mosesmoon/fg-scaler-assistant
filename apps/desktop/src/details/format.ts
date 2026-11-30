// Pure helpers of the details and logs panels: sizes, log lines and small mappings. (The summary of
// `helixsr.log` comes from the backend: `scaler.log`'s typed `summary`.)

/** A byte count as KiB / MiB text (units are not translated). */
export function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GiB`;
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KiB`;
  return `${bytes} B`;
}

/** The last segment of a path (`/a/b/OptiScaler.log` gives `OptiScaler.log`). */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/** The size of a text in KiB as the backend counts it (UTF-8 bytes), at least 1. */
export function textKiB(text: string): number {
  return Math.max(1, Math.round(new TextEncoder().encode(text).length / 1024));
}

export type ProblemKind = "error" | "failed" | "not_running" | "red_frame";

/** One log line and whether it reports a problem. */
export interface LogLine {
  text: string;
  problem: ProblemKind | null;
}

const PROBLEM = /\berror\b|\bfailed\b|not running|red frame|red border/i;

/** Which problem a line reports, by its first matching phrase. */
export function problemOf(line: string): ProblemKind | null {
  const found = PROBLEM.exec(line)?.[0]?.toLowerCase();
  if (found === undefined) return null;
  if (found === "error") return "error";
  if (found === "failed") return "failed";
  if (found === "not running") return "not_running";
  return "red_frame";
}

/**
 * Splits a log into lines marked with the problem they report. With `problems` (the backend's
 * summary of `helixsr.log`) exactly those lines are marked; a log without a summary (OptiScaler's)
 * is marked by the same phrases the backend looks for.
 */
export function logLines(text: string, problems?: ReadonlyArray<string>): LogLine[] {
  const lines = text.split(/\r\n|\n|\r/);
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  if (problems) {
    const marked = new Set(problems);
    return lines.map((line) => ({ text: line, problem: marked.has(line.trim()) ? problemOf(line) ?? "error" : null }));
  }
  return lines.map((line) => ({ text: line, problem: problemOf(line) }));
}

/** The message-key suffix of an OptiScaler file name (`dxgi.dll` gives `dxgi`, `OptiScaler.asi` gives `optiscaler`). */
export function proxyKey(name: string): string {
  return name.toLowerCase().replace(/\.[a-z]+$/, "");
}

/** What a launch view lists as DLL overrides, one `name=mode` per entry. */
export function overridesText(overrides: Record<string, string>): string {
  return Object.entries(overrides)
    .map(([name, mode]) => `${name}=${mode}`)
    .join(";");
}
