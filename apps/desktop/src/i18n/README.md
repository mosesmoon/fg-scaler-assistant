# App strings: one pair of files per area

The desktop app's own strings (everything that is not in `@fgsa/ui`'s dictionary) live in this
folder, one pair of files per area:

    <area>.en.ts        English
    <area>.zh-TW.ts     Taiwan Traditional Chinese

Each file default-exports a flat `Record<string, string>` (`export default { "games.title": "Games" }`).
`index.ts` loads every file that matches `./*.en.ts` and `./*.zh-TW.ts` (Vite's
`import.meta.glob`, eager) and merges them per language. **Adding a screen's strings means adding
its two files; nothing is registered anywhere and no shared dictionary is edited.**

Rules

- The area name is the file name before `.en.ts` / `.zh-TW.ts` (`shell` for the app shell, `games`,
  `settings`, `mako`, ...). Start every key of a new area with a prefix of its own
  (`games.card.title`) so two areas never collide (`shell` keeps its older prefixes: `startup.*`,
  `fatal.*`, `overlay.*`, `error.*`, ...).
- Both files of an area have exactly the same keys and exactly the same `{placeholder}` names
  (plural syntax as in `@fgsa/ui`: `{count, plural, one {# game} other {# games}}`).
- A key is defined by one area only.
- `src/i18n/i18n.test.ts` checks all three rules and fails with the file or key at fault.
- A key that `@fgsa/ui` defines wins over the same key here, so do not reuse ui keys; use `t()`
  from `@fgsa/ui` for those.

Using the strings

    import { useMessages } from "../messages";
    const msg = useMessages();
    msg("games.card.title");               // current language
    msg("games.count", { count: 3 });      // with placeholders

`useMessages()` first asks `@fgsa/ui`, then the merged area files; an unknown key reads as the
key itself, so a gap is visible on screen. Outside React (an event handler, the overlay window)
use `lookupMessage(language, key, params)` from `../messages`.
