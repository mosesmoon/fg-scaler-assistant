#![allow(clippy::unwrap_used)]
//! The pure combination rules and the option catalogue: one recommendation per GPU family,
//! typed reasons for unavailable options, compatibility `hide`, MAKO with every upscaler.

use std::path::PathBuf;

use fgsa_core::gpu::{self, Gfx, Gpu, Vendor};
use fgsa_scaler::hx_install::HxWay;
use fgsa_scaler::layout::{Api, GameLayout, Platform, Upscaler};
use fgsa_scaler::records::Fsr4Variant;
use fgsa_service::combo::{
    Availability, BackendBlock, BackendId, BackendOption, Combination, ComboContext, ComboGame,
    ComboWarning, ComponentNeed, GpuBlock, GpuKind, combine, needed_keys, options_for, pack_key,
};
use fgsa_service::dto::{AntiCheatVendor, ForeignToolKind, GraphicsApi};

fn layout(api: Api) -> GameLayout {
    GameLayout {
        inputs: vec![Upscaler::Dlss],
        fsr_targets: vec![PathBuf::from("/g/bin/amd_fidelityfx_upscaler_dx12.dll")],
        exe_dir: Some(PathBuf::from("/g/bin")),
        api: Some(api),
        dlss_fg: true,
        ..GameLayout::default()
    }
}

fn game() -> ComboGame {
    ComboGame {
        layout: Some(layout(Api::Dx12)),
        ..ComboGame::default()
    }
}

fn amd(gfx: (u32, u32, u32), apu: bool) -> Gpu {
    let mut gpu = Gpu::new(Vendor::Amd, 0x1234, Some(Gfx::new(gfx.0, gfx.1, gfx.2)));
    gpu.apu = apu;
    gpu
}

fn ctx(gpu: Option<Gpu>) -> ComboContext {
    ComboContext {
        fsr4_pack: gpu::fsr4_pack(gpu.as_ref()),
        gpu,
        ..ComboContext::default()
    }
}

fn find(list: &[BackendOption], id: &str) -> BackendOption {
    list.iter().find(|o| o.id.as_str() == id).cloned().unwrap()
}

fn recommended(list: &[BackendOption]) -> Vec<&str> {
    list.iter()
        .filter(|o| o.availability == Availability::Recommended)
        .map(|o| o.id.as_str())
        .collect()
}

#[test]
fn ids_round_trip_and_legacy_spellings() {
    for id in BackendId::UPSCALING.iter().chain([&BackendId::Mako]) {
        assert_eq!(BackendId::parse(id.as_str()), Some(*id));
        let json = serde_json::to_string(id).unwrap();
        assert_eq!(serde_json::from_str::<BackendId>(&json).unwrap(), *id);
    }
    assert_eq!(
        BackendId::parse("fsr4:lossy2"),
        Some(BackendId::Fsr4(Fsr4Variant::Lossy))
    );
    assert_eq!(
        BackendId::parse("helixsr:hscaler"),
        Some(BackendId::HelixSr(HxWay::Scaler))
    );
    assert_eq!(BackendId::parse("fsr5"), None);
    assert!(serde_json::from_str::<BackendId>("\"nope\"").is_err());
}

#[test]
fn upscalers_exclude_each_other_and_mako_combines_with_all() {
    let mako = BackendId::Mako;
    for a in BackendId::UPSCALING {
        for b in BackendId::UPSCALING {
            let rule = combine(a, b);
            if a == b {
                assert_eq!(rule, Combination::Allowed);
            } else {
                assert_eq!(rule, Combination::Exclusive, "{a} + {b}");
            }
        }
        let expected = if a == BackendId::AnrFg {
            Combination::AllowedWithWarning(ComboWarning::TwoFrameGenerators)
        } else {
            Combination::Allowed
        };
        assert_eq!(combine(mako, a), expected);
        assert_eq!(combine(a, mako), expected);
    }
}

