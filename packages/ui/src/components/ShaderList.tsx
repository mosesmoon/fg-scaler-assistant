import { useT } from "../i18n";
import { Button } from "./Button";
import { Checkbox } from "./Checkbox";
import { Icon } from "./Icon";
import { IconButton } from "./IconButton";
import { NumberField } from "./NumberField";
import { Select } from "./Select";
import { Slider } from "./Slider";
import { Switch } from "./Switch";
import { Tag } from "./Tag";
import "./ShaderList.css";
import { cx, useId } from "./util";

/** One editable parameter of a shader effect. `vector` params (RGB) have several numbers with their own names. */
export type ShaderParam =
  | { name: string; label: string; type: "float" | "int"; min: number; max: number; step?: number; value: number; modified?: boolean }
  | { name: string; label: string; type: "bool"; value: boolean; modified?: boolean }
  | { name: string; label: string; type: "choice"; options: ReadonlyArray<{ value: string; label: string }>; value: string; modified?: boolean }
  | { name: string; label: string; type: "vector"; components: ReadonlyArray<string>; min: number; max: number; step?: number; value: ReadonlyArray<number>; modified?: boolean };

export type ShaderParamValue = number | boolean | string | ReadonlyArray<number>;

export interface ShaderParamsProps {
  params: ReadonlyArray<ShaderParam>;
  onChange: (name: string, value: ShaderParamValue) => void;
  className?: string;
}

/** The parameter list of one effect: sliders, switches, drop-downs and RGB triples with a value read-out. */
export function ShaderParams({ params, onChange, className }: ShaderParamsProps) {
  const t = useT();
  return (
    <div className={cx("fgsa-shader-params", className)} role="group" aria-label={t("shaders.params")}>
      {params.map((param) => (
        <div key={param.name} className="fgsa-shader-param">
          <span className="fgsa-shader-param__label">
            {param.label}
            {param.modified ? <Tag kind="modified" /> : null}
          </span>
          {param.type === "float" || param.type === "int" ? (
            <Slider
              label={param.label}
              min={param.min}
              max={param.max}
              step={param.step ?? (param.type === "int" ? 1 : 0.01)}
              value={param.value}
              onChange={(v) => onChange(param.name, v)}
              format={(v) => (param.type === "int" ? String(v) : String(Math.round(v * 1000) / 1000))}
            />
          ) : param.type === "bool" ? (
            <Switch label={param.label} checked={param.value} onChange={(v) => onChange(param.name, v)} />
          ) : param.type === "choice" ? (
            <Select size="sm" label={param.label} options={param.options} value={param.value} onChange={(v) => onChange(param.name, v)} />
          ) : param.type === "vector" ? (
            <span className="fgsa-shader-param__vector">
              {param.components.map((component, index) => (
                <NumberField
                  key={component}
                  label={`${param.label} ${component}`}
                  unit={component}
                  min={param.min}
                  max={param.max}
                  step={param.step ?? 0.01}
                  value={param.value[index] ?? 0}
                  onChange={(v) => {
                    const next = [...param.value];
                    next[index] = v;
                    onChange(param.name, next);
                  }}
                />
              ))}
            </span>
          ) : null}
        </div>
      ))}
    </div>
  );
}

export interface ShaderEffect {
  id: string;
  label: string;
  enabled: boolean;
  /** Parameters shown while the effect is enabled. */
  params?: ReadonlyArray<ShaderParam>;
  /** Built into vkBasalt (no file): shown without parameters. */
  builtIn?: boolean;
}

export interface ShaderItemProps {
  effect: ShaderEffect;
  onToggle: (enabled: boolean) => void;
  onParamChange?: (name: string, value: ShaderParamValue) => void;
  onReset?: () => void;
  /** Reorder buttons; omit `onMove` to hide them. */
  onMove?: (direction: -1 | 1) => void;
  canMoveUp?: boolean;
  canMoveDown?: boolean;
}

/** One effect: a checkbox with its name, move buttons (the keyboard way to reorder) and, when on, its parameters. */
export function ShaderItem({ effect, onToggle, onParamChange, onReset, onMove, canMoveUp = true, canMoveDown = true }: ShaderItemProps) {
  const t = useT();
  const id = useId();
  const expanded = effect.enabled && effect.params && effect.params.length > 0;
  return (
    <li className={cx("fgsa-fx", effect.enabled && "is-on")}>
      <div className="fgsa-fx__head">
        {onMove ? <Icon name="grip" className="fgsa-fx__handle" /> : null}
        <Checkbox label={effect.label} checked={effect.enabled} onChange={onToggle} className="fgsa-fx__check" />
        <span className="fgsa-fx__tools">
          {expanded && onReset ? (
            <Button size="sm" variant="ghost" onClick={onReset}>
              {t("shaders.reset")}
            </Button>
          ) : null}
          {onMove ? (
            <>
              <IconButton icon="chev-up" label={`${t("shaders.moveUp")}: ${effect.label}`} variant="ghost" size="sm" disabled={!canMoveUp} onClick={() => onMove(-1)} />
              <IconButton icon="chev" label={`${t("shaders.moveDown")}: ${effect.label}`} variant="ghost" size="sm" disabled={!canMoveDown} onClick={() => onMove(1)} />
            </>
          ) : null}
        </span>
      </div>
      {expanded ? (
        <div id={id} className="fgsa-fx__params">
          <ShaderParams params={effect.params ?? []} onChange={(name, value) => onParamChange?.(name, value)} />
        </div>
      ) : null}
    </li>
  );
}

export interface ShaderListProps {
  effects: ReadonlyArray<ShaderEffect>;
  onToggle: (id: string, enabled: boolean) => void;
  onParamChange?: (id: string, name: string, value: ShaderParamValue) => void;
  onReset?: (id: string) => void;
  /** Called with the effect's current index and the new one. */
  onReorder?: (from: number, to: number) => void;
  /** Accessible name. */
  label: string;
  className?: string;
}

/** Ordered list of effects (the order is the vkBasalt chain). Enabled effects expand to their parameters. */
export function ShaderList({ effects, onToggle, onParamChange, onReset, onReorder, label, className }: ShaderListProps) {
  return (
    <ul className={cx("fgsa-fx-list", className)} aria-label={label}>
      {effects.map((effect, index) => (
        <ShaderItem
          key={effect.id}
          effect={effect}
          onToggle={(enabled) => onToggle(effect.id, enabled)}
          onParamChange={(name, value) => onParamChange?.(effect.id, name, value)}
          onReset={onReset ? () => onReset(effect.id) : undefined}
          onMove={onReorder ? (direction) => onReorder(index, index + direction) : undefined}
          canMoveUp={index > 0}
          canMoveDown={index < effects.length - 1}
        />
      ))}
    </ul>
  );
}
