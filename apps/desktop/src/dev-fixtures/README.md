# Fake backend handlers per screen area

`createDevTransport()` (in `../dev-fixture.ts`) is the fake backend used by `npm run dev -w fgsa-desktop`
in a plain browser and by tests. Each screen area adds the RPC methods it needs in its own file here,
so areas never edit a shared file.

- Add `dev-fixtures/<area>.ts` that default-exports a `DevFixture`:

  ```ts
  import type { DevFixture } from "../dev-fixture";

  const fixture: DevFixture = ({ transport, games }) => ({
    "components.status": () => [],
  });
  export default fixture;
  ```

- Every `*.ts` file here except `*.test.ts` is picked up by a Vite glob; nothing is registered by hand.
- A handler defined here replaces the basic one of the same name in `dev-fixture.ts`. Two areas must not
  define the same method: keep to the methods your screen owns.
- Keep realistic, invented data (no real game names or artwork). Long-running task methods should emit a
  few `progress` events through `transport.emit` so progress UI can be seen in the browser.
