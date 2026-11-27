#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use fgsa_scaler::dlloverride::{self as lo, OverrideConflict, OverrideRecord, RecordKind};
use fgsa_scaler::ini::{self, FfxPaths, IniError, Upscaler};
use fgsa_scaler::naming::{self, NameChoice, NameInputs, NameReason};

// ---- naming ----

fn choose(inputs: NameInputs<'_>) -> (String, NameReason) {
    let NameChoice { name, reason } = naming::choose_name(&inputs);
    (name, reason)
}

fn expect(name: &str, reason: NameReason) -> (String, NameReason) {
    (name.to_owned(), reason)
}

#[test]
fn choose_name_table() {
    let game = NameInputs {
        game_names: &["Game"],
        ..Default::default()
    };
    assert_eq!(choose(game), expect("dxgi.dll", NameReason::Default));
    let vulkan = NameInputs {
        is_vulkan: true,
        ..game
    };
    assert_eq!(choose(vulkan), expect("winmm.dll", NameReason::Vulkan));
    for title in ["Forspoken\u{2122}", "Forspoken", "FORSPOKEN"] {
        let i = NameInputs {
            game_names: &[title],
            ..Default::default()
        };
        assert_eq!(choose(i), expect("d3d12.dll", NameReason::Listed));
    }
    let vice = NameInputs {
        game_names: &["Grand Theft Auto: Vice City - The Definitive Edition"],
        ..Default::default()
    };
    assert_eq!(choose(vice), expect("d3d12.dll", NameReason::Listed));
    let blocked = NameInputs {
        blocked: &["dxgi.dll"],
        ..game
    };
    assert_eq!(choose(blocked), expect("winmm.dll", NameReason::Taken));
    let reshade = NameInputs {
        foreign_beside: &["dxgi.dll"],
        ..game
    };
    assert_eq!(choose(reshade), expect("winmm.dll", NameReason::Taken));
    let chosen = NameInputs {
        chosen: Some("dbghelp.dll"),
        ..reshade
    };
    assert_eq!(choose(chosen), expect("dbghelp.dll", NameReason::User));
    let installed = NameInputs {
        optiscaler_beside: &["version.dll"],
        ..reshade
    };
    assert_eq!(
        choose(installed),
        expect("version.dll", NameReason::Installed)
    );
}

