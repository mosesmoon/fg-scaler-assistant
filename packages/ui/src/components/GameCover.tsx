import { useState, type HTMLAttributes } from "react";
import "./GameCover.css";
import { cx } from "./util";

export interface GameCoverProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  /** Cover image URL (Steam, a launcher). Without one, or if it fails to load, a gradient from the title is shown. */
  src?: string;
  title: string;
  size?: "card" | "compact";
  /** Skeleton block while the list is loading. */
  loading?: boolean;
  /** Faded: library not connected, or nothing can be done with this game. */
  dimmed?: boolean;
}

/** Stable gradient index (0 to 7) from a game name. */
export function coverIndex(title: string): number {
  let hash = 0;
  for (const ch of title) hash = (hash * 31 + ch.codePointAt(0)!) >>> 0;
  return hash % 8;
}

/** Game cover art, or a gradient hashed from the name with the name on it. Decorative: the title is in the card. */
export function GameCover({ src, title, size = "card", loading = false, dimmed = false, className, ...rest }: GameCoverProps) {
  const [failed, setFailed] = useState(false);
  const showImage = Boolean(src) && !failed;
  return (
    <div
      {...rest}
      aria-hidden="true"
      className={cx(
        "fgsa-cover",
        size === "compact" && "fgsa-cover--compact",
        loading && "is-loading",
        dimmed && "is-dim",
        !loading && !showImage && `fgsa-cover--c${coverIndex(title)}`,
        className,
      )}
    >
      {loading ? null : showImage ? (
        <img className="fgsa-cover__img" src={src} alt="" loading="lazy" onError={() => setFailed(true)} />
      ) : (
        <span className="fgsa-cover__name">{title}</span>
      )}
    </div>
  );
}
