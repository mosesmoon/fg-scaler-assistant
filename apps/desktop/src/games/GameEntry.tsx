import { memo, useCallback, type ReactNode } from "react";
import {
  api,
  Button,
  GameCard,
  GameCover,
  IconButton,
  LauncherBadge,
  LiveStatus,
  Menu,
  MergedLaunchers,
  ProgressBar,
  SlotChip,
  SlotRow,
  StateLine,
  StatusPill,
  TabPanel,
  Tabs,
  Tag,
  useT,
  type MenuEntry,
  type TabItem,
} from "@fgsa/ui";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import { DetailsPanel, LogsPanel, MakoPanel, UpscalePanel } from "../panels";
import { coverSrc, openPath } from "../platform";
import {
  antiCheatNames,
  busyOf,
  fgSlot,
  isDimmed,
  liveItems,
  metaText,
  srSlot,
  statusView,
  steamAppId,
  stripeOf,
  type Busy,
} from "./cardModel";
import "./games.css";

type Game = api.GameDto;
type RuntimePoll = api.ResultOf<"runtime.poll">;

/** The tabs of the expanded card; the ids are the `tab` of the route. */
export type CardTab = "upscale" | "mako" | "details" | "logs";
export const CARD_TABS: ReadonlyArray<CardTab> = ["upscale", "mako", "details", "logs"];

/** The page's handlers; they take the game's id so one set serves every card. */
export interface EntryHandlers {
  onToggle: (id: string) => void;
  onOpen: (id: string, tab: CardTab) => void;
  onLaunch: (id: string) => void;
  onRepair: (id: string) => void;
  onUpdate: (id: string) => void;
  onTakeOver: (id: string) => void;
  onMakoImport: (id: string) => void;
  onMakoEnable: (id: string) => void;
  onChanged: (id: string) => void;
}

export interface GameEntryProps extends EntryHandlers {
  game: Game;
  expanded: boolean;
  tab: CardTab;
  mako: RuntimePoll["mako"][number] | undefined;
  scaler: RuntimePoll["upscaler"][number] | undefined;
  /** The work of this page's own action on this game. */
  local: Busy | undefined;
  /** Another game is being changed: this card's actions wait. */
  otherBusy: boolean;
  launching: boolean;
}

interface Primary {
  label: string;
  variant: "install" | "update" | "switch";
  icon: "wrench" | "up" | "swap" | "sliders" | "download";
  run: () => void;
  /** The game is running: repair, update and take over wait. */
  needsStopped: boolean;
}