#[test]
fn exactly_one_recommendation_per_gpu_family() {
    let cases: Vec<(Option<Gpu>, &str)> = vec![
        (Some(amd((12, 0, 1), false)), "fsr4:native"),
        (Some(amd((10, 3, 3), true)), "fsr4:lite_lossy"), // Steam Deck: Valve's build unverified
        (Some(amd((11, 5, 0), true)), "fsr4:lite_lossy"),
        (Some(amd((11, 0, 0), false)), "fsr4:exact"),
        (Some(amd((10, 3, 0), false)), "fsr4:exact"),
        (Some(amd((10, 1, 0), false)), "fsr3"), // RX 5000: no FSR 4 at all
        (Some(Gpu::new(Vendor::Nvidia, 0x2684, None)), "fsr4:exact"),
        (
            Some(Gpu::new(Vendor::Intel, 0x56a0, None)),
            "fsr4:lite_lossy",
        ),
        (None, "fsr4:exact"),
    ];
    for (gpu, expected) in cases {
        let list = options_for(&game(), &ctx(gpu.clone()));
        assert_eq!(recommended(&list), vec![expected], "{gpu:?}");
        assert_eq!(list[0].id, BackendId::Mako);
        assert_eq!(list.len(), 1 + BackendId::UPSCALING.len());
    }
}

#[test]
fn gpu_reasons_are_typed() {
    let rdna1 = options_for(&game(), &ctx(Some(amd((10, 1, 0), false))));
    assert_eq!(
        find(&rdna1, "fsr4:exact").availability,
        Availability::Unavailable(BackendBlock::GpuNotSupported {
            gpu: GpuKind::AmdRdna1,
            why: GpuBlock::Rdna1NoFsr4
        })
    );
    let rdna4 = options_for(&game(), &ctx(Some(amd((12, 0, 1), false))));
    assert_eq!(
        find(&rdna4, "fsr4:lossy").availability,
        Availability::Unavailable(BackendBlock::GpuNotSupported {
            gpu: GpuKind::AmdRdna4,
            why: GpuBlock::Rdna4UsesAmdNative
        })
    );
    let rx7900 = options_for(&game(), &ctx(Some(amd((11, 0, 0), false))));
    assert!(matches!(
        find(&rx7900, "fsr4:native").availability,
        Availability::Unavailable(BackendBlock::GpuNotSupported {
            why: GpuBlock::NeedsRdna4,
            ..
        })
    ));
    assert!(matches!(
        find(&rx7900, "fsr4:valve_deck").availability,
        Availability::Unavailable(BackendBlock::GpuNotSupported {
            why: GpuBlock::NeedsRdna2,
            ..
        })
    ));
    let nvidia = options_for(&game(), &ctx(Some(Gpu::new(Vendor::Nvidia, 0x2684, None))));
    assert!(matches!(
        find(&nvidia, "fsr4:valve_deck").availability,
        Availability::Unavailable(BackendBlock::GpuNotSupported {
            why: GpuBlock::NeedsAmdGpu,
            ..
        })
    ));
}

#[test]
fn game_reasons_are_typed() {
    let gpu = Some(amd((11, 0, 0), false));
    let vulkan = ComboGame {
        layout: Some(layout(Api::Vulkan)),
        ..ComboGame::default()
    };
    let list = options_for(&vulkan, &ctx(gpu.clone()));
    assert_eq!(
        find(&list, "fsr4:amd_lite").availability,
        Availability::Unavailable(BackendBlock::WrongApi {
            needs: vec![GraphicsApi::Dx12],
            game: Some(GraphicsApi::Vulkan)
        })
    );
    assert!(find(&list, "fsr4:exact").availability.allowed());
    assert!(matches!(
        find(&list, "anr_fg").availability,
        Availability::Unavailable(BackendBlock::WrongApi { .. })
    ));

    let mut plain = game();
    if let Some(layout) = plain.layout.as_mut() {
        layout.inputs.clear();
        layout.fsr_targets.clear();
        layout.dlss_fg = false;
    }
    let list = options_for(&plain, &ctx(gpu.clone()));
    assert_eq!(
        find(&list, "fsr3").availability,
        Availability::Unavailable(BackendBlock::NoUpscalerToTakeOver)
    );
    assert_eq!(
        find(&list, "anr_fg").availability,
        Availability::Unavailable(BackendBlock::NoDlssFrameGeneration)
    );
    assert!(recommended(&list).is_empty());
    assert_eq!(find(&list, "mako").availability, Availability::Available);

    let mut linux = game();
    if let Some(layout) = linux.layout.as_mut() {
        layout.platform = Platform::NativeLinux;
    }
    let list = options_for(&linux, &ctx(gpu.clone()));
    for option in &list[1..] {
        assert_eq!(
            option.availability,
            Availability::Unavailable(BackendBlock::NativeLinux)
        );
    }

    let offline = ComboGame {
        blocked: Some(BackendBlock::GameUnavailable),
        ..ComboGame::default()
    };
    let list = options_for(&offline, &ctx(gpu.clone()));
    assert!(list.iter().all(|o| !o.availability.allowed()));

    let foreign = ComboGame {
        foreign: Some(ForeignToolKind::DeckyFramegen),
        ..game()
    };
    let list = options_for(&foreign, &ctx(gpu));
    assert_eq!(
        find(&list, "fsr3").availability,
        Availability::Unavailable(BackendBlock::ForeignInstall {
            tool: ForeignToolKind::DeckyFramegen
        })
    );
    assert_eq!(find(&list, "mako").availability, Availability::Available);
}

