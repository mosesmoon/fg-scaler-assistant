# Credits

FG-Scaler Assistant does little of the real work itself. It finds your games, downloads the upstream projects below on your request, runs them and keeps your files safe. All the credit for frame generation and upscaling belongs to their authors: please star, support and report bugs about a backend to the project that makes it.

FG-Scaler Assistant is free software under the GPL-3.0-or-later (see [LICENSE](LICENSE)). It contains none of the downloaded programs below, except the shader files and fonts listed at the end.

## Frame generation

| Project | Role here | Licence |
|---|---|---|
| [MAKO](https://github.com/eugeniosegala/MAKO) (Eugenio Segala and contributors) | The MAKO Renderer: Vulkan layer for frame generation, spatial scaling and shaders, with its own installer, `mako-launch` and `mako-cli`. Downloaded from its GitHub Releases; its Decky plugin's profile format is followed. Also bundles a vkBasalt fork for the shaders. | Renderer GPL-3.0-or-later; the MAKO FG runtime and model are under `LicenseRef-MAKO-FG` (free for non-commercial use); other bundled parts carry their own licence files in the package |
| [Apex Neural Rendering (ANR)](https://github.com/apex-compute/ANR) (Apex Compute) | ANR FG, neural-network frame generation (Experimental). Downloaded on request and installed only through its own installer. | Closed-source beta, no licence stated; the OptiScaler build it brings is GPL-3.0 with its source on each release |

## Upscaling

| Project | Role here | Licence |
|---|---|---|
| [OptiScaler](https://github.com/optiscaler/OptiScaler) (also its [nightly builds](https://github.com/optiscaler/OptiScaler-nightly) and OptiPatcher) | Takes over a game's DLSS, XeSS or FSR 3 and replaces it with FSR 4.1 or FSR 3. Downloaded from its GitHub Releases. | GPL-3.0 |
| [fakenvapi](https://github.com/FakeMichau/fakenvapi) | Shipped inside the OptiScaler archive; lets games that look for NVIDIA's API run on AMD and Intel GPUs. | MIT, as recorded by Scaler Assistant's documentation |
| [AMD FidelityFX](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) (AMD) | The FidelityFX DLLs in the OptiScaler archive (FSR 3, AMD's FSR 4.1), and AMD's FSR 4.1.2 Lite, which is extracted on your PC from AMD's driver installer after you accept AMD's licence. | AMD's licence terms: AMD's software licence for the DLLs and the driver package |
| [fsr4-shader-performance-overrides](https://github.com/zgauthier2000/fsr4-shader-performance-overrides) (zgauthier2000, "Cyboman") | The FSR 4.1 builds Exact, Lossy, Lite and Lite Lossy. Single-player use only. | GPL-2.0-or-later for the project's scripts; the modified AMD DLLs under AMD's notice in each release |
| [HelixSR](https://github.com/lonewolf0622/HelixSR) (lonewolf0622) | The HelixSR upscaler and its setup, bridge and HelixSR Scaler. Downloaded and built on your PC only; never mirrored. | HelixSR Freeware License (free use; redistribution only unmodified and complete; the network built from NVIDIA's DLL must not be shared); HelixSR Scaler is GPL-3.0 |
| [FSR4 Injector](https://github.com/Rayekkk/FSR4Injector) (Rayekkk) | The method of cutting AMD's FSR 4 library out of AMD's driver installer, as used for AMD Lite. Not part of FG-Scaler Assistant itself. | BSD-3-Clause (plugin); LGPL-2.1-or-later (its `amdxc64.dll` shim) |
| Valve's FSR 4.1.1 files for the Steam Deck, as hosted in [OptiScaler-Bleeding-Edge](https://github.com/xXJSONDeruloXx/OptiScaler-Bleeding-Edge) | The Steam Deck build and the pinned OptiPatcher. | AMD's and Valve's own terms apply to the DLLs |

## Tools and references

| Project | Role here | Licence |
|---|---|---|
| [7-Zip](https://github.com/ip7z/7zip) (Igor Pavlov) | Unpacks OptiScaler's `.7z` archives; the static `7zzs` is bundled in the packages. | GNU LGPL with the unRAR restriction, and BSD; the licence files are included |
| [Decky MultiFrameGen](https://github.com/MWGIH/DeckyMultiFrameGen) (MWGIH) | A Decky plugin that brings several of the projects above together. The main reference for this project's design, for recognising and taking over other tools' installs, and for the Decky plugin. | GPL-3.0 |
| [Decky Framegen](https://github.com/xXJSONDeruloXx/Decky-Framegen) (Kurt Himebauch, xXJSONDeruloXx) | The origin of the OptiScaler patching approach (`fgmod`), of the file layout this project recognises and takes over, and of the OptiScaler-Bleeding-Edge mirror. | BSD-3-Clause |
| [HelixSR Manager](https://github.com/PeroTuncay/DeckyHelixSRManager) (PeroTuncay) | Reference for how HelixSR is downloaded, set up and recognised in a game. | Unlicense |
| [MAKO Assistant](https://github.com/mosesmoon/fg-scaler-assistant/tree/legacy-python) and [Scaler Assistant](https://github.com/mosesmoon/scaler-assistant) | The two earlier Python tools this project replaces: their behaviour, install records and settings are the starting point, and their settings are imported. | GPL-3.0-or-later (same author as this project) |

## Bundled shaders

The vkBasalt shaders under `crates/fgsa-mako/assets/shaders/` are copied from MAKO and keep their licences (`SOURCE.md` and the licence files are in that folder):

| Files | Origin | Licence |
|---|---|---|
| Vibrance, Curves, Technicolor, Technicolor2, Sepia, Monochrome, Vignette, FakeHDR, DPX, FilmGrain, Cartoon, Nostalgia, ChromaticAberration | [SweetFX](https://github.com/CeeJayDK/SweetFX) by CeeJayDK, through MAKO | MIT |
| Colourfulness | [crosire/reshade-shaders](https://github.com/crosire/reshade-shaders), copyright 2016-2018 bacondither | BSD-style licence in `LICENSE-Colourfulness` |
| BleachBypass, Noir, Clarity, LevelsPlus, CropStretch | Original shaders of MAKO | GPL-3.0-or-later |
| ReShade.fxh | [crosire/reshade-shaders](https://github.com/crosire/reshade-shaders) (`slim`) | CC0-1.0 |

## Fonts

The shared interface package ships the fonts **Inter** ([The Inter Project Authors](https://github.com/rsms/inter)) and **Onest** ([The Onest Project Authors](https://github.com/simpals/onest)), both under the SIL Open Font License 1.1 (`packages/ui/src/fonts/OFL.txt`).

FG-Scaler Assistant is an independent, unofficial tool and is not affiliated with or endorsed by any of these projects.
