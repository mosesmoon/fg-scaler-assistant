// Pure helpers of the details and logs panels: sizes, the HelixSR log summary and small mappings.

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

/** What a `helixsr.log` says (the same loose matching the backend uses for the card). */
export interface HelixLogSummary {
  version: string | null;
  /** The last `wave size:` line. */
  waveLine: string;
  /** Lanes of the network kernels (32 or 64) when the line says so. */
  wave: 32 | 64 | null;
  /** The last four distinct problem lines. */
  problems: Array<{ kind: ProblemKind; line: string }>;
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

/** Splits a log into lines marked with the problem they report. */
export function logLines(text: string): LogLine[] {
  const lines = text.split(/\r\n|\n|\r/);
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  return lines.map((line) => ({ text: line, problem: problemOf(line) }));
}

/** The HelixSR version, wave size and problem lines of a `helixsr.log` text. */
export function summarizeHelixLog(text: string): HelixLogSummary {
  const summary: HelixLogSummary = { version: null, waveLine: "", wave: null, problems: [] };
  for (const raw of text.split(/[\n\r]/)) {
    const line = raw.trim();
    if (line === "") continue;
    if (summary.version === null) {
      const match = /HelixSR ([0-9]+\.[0-9]+\.[0-9]+)/.exec(line);
      if (match) summary.version = match[1] ?? null;
    }
    if (/wave\s*size\s*:/i.test(line)) {
      summary.waveLine = line;
      summary.wave = /network kernels\s+wave\s*32/i.test(line) ? 32 : /network kernels\s+wave\s*64/i.test(line) ? 64 : null;
    }
    const kind = problemOf(line);
    if (kind && !summary.problems.some((problem) => problem.line === line)) summary.problems.push({ kind, line });
  }
  summary.problems = summary.problems.slice(-4);
  return summary;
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
