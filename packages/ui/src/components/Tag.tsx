import type { HTMLAttributes } from "react";
import { useT } from "../i18n";
import "./Tag.css";
import { Icon, type IconName } from "./Icon";
import { cx } from "./util";

export type TagKind = "recommended" | "experimental" | "antiCheat" | "restart" | "neutral" | "modified" | "fgTech" | "inUse";

export interface TagProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  kind: TagKind;
  /** Replaces the default text of the kind (required for `neutral`). */
  label?: string;
}

const ICONS: Partial<Record<TagKind, IconName>> = {
  recommended: "star",
  experimental: "flask",
  antiCheat: "shield",
  fgTech: "fg",
  inUse: "check",
};

/** Small tag: recommended (solid amber star), experimental (dashed flask), anti-cheat (shield), restart, ... */
export function Tag({ kind, label, className, ...rest }: TagProps) {
  const t = useT();
  const text =
    label ??
    (kind === "recommended"
      ? t("tag.recommended")
      : kind === "experimental"
        ? t("tag.experimental")
        : kind === "antiCheat"
          ? t("tag.antiCheat")
          : kind === "restart"
            ? t("tag.restart")
            : kind === "modified"
              ? t("tag.modified")
              : kind === "fgTech"
                ? t("tag.fgTech")
                : kind === "inUse"
                  ? t("tag.inUse")
                  : "");
  const icon = ICONS[kind];
  return (
    <span {...rest} className={cx("fgsa-tag", `fgsa-tag--${kind}`, className)}>
      {kind === "modified" ? <span className="fgsa-tag__dot" aria-hidden="true" /> : null}
      {icon ? <Icon name={icon} size="sm" /> : null}
      {text}
    </span>
  );
}
