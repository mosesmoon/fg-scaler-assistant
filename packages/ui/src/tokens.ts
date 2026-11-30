/**
 * The design tokens of docs/design/tokens.md as typed constants, for the few places JavaScript needs them
 * (canvas drawing, inline SVG, native overlays). Styling goes through the CSS custom properties in
 * `theme.css`; a test keeps this file and that one in sync.
 */

export type ThemeName = "dark" | "light";

/** Colour roles, keyed by the custom-property name without the leading `--`. */
export const colors = {
  dark: {
    bg: "#0a0a0c",
    "surface-solid": "#131317",
    popover: "#1a1a20",
    panel: "#ffffff09",
    "panel-2": "#ffffff0d",
    field: "#ffffff0f",
    "field-hover": "#ffffff1a",
    border: "#ffffff17",
    "border-strong": "#ffffff38",
    edge: "#ffffff42",
    track: "#ffffff24",
    scrim: "#050508a6",
    text: "#f5f5f5",
    "text-muted": "#f5f5f5a3",
    "text-faint": "#f5f5f56b",
    "on-gradient": "#ffffff",
    fg: "#b79cff",
    "fg-bg": "#946eff29",
    "fg-border": "#b79cff66",
    sr: "#5cc8ff",
    "sr-bg": "#46a8f626",
    "sr-border": "#5cc8ff66",
    ok: "#27d4b3",
    "ok-bg": "#27d4b321",
    "ok-border": "#50e6c86b",
    warn: "#f2c14e",
    "warn-bg": "#f2c14e21",
    "warn-border": "#f2c14e73",
    danger: "#ff8a87",
    "danger-bg": "#f864611f",
    "danger-border": "#ff8a8766",
    info: "#7cc0ff",
    "info-bg": "#469ef624",
    "info-border": "#96d2ff66",
    "idle-bg": "#ffffff0f",
    glass: "#6ebeff29",
    "glass-hover": "#6ebeff42",
    "glass-border": "#96d2ff66",
    "glass-fg": "#eaf6ff",
    "glass-base": "#0a0a0c8c",
    specular: "#ffffff13",
    "specular-hover": "#ffffff1f",
    glint: "#ffffff29",
    "glow-teal": "#27d4b333",
    "glow-blue": "#469ef633",
    "glow-coral": "#f8646133",
  },
  light: {
    bg: "#eef0f3",
    "surface-solid": "#ffffff",
    popover: "#ffffff",
    panel: "#ffffffb8",
    "panel-2": "#ffffffd9",
    field: "#ffffffa6",
    "field-hover": "#fffffff2",
    border: "#15171c1a",
    "border-strong": "#15171c3d",
    edge: "#ffffff",
    track: "#15171c24",
    scrim: "#15171c66",
    text: "#15171c",
    "text-muted": "#15171ca8",
    "text-faint": "#15171c70",
    "on-gradient": "#ffffff",
    fg: "#6a46d6",
    "fg-bg": "#946eff1f",
    "fg-border": "#6a46d666",
    sr: "#1670b8",
    "sr-bg": "#46a8f61f",
    "sr-border": "#1670b866",
    ok: "#09705d",
    "ok-bg": "#0f9e841f",
    "ok-border": "#0f9e846b",
    warn: "#855600",
    "warn-bg": "#f2c14e38",
    "warn-border": "#a76d0066",
    danger: "#c23a37",
    "danger-bg": "#f864611c",
    "danger-border": "#d2423f66",
    info: "#2364b8",
    "info-bg": "#469ef624",
    "info-border": "#2b74d066",
    "idle-bg": "#15171c0f",
    glass: "#469ef624",
    "glass-hover": "#469ef638",
    "glass-border": "#2b74d066",
    "glass-fg": "#1d5fae",
    "glass-base": "#ffffffb3",
    specular: "#ffffff4d",
    "specular-hover": "#ffffff80",
    glint: "#ffffff8c",
    "glow-teal": "#27d4b329",
    "glow-blue": "#469ef629",
    "glow-coral": "#f8646129",
  },
} as const;

export type ColorToken = keyof (typeof colors)["dark"];

/** Gradients. `primary` carries white text (every stop >= 4.5:1); `accent` is for surfaces without text. */
export const gradients = {
  primary: "linear-gradient(90deg, #0b7d5a 0%, #0a7391 25%, #2563eb 50%, #4f46e5 75%, #7c3aed 100%)",
  primaryHover: "linear-gradient(90deg, #0e8a64 0%, #0b809f 25%, #3b74ee 50%, #5d55ea 75%, #8a4cf0 100%)",
  accent: "linear-gradient(90deg, #22c98a 0%, #1fb8d8 25%, #3b82f6 50%, #5b5ce2 75%, #9b5cf0 100%)",
  slider: "linear-gradient(90deg, #27d4b3, #946eff)",
} as const;

/** The two product concepts. Fixed for the whole product: never reuse these colours for anything else. */
export const concepts = {
  fg: { token: "fg", icon: "fg" },
  sr: { token: "sr", icon: "sr" },
} as const;

export const fonts = {
  display: '"Onest", "Noto Sans CJK TC", "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif',
  body: '"Inter", "Noto Sans CJK TC", "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif',
  mono: '"JetBrains Mono", "DejaVu Sans Mono", "Noto Sans Mono", monospace',
} as const;

/** Type scale in px: size / line height. */
export const typeScale = {
  display: { size: 22, line: 28 },
  title: { size: 18, line: 24 },
  heading: { size: 16, line: 22 },
  subhead: { size: 14, line: 20 },
  body: { size: 13, line: 20 },
  small: { size: 12, line: 18 },
  caption: { size: 11, line: 16 },
} as const;

/** 4 px grid, in px. */
export const space = { 0: 2, 1: 4, 2: 8, 3: 12, 4: 16, 5: 20, 6: 24, 8: 32, 10: 40 } as const;

export const radius = { xs: 6, sm: 8, md: 12, lg: 16, xl: 20, pill: 999 } as const;

export const size = {
  controlHeight: 34,
  controlHeightSmall: 28,
  targetMin: 32,
  targetDecky: 40,
  /** Rows in the Decky panel are 44 px high in practice. */
  deckyRow: 44,
  cover: { width: 168, height: 94 },
  coverCompact: { width: 132, height: 74 },
} as const;

/** Durations in ms. All become 0 under `prefers-reduced-motion`. */
export const motion = {
  instant: 80,
  fast: 120,
  base: 180,
  slow: 260,
  toastIn: 240,
  toastOut: 600,
  toastHold: 10_000,
  easeStandard: "cubic-bezier(.2, .8, .2, 1)",
  easeExit: "cubic-bezier(.4, 0, 1, 1)",
} as const;

/** Window widths (px) at which the mockups re-flow. */
export const breakpoints = { wide: 1100, stackColumns: 1000, stackActions: 860 } as const;

/** `var(--name)` for a token name, e.g. `cssVar("sr-bg")`. */
export function cssVar(name: ColorToken | (string & {})): string {
  return `var(--${name})`;
}

/** Colour of a token in a theme. */
export function color(theme: ThemeName, token: ColorToken): string {
  return colors[theme][token];
}
