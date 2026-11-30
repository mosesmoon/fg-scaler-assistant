import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";

/** Joins class names, skipping falsy parts. */
export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

/** Controlled/uncontrolled value helper. */
export function useControllable<T>(
  value: T | undefined,
  defaultValue: T,
  onChange?: (next: T) => void,
): [T, (next: T) => void] {
  const [inner, setInner] = useState<T>(defaultValue);
  const controlled = value !== undefined;
  const current = controlled ? value : inner;
  const set = useCallback(
    (next: T) => {
      if (!controlled) setInner(next);
      onChange?.(next);
    },
    [controlled, onChange],
  );
  return [current, set];
}

export const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"]), [contenteditable="true"]';

/** Focusable, visible descendants of `root` in DOM order. */
export function focusableIn(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => !el.hasAttribute("hidden") && el.getAttribute("aria-hidden") !== "true",
  );
}

/**
 * Keeps Tab focus inside `ref` while `active`, focuses the element marked `data-fgsa-autofocus` (or the first
 * focusable one) on activation and gives focus back to whatever had it before when deactivated.
 */
export function useFocusTrap(ref: RefObject<HTMLElement | null>, active: boolean): void {
  useEffect(() => {
    if (!active) return undefined;
    const root = ref.current;
    if (!root) return undefined;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const initial = root.querySelector<HTMLElement>("[data-fgsa-autofocus]") ?? focusableIn(root)[0] ?? root;
    initial.focus();

    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Tab" || !root) return;
      const items = focusableIn(root);
      if (items.length === 0) {
        event.preventDefault();
        root.focus();
        return;
      }
      const first = items[0] as HTMLElement;
      const last = items[items.length - 1] as HTMLElement;
      const current = document.activeElement;
      if (event.shiftKey && (current === first || !root.contains(current))) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && (current === last || !root.contains(current))) {
        event.preventDefault();
        first.focus();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      if (previous && document.contains(previous)) previous.focus();
    };
  }, [ref, active]);
}

/** Calls `onDismiss` for Escape and for pointer-downs outside every element in `refs`, while `active`. */
export function useDismiss(
  active: boolean,
  onDismiss: () => void,
  refs: Array<RefObject<HTMLElement | null>>,
): void {
  const callback = useRef(onDismiss);
  callback.current = onDismiss;
  const refList = useRef(refs);
  refList.current = refs;
  useEffect(() => {
    if (!active) return undefined;
    function onPointerDown(event: MouseEvent | TouchEvent) {
      const target = event.target as Node | null;
      if (target && refList.current.some((r) => r.current?.contains(target))) return;
      callback.current();
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.stopPropagation();
        callback.current();
      }
    }
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("touchstart", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("touchstart", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [active]);
}

export type Orientation = "horizontal" | "vertical" | "both";

/**
 * Arrow-key navigation for a group: returns the index to move to for a key press, wrapping around and
 * skipping disabled entries; `undefined` if the key is not a navigation key. RTL is not handled in v1.
 */
export function nextIndex(
  key: string,
  current: number,
  disabled: ReadonlyArray<boolean>,
  orientation: Orientation = "horizontal",
): number | undefined {
  const count = disabled.length;
  if (count === 0) return undefined;
  const forward =
    (orientation !== "vertical" && key === "ArrowRight") || (orientation !== "horizontal" && key === "ArrowDown");
  const backward =
    (orientation !== "vertical" && key === "ArrowLeft") || (orientation !== "horizontal" && key === "ArrowUp");
  let step = 0;
  let start = current;
  if (forward) step = 1;
  else if (backward) step = -1;
  else if (key === "Home") {
    step = 1;
    start = -1;
  } else if (key === "End") {
    step = -1;
    start = count;
  } else return undefined;
  for (let i = 1; i <= count; i += 1) {
    const candidate = (((start + step * i) % count) + count) % count;
    if (!disabled[candidate]) return candidate;
  }
  return undefined;
}

/**
 * Roving-focus group: arrow keys move focus (and optionally selection) between `[data-fgsa-item]` elements.
 * `onMove(index)` is called with the new index after focus moved.
 */
export function handleRovingKeys(
  event: ReactKeyboardEvent<HTMLElement>,
  container: HTMLElement | null,
  orientation: Orientation,
  onMove?: (index: number, element: HTMLElement) => void,
  selector = "[data-fgsa-item]",
): boolean {
  if (!container) return false;
  const items = Array.from(container.querySelectorAll<HTMLElement>(selector));
  const current = items.findIndex((el) => el === document.activeElement || el.contains(document.activeElement));
  const disabled = items.map((el) => el.getAttribute("data-fgsa-disabled") === "true");
  const next = nextIndex(event.key, current < 0 ? 0 : current, disabled, orientation);
  if (next === undefined) return false;
  event.preventDefault();
  const element = items[next] as HTMLElement;
  element.focus();
  onMove?.(next, element);
  return true;
}

/** Stable unique id for aria wiring. */
export { useId } from "react";
