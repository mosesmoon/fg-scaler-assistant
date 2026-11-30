// Small formatting helpers of the upscaling panel.

/** A download size as the design shows it: "9 MB", "113 MB", "1.7 GB". */
export function formatSize(bytes: number): string {
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  if (bytes >= 1_000_000) return `${Math.round(bytes / 1_000_000)} MB`;
  if (bytes > 0) return `${Math.max(1, Math.round(bytes / 1000))} KB`;
  return "0 MB";
}

/** The sum of the sizes of components. */
export function totalSize(items: ReadonlyArray<{ size: number }>): number {
  return items.reduce((sum, item) => sum + item.size, 0);
}
