// Small formatting helpers of the components page and the first-run guide.

/** `61 MB`, `1.2 GB`, `< 1 MB`; `null` when the size is not known (0 bytes). */
export function formatSize(bytes: number): string | null {
  if (!Number.isFinite(bytes) || bytes <= 0) return null;
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  if (bytes < 500_000) return "< 1 MB";
  return `${Math.round(bytes / 1_000_000)} MB`;
}

/** The sum of sizes in bytes. */
export function sumBytes(sizes: ReadonlyArray<number>): number {
  return sizes.reduce((total, size) => total + (Number.isFinite(size) && size > 0 ? size : 0), 0);
}

/** The installed versions of a component as one line (`dll-2026-10-29`, `0.9.3, 0.9.4`); `null` when none. */
export function versionsLine(installed: ReadonlyArray<string>): string | null {
  return installed.length > 0 ? installed.join(", ") : null;
}
