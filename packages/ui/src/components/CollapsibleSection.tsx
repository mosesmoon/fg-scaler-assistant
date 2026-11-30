import type { ReactNode } from "react";
import { Icon } from "./Icon";
import "./CollapsibleSection.css";
import { cx, useControllable, useId } from "./util";

export interface CollapsibleSectionProps {
  title: string;
  /** One line shown while collapsed ("4 effects on"). */
  summary?: ReactNode;
  open?: boolean;
  defaultOpen?: boolean;
  onToggle?: (open: boolean) => void;
  children: ReactNode;
  className?: string;
}

/** A section whose body can be folded away. The header is a button (`aria-expanded`) that controls the body. */
export function CollapsibleSection({ title, summary, open, defaultOpen = false, onToggle, children, className }: CollapsibleSectionProps) {
  const [isOpen, setOpen] = useControllable(open, defaultOpen, onToggle);
  const id = useId();
  return (
    <section className={cx("fgsa-collapsible", isOpen && "is-open", className)}>
      <h4 className="fgsa-collapsible__heading">
        <button type="button" className="fgsa-collapsible__head" aria-expanded={isOpen} aria-controls={id} onClick={() => setOpen(!isOpen)}>
          <span className="fgsa-collapsible__title">{title}</span>
          {!isOpen && summary ? <span className="fgsa-collapsible__summary">{summary}</span> : null}
          <Icon name={isOpen ? "chev-up" : "chev"} className="fgsa-collapsible__chev" />
        </button>
      </h4>
      <div id={id} role="region" aria-label={title} hidden={!isOpen} className="fgsa-collapsible__body">
        {isOpen ? children : null}
      </div>
    </section>
  );
}
