// Staged shader edits: which effects are enabled and in what order, and parameter values. They are
// held with the other staged settings and written by Apply (`mako.set_shaders`, `mako.set_shader_params`).

import type { api } from "@fgsa/ui";

export type ShadersDto = api.ResultOf<"mako.shaders">;
export type ShaderDto = ShadersDto["catalogue"][number];
export type ShaderParamDto = ShaderDto["parameters"][number];

/** What the user changed and Apply has not written yet. */
export interface ShaderEdits {
  /** The enabled effects in chain order; `null` while the chain is unchanged. */
  enabled: string[] | null;
  /** Parameter key to new value; `null` means "back to the default". */
  params: Record<string, number | null>;
}

export const noShaderEdits: ShaderEdits = { enabled: null, params: {} };

const known = (shaders: ShadersDto, id: string) => shaders.catalogue.some((shader) => shader.id === id);

/** The chain as written (ids of the catalogue only, in chain order). */
export function writtenChain(shaders: ShadersDto): string[] {
  return shaders.enabled.filter((id) => known(shaders, id));
}

/** The chain with the staged edit on top. */
export function currentChain(shaders: ShadersDto, edits: ShaderEdits): string[] {
  return edits.enabled ?? writtenChain(shaders);
}

/** Every shader parameter of the catalogue by key. */
export function paramByKey(shaders: ShadersDto, key: string): ShaderParamDto | undefined {
  for (const shader of shaders.catalogue) {
    const found = shader.parameters.find((param) => param.key === key);
    if (found) return found;
  }
  return undefined;
}

/** The value in the vkBasalt config, or the default when the config has none. */
export function writtenParam(shaders: ShadersDto, param: ShaderParamDto): number {
  const text = shaders.values[param.key];
  const parsed = text === undefined ? Number.NaN : Number(text);
  return Number.isFinite(parsed) ? parsed : param.default;
}

/** The value the form shows: the staged one, else the written one. */
export function currentParam(shaders: ShadersDto, edits: ShaderEdits, param: ShaderParamDto): number {
  const staged = edits.params[param.key];
  if (staged === undefined) return writtenParam(shaders, param);
  return staged === null ? param.default : staged;
}

const close = (a: number, b: number) => Math.abs(a - b) < 1e-9;

/** The parameter changes Apply would send: only keys whose staged value differs from the written one. */
export function paramChanges(shaders: ShadersDto, edits: ShaderEdits): Record<string, number | null> {
  const out: Record<string, number | null> = {};
  for (const [key, staged] of Object.entries(edits.params)) {
    const param = paramByKey(shaders, key);
    if (!param) continue;
    const resolved = staged === null ? param.default : staged;
    if (!close(resolved, writtenParam(shaders, param))) out[key] = staged;
  }
  return out;
}

/** True when the chain (set or order) differs from the written one. */
export function chainChanged(shaders: ShadersDto, edits: ShaderEdits): boolean {
  const written = writtenChain(shaders);
  const now = currentChain(shaders, edits);
  return written.length !== now.length || written.some((id, index) => id !== now[index]);
}

/**
 * The number of changes the pending bar counts: each effect switched on or off, one for a changed
 * order of the others, and each parameter changed.
 */
export function shaderChangeCount(shaders: ShadersDto, edits: ShaderEdits): number {
  const written = writtenChain(shaders);
  const now = currentChain(shaders, edits);
  const added = now.filter((id) => !written.includes(id)).length;
  const removed = written.filter((id) => !now.includes(id)).length;
  const keptBefore = written.filter((id) => now.includes(id));
  const keptNow = now.filter((id) => written.includes(id));
  const reordered = keptBefore.some((id, index) => id !== keptNow[index]) ? 1 : 0;
  return added + removed + reordered + Object.keys(paramChanges(shaders, edits)).length;
}

/** `edits` with a parameter set; an edit equal to the written value is dropped. */
export function withParam(shaders: ShadersDto, edits: ShaderEdits, key: string, value: number | null): ShaderEdits {
  const params = { ...edits.params, [key]: value };
  const next = { ...edits, params };
  if (!(key in paramChanges(shaders, next))) delete params[key];
  return next;
}

/** `edits` with a chain set; the chain equal to the written one is dropped. */
export function withChain(shaders: ShadersDto, edits: ShaderEdits, chain: string[]): ShaderEdits {
  const next = { ...edits, enabled: chain };
  return chainChanged(shaders, next) ? next : { ...edits, enabled: null };
}
