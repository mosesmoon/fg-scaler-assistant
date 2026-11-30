// What is installed in the game (UIUX 4.4): the status from `scaler.info` (version, proxy DLL name,
// update available, issues with Repair), HelixSR Scaler's upscaler picker and ANR FG's model size.

import { useState } from "react";
import { Banner, Button, KeyValueList, Segmented, Select, Tag, type KeyValueRow, type api } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import { useUpscaleError } from "./errors";
import { backendName, hxUpscalerBlockText, hxUpscalerName, issueText } from "./names";
import type { AnrModelSize, HxUpscalerName, UpscaleInfo } from "./types";

export interface InstalledBlockProps {
  game: api.GameDto;
  info: UpscaleInfo;
  /** Why nothing can be changed now (the game runs, a change is running); `undefined`: it can. */
  lockedReason: string | undefined;
  onUpdate: () => void;
  onRepair: () => void;
  /** Something changed in the game (an upscaler was picked, a size set): fetch again. */
  onChanged: () => void | Promise<void>;
  /** Opens the components page. */
  onOpenUpdates: () => void;
}

const ANR_SIZES: ReadonlyArray<{ value: AnrModelSize; key: string }> = [
  { value: "auto", key: "upscale.anr.auto" },
  { value: "large", key: "upscale.anr.large" },
  { value: "small", key: "upscale.anr.small" },
];

function HelixUpscalerPicker({ game, info, lockedReason, onChanged, onOpenUpdates }: InstalledBlockProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useUpscaleError();
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<HxUpscalerName | null>(null);
  const value = pending ?? info.hx_upscaler;
  const options = info.hx_upscalers.map((option) => ({
    value: option.value,
    label: hxUpscalerName(msg, option.value),
    disabled: option.block !== null,
    ...(option.block ? { reason: hxUpscalerBlockText(msg, option.block) } : {}),
  }));
  const blocked = info.hx_upscalers.find((option) => option.block === "preset_k_not_built");
  return (
    <div className="upscale-row">
      <div className="upscale-row__label">
        <span>{msg("upscale.hxup.label")}</span>
        <span className="upscale-row__help">{msg("upscale.hxup.help")}</span>
      </div>
      <Select
        size="sm"
        label={msg("upscale.hxup.label")}
        options={options}
        value={value ?? undefined}
        disabled={lockedReason !== undefined}
        onChange={(next) => {
          setPending(next);
          setError(null);
          client
            .call("scaler.hx_set_upscaler", { id: game.id, value: next })
            .then(() => onChanged())
            .catch((failure: unknown) => setError(errorText(failure)))
            .finally(() => setPending(null));
        }}
      />
      {lockedReason ? <p className="upscale-row__note">{lockedReason}</p> : null}
      {blocked ? (
        <p className="upscale-row__note">
          {msg("upscale.hxup.block.preset_k_not_built")}{" "}
          <Button size="sm" variant="ghost" onClick={onOpenUpdates}>
            {msg("reason.goToUpdates")}
          </Button>
        </p>
      ) : null}
      {error ? (
        <p className="upscale-error" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

function AnrModelSize({ game, lockedReason }: InstalledBlockProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useUpscaleError();
  const size = useRpc("scaler.anr_model_size", { id: game.id });
  const [error, setError] = useState<string | null>(null);
  if (size.data === undefined || size.data === null) return null;
  return (
    <div className="upscale-row">
      <div className="upscale-row__label">
        <span>{msg("upscale.anr.label")}</span>
        <span className="upscale-row__help">{msg("upscale.anr.help")}</span>
      </div>
      <Segmented<AnrModelSize>
        label={msg("upscale.anr.label")}
        options={ANR_SIZES.map((option) => ({ value: option.value, label: msg(option.key) }))}
        value={size.data}
        disabled={lockedReason !== undefined}
        onChange={(next) => {
          setError(null);
          client
            .call("scaler.set_anr_model_size", { id: game.id, size: next })
            .then(() => size.refetch())
            .catch((failure: unknown) => setError(errorText(failure)));
        }}
      />
      {error ? (
        <p className="upscale-error" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** The status of the install and what can be done about it. */
export function InstalledBlock(props: InstalledBlockProps) {
  const { info, lockedReason, onUpdate, onRepair } = props;
  const msg = useMessages();
  if (info.backend === null) return null;

  const rows: KeyValueRow[] = [{ key: msg("upscale.installed.backend"), value: backendName(msg, info.backend) }];
  if (info.version) rows.push({ key: msg("upscale.installed.version"), value: info.version, mono: true });
  if (info.proxy_dll) rows.push({ key: msg("upscale.installed.proxy"), value: info.proxy_dll, mono: true });

  return (
    <section className="upscale-installed" aria-label={msg("upscale.installed.title")}>
      <h5 className="upscale-subtitle">
        {msg("upscale.installed.title")}
        {info.unverified ? <Tag kind="neutral" label={msg("upscale.unverified")} /> : null}
      </h5>
      <KeyValueList rows={rows} />
      {info.update ? (
        <div className="upscale-action" data-testid="upscale-update">
          <p>{msg("upscale.installed.update", { from: info.update.from, to: info.update.to })}</p>
          <Button size="sm" variant="update" icon="up" disabled={lockedReason !== undefined} disabledReason={lockedReason} onClick={onUpdate}>
            {msg("action.update")}
          </Button>
        </div>
      ) : null}
      {info.issues.length > 0 ? (
        <div className="upscale-action" data-testid="upscale-issues">
          <ul className="upscale-list upscale-list--issues" aria-label={msg("upscale.installed.issues")}>
            {info.issues.map((issue) => (
              <li key={issue}>{issueText(msg, issue)}</li>
            ))}
          </ul>
          <Button size="sm" variant="install" icon="wrench" disabled={lockedReason !== undefined} disabledReason={lockedReason} onClick={onRepair}>
            {msg("action.repair")}
          </Button>
        </div>
      ) : null}
      {info.hx_upscaler !== null && info.hx_upscalers.length > 0 ? <HelixUpscalerPicker {...props} /> : null}
      {info.backend === "anr_fg" ? <AnrModelSize {...props} /> : null}
      {info.unverified && info.frame_generation === null ? <Banner tone="info" title={msg("upscale.installed.unverifiedNote")} /> : null}
    </section>
  );
}
