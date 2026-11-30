import { useMemo, useState, type KeyboardEvent } from "react";
import { api, Banner, Button, ConfirmDialog, EmptyState, PendingBar, PowerSetSwitcher, Spinner, Tag, type PowerSetId } from "@fgsa/ui";
import { useClient, useErrorMessage, useRpc } from "../hooks";
import { useMessages } from "../messages";
import { useRouter } from "../router";
import type { GameDto } from "../panels/types";
import { describeApplyError } from "./applyError";
import type { MakoValue } from "./rules";
import { ShaderPanel } from "./ShaderPanel";
import { SettingsForm } from "./SettingsForm";
import { chainChanged, currentChain, noShaderEdits, paramChanges, shaderChangeCount, type ShaderEdits } from "./shaders";
import { effectiveEdits, sameValue, shownValues } from "./staging";
import "./mako.css";

const REFETCH_ON = ["games_rescanned", "game_changed"] as const;

/** The MAKO settings panel of the expanded game card (see `panels/MakoPanel.tsx`). */
export function MakoSettings({ game, onChanged }: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  const router = useRouter();
  if (!game.mako_managed) {
    return (
      <EmptyState
        data-testid="mako-not-managed"
        className="mako-state"
        icon="sliders"
        title={msg("mako.notManaged.title")}
        body={msg("mako.notManaged.body")}
        actions={
          <Button variant="primary" onClick={() => router.navigate(router.route, { game: game.id, tab: "upscale" })}>
            {msg("mako.notManaged.action")}
          </Button>
        }
      />
    );
  }
  // A different game starts from scratch: the staged edits belong to one game.
  return <Editor key={game.id} game={game} onChanged={onChanged} />;
}

type Notice = { kind: "applied"; restart: boolean } | { kind: "nothing" };

function Editor({ game, onChanged }: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  const client = useClient();
  const router = useRouter();
  const errorText = useErrorMessage();

  const [requested, setRequested] = useState<PowerSetId | undefined>(undefined);
  const settings = useRpc("mako.settings", { id: game.id, ...(requested ? { power_set: requested } : {}) }, { refetchOn: REFETCH_ON });
  const data = settings.data;
  const shaderRpc = useRpc("mako.shaders", { id: game.id }, { enabled: data !== undefined, refetchOn: REFETCH_ON });
  const shaders = shaderRpc.data;

  const [edits, setEdits] = useState<Record<string, MakoValue>>({});
  const [shaderEdits, setShaderEdits] = useState<ShaderEdits>(noShaderEdits);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [applyError, setApplyError] = useState<string | undefined>(undefined);
  const [applying, setApplying] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [blocked, setBlocked] = useState<PowerSetId | null>(null);

  const sections = data?.sections;
  const base = useMemo(() => (data && sections ? shownValues(data.values, sections) : {}), [data, sections]);
  const changes = useMemo(() => (sections ? effectiveEdits(sections, base, edits) : {}), [sections, base, edits]);
  const shaderCount = shaders ? shaderChangeCount(shaders, shaderEdits) : 0;
  const count = Object.keys(changes).length + shaderCount;

  const edit = (key: string, value: MakoValue) => {
    setEdits((current) => {
      const next = { ...current, [key]: value };
      if (sameValue(value, base[key])) delete next[key];
      return next;
    });
    setFieldErrors((current) => {
      if (!(key in current)) return current;
      const { [key]: _gone, ...rest } = current;
      return rest;
    });
    setNotice(null);
  };

  const changeShaders = (next: ShaderEdits) => {
    setShaderEdits(next);
    setNotice(null);
  };

  const discard = () => {
    setEdits({});
    setShaderEdits(noShaderEdits);
    setFieldErrors({});
    setApplyError(undefined);
  };

  /** Writes the staged changes; resolves true when everything was written. */
  async function apply(): Promise<boolean> {
    if (!data || applying) return false;
    setApplying(true);
    setApplyError(undefined);
    setFieldErrors({});
    let settingsWritten = false;
    try {
      let needsRestart = false;
      let wrote = false;
      if (Object.keys(changes).length > 0) {
        const result = await client.call("mako.apply_settings", { id: game.id, power_set: data.power_set, values: changes });
        settingsWritten = true;
        wrote = result.changed.length > 0;
        needsRestart = result.needs_restart;
      }
      if (shaders && chainChanged(shaders, shaderEdits)) {
        await client.call("mako.set_shaders", { id: game.id, enabled: currentChain(shaders, shaderEdits) });
        wrote = true;
        needsRestart = true;
      }
      if (shaders) {
        const params = paramChanges(shaders, shaderEdits);
        if (Object.keys(params).length > 0) {
          await client.call("mako.set_shader_params", { id: game.id, changes: params });
          wrote = true;
          needsRestart = true;
        }
      }
      await Promise.all([settings.refetch(), shaderRpc.refetch()]);
      setEdits({});
      setShaderEdits(noShaderEdits);
      setNotice(wrote ? { kind: "applied", restart: needsRestart } : { kind: "nothing" });
      onChanged();
      return true;
    } catch (failure) {
      const described = describeApplyError(failure, msg, data.sections, errorText);
      setApplyError(described.bar);
      if (described.field) setFieldErrors({ [described.field.id]: described.field.text });
      if (settingsWritten) {
        // The settings are in the file; only a shader step failed. What is left is the shader edits.
        await settings.refetch();
        setEdits({});
        onChanged();
      }
      return false;
    } finally {
      setApplying(false);
    }
  }

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && count > 0 && !applying) {
      event.preventDefault();
      void apply();
    }
  };

  if (!data) {
    if (settings.error) return <LoadFailure error={settings.error} retry={() => void settings.refetch()} navigate={router.navigate} route={router.route} gameId={game.id} />;
    return (
      <div className="mako-state mako-loading" role="status" data-testid="mako-loading">
        <Spinner /> {msg("mako.loading")}
      </div>
    );
  }

  const editing = data.power_set;
  const switching = requested !== undefined && requested !== editing && settings.fetching;
  const targetLabel = msg(`power.${editing}`);

  return (
    <div className="mako-panel" data-testid="panel-mako" data-game={game.id} aria-busy={switching || undefined} onKeyDown={onKeyDown}>
      <div className="mako-head">
        <PowerSetSwitcher
          sets={data.power_sets}
          editing={editing}
          active={data.active_power}
          onChange={setRequested}
          pending={count > 0}
          onBlocked={setBlocked}
        />
        <Tag kind="neutral" label={msg("mako.profile", { name: data.profile })} />
      </div>
      <p className="mako-intro">{msg("mako.intro", { name: data.profile })}</p>
      {game.running ? (
        <Banner tone="info" icon="play" title={msg("mako.running.title")} body={msg("mako.running.body")} data-testid="mako-running" />
      ) : null}
      {!data.capabilities.mako_fg ? <p className="mako-note" data-testid="mako-older">{msg("mako.older")}</p> : null}
      {notice ? (
        <Banner
          tone="info"
          icon="check-c"
          dismissible
          onDismiss={() => setNotice(null)}
          title={notice.kind === "nothing" ? msg("mako.applied.nothing") : notice.restart ? msg("mako.applied.restart") : msg("mako.applied.live")}
          data-testid="mako-notice"
        />
      ) : null}
      {settings.error ? <Banner tone="warn" title={errorText(settings.error)} action={<Button size="sm" onClick={() => void settings.refetch()}>{msg("action.retry")}</Button>} /> : null}

      <div className="mako-form" aria-busy={switching || undefined}>
        <SettingsForm
          sections={data.sections}
          base={base}
          changes={changes}
          edits={edits}
          onEdit={edit}
          errors={fieldErrors}
          shaders={
            shaders ? (
              <ShaderPanel shaders={shaders} edits={shaderEdits} onEdits={changeShaders} />
            ) : shaderRpc.error ? (
              <div className="mako-note mako-shaders-error" role="alert" data-testid="mako-shaders-error">
                {errorText(shaderRpc.error)} <Button size="sm" onClick={() => void shaderRpc.refetch()}>{msg("action.retry")}</Button>
              </div>
            ) : (
              <div className="mako-note" role="status">
                <Spinner /> {msg("mako.loading")}
              </div>
            )
          }
        />
      </div>

      <div className="mako-bar">
        <PendingBar count={count} target={targetLabel} error={applyError} applying={applying} onApply={() => void apply()} onDiscard={discard} />
      </div>

      <ConfirmDialog
        open={blocked !== null}
        onClose={() => setBlocked(null)}
        title={msg("mako.switch.title")}
        icon="swap"
        tone="warning"
        actions={[
          { label: msg("action.cancel"), onClick: () => setBlocked(null) },
          {
            label: msg("mako.switch.discard"),
            onClick: () => {
              const target = blocked;
              discard();
              setBlocked(null);
              if (target) setRequested(target);
            },
          },
          {
            label: msg("mako.switch.apply"),
            variant: "primary",
            default: true,
            loading: applying,
            onClick: () => {
              const target = blocked;
              void apply().then((done) => {
                setBlocked(null);
                if (done && target) setRequested(target);
              });
            },
          },
        ]}
      >
        {msg("mako.switch.body", { count, target: blocked ? msg(`power.${blocked}`) : "" })}
      </ConfirmDialog>
    </div>
  );
}

