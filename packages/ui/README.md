# @fgsa/ui

Shared React UI of FG-Scaler Assistant: design tokens and theme, components, and the zh-TW / English i18n layer.
Consumed from source by the Tauri desktop app and the Decky Loader panel (ESM; `react` and `react-dom` are peer dependencies).

## Use

```tsx
import "@fgsa/ui/fonts.css";   // Inter and Onest (skip in Decky: Steam brings its own)
import "@fgsa/ui/theme.css";   // tokens; each component imports its own CSS
import { I18nProvider, ThemeProvider, Button } from "@fgsa/ui";

<I18nProvider language="zh-TW">          {/* omit `language` to detect it from navigator.languages */}
  <ThemeProvider theme="auto" backdrop>  {/* "auto" follows prefers-color-scheme; Decky: theme="dark" density="decky" */}
    <Button variant="primary">…</Button>
  </ThemeProvider>
</I18nProvider>
```

`ThemeProvider` renders the wrapper `<div class="fgsa-root" data-fgsa-theme="dark|light">`. Everything lives inside it;
dialogs re-create the wrapper in a portal. Without a provider the components speak English.

## Class-prefix rule

All CSS is scoped: every class starts with `fgsa-`, custom properties are defined on `.fgsa-root` only, and no rule
styles a bare element, `:root`, `html` or `body` (a test enforces this), so the same CSS can be injected into Steam's UI.
The focus ring is `:where(.fgsa-root) :focus-visible` (zero specificity): override it with your own class.
`@font-face` in `fonts.css` is the one global at-rule.

## i18n

`useT()` gives `t(key, params)` with typed keys (from the English dictionary), `{name}` placeholders and
`{count, plural, one {…} other {…}}`. Keys that arrive as data from the backend (`setting.<id>.label`,
`shader.<id>.label`, …) go through `useI18n().td(key)`. A missing key falls back to English (console warning in development).

## Develop

```
npm run typecheck -w @fgsa/ui
npm test -w @fgsa/ui
npm run preview -w @fgsa/ui    # gallery: ?theme=dark|light|auto&lang=zh-TW|en
```
