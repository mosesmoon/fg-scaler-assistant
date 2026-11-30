// Fake backend of the upscaling panel (area `upscale`): `scaler.options`, `scaler.plan`,
// `scaler.apply` (progress events; the first call answers `needs_confirmation` for the download,
// then the Lossy warning for the lossy variants, ...), `scaler.uninstall`, `scaler.hx_*`,
// `scaler.anr_*`, `mako.enable` / `disable` / `import` / `status` and `lossless.status`.
// `scaler.info` belongs to the games area and `mako.settings` / `mako.apply_settings` to the mako
// area: they are not defined here (the panel's harness and tests install their own).

import type { DevFixture } from "../dev-fixture";
import { createFakeUpscale } from "../upscale/fakeBackend";

const fixture: DevFixture = (context) => createFakeUpscale(context).handlers;

export default fixture;
