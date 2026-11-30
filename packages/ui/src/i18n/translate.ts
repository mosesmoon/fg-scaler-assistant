/**
 * Message formatting: `{name}` interpolation and a small plural syntax, with no dependencies.
 *
 *   "Hello {name}"
 *   "{count, plural, =0 {No games} one {# game} other {# games}}"
 *
 * Plural categories come from `Intl.PluralRules` for the language (`zero`, `one`, `two`, `few`, `many`,
 * `other`); an exact `=N` branch wins over a category; `#` is replaced by the number. Branches may contain
 * `{name}` placeholders. Unknown placeholders are left in the text as written, so a missing parameter is
 * visible instead of silently empty.
 */

export type Params = Readonly<Record<string, string | number | boolean | null | undefined>>;

/** Index of the brace that closes the one opened at `open`, or -1. */
function matchBrace(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    const ch = text[i];
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

/** Parses `one {…} other {…} =0 {…}` into selector/body pairs. */
function parseBranches(source: string): Array<[string, string]> {
  const branches: Array<[string, string]> = [];
  let i = 0;
  while (i < source.length) {
    while (i < source.length && /\s/.test(source[i] ?? "")) i += 1;
    const start = i;
    while (i < source.length && !/[\s{]/.test(source[i] ?? "")) i += 1;
    const selector = source.slice(start, i);
    while (i < source.length && /\s/.test(source[i] ?? "")) i += 1;
    if (source[i] !== "{") break;
    const close = matchBrace(source, i);
    if (close < 0) break;
    branches.push([selector, source.slice(i + 1, close)]);
    i = close + 1;
  }
  return branches;
}

const pluralRulesCache = new Map<string, Intl.PluralRules>();

function pluralCategory(language: string, n: number): string {
  let rules = pluralRulesCache.get(language);
  if (!rules) {
    try {
      rules = new Intl.PluralRules(language);
    } catch {
      rules = new Intl.PluralRules("en");
    }
    pluralRulesCache.set(language, rules);
  }
  return rules.select(n);
}

function formatValue(value: Params[string]): string {
  return value === null || value === undefined ? "" : String(value);
}

/** Plural selection for a number: picks the branch for `n` out of `{ one, other, =0, … }`. */
export function selectPlural(
  language: string,
  n: number,
  branches: ReadonlyArray<readonly [string, string]> | Readonly<Record<string, string>>,
): string | undefined {
  const entries: ReadonlyArray<readonly [string, string]> = Array.isArray(branches)
    ? (branches as ReadonlyArray<readonly [string, string]>)
    : Object.entries(branches as Record<string, string>);
  const exact = entries.find(([selector]) => selector === `=${n}`);
  if (exact) return exact[1];
  const category = pluralCategory(language, n);
  return (entries.find(([selector]) => selector === category) ?? entries.find(([selector]) => selector === "other"))?.[1];
}

/** Replaces placeholders and plural blocks in `message`. */
export function format(message: string, params: Params | undefined, language: string): string {
  if (!message.includes("{")) return message;
  let out = "";
  let i = 0;
  while (i < message.length) {
    const ch = message[i];
    if (ch !== "{") {
      out += ch;
      i += 1;
      continue;
    }
    const close = matchBrace(message, i);
    if (close < 0) {
      out += message.slice(i);
      break;
    }
    const inner = message.slice(i + 1, close);
    const comma = inner.indexOf(",");
    if (comma < 0) {
      const name = inner.trim();
      out += params && name in params ? formatValue(params[name]) : `{${inner}}`;
    } else {
      const name = inner.slice(0, comma).trim();
      const rest = inner.slice(comma + 1);
      const second = rest.indexOf(",");
      const kind = (second < 0 ? rest : rest.slice(0, second)).trim();
      if (kind === "plural" && second >= 0) {
        const raw = params?.[name];
        const n = typeof raw === "number" ? raw : Number(raw);
        const body = Number.isFinite(n) ? selectPlural(language, n, parseBranches(rest.slice(second + 1))) : undefined;
        out +=
          body === undefined
            ? `{${inner}}`
            : format(body.replace(/#/g, String(n)), params, language);
      } else {
        out += `{${inner}}`;
      }
    }
    i = close + 1;
  }
  return out;
}
