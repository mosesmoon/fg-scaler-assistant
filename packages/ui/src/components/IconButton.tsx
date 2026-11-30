import { forwardRef } from "react";
import { Button, type ButtonProps } from "./Button";
import type { IconName } from "./Icon";
import { cx } from "./util";

export interface IconButtonProps extends Omit<ButtonProps, "children" | "icon" | "aria-label"> {
  icon: IconName;
  /** Required: the accessible name (and tooltip text) of the button. */
  label: string;
}

/** A button that shows only an icon. The label is the accessible name. */
export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { icon, label, className, title, ...rest },
  ref,
) {
  return (
    <Button {...rest} ref={ref} icon={icon} aria-label={label} title={title ?? label} className={cx("fgsa-btn--icon", className)} />
  );
});
