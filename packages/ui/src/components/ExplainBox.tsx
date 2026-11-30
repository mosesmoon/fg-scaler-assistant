import type { HTMLAttributes, ReactNode } from "react";
import { Icon, type IconName } from "./Icon";
import "./ExplainBox.css";
import { cx } from "./util";

export interface ExplainBoxProps extends HTMLAttributes<HTMLDivElement> {
  icon: IconName;
  children: ReactNode;
}

/** Dashed-frame explanation ("frame generation and upscaling can be on at the same time"). */
export function ExplainBox({ icon, children, className, ...rest }: ExplainBoxProps) {
  return (
    <div {...rest} className={cx("fgsa-explain", className)}>
      <Icon name={icon} className="fgsa-explain__icon" />
      <div className="fgsa-explain__text">{children}</div>
    </div>
  );
}
