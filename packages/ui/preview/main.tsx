import { StrictMode, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import "../src/fonts.css";
import "../src/theme.css";
import "./preview.css";
import {
  AppShell,
  Banner,
  Button,
  Checkbox,
  CollapsibleSection,
  ComponentRow,
  ConceptPanel,
  ConfirmDialog,
  DownloadTable,
  EmptyState,
  ExplainBox,
  Field,
  FilterGroup,
  GameCard,
  GameCardList,
  GameCover,
  I18nProvider,
  Icon,
  IconButton,
  KeyValueList as KeyValue,
  LauncherBadge,
  LauncherStatusPill,
  LiveStatus,
  LogDrawer,
  Menu,
  MergedLaunchers,
  NumberField,
  OverlayCard,
  PendingBar,
  PickRow,
  PlanBar,
  Pill,
  PowerSetSwitcher,
  ProgressBar,
  Radio,
  RadioCardList,
  SearchField,
  Segmented,
  Select,
  ShaderList,
  SlotChip,
  SlotPopover,
  SlotRow,
  Slider,
  Spinner,
  StateLine,
  StatusChip,
  StatusPill,
  StepList,
  Switch,
  TabPanel,
  Tabs,
  Tag,
  ThemeProvider,
  Toast,
  Tooltip,
  TopNav,
  WarningText,
  Wizard,
  WizardStep,
  iconNames,
  statusKinds,
  useT,
  type DialogTone,
  type Language,
  type RadioCardOption,
  type ShaderEffect,
  type ThemePreference,
} from "../src";

const params = new URLSearchParams(window.location.search);
const initialTheme = (params.get("theme") as ThemePreference | null) ?? "dark";
const initialLang = (params.get("lang") as Language | null) ?? "zh-TW";
const dialogParam = params.get("dialog") as DialogTone | null;

// Sample data only: game names, versions and sizes are made up (as in the design mockups).
const sample = {
  "zh-TW": {
    fgValue: "MAKO FG · 自適應 120 FPS",
    srValue: "FSR 4.1 Lite Lossy",
    fgFixed: "MAKO FG · 固定 ×2",
    srHelix: "HelixSR Scaler · HLX DLSS",
    repairWhy: "遊戲更新後，dxgi.dll 被換回遊戲原本的檔案",
    updateWhy: "HelixSR 3.3 可用（這款遊戲用的是 3.2.1）",
    plan: "先移除 FSR 3 並還原檔案，再放入新的 DLL（下載 9 MB）。啟動選項不需要改。補幀不受影響。",
    games: ["星海旅人", "霧鎖群島", "鐵幕行動", "晨光餐館"],
    live: ["MAKO 運作中：自適應，目標 120（最高 ×3）", "OptiScaler 已載入（winmm.dll）", "FSR 4.1 Lite Lossy 尚未載入"],
    hint: "在遊戲中選擇 DLSS",
    meta: "Direct3D 12 · 內建 DLSS · 反作弊",
    log: ["已為「星海旅人」啟用 MAKO", "無法寫入啟動選項，已還原", "掃描完成：128 款遊戲"],
    lossy: "Lossy 比 Exact 快，但畫面與 AMD 的並不相同。以下是上游的 WARNING.txt 原文。",
    shaderNames: ["鮮豔度", "清晰度", "底片顆粒"],
    makoModel: "補幀模型",
  },
  en: {
    fgValue: "MAKO FG · Adaptive 120 FPS",
    srValue: "FSR 4.1 Lite Lossy",
    fgFixed: "MAKO FG · Fixed ×2",
    srHelix: "HelixSR Scaler · HLX DLSS",
    repairWhy: "dxgi.dll was replaced by the game's own file after an update",
    updateWhy: "HelixSR 3.3 is available (this game uses 3.2.1)",
    plan: "Removes FSR 3 and restores its files first, then puts the new DLL in place (9 MB download). Launch options do not change. Frame generation is not affected.",
    games: ["Star Voyager", "Misty Isles", "Iron Curtain Ops", "Dawn Diner"],
    live: ["MAKO running: adaptive, target 120 (up to ×3)", "OptiScaler loaded (winmm.dll)", "FSR 4.1 Lite Lossy not loaded yet"],
    hint: "Select DLSS in the game",
    meta: "Direct3D 12 · Built-in DLSS · Anti-cheat",
    log: ["Enabled MAKO for “Star Voyager”", "Could not write the launch options; rolled back", "Scan finished: 128 games"],
    lossy: "Lossy is faster than Exact but does not give AMD's picture. Below is the upstream WARNING.txt, unchanged.",
    shaderNames: ["Vibrance", "Clarity", "Film grain"],
    makoModel: "Frame generation model",
  },
} as const;

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="pv-section">
      <h2>{title}</h2>
      {children}
    </section>
  );
}

function Labeled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="pv-col">
      <span className="pv-label">{label}</span>
      {children}
    </div>
  );
}

