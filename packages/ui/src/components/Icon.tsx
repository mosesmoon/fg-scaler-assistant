import type { SVGAttributes } from "react";
import "./Icon.css";
import { iconPaths, type IconName } from "./iconPaths";
import { cx } from "./util";

export type IconSize = "sm" | "md" | "lg" | "xl";

export interface IconProps extends Omit<SVGAttributes<SVGSVGElement>, "name"> {
  name: IconName;
  size?: IconSize;
  /** Accessible name. Icons are decorative (`aria-hidden`) unless a title is given. */
  title?: string;
}

/** Line icon from the shared set (24 x 24 grid, `currentColor`). */
export function Icon({ name, size = "md", title, className, ...rest }: IconProps) {
  const labelled = Boolean(title);
  return (
    <svg
      {...rest}
      className={cx("fgsa-icon", `fgsa-icon--${size}`, className)}
      viewBox="0 0 24 24"
      focusable="false"
      role={labelled ? "img" : undefined}
      aria-label={title}
      aria-hidden={labelled ? undefined : true}
      data-icon={name}
      dangerouslySetInnerHTML={{ __html: iconPaths[name] }}
    />
  );
}

export type { IconName };
export { iconNames } from "./iconPaths";