function LoadFailure({
  error,
  retry,
  navigate,
  route,
  gameId,
}: {
  error: api.RpcCallError;
  retry: () => void;
  navigate: ReturnType<typeof useRouter>["navigate"];
  route: ReturnType<typeof useRouter>["route"];
  gameId: string;
}) {
  const msg = useMessages();
  const errorText = useErrorMessage();
  if (api.isErrorCode(error, "mako_not_installed")) {
    return (
      <EmptyState
        data-testid="mako-not-installed"
        className="mako-state"
        icon="download"
        title={msg("mako.notInstalled.title")}
        body={msg("mako.notInstalled.body")}
        actions={<Button variant="primary" onClick={() => navigate("updates")}>{msg("mako.notInstalled.action")}</Button>}
      />
    );
  }
  if (api.isErrorCode(error, "mako_config_missing")) {
    return (
      <EmptyState
        data-testid="mako-config-missing"
        className="mako-state"
        icon="warn"
        title={msg("mako.configMissing.title")}
        body={msg("mako.configMissing.body", { path: error.params.path })}
        actions={<Button onClick={retry}>{msg("action.retry")}</Button>}
      />
    );
  }
  if (api.isErrorCode(error, "no_game_profile")) {
    return (
      <EmptyState
        data-testid="mako-no-profile"
        className="mako-state"
        icon="sliders"
        title={msg("mako.noProfile.title")}
        body={msg("mako.noProfile.body")}
        actions={
          <Button variant="primary" onClick={() => navigate(route, { game: gameId, tab: "upscale" })}>
            {msg("mako.notManaged.action")}
          </Button>
        }
      />
    );
  }
  return (
    <EmptyState
      data-testid="mako-error"
      className="mako-state"
      icon="warn"
      title={msg("mako.loadError.title")}
      body={errorText(error)}
      actions={<Button onClick={retry}>{msg("action.retry")}</Button>}
    />
  );
}