function Gallery({ lang }: { lang: Language }) {
  const t = useT();
  const s = sample[lang];
  const [tab, setTab] = useState("one");
  const [nav, setNav] = useState("games");
  const [seg, setSeg] = useState("adaptive");
  const [seg2, setSeg2] = useState("base");
  const [sw, setSw] = useState(true);
  const [slider, setSlider] = useState(3);
  const [num, setNum] = useState(120);
  const [filter, setFilter] = useState(["all"]);
  const [launchers, setLaunchers] = useState(["steam", "heroic", "lutris"]);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("attention");
  const [expanded, setExpanded] = useState<string | null>("a");
  const [cardTab, setCardTab] = useState("generation");
  const [upscale, setUpscale] = useState("lite_lossy");
  const [logOpen, setLogOpen] = useState(true);
  const [dialog, setDialog] = useState<DialogTone | null>(dialogParam);
  const [wizard, setWizard] = useState("download");
  const [picks, setPicks] = useState({ mako: true, opti: true, lossless: false });
  const [effects, setEffects] = useState<ShaderEffect[]>([
    {
      id: "vibrance",
      label: s.shaderNames[0],
      enabled: true,
      params: [
        { name: "Vibrance", label: s.shaderNames[0], type: "float", min: -1, max: 1, step: 0.05, value: 0.15, modified: true },
        { name: "VibranceRGBBalance", label: "RGB", type: "vector", components: ["R", "G", "B"], min: 0, max: 10, value: [1, 1, 1] },
      ],
    },
    { id: "clarity", label: s.shaderNames[1], enabled: false },
    { id: "film_grain", label: s.shaderNames[2], enabled: false },
  ]);

  const options: RadioCardOption[] = [
    { id: "none", name: t("upscale.none") },
    {
      id: "fsr41",
      name: t("upscale.fsr41"),
      side: t("upscale.sizeToDownload", { size: "9 MB" }),
      description: t("upscale.hint.selectInGame"),
      children: [
        { id: "lite_lossy", name: t("upscale.fsr41.liteLossy"), recommended: true, current: true, description: t("upscale.hint.liteLossy"), side: "4.1.2l" },
        { id: "lite", name: t("upscale.fsr41.lite"), description: t("upscale.hint.lite") },
        { id: "exact", name: t("upscale.fsr41.exact"), description: t("upscale.hint.exact") },
        { id: "native", name: t("upscale.fsr41.native"), availability: "unavailable", reason: t("reason.gpuUnsupported") },
      ],
    },
    { id: "fsr3", name: t("upscale.fsr3"), side: "3.1.4" },
    { id: "helixsr", name: t("upscale.helixsr"), availability: "unavailable", reason: t("reason.needsBuild"), reasonAction: <a href="#updates" style={{ color: "inherit" }}>{t("reason.goToUpdates")}</a> },
    { id: "anr", name: t("upscale.anrFg"), experimental: true, conceptHint: "fg", availability: "unavailable", reason: t("reason.needsApi", { api: "Direct3D 12", current: "Vulkan" }) },
  ];

  const dialogs: Array<{ tone: DialogTone; title: string; body: ReactNode; confirm: string; variant: "primary" | "danger" | "install" }> = [
    { tone: "consent", title: t("dialog.download.title", { count: 3 }), body: <DownloadTable items={[{ name: "MAKO Renderer 5.0", source: "github.com/…", size: "21 MB" }, { name: "OptiScaler", source: "github.com/…", size: "11 MB" }, { name: "FSR 4.1 Lite", source: "github.com/…", size: "9 MB" }]} total="41 MB" />, confirm: t("dialog.download.confirm"), variant: "primary" },
    { tone: "warning", title: t("dialog.lossy.title", { name: "FSR 4.1 Lite Lossy" }), body: (<><p>{s.lossy}</p><WarningText label="WARNING.txt" text={"Lite Lossy runs the network on every other frame.\nExpect shimmering on fine detail, slight ghosting in fast motion.\n\n(upstream text, unchanged)"} /></>), confirm: t("dialog.lossy.confirm"), variant: "primary" },
    { tone: "danger", title: t("dialog.antiCheat.title", { name: "FSR 4.1", anticheat: "EAC" }), body: <p>{t("banner.antiCheat", { name: "EAC" })}</p>, confirm: t("dialog.antiCheat.confirm"), variant: "danger" },
    { tone: "experimental", title: t("dialog.experimental.title", { name: "ANR FG" }), body: <p>{t("tag.experimental")}</p>, confirm: t("dialog.experimental.confirm", { name: "ANR FG" }), variant: "primary" },
  ];
  const open = dialogs.find((d) => d.tone === dialog);

  return (
    <div className="pv-page">
      <Section title="App shell">
        <div className="pv-box">
          <AppShell
            nav={
              <TopNav
                active={nav}
                onChange={setNav}
                items={[
                  { id: "games", label: t("nav.games"), icon: "gamepad" },
                  { id: "updates", label: t("nav.updates"), icon: "box", badge: 2 },
                  { id: "tools", label: t("nav.tools"), icon: "tool" },
                  { id: "settings", label: t("nav.settings"), icon: "sliders" },
                ]}
              />
            }
            statusSlot={
              <>
                <LauncherStatusPill launchers={[{ id: "steam", running: true, writeMode: "live" }, { id: "heroic", running: false }, { id: "lutris", running: false }]} />
                <Pill icon="cube">AMD Radeon RX 7800 XT</Pill>
                <Button variant="update" icon="up">
                  {t("topbar.updateAll", { count: 2 })}
                </Button>
                <IconButton icon="refresh" label={t("topbar.rescan")} />
              </>
            }
            banners={
              <>
                <Banner icon="swap" title={t("banner.foreign", { count: 3 })} action={<Button size="sm" variant="switch">{t("action.view")}</Button>} dismissible />
                <Banner tone="warn" title={t("banner.scanError", { launcher: "Lutris" })} action={<><Button size="sm">{t("action.retry")}</Button><Button size="sm" variant="ghost">{t("action.viewLog")}</Button></>} />
              </>
            }
          >
            <div className="pv-row">
              <SearchField value={query} onChange={setQuery} placeholder={t("filter.search.placeholder")} shortcut="Ctrl F" style={{ flex: "1 1 260px" } as never} />
              <FilterGroup
                label={t("filter.status.label")}
                selected={filter}
                onChange={setFilter}
                options={[
                  { id: "all", label: t("filter.status.all"), count: 128 },
                  { id: "configured", label: t("filter.status.configured"), count: 12 },
                  { id: "not", label: t("filter.status.notConfigured"), count: 116, icon: "circle" },
                  { id: "attention", label: t("filter.status.needsAttention"), count: 3, icon: "warn" },
                  { id: "running", label: t("filter.status.running"), count: 1, icon: "play" },
                ]}
              />
            </div>
            <div className="pv-row">
              <FilterGroup multi label={t("filter.launchers")} selected={launchers} onChange={setLaunchers} options={[{ id: "steam", label: "Steam", count: 96 }, { id: "heroic", label: "Heroic", count: 24 }, { id: "lutris", label: "Lutris", count: 8 }]} />
              <Select size="sm" label={t("filter.sort.label")} prefix={`${t("filter.sort.label")}:`} value={sort} onChange={setSort} options={[{ value: "attention", label: t("filter.sort.attention") }, { value: "name", label: t("filter.sort.name") }]} />
            </div>
          </AppShell>
        </div>
      </Section>

      <Section title="Game cards">
        <GameCardList label={t("nav.games")}>
          <GameCard
            title={s.games[0]}
            cover={<GameCover title={s.games[0]} />}
            badges={<><StatusPill status="running" /><LauncherBadge kind="steam" /></>}
            meta={s.meta}
            stripe="running"
            slots={<SlotRow><SlotChip concept="fg" state="on" value={s.fgValue} onOpen={() => {}} /><SlotChip concept="sr" state="on" value={s.srValue} onOpen={() => {}} /></SlotRow>}
            status={<LiveStatus items={[{ result: "loaded", text: s.live[0] ?? "" }, { result: "loaded", text: s.live[1] ?? "" }, { result: "waiting", text: s.live[2] ?? "", hint: s.hint }]} />}
            actions={<Button variant="running" icon="play" disabled>{t("action.running")}</Button>}
            expanded={expanded === "a"}
            onToggle={() => setExpanded(expanded === "a" ? null : "a")}
          >
            <Tabs
              label={t("card.slots")}
              idBase="card-a"
              active={cardTab}
              onChange={setCardTab}
              items={[
                { id: "generation", label: t("card.expandTab.generation") },
                { id: "mako", label: t("card.expandTab.mako") },
                { id: "details", label: t("card.expandTab.details") },
                { id: "logs", label: t("card.expandTab.logs"), badge: 1 },
              ]}
            />
            <TabPanel idBase="card-a" id="generation" active={cardTab === "generation"}>
              <div className="pv-grid2" style={{ gridTemplateColumns: "minmax(0,1fr) minmax(0,1.25fr)" }}>
                <ConceptPanel concept="fg">
                  <Field label={t("mako.useInGame")}>{({ labelId }) => <Switch labelledBy={labelId} checked={sw} onChange={setSw} />}</Field>
                  <Field label={s.makoModel} layout="stacked">
                    <Select label={s.makoModel} value="mako-fg" onChange={() => {}} options={[{ value: "mako-fg", label: t("setting.fg_model.option.mako-fg") }, { value: "lsfg-quality", label: t("setting.fg_model.option.lsfg-quality"), disabled: true, reason: t("reason.needsLossless") }]} />
                  </Field>
                  <Field label={t("mako.mode")} layout="stacked">
                    <Segmented label={t("mako.mode")} full value={seg} onChange={setSeg} options={[{ value: "fixed", label: t("mako.modeFixed") }, { value: "adaptive", label: t("mako.modeAdaptive") }]} />
                  </Field>
                  <Field label={t("setting.target_fps.label")} layout="stacked" help={t("setting.target_fps.desc")} restart>
                    <NumberField label={t("setting.target_fps.label")} unit="FPS" min={10} max={1000} value={num} onChange={setNum} />
                  </Field>
                  <Field label={t("setting.multiplier.label")} layout="stacked" value={`${slider}x`} modified>
                    <Slider label={t("setting.multiplier.label")} min={2} max={5} value={slider} onChange={setSlider} format={(v) => `${v}x`} showValue={false} />
                  </Field>
                  <Button size="sm" icon="sliders">{t("mako.allSettings")}</Button>
                  <ExplainBox icon="info">{t("concept.both")}</ExplainBox>
                </ConceptPanel>
                <ConceptPanel concept="sr">
                  <Banner tone="warn" icon="shield" title={t("banner.antiCheat", { name: "EAC" })} />
                  <RadioCardList label={t("upscale.group")} options={options} value={upscale} onChange={setUpscale} />
                  <PlanBar summary={s.plan} primaryLabel={t("action.switchTo", { name: "FSR 4.1 Exact" })} onConfirm={() => {}} onCancel={() => {}} />
                </ConceptPanel>
              </div>
            </TabPanel>
          </GameCard>
          <GameCard
            title={s.games[1]}
            cover={<GameCover title={s.games[1]} />}
            badges={<LauncherBadge kind="heroic_gog" writeTarget />}
            meta={s.meta}
            stripe="repair"
            slots={<SlotRow><SlotChip concept="fg" state="off" onOpen={() => {}} /><SlotChip concept="sr" state="on" value="FSR 4.1 Exact" onOpen={() => {}} /></SlotRow>}
            status={<StateLine status="needsRepair" reason={s.repairWhy} />}
            actions={<><Button icon="play">{t("action.launch")}</Button><Button variant="install" icon="wrench">{t("action.repair")}</Button></>}
            onToggle={() => {}}
          />
          <GameCard
            title={s.games[2]}
            cover={<GameCover title={s.games[2]} />}
            badges={<MergedLaunchers entries={[{ kind: "heroic_epic", writeTarget: true }, { kind: "shortcut" }]} />}
            meta={s.meta}
            stripe="update"
            slots={<SlotRow><SlotChip concept="fg" state="on" value={s.fgFixed} onOpen={() => {}} /><SlotChip concept="sr" state="on" value={s.srHelix} onOpen={() => {}} /></SlotRow>}
            status={<StateLine status="updateAvailable" reason={s.updateWhy} />}
            actions={<><Button icon="play">{t("action.launch")}</Button><Button variant="update" icon="up">{t("action.update")}</Button></>}
            onToggle={() => {}}
          />
          <GameCard
            title={s.games[3]}
            cover={<GameCover title={s.games[3]} />}
            badges={<LauncherBadge kind="lutris" />}
            stripe="foreign"
            slots={<SlotRow><SlotChip concept="fg" state="external" value="Decky Framegen" /><SlotChip concept="sr" state="off" onOpen={() => {}} /></SlotRow>}
            status={<StateLine status="foreignInstall" tool="Decky Framegen" />}
            actions={<Button variant="switch" icon="swap">{t("action.takeOver")}</Button>}
            onToggle={() => {}}
          />
          <GameCard
            title={s.games[0] + " II"}
            cover={<GameCover title={s.games[0] + " II"} />}
            badges={<LauncherBadge kind="steam" />}
            slots={<SlotRow><SlotChip concept="fg" state="installing" value="MAKO" progress={62} /><SlotChip concept="sr" state="unavailable" reason={t("upscaleBlock.no_upscaler_in_game")} /></SlotRow>}
            status={<><StateLine status="working" operation={t("work.installing")} percent={62} /><ProgressBar value={62} label={t("work.installing")} /></>}
            actions={<Button disabled icon="play">{t("action.launch")}</Button>}
          />
          <GameCard
            title={s.games[1] + " (HD)"}
            cover={<GameCover title={s.games[1] + " (HD)"} dimmed />}
            badges={<LauncherBadge kind="heroic_amazon" />}
            dimmed
            slots={<SlotRow><SlotChip concept="fg" state="off" /><SlotChip concept="sr" state="off" /></SlotRow>}
            status={<StateLine status="libraryOffline" />}
          />
          <GameCard title="" loading cover={<GameCover title="" loading />} />
        </GameCardList>
      </Section>

      <Section title="Buttons, icon buttons, tooltips, spinner">
        <div className="pv-row">
          {(["neutral", "primary", "install", "switch", "update", "remove", "ghost", "running"] as const).map((v) => (
            <Button key={v} variant={v} icon={v === "install" ? "wrench" : v === "update" ? "up" : v === "remove" ? "trash" : v === "switch" ? "swap" : undefined}>
              {v}
            </Button>
          ))}
        </div>
        <div className="pv-row">
          {(["neutral", "primary", "install", "switch", "update", "remove"] as const).map((v) => (
            <Button key={v} variant={v} size="sm">
              {v} sm
            </Button>
          ))}
          <Button disabled>disabled</Button>
          <Button disabled disabledReason={t("reason.gameRunning")}>
            {t("action.update")}
          </Button>
          <Button loading variant="primary">
            {t("action.apply")}
          </Button>
          <IconButton icon="refresh" label={t("topbar.rescan")} />
          <IconButton icon="x" label={t("action.close")} variant="ghost" size="sm" />
          <Tooltip content={t("topbar.rescan")}>
            <Button variant="neutral">Tooltip</Button>
          </Tooltip>
          <Spinner label={t("common.loading")} />
        </div>
        <div className="pv-row">
          <span className="pv-label">Icons</span>
          {iconNames.map((n) => (
            <Icon key={n} name={n} size="lg" title={n} />
          ))}
        </div>
      </Section>

      <Section title="Status, tags, launchers, slots">
        <div className="pv-row">
          {statusKinds.map((k) => (
            <StatusPill key={k} status={k} tool="Decky Framegen" operation={t("work.installing")} percent={62} version="3.3" />
          ))}
        </div>
        <div className="pv-row">
          {(["ok", "warn", "danger", "info", "idle", "fg", "sr"] as const).map((tone) => (
            <StatusChip key={tone} tone={tone} icon={tone === "fg" ? "fg" : tone === "sr" ? "sr" : undefined} live={tone === "ok"}>
              {tone}
            </StatusChip>
          ))}
          <Tag kind="recommended" />
          <Tag kind="experimental" />
          <Tag kind="antiCheat" label={t("tag.antiCheatNamed", { name: "EAC" })} />
          <Tag kind="restart" />
          <Tag kind="modified" />
          <Tag kind="neutral" label={t("tag.autoByGpu")} />
          <Tag kind="fgTech" />
          <Tag kind="inUse" />
        </div>
        <div className="pv-row">
          {(["steam", "shortcut", "heroic_epic", "heroic_gog", "heroic_amazon", "heroic_sideload", "lutris"] as const).map((k) => (
            <LauncherBadge key={k} kind={k} />
          ))}
          <LauncherBadge kind="steam" writeTarget />
        </div>
        <div className="pv-grid2">
          <div className="pv-col">
            <span className="pv-label">fg</span>
            <SlotRow>
              <SlotChip concept="fg" state="on" value={s.fgValue} onOpen={() => {}} />
              <SlotChip concept="fg" state="off" onOpen={() => {}} />
              <SlotChip concept="fg" state="unavailable" reason={t("reason.needsLossless")} />
              <SlotChip concept="fg" state="external" value="MAKO Decky" />
              <SlotChip concept="fg" state="installing" value="MAKO" progress={30} />
            </SlotRow>
          </div>
          <div className="pv-col">
            <span className="pv-label">sr</span>
            <SlotRow>
              <SlotChip concept="sr" state="on" value={s.srValue} onOpen={() => {}} />
              <SlotChip concept="sr" state="off" onOpen={() => {}} />
              <SlotChip concept="sr" state="unavailable" reason={t("upscaleBlock.native_linux")} />
              <SlotChip concept="sr" state="external" value="HelixSR Manager" />
              <SlotChip concept="sr" state="installing" value="FSR 4.1" />
            </SlotRow>
          </div>
        </div>
        <div className="pv-row" style={{ alignItems: "flex-start", minHeight: 150 }}>
          <SlotPopover chip={{ concept: "fg", state: "on", value: s.fgValue }} label={t("slot.fgFull")} defaultOpen>
            <Field label={t("mako.useInGame")}>{({ labelId }) => <Switch labelledBy={labelId} defaultChecked />}</Field>
            <Segmented label={t("mako.mode")} full defaultValue="adaptive" options={[{ value: "fixed", label: t("mako.modeFixed") }, { value: "adaptive", label: t("mako.modeAdaptive") }]} />
          </SlotPopover>
        </div>
      </Section>

      <Section title="Controls">
        <div className="pv-grid3">
          <Labeled label="Segmented gradient">
            <Segmented label="x" value={seg} onChange={setSeg} options={[{ value: "fixed", label: t("mako.modeFixed") }, { value: "adaptive", label: t("mako.modeAdaptive") }, { value: "off", label: t("slot.off"), disabled: true, reason: "n/a" }]} />
          </Labeled>
          <Labeled label="Segmented crystal">
            <Segmented variant="crystal" label="y" value={seg2} onChange={setSeg2} options={[{ value: "base", label: t("power.base") }, { value: "handheld", label: t("power.handheld"), icon: "battery" }, { value: "docked", label: t("power.docked"), icon: "plug" }]} />
          </Labeled>
          <Labeled label="Switch / Checkbox / Radio">
            <div className="pv-row">
              <Switch label="a" checked={sw} onChange={setSw} />
              <Switch label="b" checked={false} onChange={() => {}} />
              <Switch label="c" checked disabled onChange={() => {}} />
              <Checkbox label={t("settings.showToast")} checked={sw} onChange={setSw} />
              <Checkbox label="indeterminate" checked={false} indeterminate onChange={() => {}} />
              <Radio name="r" value="1" label="Radio" checked onChange={() => {}} description="description" />
            </div>
          </Labeled>
          <Labeled label="Slider / Number / Select">
            <Slider label="s" min={2} max={5} value={slider} onChange={setSlider} format={(v) => `${v}x`} />
            <NumberField label="n" value={0} offLabel={t("setting.value.off")} unit="FPS" onChange={() => {}} />
            <NumberField label="n2" value={5000} max={1000} unit="FPS" onChange={() => {}} />
            <Select label="sel" options={[{ value: "a", label: "FSR 4.1" }]} value="a" onChange={() => {}} />
          </Labeled>
          <Labeled label="Menu (open)">
            <div style={{ minHeight: 190 }}>
            <Menu
              label="More"
              trigger={<IconButton icon="dots" label={t("action.more")} />}
              defaultOpen
              items={[
                { id: "1", label: t("card.menu.openFolder"), icon: "folder", onSelect: () => {} },
                { id: "2", label: t("card.menu.viewLog"), icon: "list", disabled: true, reason: t("empty.noLog"), onSelect: () => {} },
                { id: "s", separator: true },
                { id: "3", label: t("card.menu.removeAll"), icon: "trash", tone: "danger", onSelect: () => {} },
              ]}
            />
            </div>
          </Labeled>
          <Labeled label="Tabs (underline, pill)">
            <Tabs label="t" active={tab} onChange={setTab} items={[{ id: "one", label: "One" }, { id: "two", label: "Two", badge: 3 }, { id: "three", label: "Three" }]} />
            <Tabs variant="pill" label="p" active={tab} onChange={setTab} items={[{ id: "one", label: "One", icon: "gamepad" }, { id: "two", label: "Two" }]} />
          </Labeled>
        </div>
        <div className="pv-grid2">
          <div className="pv-col">
            <span className="pv-label">PowerSetSwitcher / PendingBar</span>
            <PowerSetSwitcher sets={["base", "handheld", "docked"]} editing={seg2 as "base"} active="handheld" onChange={(v) => setSeg2(v)} />
            <PendingBar count={3} target="mako" onApply={() => {}} onDiscard={() => {}} />
            <PendingBar count={1} error="flow_scale: 0.1" onApply={() => {}} onDiscard={() => {}} />
          </div>
          <div className="pv-col">
            <span className="pv-label">PlanBar (applying / error)</span>
            <PlanBar summary="" primaryLabel="" onConfirm={() => {}} onCancel={() => {}} progress={55} progressLabel={t("plan.applying")} />
            <PlanBar summary="" primaryLabel="" onConfirm={() => {}} onCancel={() => {}} error="WINEDLLOVERRIDES" onViewLog={() => {}} />
            <ProgressBar label="p" showValue value={40} />
            <ProgressBar label="p" />
          </div>
        </div>
      </Section>

      <Section title="Panels, lists and tables">
        <div className="pv-grid2">
          <div className="pv-col">
            <CollapsibleSection title={t("mako.allSettings")} summary="12" defaultOpen>
              <ShaderList
                label="Shaders"
                effects={effects}
                onToggle={(id, enabled) => setEffects((e) => e.map((x) => (x.id === id ? { ...x, enabled } : x)))}
                onReorder={(from, to) => setEffects((e) => { const next = [...e]; const [m] = next.splice(from, 1); if (m) next.splice(to, 0, m); return next; })}
                onReset={() => {}}
                onParamChange={() => {}}
              />
            </CollapsibleSection>
            <CollapsibleSection title={t("setting.section.scaling.label")} summary={t("setting.value.off")}>
              <p>{t("setting.scaling_enabled.desc")}</p>
            </CollapsibleSection>
            <Field label={t("setting.scaling_method.label")} help={t("setting.scaling_method.desc")} restart modified>
              <Select size="sm" label="m" value="mako" onChange={() => {}} options={[{ value: "mako", label: t("setting.scaling_method.option.mako") }]} />
            </Field>
          </div>
          <div className="pv-col">
            <KeyValueListDemo lang={lang} />
            <DownloadTable items={[{ name: "OptiScaler", source: "github.com/optiscaler", license: "MIT", size: "11 MB" }, { name: "FSR 4.1 Lite", source: "github.com/…", license: "AMD", size: "9 MB" }]} total="20 MB" />
          </div>
        </div>
        <ComponentRow concept="sr" name="FSR 4.1 DLL" tags={<Tag kind="neutral" label={t("tag.autoByGpu")} />} description="Lite Lossy / Lite / Exact / Lossy" usedBy={t("updates.usedBy", { count: 4 })} installed="dll-2026-10-29" latest="dll-2026-11-20" hasUpdate status={<StatusPill status="updateAvailable" />} actions={<Button size="sm" variant="update">{t("action.update")}</Button>} />
        <ComponentRow concept="fg" name="MAKO Renderer" description="Vulkan layer" installed="5.0.1" latest="5.0.1" status={<StatusPill status="upToDate" />} />
        <ComponentRow
          concept="sr"
          name="HelixSR"
          tags={<Tag kind="experimental" />}
          installed="3.2.1"
          latest="3.3"
          hasUpdate
          status={<StatusPill status="building" />}
          actions={<Button size="sm">{t("updates.cancelBuild")}</Button>}
          extra={<StepList label="steps" steps={[{ label: "Download", state: "done" }, { label: "Build the network", state: "now", progress: 62 }, { label: "NVIDIA DLSS file", state: "ask" }, { label: "Install", state: "todo" }]} />}
        />
        <div className="pv-grid2">
          <PickRow checked={picks.mako} onChange={(v) => setPicks({ ...picks, mako: v })} concept="fg" name="MAKO Renderer" size="21 MB" description={t("concept.fg.tagline")} tags={<Tag kind="recommended" />} />
          <PickRow checked={picks.opti} onChange={(v) => setPicks({ ...picks, opti: v })} concept="sr" name="OptiScaler + FSR 4.1" size="20 MB" description={t("concept.sr.tagline")} tags={<Tag kind="recommended" />} />
          <PickRow checked={false} onChange={() => {}} concept="fg" name="Lossless Scaling" disabledReason={t("reason.needsLossless")} />
        </div>
      </Section>

      <Section title="Messages: banners, toasts, overlay, empty state, activity">
        <div className="pv-grid2">
          <div className="pv-col">
            <Banner title={t("banner.offline", { date: "2026-11-20" })} />
            <Banner title={t("banner.makoMissing")} action={<Button size="sm" variant="install">{t("action.install")}</Button>} />
            <Banner tone="warn" title={t("banner.antiCheat", { name: "EAC" })} />
            <Banner tone="danger" title={t("banner.error")} body={t("unavailable.folder_unknown")} action={<Button size="sm">{t("action.retry")}</Button>} />
            <Toast tone="ok" title={t("overlay.allLoaded")} body={s.live[1]} onDismiss={() => {}} />
            <Toast tone="warn" title={t("status.updateAvailable")} body={s.updateWhy} action={<Button size="sm" variant="update">{t("action.update")}</Button>} />
            <Toast tone="danger" title={t("plan.errorTitle")} body="…" onDismiss={() => {}} />
          </div>
          <div className="pv-col">
            <div className="pv-screen">
              <OverlayCard game={s.games[0]} durationMs={600000} items={[{ concept: "fg", result: "loaded", text: s.fgFixed }, { concept: "sr", result: "waiting", text: s.srValue, hint: t("overlay.waitingSr") }]} />
            </div>
            <div className="pv-screen">
              <OverlayCard variant="warning" game={s.games[0]} durationMs={600000} items={[{ concept: "fg", result: "notLoaded", text: "MAKO FG ×2", hint: t("overlay.makoNotLoaded", { name: s.games[0] }) }, { concept: "sr", result: "loaded", text: s.srValue }]} />
            </div>
            <EmptyState icon="search" title={t("empty.noMatches.title")} body={t("empty.noMatches.body")} actions={<Button size="sm">{t("filter.clear")}</Button>} />
          </div>
        </div>
        <LogDrawer
          open={logOpen}
          onOpenChange={setLogOpen}
          onViewLog={() => {}}
          entries={[
            { id: "1", time: "12:04:31", game: s.games[0], message: s.log[0] ?? "" },
            { id: "2", time: "12:05:02", game: s.games[1], message: s.log[1] ?? "", level: "error", detail: "~/.steam/steam/userdata/…/localconfig.vdf" },
            { id: "3", time: "12:06:40", message: s.log[2] ?? "" },
          ]}
        />
        <LogDrawer entries={[{ id: "1", time: "12:06:40", message: s.log[2] ?? "" }]} />
      </Section>

      <Section title="Wizard and dialogs">
        <Wizard
          current={wizard}
          onNext={() => setWizard(wizard === "download" ? "done" : "download")}
          onBack={() => setWizard("scan")}
          onSkip={() => {}}
          nextLabel={t("action.downloadAndInstall", { size: "41 MB" })}
          steps={[
            { id: "language", label: t("wizard.step.language") },
            { id: "scan", label: t("wizard.step.scan") },
            { id: "import", label: t("wizard.step.import") },
            { id: "download", label: t("wizard.step.download") },
            { id: "done", label: t("wizard.step.done") },
          ]}
        >
          <WizardStep title={t("wizard.step.download")} description={t("concept.both")}>
            <PickRow checked={picks.mako} onChange={(v) => setPicks({ ...picks, mako: v })} concept="fg" name="MAKO Renderer" size="21 MB" description={t("concept.fg.tagline")} tags={<Tag kind="recommended" />} />
            <PickRow checked={picks.opti} onChange={(v) => setPicks({ ...picks, opti: v })} concept="sr" name="OptiScaler + FSR 4.1" size="20 MB" description={t("concept.sr.tagline")} />
            <PickRow checked={false} onChange={() => {}} name="Lossless Scaling" disabledReason={t("reason.needsLossless")} />
          </WizardStep>
        </Wizard>
        <div className="pv-row">
          {dialogs.map((d) => (
            <Button key={d.tone} onClick={() => setDialog(d.tone)}>
              {d.tone}
            </Button>
          ))}
        </div>
        <ConfirmDialog
          open={Boolean(open)}
          onClose={() => setDialog(null)}
          tone={open?.tone}
          title={open?.title ?? ""}
          width="lg"
          secondaryLeft={open?.tone === "warning" ? { label: t("dialog.lossy.useExact"), onClick: () => setDialog(null) } : undefined}
          actions={[
            { label: t("action.cancel"), default: true, onClick: () => setDialog(null) },
            { label: open?.confirm ?? "", variant: open?.variant ?? "primary", onClick: () => setDialog(null) },
          ]}
        >
          {open?.body}
        </ConfirmDialog>
      </Section>

      <Section title="Decky panel (300 px, decky density, stacked slots)">
        <ThemeProvider theme="dark" density="decky">
          <div className="pv-deck">
            <div className="pv-col">
              <strong style={{ fontFamily: "var(--font-display)", fontSize: 17 }}>{s.games[0]}</strong>
              <SlotRow stacked>
                <SlotChip concept="fg" state="on" value={s.fgFixed} />
                <SlotChip concept="sr" state="on" value={s.srValue} />
              </SlotRow>
              <LiveStatus layout="stack" items={[{ result: "loaded", text: s.live[1] ?? "" }, { result: "waiting", text: s.live[2] ?? "", hint: s.hint }]} />
              <Button variant="install" icon="wrench" style={{ width: "100%", height: 44 }}>{t("action.repair")}</Button>
              <Field label={t("mako.useInGame")}>{({ labelId }) => <Switch labelledBy={labelId} defaultChecked />}</Field>
              <Segmented full label="s" defaultValue="adaptive" options={[{ value: "fixed", label: t("mako.modeFixed") }, { value: "adaptive", label: t("mako.modeAdaptive") }]} />
            </div>
          </div>
        </ThemeProvider>
      </Section>
    </div>
  );
}