/** One game's card: the shared `GameCard` filled with this game's slots, status and actions. */
function GameEntryImpl(props: GameEntryProps) {
  const { game, expanded, tab, mako, scaler, local, otherBusy, launching } = props;
  const { onToggle, onOpen, onLaunch, onRepair, onUpdate, onTakeOver, onMakoImport, onMakoEnable, onChanged } = props;
  const t = useT();
  const msg = useMessages();
  const id = game.id;
  const title = game.display_title;
  const busy = busyOf(game, local);
  const updating = game.status.kind === "update_available";
  const info = useRpc("scaler.info", { id }, { enabled: updating });

  const fg = fgSlot(game, msg, busy);
  const sr = srSlot(game, msg, busy);
  const status = statusView(game, msg, busy, info.data?.update);
  const running = game.running || mako !== undefined || scaler !== undefined;
  const live = running ? liveItems(mako, scaler, msg) : [];
  const unavailable = game.status.kind === "unavailable";

  const primary = ((): Primary | null => {
    if (busy || unavailable) return null;
    switch (game.status.kind) {
      case "needs_repair":
        return { label: t("action.repair"), variant: "install", icon: "wrench", run: () => onRepair(id), needsStopped: true };
      case "update_available":
        return { label: t("action.update"), variant: "update", icon: "up", run: () => onUpdate(id), needsStopped: true };
      case "foreign_install":
        return { label: t("action.takeOver"), variant: "switch", icon: "swap", run: () => onTakeOver(id), needsStopped: true };
      default:
        break;
    }
    if (game.frame_generation.kind === "wrapper_without_profile") {
      return { label: t("action.importSettings"), variant: "install", icon: "download", run: () => onMakoImport(id), needsStopped: false };
    }
    if (game.frame_generation.kind === "profile_only") {
      return { label: t("action.reenable"), variant: "install", icon: "sliders", run: () => onMakoEnable(id), needsStopped: false };
    }
    if (game.status.kind === "not_configured") {
      return { label: t("action.setUp"), variant: "switch", icon: "sliders", run: () => onOpen(id, "upscale"), needsStopped: false };
    }
    return null;
  })();
  const primaryReason = primary
    ? otherBusy && primary.label !== t("action.setUp")
      ? msg("games.action.busyOther")
      : primary.needsStopped && running
        ? t("reason.gameRunning")
        : undefined
    : undefined;

  const launchDisabled = running || Boolean(busy) || unavailable;
  const launchReason = unavailable && game.status.kind === "unavailable" ? t(`unavailable.${game.status.reason}`) : undefined;

  const openSlot = useCallback(() => onOpen(id, "upscale"), [onOpen, id]);

  const menu: MenuEntry[] = [
    {
      id: "folder",
      label: t("card.menu.openFolder"),
      icon: "folder",
      disabled: !game.folder,
      onSelect: () => {
        if (game.folder) void openPath(game.folder);
      },
    },
    { id: "log", label: t("card.menu.viewLog"), icon: "list", onSelect: () => onOpen(id, "logs") },
    { id: "name", label: t("card.menu.optiscalerName"), icon: "tool", onSelect: () => onOpen(id, "details") },
  ];

  const badges: ReactNode = (
    <>
      {game.badges.length > 1 ? (
        <MergedLaunchers entries={game.badges.map((badge) => ({ kind: badge.kind, writeTarget: badge.write_target }))} />
      ) : game.badges[0] ? (
        <LauncherBadge kind={game.badges[0].kind} writeTarget={false} />
      ) : null}
      {game.running ? <StatusPill status="running" /> : null}
    </>
  );

  const appId = steamAppId(game);
  const meta: ReactNode = (
    <>
      {metaText(game, msg).map((part, index) => (
        <span key={index} className="games-meta__part">
          {index > 0 ? <span aria-hidden="true">· </span> : null}
          {part}
        </span>
      ))}
      {game.anti_cheat.length > 0 ? <Tag kind="antiCheat" label={t("tag.antiCheatNamed", { name: antiCheatNames(game, msg) })} /> : null}
      {expanded && appId ? <span className="games-meta__part">· {msg("games.card.appId", { id: appId })}</span> : null}
    </>
  );

  const slots = (
    <SlotRow>
      <SlotChip concept="fg" {...fg} onOpen={openSlot} />
      <SlotChip concept="sr" {...sr} onOpen={openSlot} />
    </SlotRow>
  );

  const statusNode: ReactNode =
    status || live.length > 0 ? (
      <>
        {status ? (
          <StateLine
            status={status.kind}
            {...(status.tool ? { tool: status.tool } : {})}
            {...(status.operation ? { operation: status.operation } : {})}
            {...(status.percent === undefined ? {} : { percent: status.percent })}
            {...(status.label ? { label: status.label } : {})}
            {...(status.reason ? { reason: status.reason } : {})}
          />
        ) : null}
        {busy ? <ProgressBar className="games-card__progress" label={status?.operation ?? t("common.progress")} {...(busy.progress === null ? {} : { value: busy.progress })} /> : null}
        {live.length > 0 ? <LiveStatus items={live} /> : null}
      </>
    ) : null;

  const actions = (
    <>
      <Button
        variant={running ? "running" : "neutral"}
        icon="play"
        loading={launching}
        disabled={launchDisabled}
        {...(launchReason ? { disabledReason: launchReason } : {})}
        aria-label={`${running ? t("action.running") : t("action.launch")}: ${title}`}
        onClick={() => onLaunch(id)}
      >
        {running ? t("action.running") : t("action.launch")}
      </Button>
      {primary ? (
        <Button
          variant={primary.variant}
          icon={primary.icon}
          disabled={Boolean(primaryReason)}
          {...(primaryReason ? { disabledReason: primaryReason } : {})}
          aria-label={`${primary.label}: ${title}`}
          onClick={primary.run}
        >
          {primary.label}
        </Button>
      ) : null}
      <Menu
        label={msg("games.card.more", { title })}
        align="end"
        items={menu}
        trigger={<IconButton icon="dots" label={msg("games.card.more", { title })} variant="ghost" />}
      />
    </>
  );

  const tabs: TabItem<CardTab>[] = [
    { id: "upscale", label: t("card.expandTab.generation"), icon: "layers" },
    { id: "mako", label: t("card.expandTab.mako"), icon: "sliders", disabled: game.frame_generation.kind === "off" },
    { id: "details", label: t("card.expandTab.details"), icon: "info" },
    { id: "logs", label: t("card.expandTab.logs"), icon: "list" },
  ];
  const changed = () => onChanged(id);
  const base = `games-${id}`;

  return (
    <GameCard
      data-game-id={id}
      className="games-card"
      title={title}
      headingLevel={3}
      cover={<GameCover src={coverSrc(game.cover)} title={title} dimmed={isDimmed(game)} />}
      badges={badges}
      meta={meta}
      slots={slots}
      status={statusNode}
      actions={actions}
      stripe={stripeOf(game)}
      dimmed={isDimmed(game)}
      expanded={expanded}
      onToggle={() => onToggle(id)}
      onKeyDown={(event) => {
        // Escape on the card itself folds it up; inside the card it only returns to the card.
        if (event.key === "Escape" && expanded && event.target === event.currentTarget) {
          event.preventDefault();
          onToggle(id);
        }
      }}
    >
      <Tabs
        items={tabs}
        active={tab}
        onChange={(next) => onOpen(id, next)}
        idBase={base}
        label={msg("games.card.tabs", { title })}
      />
      <TabPanel idBase={base} id="upscale" active={tab === "upscale"}>
        <UpscalePanel game={game} onChanged={changed} />
      </TabPanel>
      <TabPanel idBase={base} id="mako" active={tab === "mako"}>
        <MakoPanel game={game} onChanged={changed} />
      </TabPanel>
      <TabPanel idBase={base} id="details" active={tab === "details"}>
        <DetailsPanel game={game} onChanged={changed} />
      </TabPanel>
      <TabPanel idBase={base} id="logs" active={tab === "logs"}>
        <LogsPanel game={game} onChanged={changed} />
      </TabPanel>
    </GameCard>
  );
}

/** Re-renders only when this game's own data, its live state or the page's flags change. */
export const GameEntry = memo(GameEntryImpl);
