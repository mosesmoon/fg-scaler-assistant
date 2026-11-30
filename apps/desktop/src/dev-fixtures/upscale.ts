// Fake backend of the upscaling panel (area `upscale`): `scaler.options`, `scaler.plan`,
// `scaler.apply` (progress events; the first call answers `needs_confirmation` for the download,
// then the Lossy warning for the lossy variants, ...), `scaler.uninstall`, `scaler.hx_*`,
// `scaler.anr_*` and `mako.enable` / `disable` / `import`.
// `scaler.info` belongs to the games area and `mako.settings` / `mako.apply_settings` to the mako
// area: they are not defined here (the panel's harness and tests install their own).

import type { DevFixture } from "../dev-fixture";
import { createFakeUpscale } from "../upscale/fakeBackend";

// `mako.status` is owned by the updates area's fixture and `lossless.status` by the tools area's:
// the fake upscaling backend has its own versions for this panel's tests and harness, but they
// are left out here so the areas do not overwrite each other in the app's fake backend.
const fixture: DevFixture = (context) => {
  const { "mako.status": _makoStatus, "lossless.status": _losslessStatus, ...handlers } = createFakeUpscale(context).handlers;
  return handlers;
};

export default fixture;