function KeyValueListDemo({ lang }: { lang: Language }) {
  const t = useT();
  return (
    <div className="pv-col">
      <ExplainBox icon="info">{lang === "en" ? "Details tab" : "詳細資訊分頁"}</ExplainBox>
      <KeyValue
        rows={[
          { key: t("details.api"), value: "Direct3D 12" },
          { key: t("details.antiCheat"), value: "EAC" },
          { key: t("details.exeFolder"), value: "/home/deck/.steam/steam/steamapps/common/Star Voyager/Binaries/Win64", mono: true, copy: true },
          { key: t("details.launchOptions"), value: "WINEDLLOVERRIDES=winmm=n,b mako-launch %command%", mono: true, copy: true },
        ]}
      />
    </div>
  );
}

function App() {
  const [theme, setTheme] = useState<ThemePreference>(initialTheme);
  const [lang, setLang] = useState<Language>(initialLang);
  return (
    <I18nProvider language={lang}>
      <ThemeProvider theme={theme} backdrop>
        <div className="pv-page" style={{ paddingBottom: 0 }}>
          <div className="pv-bar">
            <h1>@fgsa/ui</h1>
            <Segmented variant="crystal" label="Theme" value={theme} onChange={setTheme} options={[{ value: "auto", label: "auto" }, { value: "dark", label: "dark" }, { value: "light", label: "light" }]} />
            <Segmented variant="crystal" label="Language" value={lang} onChange={setLang} options={[{ value: "zh-TW", label: "台灣正體中文" }, { value: "en", label: "English" }]} />
          </div>
        </div>
        <Gallery lang={lang} key={lang} />
      </ThemeProvider>
    </I18nProvider>
  );
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