#[test]
fn helixsr_options_say_what_is_missing() {
    let list = options_for(&game(), &ctx(Some(amd((11, 0, 0), false))));
    for way in [
        "helixsr:scaler",
        "helixsr:direct",
        "helixsr:optiscaler",
        "helixsr:dlss",
    ] {
        assert_eq!(
            find(&list, way).availability,
            Availability::Unavailable(BackendBlock::NeedsHelixSr),
            "{way}"
        );
    }
    assert_eq!(
        find(&list, "opti_helix").availability,
        Availability::Unavailable(BackendBlock::NeedsHelixSrLegacy)
    );

    let dir = fgsa_testkit::TestDir::new();
    let raw = fgsa_testkit::helixsr::make_helixsr(&dir.join("raw"), "1.8.1", false);
    let built = fgsa_testkit::helixsr::make_helixsr(&dir.join("built"), "1.8.1", true);
    let mut context = ctx(Some(amd((11, 0, 0), false)));
    context.helixsr = fgsa_scaler::helixsr::inspect(&raw);
    let list = options_for(&game(), &context);
    let direct = find(&list, "helixsr:direct");
    assert_eq!(
        direct.availability,
        Availability::Unavailable(BackendBlock::NeedsHelixSrBuild)
    );
    assert!(direct.needs_helixsr_build);

    context.helixsr = fgsa_scaler::helixsr::inspect(&built);
    let list = options_for(&game(), &context);
    assert!(find(&list, "helixsr:direct").availability.allowed());
    assert!(find(&list, "helixsr:optiscaler").availability.allowed());
    assert_eq!(
        find(&list, "helixsr:dlss").availability,
        Availability::Unavailable(BackendBlock::DlssNeedsNvidia)
    );
    assert_eq!(
        find(&list, "helixsr:scaler").availability,
        Availability::Unavailable(BackendBlock::HelixSrWayMissing)
    );
    context.helixsr_legacy = context.helixsr.clone();
    assert!(
        find(&options_for(&game(), &context), "opti_helix")
            .availability
            .allowed()
    );
}

#[test]
fn compat_hide_and_notes() {
    let hidden = ComboGame {
        hidden: vec!["helixsr-dropin".into(), "optiscaler".into()],
        notes_key: Some("compat.example.note".into()),
        ..game()
    };
    let list = options_for(&hidden, &ctx(Some(amd((11, 0, 0), false))));
    let block = Availability::Unavailable(BackendBlock::HiddenByCompat {
        notes_key: Some("compat.example.note".into()),
    });
    for id in ["helixsr:direct", "fsr4:exact", "fsr4:lite", "fsr3"] {
        assert_eq!(find(&list, id).availability, block, "{id}");
    }
    assert!(find(&list, "anr_fg").availability.allowed());
    // Nothing of OptiScaler left: no recommendation among the hidden ones.
    assert!(recommended(&list).is_empty());
}