#[test]
fn choose_name_priorities_and_fallback_skipping() {
    // An installed OptiScaler that the launch options block is not reused.
    let i = NameInputs {
        optiscaler_beside: &["winmm.dll"],
        blocked: &["winmm.dll"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("dxgi.dll", NameReason::Default));
    // A listed name that is taken falls through to the normal rules.
    let i = NameInputs {
        game_names: &["Forspoken"],
        foreign_beside: &["d3d12.dll"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("dxgi.dll", NameReason::Default));
    // Fallbacks that are taken or blocked are skipped, in order.
    let i = NameInputs {
        is_vulkan: true,
        foreign_beside: &["winmm.dll"],
        blocked: &["version.dll"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("dbghelp.dll", NameReason::Vulkan));
    // Everything taken: the first fallback.
    let i = NameInputs {
        is_vulkan: true,
        foreign_beside: &[
            "winmm.dll",
            "version.dll",
            "dbghelp.dll",
            "winhttp.dll",
            "wininet.dll",
        ],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("winmm.dll", NameReason::Vulkan));
    // File names compare case-insensitively.
    let i = NameInputs {
        foreign_beside: &["DXGI.DLL"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("winmm.dll", NameReason::Taken));
    // An unknown user choice is ignored.
    let i = NameInputs {
        chosen: Some("kernel32.dll"),
        ..Default::default()
    };
    assert_eq!(choose(i), expect("dxgi.dll", NameReason::Default));
}

#[test]
fn choose_name_remote_db_override_replaces_builtin_entry() {
    let i = NameInputs {
        game_names: &["Forspoken"],
        db_name: Some("version.dll"),
        ..Default::default()
    };
    assert_eq!(choose(i), expect("version.dll", NameReason::Listed));
    let i = NameInputs {
        game_names: &["Game"],
        db_name: Some("winhttp.dll"),
        ..Default::default()
    };
    assert_eq!(choose(i), expect("winhttp.dll", NameReason::Listed));
    // A taken database name falls through like a built-in one.
    let i = NameInputs {
        game_names: &["Game"],
        db_name: Some("winhttp.dll"),
        foreign_beside: &["winhttp.dll"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("dxgi.dll", NameReason::Default));
    // A name that is not selectable is ignored (the built-in entry applies).
    let i = NameInputs {
        game_names: &["Forspoken"],
        db_name: Some("kernel32.dll"),
        ..Default::default()
    };
    assert_eq!(choose(i), expect("d3d12.dll", NameReason::Listed));
}

#[test]
fn asi_is_selectable_and_needs_no_launch_option() {
    assert!(naming::selectable_names().contains(&"OptiScaler.asi"));
    assert_eq!(naming::selectable_names()[0], "dxgi.dll");
    let i = NameInputs {
        chosen: Some("OptiScaler.asi"),
        ..Default::default()
    };
    assert_eq!(choose(i), expect("OptiScaler.asi", NameReason::User));
    let i = NameInputs {
        optiscaler_beside: &["OptiScaler.asi"],
        ..Default::default()
    };
    assert_eq!(choose(i), expect("OptiScaler.asi", NameReason::Installed));
    assert!(!naming::needs_launch_option("OptiScaler.asi"));
    assert!(!lo::needs_override("OptiScaler.asi"));
}

#[test]
fn listed_names_match_loosely() {
    assert_eq!(naming::listed_name(&["x", "Redfall"]), Some("winmm.dll"));
    assert_eq!(
        naming::listed_name(&["Marvel\u{2019}s Midnight Suns"]),
        Some("d3d12.dll")
    );
    assert_eq!(naming::listed_name(&["Nothing"]), None);
    assert_eq!(naming::GAME_NAMES.len(), 15);
}

// ---- ini ----

const OPTI_INI_FULL: &str = concat!(
    "[Upscalers]\r\n",
    "; fsr22 (native DX11), fsr31 (native DX11), xess_12 (dx11on12), fsr31_12 (dx11on12, FSR4), dlss\r\n",
    "Dx11Upscaler=auto\r\n",
    "; xess, fsr21, fsr22, fsr31 (also for FSR4), dlss - Default (auto) is xess\r\n",
    "Dx12Upscaler=auto\r\n",
    "; fsr21 (native VK), fsr31 (native VK), fsr31_12 (VKon12, FSR4), dlss\r\n",
    "VulkanUpscaler=auto\r\n",
    "\r\n[FSR]\r\nUpscalerIndex=auto\r\nFsr4Update=auto\r\nFsr4ForceEnableInt8=auto\r\n",
    "\r\n[Libraries]\r\nFfxDx12Path=auto\r\nFfxDx12SRPath=auto\r\nFfxDx12FGPath=auto\r\n",
    "FfxVkPath=auto\r\n\r\n[Menu]\r\nScale=auto\r\n",
);

fn up_paths() -> FfxPaths {
    FfxPaths {
        upscaler: Some(PathBuf::from("/g/ScalerAssistant/up.dll")),
        ..Default::default()
    }
}

#[test]
fn configure_uses_the_values_this_version_lists() {
    let text = ini::configure(OPTI_INI_FULL, Upscaler::Fsr4, true, &up_paths()).unwrap();
    assert!(text.contains("Dx11Upscaler=fsr31_12\r\n"));
    assert!(text.contains("Dx12Upscaler=fsr31\r\n"));
    assert!(text.contains("VulkanUpscaler=fsr31_12\r\n"));
    assert!(text.contains("UpscalerIndex=0\r\n"));
    assert!(text.contains("Fsr4Update=true\r\n"));
    assert!(text.contains("Fsr4ForceEnableInt8=true\r\n"));
    assert!(text.contains("FfxDx12SRPath=Z:\\g\\ScalerAssistant\\up.dll\r\n"));
    assert!(text.contains("FfxDx12Path=auto\r\n"));
    let newer = OPTI_INI_FULL
        .replace("fsr31_12", "ffx_12")
        .replace("fsr31 (", "ffx (");
    let text = ini::configure(&newer, Upscaler::Fsr4, false, &up_paths()).unwrap();
    assert!(text.contains("Dx11Upscaler=ffx_12\r\n"));
    assert!(text.contains("Dx12Upscaler=ffx\r\n"));
    assert!(text.contains("Fsr4ForceEnableInt8=auto\r\n"));
}

#[test]
fn configure_fsr3_and_all_library_paths() {
    let paths = FfxPaths {
        loader: Some(PathBuf::from("/a/l.dll")),
        upscaler: Some(PathBuf::from("/a/u.dll")),
        framegeneration: Some(PathBuf::from("/a/./b/../f.dll")),
        vulkan: Some(PathBuf::from("/a/v.dll")),
    };
    let text = ini::configure(OPTI_INI_FULL, Upscaler::Fsr3, true, &paths).unwrap();
    assert!(text.contains("Dx11Upscaler=fsr31\r\n"));
    assert!(text.contains("VulkanUpscaler=fsr31\r\n"));
    assert!(text.contains("UpscalerIndex=1\r\n"));
    assert!(text.contains("Fsr4Update=false\r\n"));
    assert!(text.contains("Fsr4ForceEnableInt8=auto\r\n"));
    assert!(text.contains("FfxDx12Path=Z:\\a\\l.dll\r\n"));
    assert!(text.contains("FfxDx12FGPath=Z:\\a\\f.dll\r\n"));
    assert!(text.contains("FfxVkPath=Z:\\a\\v.dll\r\n"));
    assert!(text.contains("[Menu]\r\nScale=auto\r\n"));
    assert_eq!(ini::win_path(Path::new("/g/x")), "Z:\\g\\x");
}

#[test]
fn configure_without_a_listing_takes_the_first_wanted_value() {
    let text = ini::configure("", Upscaler::Fsr4, false, &FfxPaths::default()).unwrap();
    assert_eq!(
        text,
        "[Upscalers]\nDx12Upscaler=fsr31\nDx11Upscaler=fsr31_12\nVulkanUpscaler=fsr31_12\n\
         [FSR]\nUpscalerIndex=0\nFsr4Update=true\nFsr4ForceEnableInt8=auto\n"
    );
}

#[test]
fn set_value() {
    let text = "[Upscalers]\r\nDx12Upscaler=auto\r\n[Libraries]\r\n";
    let text = ini::set_value(text, "Upscalers", "Dx12Upscaler", "fsr31").unwrap();
    let text = ini::set_value(&text, "Libraries", "FfxDx12Path", "Z:\\a").unwrap();
    let text = ini::set_value(&text, "Plugins", "X", "1").unwrap();
    assert_eq!(
        text,
        "[Upscalers]\r\nDx12Upscaler=fsr31\r\n[Libraries]\r\nFfxDx12Path=Z:\\a\r\n[Plugins]\r\nX=1\r\n"
    );
    assert_eq!(
        ini::set_value("[S]\nA=1\nA=2\n", "S", "A", "3"),
        Err(IniError::DuplicateKey("A".into()))
    );
    // The same key name in another section is not touched.
    let text = ini::set_value(
        "[XeSS]\nDebugView=auto\n\n[FSR]\nDebugView=auto\n\n[Menu]\n",
        "FSR",
        "DebugView",
        "true",
    )
    .unwrap();
    assert_eq!(
        text,
        "[XeSS]\nDebugView=auto\n\n[FSR]\nDebugView=true\n\n[Menu]\n"
    );
    let text = ini::set_value("[FSR]\nA=1\n\n[Menu]\n", "FSR", "B", "2").unwrap();
    assert_eq!(text, "[FSR]\nA=1\nB=2\n\n[Menu]\n");
}

#[test]
fn set_value_edge_cases() {
    // Comments and unrelated lines stay; only the first section of that name counts.
    let text = "; head\n[A]\nk=1 ; c\n[B]\nk=2\n[A]\nk=9\n";
    assert_eq!(
        ini::set_value(text, "a", "k", "5").unwrap(),
        "; head\n[A]\nk=5\n[B]\nk=2\n[A]\nk=9\n"
    );
    // A key duplicated only in a later section is not an error.
    assert!(ini::set_value("[A]\nk=1\n[B]\nk=1\nk=2\n", "A", "k", "7").is_ok());
    // The replaced line keeps its own ending, even in mixed files.
    assert_eq!(
        ini::set_value("[A]\r\nk=1\nj=2\r\n", "A", "k", "3").unwrap(),
        "[A]\r\nk=3\nj=2\r\n"
    );
    // A last line without ending gets the detected one.
    assert_eq!(
        ini::set_value("[A]\nk=1", "A", "k", "2").unwrap(),
        "[A]\nk=2\n"
    );
    assert_eq!(
        ini::set_value("[A]\nk=1", "A", "j", "2").unwrap(),
        "[A]\nk=1\nj=2\n"
    );
    assert_eq!(
        ini::set_value("x=1", "A", "j", "2").unwrap(),
        "x=1\n[A]\nj=2\n"
    );
    assert_eq!(
        ini::set_value("[A]\r\nx=1", "B", "j", "2").unwrap(),
        "[A]\r\nx=1\r\n[B]\r\nj=2\r\n"
    );
    // Empty section: inserted right after the header.
    assert_eq!(
        ini::set_value("[A]\n\n[B]\n", "A", "k", "1").unwrap(),
        "[A]\nk=1\n\n[B]\n"
    );
    // Empty text.
    assert_eq!(ini::set_value("", "A", "k", "1").unwrap(), "[A]\nk=1\n");
    // Indented keys with spaces around `=` are found.
    assert_eq!(
        ini::set_value("[A]\n  k = 1\n", "A", "k", "2").unwrap(),
        "[A]\nk=2\n"
    );
}

#[test]
fn get_value_and_section_text() {
    let text = "[A]\nk=1 ; note\n[B]\nj = two \n";
    assert_eq!(ini::get_value(text, "k").as_deref(), Some("1"));
    assert_eq!(ini::get_value(text, "j").as_deref(), Some("two"));
    assert_eq!(ini::get_value(text, "z"), None);
    assert_eq!(ini::section_text(text, "A"), "[A]\nk=1 ; note\n");
    assert_eq!(ini::section_text(text, "b"), "[B]\nj = two \n");
    assert_eq!(ini::section_text(text, "C"), "");
}

// ---- dlloverride ----

const CASES: [(&str, &str); 7] = [
    ("", "WINEDLLOVERRIDES=\"winmm=n,b\" %command%"),
    ("%command%", "WINEDLLOVERRIDES=\"winmm=n,b\" %command%"),
    ("-dx12", "WINEDLLOVERRIDES=\"winmm=n,b\" %command% -dx12"),
    (
        "gamemoderun %command% -dx12",
        "WINEDLLOVERRIDES=\"winmm=n,b\" gamemoderun %command% -dx12",
    ),
    (
        "WINEDLLOVERRIDES=\"xinput1_3=n,b\" %command%",
        "WINEDLLOVERRIDES=\"xinput1_3=n,b;winmm=n,b\" %command%",
    ),
    (
        "WINEDLLOVERRIDES=d3dcompiler_47=n %command%",
        "WINEDLLOVERRIDES=d3dcompiler_47=n;winmm=n,b %command%",
    ),
    (
        "WINEDLLOVERRIDES='a=n;' %command%",
        "WINEDLLOVERRIDES='a=n;winmm=n,b' %command%",
    ),
];

fn added(options: &str, dll: &str) -> (String, OverrideRecord) {
    let (after, record) = lo::add(options, dll).unwrap();
    (after, record.unwrap())
}

#[test]
fn add_and_remove_round_trip() {
    for (before, after) in CASES {
        let (got, record) = added(before, "winmm.dll");
        assert_eq!(got, after, "{before}");
        assert_eq!(record.before, before);
        assert_eq!(record.after, after);
        assert_eq!(lo::remove(&got, &record), before, "{before}");
    }
}

#[test]
fn remove_after_the_user_edited() {
    let (a, record) = added("WINEDLLOVERRIDES=\"a=n\" %command%", "winmm.dll");
    let edited = a.replace("%command%", "%command% -novid");
    assert_eq!(
        lo::remove(&edited, &record),
        "WINEDLLOVERRIDES=\"a=n\" %command% -novid"
    );
    let (a, record) = added("-dx12", "version.dll");
    let edited = format!("PROTON_LOG=1 {a}");
    assert_eq!(lo::remove(&edited, &record), "PROTON_LOG=1 %command% -dx12");
}

#[test]
fn existing_entries() {
    assert_eq!(
        lo::add("WINEDLLOVERRIDES=\"winmm=n,b\" %command%", "winmm.dll").unwrap(),
        ("WINEDLLOVERRIDES=\"winmm=n,b\" %command%".to_owned(), None)
    );
    assert_eq!(
        lo::add("WINEDLLOVERRIDES=\"winmm=b\" %command%", "winmm.dll"),
        Err(OverrideConflict("winmm".into()))
    );
    assert_eq!(
        lo::blocked_names("WINEDLLOVERRIDES=\"winmm,version=b;dxgi=n\" %command%"),
        vec!["version.dll".to_owned(), "winmm.dll".to_owned()]
    );
    assert!(!(lo::needs_override("dxgi.dll") || lo::needs_override("d3d12.dll")));
    assert!(lo::needs_override("winmm.dll"));
    assert!(lo::has_override(
        "WINEDLLOVERRIDES=\"winmm=n,b\" %command%",
        "WINMM.dll"
    ));
    assert!(!lo::has_override(
        "WINEDLLOVERRIDES=\"winmm=b\" %command%",
        "winmm.dll"
    ));
    assert!(!lo::has_override("%command%", "winmm.dll"));
    // Another variable with a similar name is not WINEDLLOVERRIDES.
    assert!(!lo::has_override(
        "XWINEDLLOVERRIDES=winmm=n %command%",
        "winmm.dll"
    ));
}

#[test]
fn record_serde_matches_the_python_record() {
    let (_, record) = added("-dx12", "winmm.dll");
    let json = serde_json::to_value(&record).unwrap();
    assert_eq!(json["dll"], "winmm");
    assert_eq!(json["kind"], "assignment");
    assert_eq!(json["text"], "WINEDLLOVERRIDES=\"winmm=n,b\"");
    assert_eq!(json["before"], "-dx12");
    let old: OverrideRecord = serde_json::from_str(
        r#"{"dll":"winmm","kind":"entry","text":";winmm=n,b","before":"a","after":"b"}"#,
    )
    .unwrap();
    assert_eq!(old.kind, RecordKind::Entry);
    assert_eq!(lo::remove("b", &old), "a");
}

const MAKO: &str = "~/.local/bin/mako-launch %command%";

#[test]
fn mako_wrapper_already_present_is_restored_exactly() {
    for options in [
        MAKO.to_owned(),
        format!("{MAKO} -dx12"),
        format!("gamemoderun {MAKO}"),
        format!("WINEDLLOVERRIDES=\"a=n\" {MAKO}"),
    ] {
        let (after, record) = added(&options, "winmm.dll");
        assert!(after.contains("mako-launch %command%"));
        assert_eq!(lo::remove(&after, &record), options);
    }
    let (after, _) = added(MAKO, "winmm.dll");
    assert_eq!(after, format!("WINEDLLOVERRIDES=\"winmm=n,b\" {MAKO}"));
}

#[test]
fn mako_wrapper_inserted_or_removed_between_add_and_remove() {
    // Assignment kind: MAKO inserts its wrapper right before %command%.
    let (after, record) = added("%command% -dx12", "winmm.dll");
    let with_mako = after.replace("%command%", MAKO);
    assert_eq!(lo::remove(&with_mako, &record), format!("{MAKO} -dx12"));
    // The wrapper is later removed again: back to exact equality with `after`.
    let without = with_mako.replace(MAKO, "%command%");
    assert_eq!(without, after);
    assert_eq!(lo::remove(&without, &record), "%command% -dx12");

    // Entry kind.
    let (after, record) = added("WINEDLLOVERRIDES=\"a=n\" %command%", "winmm.dll");
    let with_mako = after.replace("%command%", MAKO);
    assert_eq!(
        lo::remove(&with_mako, &record),
        format!("WINEDLLOVERRIDES=\"a=n\" {MAKO}")
    );

    // Wrapper present at add time and removed by the other tool before remove.
    let (after, record) = added(MAKO, "winmm.dll");
    let stripped = after.replace(MAKO, "%command%");
    assert_eq!(lo::remove(&stripped, &record), "%command%");

    // Empty options: add creates `%command%`, MAKO wraps it, remove leaves only the wrapper.
    let (after, record) = added("", "winmm.dll");
    let with_mako = after.replace("%command%", MAKO);
    assert_eq!(lo::remove(&with_mako, &record), MAKO);
}
