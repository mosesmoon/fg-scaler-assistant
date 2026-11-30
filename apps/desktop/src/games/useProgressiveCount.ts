import { useEffect, useState } from "react";

/**
 * How many rows of a long list to mount: the first screenful at once, the rest in small batches on
 * following timer ticks, so a library of several hundred games appears at once and never blocks
 * typing or scrolling. `min` keeps rows that must exist (the expanded card) mounted.
 */
export function useProgressiveCount(total: number, min = 0, first = 30, step = 60): number {
  const [limit, setLimit] = useState(first);
  useEffect(() => {
    if (limit >= total) return undefined;
    const timer = setTimeout(() => setLimit((current) => current + step), 16);
    return () => clearTimeout(timer);
  }, [limit, total, step]);
  return Math.min(total, Math.max(limit, min));
}
