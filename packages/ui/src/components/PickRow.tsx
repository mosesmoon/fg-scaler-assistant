import type { ReactNode } from "react";
import { Icon } from "./Icon";
import "./PickRow.css";
import "./Checkbox.css";
import type { Concept } from "./SlotChip";
import { StatusChip } from "./StatusChip";
import { useT } from "../i18n";
import { cx, useId } from "./util";

export interface PickRowProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  concept?: Concept;
  name: string;
  /** Download size ("38 MB"). */
  size?: string;
  description?: ReactNode;
  /** Tags: recommended, experimental. */
  tags?: ReactNode;
  /** Cannot be chosen (Lossless Scaling is only detected, never downloaded): dashed, ban icon, this text. */
  disabledReason?: string;
  className?: string;
}

/** A wizard download choice: checkbox, concept icon, name with concept chip and tags, size, description. */
export function PickRow({ checked, onChange, concept, name, size, description, tags, disabledReason, className }: PickRowProps) {
  const t = useT();
  const id = useId();
  const disabled = Boolean(disabledReason);
  return (
    <div className={cx("fgsa-pick", checked && !disabled && "is-on", disabled && "is-na", className)}>
      <input
        id={id}
        type="checkbox"
        className="fgsa-choice__input fgsa-choice__input--check fgsa-pick__check"
        checked={checked && !disabled}
        disabled={disabled}
        aria-describedby={`${id}-desc`}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className={cx("fgsa-pick__icon", disabled ? "is-na" : concept && `is-${concept}`)} aria-hidden="true">
        <Icon name={disabled ? "ban" : (concept ?? "box")} size="lg" />
      </span>
      <label htmlFor={id} className="fgsa-pick__name">
        {name}
        {concept ? (
          <StatusChip tone={concept} icon={concept}>
            {t(concept === "fg" ? "slot.fgFull" : "slot.srFull")}
          </StatusChip>
        ) : null}
        {tags}
      </label>
      {size ? <span className="fgsa-pick__size">{size}</span> : null}
      <span id={`${id}-desc`} className="fgsa-pick__desc">
        {disabled ? (
          <>
            <Icon name="ban" size="sm" /> {disabledReason}
          </>
        ) : (
          description
        )}
      </span>
    </div>
  );
}
