# Panels of the expanded game card

The games page imports the four panels from `panels/index.ts` and gives each the same props
(`PanelProps` in `types.ts`):

    <UpscalePanel game={game} onChanged={refetch} />

| File | Panel | Owner area (messages in `../i18n/<area>.{en,zh-TW}.ts`) |
| --- | --- | --- |
| `UpscalePanel.tsx` | frame generation column and the upscaling chooser | `upscale` |
| `MakoPanel.tsx` | full MAKO settings and shaders | `mako` |
| `DetailsPanel.tsx` | folder, launchers, issues, install state | `details` |
| `LogsPanel.tsx` | MAKO / OptiScaler / HelixSR logs | `logs` |

Rules

- Every file is a placeholder (an `EmptyState` with the panel's name) until its owner's task
  replaces the body. The owner changes only its own panel file and its own area's two message
  files (adding more files under `panels/` for its own helpers is fine); `index.ts`, `types.ts`
  and the other panels are never edited, so panel tasks never conflict.
- The props are fixed: `{ game: GameDto; onChanged(): void }`. Call `onChanged()` after the panel
  changed something about the game, so the games page fetches the game again.
- Strings: `useMessages()` from `../messages`, keys of the panel's own area (`mako.panel.name`
  is the placeholder's). Never touch another area's files; see `../i18n/README.md`.