#[test]
fn flags_downloads_warnings_and_anti_cheat() {
    let mut context = ctx(Some(amd((11, 0, 0), false)));
    let pack = pack_key(gpu::Fsr4Pack::Rx7000);
    assert_eq!(pack, "fsr4-rx7000");
    for (key, component) in [("optiscaler", "optiscaler"), (pack.as_str(), "fsr4-dll")] {
        context.missing.insert(
            key.to_owned(),
            ComponentNeed {
                key: key.to_owned(),
                component: component.to_owned(),
                version: "1".into(),
                size: 10,
            },
        );
    }
    let protected = ComboGame {
        anti_cheat: vec![AntiCheatVendor::EasyAntiCheat],
        mako: true,
        ..game()
    };
    let list = options_for(&protected, &context);
    let lossy = find(&list, "fsr4:lossy");
    assert_eq!(lossy.one_time_warning.as_deref(), Some("fsr4_lossy_r2"));
    assert_eq!(
        lossy
            .needs_download
            .iter()
            .map(|c| c.key.as_str())
            .collect::<Vec<_>>(),
        vec!["optiscaler", "fsr4-rx7000"]
    );
    assert_eq!(
        lossy.needs_confirmation,
        vec![AntiCheatVendor::EasyAntiCheat]
    );
    assert!(lossy.single_player_only && lossy.verified);
    let fsr3 = find(&list, "fsr3");
    assert_eq!(fsr3.needs_download.len(), 1);
    assert!(!fsr3.single_player_only);
    let anr = find(&list, "anr_fg");
    assert!(anr.experimental && !anr.verified);
    assert_eq!(anr.combo_warning, Some(ComboWarning::TwoFrameGenerators));
    assert!(find(&list, "mako").current);
    assert!(find(&list, "mako").needs_confirmation.is_empty());

    context.accepted_warnings.insert("fsr4_lossy_r2".into());
    let list = options_for(&protected, &context);
    assert_eq!(find(&list, "fsr4:lossy").one_time_warning, None);
    assert_eq!(
        find(&list, "fsr4:lite_lossy").one_time_warning.as_deref(),
        Some("fsr4_lite_lossy")
    );

    assert_eq!(
        needed_keys(BackendId::Fsr4(Fsr4Variant::AmdLite), None),
        vec![
            "optiscaler",
            "optiscaler-nightly",
            "amd-fsr4-lite",
            "optipatcher"
        ]
    );
    assert_eq!(needed_keys(BackendId::AnrFg, None), vec!["anr-fg"]);
}

#[test]
fn current_backend_and_mako_warning() {
    let with_anr = ComboGame {
        current: Some(BackendId::AnrFg),
        ..game()
    };
    let list = options_for(&with_anr, &ctx(None));
    assert!(find(&list, "anr_fg").current);
    assert_eq!(
        find(&list, "mako").combo_warning,
        Some(ComboWarning::TwoFrameGenerators)
    );
    assert_eq!(find(&list, "fsr3").combo_warning, None);
}

#[test]
fn helixsr_frame_generation_beside_mako_warns_but_never_blocks() {
    use fgsa_service::combo::warning_for;
    let hx = BackendId::HelixSr(HxWay::Scaler);
    let both = ComboGame {
        mako: true,
        hx_fg: true,
        current: Some(hx),
        ..game()
    };
    let list = options_for(&both, &ctx(None));
    assert_eq!(
        find(&list, "helixsr:scaler").combo_warning,
        Some(ComboWarning::TwoFrameGenerators)
    );
    assert_eq!(
        find(&list, "mako").combo_warning,
        Some(ComboWarning::TwoFrameGenerators)
    );
    assert_eq!(
        warning_for(hx, &both),
        Some(ComboWarning::TwoFrameGenerators)
    );
    // Only one of them: no warning. The other HelixSR ways and other upscalers never have one.
    for game in [
        ComboGame {
            hx_fg: false,
            ..both.clone()
        },
        ComboGame {
            current: None,
            hx_fg: false,
            ..both.clone()
        },
    ] {
        let list = options_for(&game, &ctx(None));
        assert_eq!(find(&list, "helixsr:scaler").combo_warning, None);
        assert_eq!(find(&list, "mako").combo_warning, None);
    }
    // MAKO not enabled yet: the HelixSR option has nothing to warn about, the MAKO option says
    // what enabling it would mean (as it does beside ANR FG).
    let list = options_for(
        &ComboGame {
            mako: false,
            ..both.clone()
        },
        &ctx(None),
    );
    assert_eq!(find(&list, "helixsr:scaler").combo_warning, None);
    assert_eq!(
        find(&list, "mako").combo_warning,
        Some(ComboWarning::TwoFrameGenerators)
    );
    assert_eq!(warning_for(BackendId::Fsr3, &both), None);
    assert_eq!(warning_for(BackendId::HelixSr(HxWay::Direct), &both), None);
    // It is only a warning: the combination is allowed.
    assert_eq!(combine(hx, BackendId::Mako), Combination::Allowed);
    // A HelixSR folder this project has not verified (3.4.x) makes its options unverified.
    let unverified = ComboContext {
        helixsr_unverified: true,
        ..ctx(None)
    };
    let list = options_for(&both, &unverified);
    assert!(!find(&list, "helixsr:scaler").verified);
    assert!(!find(&list, "helixsr:direct").verified);
    assert!(find(&list, "fsr3").verified);
    assert!(find(&options_for(&both, &ctx(None)), "helixsr:scaler").verified);
}
