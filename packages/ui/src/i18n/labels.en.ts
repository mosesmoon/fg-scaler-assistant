// Names for ids and label keys the backend sends as data:
// - `backend.<id>`: every backend id (`BackendId`, with its variant: `fsr4:lite_lossy`), wherever a
//   backend is named (the option list, plan steps, the suggestion after a take-over, logs);
// - `component.<key>`: the component keys of the version list (`item` of `progress.download`);
// - `helixsr.known_issue.*` and `hx_fg.setting.<name>.label`: HelixSR's frame generation.
// `i18n.test.tsx` checks the sets against the backend's lists.
export const enLabels = {
  "backend.mako": "MAKO",
  "backend.fsr4:lite_lossy": "FSR 4.1 Lite Lossy",
  "backend.fsr4:lite": "FSR 4.1 Lite",
  "backend.fsr4:exact": "FSR 4.1 Exact",
  "backend.fsr4:lossy": "FSR 4.1 Lossy",
  "backend.fsr4:valve_deck": "FSR 4.1 Steam Deck build",
  "backend.fsr4:amd_lite": "FSR 4.1 AMD Lite",
  "backend.fsr4:native": "AMD native FSR 4.1",
  "backend.fsr3": "FSR 3",
  "backend.opti_helix": "OptiScaler + HelixSR",
  "backend.helixsr:scaler": "HelixSR Scaler",
  "backend.helixsr:direct": "HelixSR FSR way",
  "backend.helixsr:optiscaler": "HelixSR OptiScaler way",
  "backend.helixsr:dlss": "HelixSR DLSS way",
  "backend.anr_fg": "ANR FG",

  "component.mako-renderer": "MAKO Renderer",
  "component.anr-fg": "ANR FG",
  "component.optiscaler": "OptiScaler",
  "component.optiscaler-nightly": "OptiScaler nightly",
  "component.optipatcher": "OptiPatcher",
  "component.fsr4-dll": "FSR 4.1 DLL",
  "component.fsr4-rx7000": "FSR 4.1 DLL (RX 7000)",
  "component.fsr4-rx6000": "FSR 4.1 DLL (RX 6000)",
  "component.fsr4-igpu-rdna3": "FSR 4.1 DLL (RDNA 3 built-in)",
  "component.fsr4-igpu-rdna2": "FSR 4.1 DLL (RDNA 2 built-in)",
  "component.fsr4-valve-deck": "FSR 4.1 Steam Deck build",
  "component.amd-fsr4-lite": "AMD FSR 4.1.2 Lite",
  "component.helixsr": "HelixSR",
  "component.helixsr-legacy": "HelixSR 1.9.3",
  "component.7zip": "7-Zip",
  "component.dxc": "Shader compiler",
  "component.dxc-2609": "Shader compiler (2609)",
  "component.python-portable": "Portable Python",

  "helixsr.known_issue.menu_interpolated": "The game's menus can be interpolated too and look smeared.",
  "helixsr.known_issue.fast_camera_halo": "Fast camera movement can leave a halo around objects.",
  "helixsr.known_issue.preset_k_overlay_freeze": "With Preset K, the Steam overlay can make the game freeze.",
  "helixsr.known_issue.preset_k_deepreuse_hang": "With Preset K, DeepReuse can make the game hang.",
  "helixsr.known_issue.fsr4_full_deepreuse_ghosting": "With FSR 4 Full, DeepReuse can cause ghosting.",
  "helixsr.known_issue.preset_k_foliage_sparkle": "With Preset K, foliage can sparkle.",
  "helixsr.known_issue.hlx_dlss_crash_3_4_0": "HLX DLSS can crash the game in HelixSR 3.4.0 (reported by a manager plugin, not by the release notes).",

  "hx_fg.setting.multiplier.label": "Multiplier",
  "hx_fg.setting.dynamic.label": "Dynamic multiplier",
  "hx_fg.setting.target_fps.label": "Target FPS",
  "hx_fg.setting.max_generated_frames.label": "Most generated frames",
  "hx_fg.setting.scene_change.label": "Scene change detection",
  "hx_fg.setting.latency_pacing.label": "Latency pacing",
  "hx_fg.setting.pause_in_menu.label": "Pause in the menu",
  "hx_fg.setting.quick_flow.label": "Quick flow",
} as const;
