import { useState } from "react";
import { Button, Panel, ShaderList, Tag, type ShaderEffect, type ShaderParam, type ShaderParamValue } from "@fgsa/ui";
import { useMessages } from "../messages";
import {
  currentChain,
  currentParam,
  paramChanges,
  writtenChain,
  withChain,
  withParam,
  type ShaderDto,
  type ShaderEdits,
  type ShadersDto,
} from "./shaders";

export interface ShaderPanelProps {
  shaders: ShadersDto;
  edits: ShaderEdits;
  onEdits: (next: ShaderEdits) => void;
  /** The write of the shader files failed, when the settings load did; shows the retry. */
  disabled?: boolean;
}

/**
 * The vkBasalt effects of the game: the enabled ones in chain order (reorder with the buttons),
 * their parameters, and "All effects…" for the rest. Changes are staged with the other settings
 * and written by Apply.
 */
export function ShaderPanel({ shaders, edits, onEdits, disabled = false }: ShaderPanelProps) {
  const msg = useMessages();
  const [showAll, setShowAll] = useState(false);
  const chain = currentChain(shaders, edits);
  const changes = paramChanges(shaders, edits);
  const byId = new Map(shaders.catalogue.map((shader) => [shader.id, shader] as const));
  const enabledShaders = chain.map((id) => byId.get(id)).filter((shader): shader is ShaderDto => shader !== undefined);
  // Effects switched off in this editing session stay in view (unchecked) until Apply, so a slip can be undone.
  const switchedOff = writtenChain(shaders)
    .filter((id) => !chain.includes(id))
    .map((id) => byId.get(id))
    .filter((shader): shader is ShaderDto => shader !== undefined);
  const others = shaders.catalogue.filter((shader) => !chain.includes(shader.id) && !switchedOff.includes(shader));

  const paramOf = (shader: ShaderDto): ShaderParam[] =>
    shader.parameters.map((param): ShaderParam => {
      const value = currentParam(shaders, edits, param);
      const base = { name: param.key, label: msg(param.label_key), modified: param.key in changes };
      switch (param.kind.kind) {
        case "float":
          return { ...base, type: "float", min: param.kind.min, max: param.kind.max, step: param.kind.step, value };
        case "int":
          return { ...base, type: "int", min: param.kind.min, max: param.kind.max, step: 1, value };
        case "bool":
          return { ...base, type: "bool", value: value !== 0 };
        case "choice":
          return {
            ...base,
            type: "choice",
            options: param.kind.items.map((label, index) => ({ value: String(index), label })),
            value: String(value),
          };
      }
    });

  const effectOf = (shader: ShaderDto, enabled: boolean): ShaderEffect => ({
    id: shader.id,
    label: msg(shader.label_key),
    enabled,
    builtIn: shader.built_in,
    params: enabled && !shader.built_in ? paramOf(shader) : undefined,
  });

  const toggle = (id: string, enabled: boolean) =>
    onEdits(withChain(shaders, edits, enabled ? [...chain.filter((other) => other !== id), id] : chain.filter((other) => other !== id)));

  const changeParam = (id: string, key: string, value: ShaderParamValue) => {
    const param = byId.get(id)?.parameters.find((candidate) => candidate.key === key);
    if (!param) return;
    const number = typeof value === "boolean" ? (value ? 1 : 0) : typeof value === "string" ? Number(value) : Array.isArray(value) ? undefined : (value as number);
    if (number === undefined || !Number.isFinite(number)) return;
    onEdits(withParam(shaders, edits, key, number));
  };

  const reset = (id: string) => {
    let next = edits;
    for (const param of byId.get(id)?.parameters ?? []) next = withParam(shaders, next, param.key, null);
    onEdits(next);
  };

  const reorder = (from: number, to: number) => {
    if (to < 0 || to >= chain.length) return;
    const next = [...chain];
    const [moved] = next.splice(from, 1);
    if (moved === undefined) return;
    next.splice(to, 0, moved);
    onEdits(withChain(shaders, edits, next));
  };

  const title = (
    <>
      {msg("mako.shaders.title")}
      <Tag kind="restart" />
    </>
  );

  return (
    <Panel title={title} disabled={disabled} className="mako-shaders" data-testid="mako-shaders">
      {!shaders.available ? <p className="mako-note">{msg("mako.shaders.unavailable")}</p> : null}
      <p className="mako-note">{msg("mako.shaders.note")}</p>
      {enabledShaders.length > 0 ? (
        <ShaderList
          label={msg("mako.shaders.enabledList")}
          effects={enabledShaders.map((shader) => effectOf(shader, true))}
          onToggle={toggle}
          onParamChange={changeParam}
          onReset={reset}
          onReorder={reorder}
        />
      ) : (
        <p className="mako-note" data-testid="mako-shaders-none">
          {msg("mako.shaders.none")}
        </p>
      )}
      {switchedOff.length > 0 ? (
        <ShaderList
          label={msg("mako.shaders.switchedOffList")}
          effects={switchedOff.map((shader) => effectOf(shader, false))}
          onToggle={toggle}
          className="mako-shaders__off"
        />
      ) : null}
      {others.length > 0 ? (
        <div className="mako-shaders__more">
          <Button size="sm" icon="layers" aria-expanded={showAll} onClick={() => setShowAll((open) => !open)}>
            {showAll ? msg("mako.shaders.hideOthers") : msg("shaders.all")}
          </Button>
          {showAll ? (
            <ShaderList
              label={msg("mako.shaders.otherList")}
              effects={others.map((shader) => effectOf(shader, false))}
              onToggle={toggle}
            />
          ) : null}
        </div>
      ) : null}
    </Panel>
  );
}
