import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  type HTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { useT } from "../i18n";
import { cx, focusableIn, useId } from "./util";
import "./GameCard.css";
import { IconButton } from "./IconButton";

/** The left-edge stripe: a different pattern per state, so it never relies on colour. */
export type CardStripe = "none" | "running" | "update" | "repair" | "foreign";

export interface GameCardProps extends Omit<HTMLAttributes<HTMLElement>, "title" | "onToggle" | "children"> {
  /** Game name: the heading that names the `article`. */
  title: ReactNode;
  headingLevel?: 2 | 3 | 4;
  /** The cover (`GameCover`). */
  cover?: ReactNode;
  /** Right of the title: launcher badges, a "Running" pill. */
  badges?: ReactNode;
  /** Under the title: API, built-in upscaler, anti-cheat tag. */
  meta?: ReactNode;
  /** The pair of slots (`SlotRow`). */
  slots?: ReactNode;
  /** The status line, live status or progress. */
  status?: ReactNode;
  /** The actions column: Launch, Repair, ... */
  actions?: ReactNode;
  stripe?: CardStripe;
  /** Faded (library not connected, nothing possible). */
  dimmed?: boolean;
  expanded?: boolean;
  /** Present: shows the expand/collapse button, and Enter/Space on the card toggles. */
  onToggle?: () => void;
  /** The expanded body (tabs and panels), rendered only while expanded. */
  children?: ReactNode;
  /** Skeleton placeholder while the first scan runs. */
  loading?: boolean;
}

const InListContext = createContext(false);

/**
 * Game card shell: cover, title, badges, meta line, slots, status line, actions, expand toggle and a left-edge
 * state stripe. The content comes in as props, so each app fills it. An `article` named by its title.
 * Keyboard: Enter/Space expands, Right moves into the controls, Escape returns to the card; inside a
 * `GameCardList` Up/Down move between cards (roving tab stop).
 */
export function GameCard({
  title,
  headingLevel = 3,
  cover,
  badges,
  meta,
  slots,
  status,
  actions,
  stripe = "none",
  dimmed = false,
  expanded = false,
  onToggle,
  children,
  loading = false,
  className,
  onKeyDown,
  ...rest
}: GameCardProps) {
  const t = useT();
  const inList = useContext(InListContext);
  const titleId = useId();
  const bodyId = useId();
  const Heading = `h${headingLevel}` as "h2" | "h3" | "h4";

  function handleKeyDown(event: KeyboardEvent<HTMLElement>) {
    onKeyDown?.(event);
    if (event.defaultPrevented) return;
    const card = event.currentTarget;
    if (event.target === card) {
      if ((event.key === "Enter" || event.key === " ") && onToggle) {
        event.preventDefault();
        onToggle();
      } else if (event.key === "ArrowRight") {
        const first = focusableIn(card).find((el) => !el.closest('[data-fgsa-card-body]'));
        if (first) {
          event.preventDefault();
          first.focus();
        }
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      card.focus();
    }
  }

  if (loading) {
    return (
      <article aria-busy="true" aria-label={t("card.loading")} className={cx("fgsa-card", "is-loading", className)}>
        <div className="fgsa-card__cover">{cover}</div>
        <div className="fgsa-card__main">
          <span className="fgsa-skeleton fgsa-skeleton--title" />
          <span className="fgsa-skeleton" />
          <span className="fgsa-skeleton fgsa-skeleton--short" />
        </div>
      </article>
    );
  }

  return (
    <article
      {...rest}
      aria-labelledby={titleId}
      tabIndex={inList ? -1 : 0}
      data-fgsa-card=""
      data-stripe={stripe}
      className={cx("fgsa-card", `fgsa-card--stripe-${stripe}`, dimmed && "is-dim", expanded && "is-expanded", className)}
      onKeyDown={handleKeyDown}
    >
      {cover ? <div className="fgsa-card__cover">{cover}</div> : null}
      <div className="fgsa-card__main">
        <div className="fgsa-card__title-row">
          <Heading id={titleId} className="fgsa-card__title">
            {title}
          </Heading>
          {badges}
        </div>
        {meta ? <div className="fgsa-card__meta">{meta}</div> : null}
        {slots}
        {status}
      </div>
      {actions || onToggle ? (
        <div className="fgsa-card__actions">
          {actions}
          {onToggle ? (
            <IconButton
              icon={expanded ? "chev-up" : "chev"}
              label={expanded ? t("action.collapse") : t("action.expand")}
              aria-expanded={expanded}
              aria-controls={bodyId}
              onClick={onToggle}
            />
          ) : null}
        </div>
      ) : null}
      {expanded && children ? (
        <div id={bodyId} className="fgsa-card__body" data-fgsa-card-body="">
          {children}
        </div>
      ) : null}
    </article>
  );
}

export interface GameCardListProps extends HTMLAttributes<HTMLDivElement> {
  /** Accessible name of the list. */
  label: string;
  children: ReactNode;
}

/**
 * Container for `GameCard`s with a roving tab stop: one card is in the tab order, Up/Down/Home/End move between
 * cards. Controls inside a card stay normal tab stops.
 */
export function GameCardList({ label, children, className, onKeyDown, onFocus, ...rest }: GameCardListProps) {
  const ref = useRef<HTMLDivElement>(null);

  function cards(): HTMLElement[] {
    return Array.from(ref.current?.querySelectorAll<HTMLElement>("[data-fgsa-card]") ?? []);
  }

  function setStop(target: HTMLElement | undefined) {
    for (const card of cards()) card.tabIndex = card === target ? 0 : -1;
  }

  // Keep exactly one card in the tab order after every render (cards come and go with the filter).
  useLayoutEffect(() => {
    const all = cards();
    if (all.length === 0) return;
    const current = all.find((c) => c.tabIndex === 0) ?? all.find((c) => c.contains(document.activeElement)) ?? all[0];
    setStop(current);
  });

  return (
    <InListContext.Provider value>
      <div
        {...rest}
        ref={ref}
        role="group"
        aria-label={label}
        className={cx("fgsa-card-list", className)}
        onFocus={(event) => {
          onFocus?.(event);
          const card = (event.target as HTMLElement).closest<HTMLElement>("[data-fgsa-card]");
          if (card) setStop(card);
        }}
        onKeyDown={(event) => {
          onKeyDown?.(event);
          if (event.defaultPrevented || !(event.target instanceof HTMLElement) || !event.target.hasAttribute("data-fgsa-card")) return;
          const all = cards();
          const index = all.indexOf(event.target);
          let next = -1;
          if (event.key === "ArrowDown") next = Math.min(all.length - 1, index + 1);
          else if (event.key === "ArrowUp") next = Math.max(0, index - 1);
          else if (event.key === "Home") next = 0;
          else if (event.key === "End") next = all.length - 1;
          if (next >= 0) {
            event.preventDefault();
            all[next]?.focus();
          }
        }}
      >
        {children}
      </div>
    </InListContext.Provider>
  );
}
