// The upscaling list: turns `scaler.options` into the cards of `RadioCardList`, in the order and
// grouping of the design (UIUX 5.2): "do not use", FSR 4.1 with its variants, FSR 3, HelixSR with
// its ways, OptiScaler + HelixSR, ANR FG. Unavailable options keep their typed reason.

import type { ReactNode } from "react";
import { Button, Tag, type RadioCardOption, type api } from "@fgsa/ui";
import type { MessageFunction } from "../messages";
import { formatSize, totalSize } from "./format";
import { FSR4_GROUP, FSR4_ORDER, HELIXSR_GROUP, HELIXSR_LEGACY, HELIXSR_ORDER, NONE, reasonOf } from "./names";
import type { BackendOption, GraphicsApi } from "./types";

/** The card names (keys of `@fgsa/ui` for what it has, `upscale.sr.*` for the rest). */
const CARD_NAMES: Record<string, string> = {
  "fsr4:lite_lossy": "upscale.fsr41.liteLossy",
  "fsr4:lite": "upscale.fsr41.lite",
  "fsr4:exact": "upscale.fsr41.exact",
  "fsr4:lossy": "upscale.fsr41.lossy",
  "fsr4:valve_deck": "upscale.fsr41.deck",
  "fsr4:amd_lite": "upscale.fsr41.amdLite",
  "fsr4:native": "upscale.fsr41.native",
  fsr3: "upscale.fsr3",
  opti_helix: "upscale.helixsr193",
  "helixsr:scaler": "upscale.sr.card.helixScaler",
  "helixsr:direct": "upscale.helixsr.fsrWay",
  "helixsr:optiscaler": "upscale.sr.card.helixOptiScaler",
  "helixsr:dlss": "upscale.sr.card.helixDlss",
  anr_fg: "upscale.anrFg",
};

/** One line of help per card: what to select in the game or how it differs. */
const CARD_DESCRIPTIONS: Record<string, string> = {
  [FSR4_GROUP]: "upscale.hint.selectInGame",
  "fsr4:lite_lossy": "upscale.hint.liteLossy",
  "fsr4:lite": "upscale.hint.lite",
  "fsr4:exact": "upscale.hint.exact",
  "fsr4:lossy": "upscale.hint.lossy",
  "fsr4:valve_deck": "upscale.sr.desc.deck",
  "fsr4:amd_lite": "upscale.sr.desc.amdLite",
  "fsr4:native": "upscale.hint.native",
  fsr3: "upscale.hint.selectInGame",
  opti_helix: "upscale.hint.selectInGame",
  "helixsr:scaler": "upscale.sr.desc.helixScaler",
  "helixsr:direct": "upscale.hint.selectFsr",
  "helixsr:optiscaler": "upscale.hint.selectInGame",
  "helixsr:dlss": "upscale.hint.selectDlss",
  anr_fg: "upscale.sr.desc.anrFg",
};

/** The list and what the panel needs to know about it. */
export interface OptionModel {
  /** The cards, for `RadioCardList`. */
  cards: RadioCardOption[];
  /** The id of the backend in the game now (`none` when there is none). */
  currentId: string;
  /** The recommended backend (at most one), when any is available. */
  recommendedId: string | null;
  /** The backend options by id (without MAKO). */
  byId: ReadonlyMap<string, BackendOption>;
  /** The backend a card id stands for: a group's card means its best child. */
  resolve: (id: string) => string;
  /** How many options are left out because they cannot be used (`hideUnavailable`). */
  hidden: number;
}

export interface BuildOptionsInput {
  msg: MessageFunction;
  /** `scaler.options` (MAKO's own entry is ignored here). */
  options: ReadonlyArray<BackendOption>;
  /** The game's graphics API (reasons mention it). */
  gameApi: GraphicsApi | null;
  /** The card or backend now selected (`null`: the one in use); a group's tags move to the group while it is collapsed. */
  selectedId: string | null;
  /** The version of the install in the game, when known (shown on the card in use). */
  installedVersion: string | null;
  /** Opens the components page (the link of a reason). */
  onOpenUpdates: () => void;
  /**
   * Leave out the options this PC cannot use (the "show unavailable options" setting is off). The
   * option in use and the selected one always stay.
   */
  hideUnavailable?: boolean;
}

/** Leaves out the unavailable cards (and group children) that are neither in use nor selected; counts them. */
function withoutUnavailable(cards: RadioCardOption[], keep: ReadonlySet<string>): { cards: RadioCardOption[]; hidden: number } {
  let hidden = 0;
  const out: RadioCardOption[] = [];
  for (const card of cards) {
    if (card.children) {
      const children = card.children.filter((child) => {
        const drop = child.availability === "unavailable" && !keep.has(child.id);
        if (drop) hidden += 1;
        return !drop;
      });
      if (children.length > 0) out.push({ ...card, children });
      continue;
    }
    if (card.availability === "unavailable" && !keep.has(card.id)) {
      hidden += 1;
      continue;
    }
    out.push(card);
  }
  return { cards: out, hidden };
}

function isAllowed(option: BackendOption): boolean {
  return option.availability.kind !== "unavailable";
}

function sideOf(input: BuildOptionsInput, option: BackendOption): ReactNode {
  const { msg } = input;
  const parts: ReactNode[] = [];
  if (option.single_player_only) parts.push(<Tag key="sp" kind="neutral" label={msg("upscale.sr.singlePlayerOnly")} />);
  if (!option.verified) parts.push(<Tag key="unverified" kind="neutral" label={msg("upscale.unverified")} />);
  if (option.needs_download.length > 0 && isAllowed(option)) {
    parts.push(<span key="size">{msg("upscale.sizeToDownload", { size: formatSize(totalSize(option.needs_download)) })}</span>);
  } else if (option.current && input.installedVersion) {
    parts.push(<span key="version">{msg("upscale.version", { version: input.installedVersion })}</span>);
  }
  return parts.length > 0 ? <span className="upscale-side">{parts}</span> : undefined;
}

function leaf(input: BuildOptionsInput, option: BackendOption): RadioCardOption {
  const { msg } = input;
  const id = option.id;
  const card: RadioCardOption = {
    id,
    name: msg(CARD_NAMES[id] ?? id),
    availability: isAllowed(option) ? "available" : "unavailable",
    current: option.current,
    recommended: option.availability.kind === "recommended",
    experimental: option.experimental,
  };
  const description = CARD_DESCRIPTIONS[id];
  if (description) card.description = msg(description);
  const side = sideOf(input, option);
  if (side) card.side = side;
  if (option.experimental && id === "anr_fg") card.conceptHint = "fg";
  if (option.availability.kind === "unavailable") {
    const reason = reasonOf(msg, option.availability.reason, input.gameApi);
    card.reason = reason.text;
    if (reason.link === "updates") {
      card.reasonAction = (
        <Button size="sm" variant="ghost" onClick={input.onOpenUpdates}>
          {msg("reason.goToUpdates")}
        </Button>
      );
    }
  }
  return card;
}

function group(input: BuildOptionsInput, selected: string, id: string, name: string, children: RadioCardOption[]): RadioCardOption {
  const { msg } = input;
  const open = selected === id || children.some((child) => child.id === selected);
  const anyAllowed = children.some((child) => child.availability !== "unavailable");
  const card: RadioCardOption = {
    id,
    name,
    availability: anyAllowed ? "available" : "unavailable",
    children,
    // The marks of a hidden child show on the group, so exactly one "recommended" is ever on screen.
    recommended: !open && children.some((child) => child.recommended),
    current: !open && children.some((child) => child.current),
  };
  const description = CARD_DESCRIPTIONS[id];
  if (description) card.description = msg(description);
  if (!anyAllowed) {
    const first = children[0];
    if (first?.reason) card.reason = first.reason;
    if (first?.reasonAction) card.reasonAction = first.reasonAction;
  }
  return card;
}

/** Builds the list for a game. */
export function buildOptions(input: BuildOptionsInput): OptionModel {
  const { msg } = input;
  const byId = new Map<string, BackendOption>();
  for (const option of input.options) if (option.id !== "mako") byId.set(option.id, option);

  const currentOption = [...byId.values()].find((option) => option.current);
  const currentId = currentOption?.id ?? NONE;
  const recommended = [...byId.values()].find((option) => option.availability.kind === "recommended");
  const selected = input.selectedId ?? currentId;

  const cards: RadioCardOption[] = [];
  const none: RadioCardOption = {
    id: NONE,
    name: msg("upscale.none"),
    side: msg("slot.gameOwn"),
    availability: "available",
    current: currentId === NONE,
  };
  cards.push(none);

  const fsr4 = FSR4_ORDER.map((id) => byId.get(id)).filter((option): option is BackendOption => option !== undefined);
  if (fsr4.length > 0) {
    cards.push(
      group(
        input,
        selected,
        FSR4_GROUP,
        msg("upscale.fsr41"),
        fsr4.map((option) => leaf(input, option)),
      ),
    );
  }
  const fsr3 = byId.get("fsr3");
  if (fsr3) cards.push(leaf(input, fsr3));

  const ways = HELIXSR_ORDER.map((id) => byId.get(id)).filter(
    (option): option is BackendOption => option !== undefined && (!HELIXSR_LEGACY.has(option.id) || isAllowed(option) || option.current),
  );
  if (ways.length > 0) {
    cards.push(
      group(
        input,
        selected,
        HELIXSR_GROUP,
        msg("upscale.helixsr"),
        ways.map((option) => leaf(input, option)),
      ),
    );
  }
  const optiHelix = byId.get("opti_helix");
  if (optiHelix) cards.push(leaf(input, optiHelix));
  const anr = byId.get("anr_fg");
  if (anr) cards.push(leaf(input, anr));

  const resolve = (id: string): string => {
    const parent = cards.find((card) => card.id === id);
    if (!parent?.children) return id;
    const leaves = parent.children;
    const inGroup = leaves.find((child) => child.id === currentId);
    if (inGroup) return inGroup.id;
    const picked = leaves.find((child) => child.recommended && child.availability !== "unavailable") ?? leaves.find((child) => child.availability !== "unavailable");
    return (picked ?? leaves[0])?.id ?? id;
  };

  if (input.hideUnavailable) {
    const shown = withoutUnavailable(cards, new Set([currentId, selected]));
    return { cards: shown.cards, currentId, recommendedId: recommended?.id ?? null, byId, resolve, hidden: shown.hidden };
  }
  return { cards, currentId, recommendedId: recommended?.id ?? null, byId, resolve, hidden: 0 };
}
