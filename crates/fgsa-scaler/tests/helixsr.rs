#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::Duration;

use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_core::hostenv::HostEnv;
use fgsa_core::pe::GraphicsApi;
use fgsa_scaler::bridge::{self, Bridge, BridgeError, Command, InstallRequest, InstallWay};
use fgsa_scaler::helixsr::{self, Layout, Problem, SearchRoot, Way};
use fgsa_scaler::hxlog::{self, ProblemKind};
use fgsa_scaler::hxscaler::{self, HxUpscaler};
use fgsa_scaler::hxsettings;
use fgsa_testkit::helixsr::{
    HelixModern, HelixNgx, helixsr_dll, hlx_dll, make_helixsr, make_helixsr_modern,
    make_helixsr_ngx,
};
use fgsa_testkit::{TestDir, mkdir, snapshot, write};

fn inspect(folder: &Path) -> helixsr::HelixSrFolder {
    helixsr::inspect(folder).unwrap()
}

// ---- folders: HelixSR 1.x ----

#[test]
fn legacy_folder_inspect() {
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr(&tmp.join("hx"), "1.9.0", true));
    assert_eq!(folder.version.as_deref(), Some("1.9.0"));
    assert_eq!(folder.layout, Layout::Legacy);
    assert!(folder.ready() && folder.supported() && folder.network_built);
    assert!(folder.has_loader() && folder.has_optiscaler());
    assert_eq!(folder.problem(), None);
    assert_eq!(folder.dll, tmp.join("hx/amd_fidelityfx_dx12.dll"));
    assert!(folder.reads_int8());
    assert!(!folder.fg_available && !folder.modern());
    assert!(helixsr::looks_like_helixsr(&tmp.join("hx")));

    let old = inspect(&make_helixsr(&tmp.join("old"), "1.7.0", true));
    assert_eq!(old.problem(), Some(Problem::TooOld));
    assert!(!old.supported() && !old.ready() && old.ways().is_empty());
    let raw = inspect(&make_helixsr(&tmp.join("raw"), "1.9.0", false));
    assert_eq!(raw.problem(), Some(Problem::NotBuilt));
    assert!(!raw.ready() && !raw.can_install(Way::Fsr));

    let eight = inspect(&make_helixsr(&tmp.join("eight"), "1.8.1", true));
    assert!(!eight.reads_int8());
}

#[test]
fn ways_by_version() {
    let tmp = TestDir::new();
    let eight = inspect(&make_helixsr(&tmp.join("a"), "1.8.1", true));
    assert_eq!(eight.ways(), [Way::Fsr, Way::OptiScaler, Way::Dlss]);
    for version in ["1.9.0", "1.9.3"] {
        let folder = inspect(&make_helixsr(&tmp.join(version), version, true));
        assert_eq!(folder.ways(), [Way::Fsr], "{version}");
    }
    let two = inspect(&make_helixsr_modern(
        &tmp.join("two"),
        &HelixModern::default(),
    ));
    assert_eq!(two.ways(), [Way::Scaler, Way::Fsr]);
    let three = inspect(&make_helixsr_ngx(&tmp.join("three"), &HelixNgx::default()));
    assert_eq!(three.ways(), [Way::Scaler, Way::Fsr]);
}

#[test]
fn ways_without_their_files_are_missing_them() {
    // HelixSR 1.9 releases carry neither optiscaler/ nor dlss-loader/: only the FSR way.
    let tmp = TestDir::new();
    let root = make_helixsr(&tmp.join("hx"), "1.9.0", true);
    fs::remove_dir_all(root.join("optiscaler")).unwrap();
    fs::remove_dir_all(root.join("dlss-loader")).unwrap();
    let folder = inspect(&root);
    assert!(!folder.has_loader() && !folder.has_optiscaler());
    assert!(folder.missing_for(Way::Fsr).is_empty());
    assert_eq!(
        folder.missing_for(Way::Dlss),
        [root.join("dlss-loader/dxgi.dll")]
    );
    let missing = folder.missing_for(Way::OptiScaler);
    assert!(missing.contains(&root.join("optiscaler/OptiScaler.dll")));
    assert!(!missing.contains(&root.join("amd-fsr/amd_fidelityfx_framegeneration_dx12.dll")));
}

#[test]
fn fsr_source_prefers_the_users_own_dll() {
    let tmp = TestDir::new();
    let root = make_helixsr(&tmp.join("hx"), "1.9.0", true);
    let folder = inspect(&root);
    assert_eq!(
        folder.fsr_source(),
        root.join("amd-fsr/amd_fidelityfx_upscaler_dx12.dll")
    );
    write(root.join("my-fsr/notes.txt"), "ffxCreateContext");
    write(root.join("my-fsr/other.dll"), b"MZ nothing");
    write(root.join("my-fsr/mine.DLL"), b"MZ ffxCreateContext mine");
    assert_eq!(folder.fsr_source(), root.join("my-fsr/mine.DLL"));
}

#[test]
fn empty_or_foreign_folders() {
    let tmp = TestDir::new();
    mkdir(tmp.join("empty"));
    assert!(helixsr::inspect(&tmp.join("empty")).is_none());
    assert!(helixsr::inspect(&tmp.join("missing")).is_none());
    assert!(!helixsr::looks_like_helixsr(&tmp.join("empty")));
    // a DLL without HelixSR's version marker
    write(tmp.join("odd/amd_fidelityfx_dx12.dll"), b"MZ other");
    let odd = inspect(&tmp.join("odd"));
    assert_eq!(odd.version, None);
    assert_eq!(odd.problem(), Some(Problem::NotHelixSr));
    // the setup script alone is not enough
    write(tmp.join("setup-only/helixsr-setup.sh"), "#!/bin/sh\n");
    assert!(!helixsr::looks_like_helixsr(&tmp.join("setup-only")));
}

#[test]
fn finds_folders_in_home() {
    let tmp = TestDir::new();
    let home = tmp.join("home");
    make_helixsr(
        &home.join("Downloads/HelixSR-1.8.1/HelixSR-1.8.1"),
        "1.8.1",
        true,
    );
    make_helixsr(&home.join("HelixSR-1.9.0"), "1.9.0", false);
    make_helixsr(&home.join("Games/HelixSR-1.9.0"), "1.9.0", true);
    make_helixsr(&home.join(".hidden/HelixSR-2.0.0"), "1.9.9", true);
    let roots = helixsr::default_roots(&home, &tmp.join("data"));
    let found = helixsr::find_candidates(&roots);
    let summary: Vec<(String, String, bool)> = found
        .iter()
        .map(|f| {
            (
                f.path
                    .parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                f.version.clone().unwrap(),
                f.network_built,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("Games".to_owned(), "1.9.0".to_owned(), true),
            ("HelixSR-1.8.1".to_owned(), "1.8.1".to_owned(), true),
            ("home".to_owned(), "1.9.0".to_owned(), false),
        ]
    );
    // a root with depth 1 sees only its direct children
    let shallow = [SearchRoot {
        path: home.join("Downloads"),
        depth: 1,
    }];
    assert!(helixsr::find_candidates(&shallow).is_empty());
    // the folder FG-Scaler downloads into
    make_helixsr(
        &tmp.join("data/fg-scaler-assistant/helixsr/v2"),
        "2.0.0",
        true,
    );
    let roots = helixsr::default_roots(&home, &tmp.join("data"));
    assert!(
        helixsr::find_candidates(&roots)
            .iter()
            .any(|f| f.version.as_deref() == Some("2.0.0"))
    );
}

// ---- folders: HelixSR 2.0 and 3.x ----

#[test]
fn modern_folder_and_ways() {
    let tmp = TestDir::new();
    let root = make_helixsr_modern(&tmp.join("hx2"), &HelixModern::default());
    let folder = inspect(&root);
    assert_eq!(folder.layout, Layout::Modern);
    assert!(folder.modern() && folder.ready());
    assert_eq!(folder.version.as_deref(), Some("2.0.0"));
    assert_eq!(folder.scaler_version().as_deref(), Some("1.1.0"));
    assert_eq!(
        folder.dll,
        root.join("HelixSR-fsrfg/amd_fidelityfx_dx12.dll")
    );
    assert_eq!(folder.bridge, root.join("setup/helixsr_bridge.py"));
    assert_eq!(folder.scaler_pkg, root.join("helixsr-scaler"));
    assert!(helixsr::looks_like_helixsr(&root));
    assert!(folder.fg_available && !folder.fg_ready());
    assert!(folder.hlx_dll.is_none() && !folder.preset_k.available && !folder.vulkan_option);
    assert!(!folder.has_loader() && !folder.has_optiscaler());
    assert!(folder.missing_for(Way::Scaler).is_empty());
    assert!(folder.missing_for(Way::Fsr).is_empty());
    assert!(folder.can_install(Way::Scaler) && folder.can_install(Way::Fsr));

    let unbuilt = make_helixsr_modern(
        &tmp.join("raw"),
        &HelixModern {
            built: false,
            ..HelixModern::default()
        },
    );
    assert_eq!(inspect(&unbuilt).problem(), Some(Problem::NotBuilt));

    fs::remove_file(root.join("helixsr-scaler/OptiScaler.dll")).unwrap();
    assert_eq!(
        folder.missing_for(Way::Scaler),
        [root.join("helixsr-scaler/OptiScaler.dll")]
    );
    assert_eq!(folder.scaler_version(), None);
}

#[test]
fn modern_frame_generation_state() {
    let tmp = TestDir::new();
    let built = make_helixsr_modern(
        &tmp.join("fg"),
        &HelixModern {
            fg: true,
            ..HelixModern::default()
        },
    );
    assert!(inspect(&built).fg_ready());
    let plain = make_helixsr_modern(&tmp.join("nofg"), &HelixModern::default());
    assert!(!inspect(&plain).fg_ready());
    fs::remove_file(plain.join("setup/fg/fg_setup.py")).unwrap();
    assert!(!inspect(&plain).fg_available);
}

#[test]
fn ngx_folder() {
    let tmp = TestDir::new();
    let root = make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default());
    let folder = inspect(&root);
    assert_eq!(folder.layout, Layout::Ngx);
    assert!(folder.modern() && folder.ready() && folder.hlx_built && folder.network_built);
    assert_eq!(folder.version.as_deref(), Some("3.0.0"));
    assert_eq!(folder.scaler_version().as_deref(), Some("2.0.0"));
    assert_eq!(folder.dll, root.join("HelixSR/helixsr.dll"));
    assert_eq!(
        folder.hlx_dll,
        Some(root.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"))
    );
    assert!(!folder.fg_available && !folder.fg_ready());
    assert!(helixsr::looks_like_helixsr(&root));
    assert!(folder.missing_for(Way::Fsr).is_empty());
    assert!(folder.can_install(Way::Fsr) && folder.can_install(Way::Scaler));

    // HLX FSR 4 needs only its own build; HelixSR Scaler needs the network
    let raw = make_helixsr_ngx(
        &tmp.join("raw"),
        &HelixNgx {
            built: false,
            ..HelixNgx::default()
        },
    );
    let folder = inspect(&raw);
    assert!(folder.ready() && folder.can_install(Way::Fsr));
    assert!(!folder.can_install(Way::Scaler));
    assert_eq!(folder.problem(), None);
    write(
        raw.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"),
        hlx_dll(false),
    );
    let folder = inspect(&raw);
    assert_eq!(folder.problem(), Some(Problem::NotBuilt));
    assert!(!folder.hlx_built && !folder.ready());
}

#[test]
fn ngx_needs_the_bridge() {
    // without setup/helixsr_bridge.py a HelixSR/helixsr.dll folder is not the 3.0 layout
    let tmp = TestDir::new();
    let root = make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default());
    fs::remove_file(root.join("setup/helixsr_bridge.py")).unwrap();
    assert!(helixsr::inspect(&root).is_none());
    assert!(helixsr::looks_like_helixsr(&root));
}

#[test]
fn preset_k_and_vulkan_options() {
    let tmp = TestDir::new();
    let ngx = |name: &str, version: &str, preset_k: bool| {
        let options = HelixNgx {
            version: version.to_owned(),
            preset_k,
            ..HelixNgx::default()
        };
        make_helixsr_ngx(&tmp.join(name), &options)
    };
    // 3.2.1 with Preset K built
    let k = inspect(&ngx("k", "3.2.1", true));
    assert!(k.preset_k.available && k.preset_k.built);
    assert!(!k.vulkan_option);
    // 3.2.1 able to build it
    let root = ngx("buildable", "3.2.1", false);
    assert!(!inspect(&root).preset_k.available);
    mkdir(root.join("setup/preset-k"));
    let folder = inspect(&root);
    assert!(folder.preset_k.available && !folder.preset_k.built);
    // 3.2.0 has no Preset K even with the files
    let old = inspect(&ngx("old", "3.2.0", true));
    assert!(!old.preset_k.available);
    // 3.3: the Vulkan kernels option, built when the setup record says so
    let root = ngx("vk", "3.3.0", false);
    let folder = inspect(&root);
    assert!(folder.vulkan_option && !folder.vulkan_built);
    write(root.join("helixsr_setup.json"), r#"{"vulkan": true}"#);
    assert!(inspect(&root).vulkan_built);
    write(root.join("helixsr_setup.json"), r#"{"vulkan": false}"#);
    assert!(!inspect(&root).vulkan_built);
    write(root.join("helixsr_setup.json"), "not json");
    assert!(!inspect(&root).vulkan_built);
}

#[test]
fn hlx_fsr4_comes_built_in_3_3() {
    let tmp = TestDir::new();
    let options = HelixNgx {
        version: "3.3.0".to_owned(),
        scaler: "2.3.0".to_owned(),
        hlx_builder: false,
        custom: true,
        ..HelixNgx::default()
    };
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx"), &options));
    assert!(folder.ready() && folder.hlx_built && folder.can_install(Way::Fsr));
    assert_eq!(folder.scaler_version().as_deref(), Some("2.3.0"));
}

// ---- byte markers ----

#[test]
fn byte_marker_predicates() {
    let tmp = TestDir::new();
    let dll = tmp.join("helix.dll");
    write(&dll, helixsr_dll("1.9.0", true, b""));
    assert_eq!(helixsr::dll_version(&dll).as_deref(), Some("1.9.0"));
    assert!(helixsr::is_helixsr(&dll) && helixsr::has_network(&dll));
    assert!(helixsr::is_dropin(&dll));
    assert!(!helixsr::is_optiscaler(&dll) && !helixsr::is_hlx(&dll));

    let unbuilt = tmp.join("unbuilt.dll");
    write(&unbuilt, helixsr_dll("1.9.0", false, b""));
    assert!(helixsr::is_helixsr(&unbuilt) && !helixsr::has_network(&unbuilt));

    let game_fsr = tmp.join("game_fsr.dll");
    write(&game_fsr, b"MZ ffxCreateContext game FSR");
    assert!(!helixsr::is_helixsr(&game_fsr) && !helixsr::is_dropin(&game_fsr));
    assert!(helixsr::is_fidelityfx(&game_fsr));
    assert!(!helixsr::has_network(&game_fsr));

    let opti = tmp.join("opti.dll");
    write(&opti, b"MZ OptiScaler 0.9.4");
    assert!(helixsr::is_optiscaler(&opti) && !helixsr::is_helixsr(&opti));

    let loader = tmp.join("dxgi.dll");
    write(&loader, b"MZ HelixSR DLSS loader");
    assert!(helixsr::is_loader(&loader) && !helixsr::is_loader(&opti));

    let hlx = tmp.join("hlx.dll");
    write(&hlx, hlx_dll(true));
    assert!(helixsr::is_hlx(&hlx) && helixsr::hlx_built(&hlx) && helixsr::is_dropin(&hlx));
    let hlx_raw = tmp.join("hlx_raw.dll");
    write(&hlx_raw, hlx_dll(false));
    assert!(helixsr::is_hlx(&hlx_raw) && !helixsr::hlx_built(&hlx_raw));

    // unreadable or tiny files are simply "no"
    let tiny = tmp.join("tiny.dll");
    write(&tiny, b"MZ");
    assert!(!helixsr::has_network(&tiny) && !helixsr::hlx_built(&tiny));
    let missing = tmp.join("missing.dll");
    assert!(helixsr::dll_version(&missing).is_none());
    assert!(!helixsr::is_optiscaler(&missing) && !helixsr::has_network(&missing));
    assert!(helixsr::dll_version(tmp.path()).is_none());
}

#[test]
fn version_marker_forms() {
    let tmp = TestDir::new();
    // the exact form (NUL on both sides) wins over a looser mention earlier in the file
    let both = tmp.join("both.dll");
    write(&both, b"MZ HelixSR 9.9.9 mention \0HelixSR 1.8.1\0");
    assert_eq!(helixsr::dll_version(&both).as_deref(), Some("1.8.1"));
    let loose = tmp.join("loose.dll");
    write(&loose, b"MZ HelixSR 2.0.0 and more");
    assert_eq!(helixsr::dll_version(&loose).as_deref(), Some("2.0.0"));
    // only the first 4 MiB are searched
    let late = tmp.join("late.dll");
    let mut bytes = vec![0u8; 5 << 20];
    bytes.extend_from_slice(b"\0HelixSR 1.9.0\0");
    write(&late, bytes);
    assert_eq!(helixsr::dll_version(&late), None);
}

#[test]
fn marker_search_spans_chunk_borders() {
    let tmp = TestDir::new();
    let path = tmp.join("big.dll");
    let mut bytes = vec![b'x'; (1 << 20) - 5];
    bytes.extend_from_slice(b"OptiScaler");
    bytes.extend_from_slice(&[b'y'; 100]);
    write(&path, &bytes);
    assert!(helixsr::file_contains(&path, b"OptiScaler", 32 << 20));
    assert!(!helixsr::file_contains(&path, b"OptiScaler", 1 << 20));
    assert!(helixsr::file_contains(&path, b"", 10));
    assert_eq!(helixsr::parse_version("1.9.3"), [1, 9, 3]);
    assert!(helixsr::parse_version("x.1").is_empty());
    assert!(helixsr::parse_version("").is_empty());
}

// ---- bridge ----

fn python3(host: &HostEnv) -> bool {
    host.which("python3").is_some()
}

fn game_with_exe(root: &Path) -> PathBuf {
    let game = root.join("game/bin");
    write(game.join("game.exe"), b"MZ");
    game
}

fn calls(folder: &Path) -> String {
    fs::read_to_string(folder.join("bridge-calls.txt")).unwrap()
}

fn replace_bridge(folder: &helixsr::HelixSrFolder, script: &str) {
    fs::write(&folder.bridge, script).unwrap();
}

#[test]
fn bridge_command_arguments() {
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx"), &HelixNgx::default()));
    let scaler = Command::Install(InstallRequest {
        game: "/g/bin".into(),
        way: InstallWay::Scaler,
        scaler_name: Some("winmm.dll".to_owned()),
        scaler_version: Some("2.0.0".to_owned()),
        anticheat_ok: true,
        fg: Some(false),
    });
    assert_eq!(scaler.name(), "install");
    assert_eq!(
        scaler.args(&folder),
        [
            "--game",
            "/g/bin",
            "--way",
            "scaler",
            "--scaler",
            &folder.scaler_pkg.to_string_lossy(),
            "--scaler-version",
            "2.0.0",
            "--scaler-name",
            "winmm.dll",
            "--anticheat-ok",
            "yes",
            "--fg",
            "off",
        ]
    );
    let bare = Command::Install(InstallRequest {
        game: "/g/bin".into(),
        way: InstallWay::Scaler,
        scaler_name: None,
        scaler_version: None,
        anticheat_ok: false,
        fg: None,
    });
    assert_eq!(
        bare.args(&folder),
        [
            "--game",
            "/g/bin",
            "--way",
            "scaler",
            "--scaler",
            &folder.scaler_pkg.to_string_lossy()
        ]
    );
    let fsr = Command::Install(InstallRequest {
        game: "/g/bin".into(),
        way: InstallWay::Fsr,
        scaler_name: Some("ignored.dll".to_owned()),
        scaler_version: Some("1".to_owned()),
        anticheat_ok: true,
        fg: Some(true),
    });
    assert_eq!(fsr.args(&folder), ["--game", "/g/bin", "--way", "fsr"]);
    let remove = Command::Remove {
        game: "/g/bin".into(),
    };
    assert_eq!(
        (remove.name(), remove.args(&folder)),
        ("remove", vec!["--game".to_owned(), "/g/bin".to_owned()])
    );
    let fg = Command::ScalerFg {
        game: "/g/bin".into(),
        on: true,
    };
    assert_eq!(fg.name(), "scaler-fg");
    assert_eq!(fg.args(&folder), ["--game", "/g/bin", "--on", "true"]);
}

#[test]
fn bridge_installs_switches_and_removes_hscaler() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let release = make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default());
    let folder = inspect(&release);
    let game = game_with_exe(tmp.path());
    let bridge = Bridge::new(&host);
    let before = snapshot(tmp.join("game"));
    let answer = bridge
        .run(
            &folder,
            &Command::Install(InstallRequest {
                game: game.clone(),
                way: InstallWay::Scaler,
                scaler_name: Some("winmm.dll".to_owned()),
                scaler_version: folder.scaler_version(),
                anticheat_ok: true,
                fg: None,
            }),
        )
        .unwrap();
    assert_eq!(answer.messages, ["fake bridge"]);
    assert_eq!(answer.data.get("ok"), Some(&serde_json::Value::Bool(true)));
    assert!(game.join("winmm.dll").is_file() && game.join("HelixSR/helixsr.dll").is_file());
    let log = calls(&release);
    assert!(log.contains("--scaler-name winmm.dll"), "{log}");
    assert!(log.contains("--scaler-version 2.0.0"), "{log}");
    assert!(log.contains("--anticheat-ok yes"), "{log}");
    assert!(!log.contains("--fg"), "{log}");
    assert!(
        fs::read_to_string(game.join("HelixSR-Scaler.files"))
            .unwrap()
            .contains("# version=2.0.0")
    );
    // remove: the fake only answers; the call is what matters
    bridge
        .run(&folder, &Command::Remove { game: game.clone() })
        .unwrap();
    assert!(
        calls(&release)
            .lines()
            .any(|l| l.starts_with("remove --game "))
    );
    assert_ne!(snapshot(tmp.join("game")), before);
}

#[test]
fn bridge_fsr_way_is_hlx_fsr4() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default()));
    let game = game_with_exe(tmp.path());
    write(
        game.join("amd_fidelityfx_upscaler_dx12.dll"),
        b"MZ ffxCreateContext game FSR",
    );
    Bridge::new(&host)
        .run(
            &folder,
            &Command::Install(InstallRequest {
                game: tmp.join("game"),
                way: InstallWay::Fsr,
                scaler_name: None,
                scaler_version: None,
                anticheat_ok: false,
                fg: None,
            }),
        )
        .unwrap();
    let installed = game.join("amd_fidelityfx_upscaler_dx12.dll");
    assert!(helixsr::is_hlx(&installed));
    assert_eq!(
        fs::read(game.join("amd_fidelityfx_upscaler_dx12.original.dll")).unwrap(),
        b"MZ ffxCreateContext game FSR"
    );
    assert!(game.join("helixsr-install.json").is_file());
}

#[test]
fn bridge_frame_generation_switch() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let release = make_helixsr_modern(
        &tmp.join("hx2"),
        &HelixModern {
            fg: true,
            ..HelixModern::default()
        },
    );
    let folder = inspect(&release);
    let game = game_with_exe(tmp.path());
    let bridge = Bridge::new(&host);
    bridge
        .run(
            &folder,
            &Command::ScalerFg {
                game: game.clone(),
                on: true,
            },
        )
        .unwrap();
    let ini = fs::read_to_string(game.join("OptiScaler.ini")).unwrap();
    assert!(ini.contains("FGInput=nvngxfg"), "{ini}");
    assert!(game.join("HelixSR-fsrfg/helixsr-fg/nvexec64.dll").is_file());
    bridge
        .run(
            &folder,
            &Command::ScalerFg {
                game: game.clone(),
                on: false,
            },
        )
        .unwrap();
    assert!(
        fs::read_to_string(game.join("OptiScaler.ini"))
            .unwrap()
            .contains("FGInput=auto")
    );
    assert!(calls(&release).contains("scaler-fg --game"));
}

#[test]
fn bridge_failure_carries_helixsrs_message() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default()));
    let bridge = Bridge::new(&host);
    assert_eq!(
        bridge.run_raw(&folder, "bogus", &[]).unwrap_err(),
        BridgeError::Failed {
            error: "unknown".to_owned(),
            messages: Vec::new()
        }
    );
    replace_bridge(
        &folder,
        r#"import json
print(json.dumps({"ok": False, "error": "no space", "messages": ["a", "b"]}))
"#,
    );
    assert_eq!(
        bridge.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::Failed {
            error: "no space".to_owned(),
            messages: vec!["a".to_owned(), "b".to_owned()]
        }
    );
    replace_bridge(&folder, "print('{\"ok\": false}')\n");
    assert_eq!(
        bridge.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::Failed {
            error: "failed".to_owned(),
            messages: Vec::new()
        }
    );
}

#[test]
fn bridge_output_parsing() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default()));
    let bridge = Bridge::new(&host);
    // progress text, a broken object, the answer, a later broken line: the last valid object wins
    replace_bridge(
        &folder,
        r#"print("working...")
print('{"ok": true, "messages": ["early"]}')
print('{"ok": true, "messages": ["a", 2], "extra": 7}')
print('{not json')
print("done")
"#,
    );
    let answer = bridge.run_raw(&folder, "install", &[]).unwrap();
    assert_eq!(answer.messages, ["a", "2"]);
    assert_eq!(answer.data.get("extra"), Some(&serde_json::json!(7)));
    // no answer: the end of stderr, else of stdout, else the exit code
    replace_bridge(
        &folder,
        "import sys\nprint('a\\nb\\nc\\nd', file=sys.stderr)\nsys.exit(3)\n",
    );
    assert_eq!(
        bridge.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::BadOutput("b c d".to_owned())
    );
    replace_bridge(&folder, "print('only stdout')\n");
    assert_eq!(
        bridge.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::BadOutput("only stdout".to_owned())
    );
    replace_bridge(&folder, "import sys\nsys.exit(3)\n");
    assert_eq!(
        bridge.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::BadOutput("exit code 3".to_owned())
    );
}

#[test]
fn bridge_runs_in_the_release_folder_with_isolated_python() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default()));
    replace_bridge(
        &folder,
        r#"import json, os, sys
print(json.dumps({"ok": True, "messages": [os.getcwd(), sys.argv[1], sys.argv[2], " ".join(sys.argv[3:]), str(sys.flags.isolated), __name__]}))
"#,
    );
    let args = ["--game".to_owned(), "/x y/z".to_owned()];
    let answer = Bridge::new(&host)
        .run_raw(&folder, "remove", &args)
        .unwrap();
    let root = fs::canonicalize(&folder.path).unwrap();
    assert_eq!(fs::canonicalize(&answer.messages[0]).unwrap(), root);
    assert_eq!(Path::new(&answer.messages[1]), folder.path);
    assert_eq!(answer.messages[2], "remove");
    assert_eq!(answer.messages[3], "--game /x y/z");
    assert_eq!(&answer.messages[4..], ["1", "__main__"]);
}

#[test]
fn bridge_timeout_and_not_runnable() {
    let host = HostEnv::detect();
    if !python3(&host) {
        return;
    }
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx3"), &HelixNgx::default()));
    replace_bridge(&folder, "import time\ntime.sleep(30)\n");
    let slow = Bridge::new(&host).with_timeout(Duration::from_millis(300));
    assert_eq!(
        slow.run_raw(&folder, "install", &[]).unwrap_err(),
        BridgeError::Timeout
    );

    let nowhere = Bridge::new(&host).with_python("python-that-is-not-installed-anywhere");
    assert!(matches!(
        nowhere.run_raw(&folder, "install", &[]),
        Err(BridgeError::NotRunnable(_))
    ));
    let bad_path = Bridge::new(&host).with_python("/nonexistent/bin/python3");
    assert!(matches!(
        bad_path.run_raw(&folder, "install", &[]),
        Err(BridgeError::NotRunnable(_))
    ));
    fs::remove_file(&folder.bridge).unwrap();
    let error = Bridge::new(&host)
        .run_raw(&folder, "install", &[])
        .unwrap_err();
    assert!(matches!(&error, BridgeError::NotRunnable(m) if m.contains("helixsr_bridge.py")));
}

#[test]
fn bridge_runner_treats_permission_errors_as_not_there() {
    // HelixSR's installer runs with unreadable folders counting as not there.
    let host = HostEnv::detect();
    let Some(python) = host.which("python3") else {
        return;
    };
    let tmp = TestDir::new();
    let script = tmp.join("bridge.py");
    write(
        &script,
        "import pathlib, sys\n\
         def denied(self, *a, **k):\n    raise PermissionError(13, 'Permission denied', str(self))\n\
         pathlib.Path.stat = denied\n\
         pathlib.Path.lstat = denied\n\
         p = pathlib.Path(sys.argv[1])\n\
         print(p.exists(), p.is_file(), p.is_dir(), sys.argv[1:], __name__)\n\
         sys.exit(3)\n",
    );
    let done = Process::new(python)
        .args(["-I", "-c", bridge::RUNNER])
        .arg(&script)
        .args(["/x/HelixSR/helixsr-install.json", "games"])
        .output()
        .unwrap();
    assert_eq!(
        done.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&done.stdout).trim(),
        "False False False ['/x/HelixSR/helixsr-install.json', 'games'] __main__"
    );
}

// ---- HelixSR Scaler's upscaler ----

const SCALER_INI: &str = "[HelixSR]\r\nInt8=auto\r\n\r\n[Upscalers]\r\nDx11Upscaler=auto\r\n\
    Dx12Upscaler=auto\r\nVulkanUpscaler=auto\r\n\r\n[FSR]\r\nUpscalerIndex=auto\r\n";

fn ini_values(exe: &Path) -> (String, String, String, Option<String>) {
    use fgsa_scaler::ini::{get_value, section_text};
    let text = fs::read_to_string(exe.join("OptiScaler.ini")).unwrap();
    let upscalers = section_text(&text, "Upscalers");
    (
        get_value(&upscalers, "Dx12Upscaler").unwrap(),
        get_value(&upscalers, "Dx11Upscaler").unwrap(),
        get_value(&upscalers, "VulkanUpscaler").unwrap(),
        get_value(&section_text(&text, "HelixSR"), "DlssModel"),
    )
}

fn game_with_ini(tmp: &TestDir) -> PathBuf {
    let exe = tmp.join("game/bin");
    write(exe.join("OptiScaler.ini"), SCALER_INI);
    exe
}

#[test]
fn each_upscaler_written_and_read_back() {
    let tmp = TestDir::new();
    let exe = game_with_ini(&tmp);
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::DlssE)
    );
    let s = |a: &str, b: &str, c: &str, d: Option<&str>| {
        (
            a.to_owned(),
            b.to_owned(),
            c.to_owned(),
            d.map(str::to_owned),
        )
    };

    hxscaler::write(&exe, HxUpscaler::Fsr4).unwrap();
    assert_eq!(ini_values(&exe), s("ffx", "ffx_12", "ffx_12", None));
    for api in [GraphicsApi::Dx12, GraphicsApi::Dx11, GraphicsApi::Vulkan] {
        assert_eq!(
            hxscaler::current(&exe, api),
            Some(HxUpscaler::Fsr4),
            "{api:?}"
        );
    }
    hxscaler::write(&exe, HxUpscaler::Fsr4Full).unwrap();
    assert_eq!(
        ini_values(&exe),
        s("HLX FSR 4 Full", "ffx_12", "ffx_12", None)
    );
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::Fsr4Full)
    );
    // Full is DirectX 12 only: the other APIs read as HLX FSR 4
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx11),
        Some(HxUpscaler::Fsr4)
    );
    hxscaler::write(&exe, HxUpscaler::DlssE).unwrap();
    assert_eq!(ini_values(&exe), s("auto", "auto", "auto", Some("auto")));
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::DlssE)
    );
    hxscaler::write(&exe, HxUpscaler::DlssK).unwrap();
    assert_eq!(ini_values(&exe), s("auto", "auto", "auto", Some("k")));
    for api in [GraphicsApi::Dx12, GraphicsApi::Dx11, GraphicsApi::Vulkan] {
        assert_eq!(
            hxscaler::current(&exe, api),
            Some(HxUpscaler::DlssK),
            "{api:?}"
        );
    }
    hxscaler::write(&exe, HxUpscaler::Fsr4).unwrap();
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::Fsr4)
    );

    // everything else in the file stays, in its own line ending
    let text = fs::read_to_string(exe.join("OptiScaler.ini")).unwrap();
    assert!(text.contains("[HelixSR]\r\nInt8=auto\r\n"), "{text:?}");
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    assert!(!tmp.join("game/bin/OptiScaler.ini.fgsa.bak").exists());
}

#[test]
fn hlx_fsr4_vulkan_build_is_used_when_the_game_has_it() {
    let tmp = TestDir::new();
    let exe = game_with_ini(&tmp);
    write(exe.join(hxscaler::VK_DLL), b"MZ HLX FSR 4 (4.1.2) stand-in");
    hxscaler::write(&exe, HxUpscaler::Fsr4).unwrap();
    assert_eq!(ini_values(&exe).2, "HLX FSR 4");
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Vulkan),
        Some(HxUpscaler::Fsr4)
    );
    hxscaler::write(&exe, HxUpscaler::Fsr4Full).unwrap();
    assert_eq!(
        ini_values(&exe),
        (
            "HLX FSR 4 Full".into(),
            "ffx_12".into(),
            "HLX FSR 4".into(),
            None
        )
    );
}

#[test]
fn other_choice_in_its_menu_is_left_alone() {
    let tmp = TestDir::new();
    let exe = game_with_ini(&tmp);
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::DlssE)
    );
    let text = fs::read_to_string(exe.join("OptiScaler.ini")).unwrap();
    fs::write(
        exe.join("OptiScaler.ini"),
        text.replace("Dx12Upscaler=auto", "Dx12Upscaler=xess"),
    )
    .unwrap();
    assert_eq!(hxscaler::current(&exe, GraphicsApi::Dx12), None);
    // FSR picked but on another upscaler index (AMD's FSR 2): not ours either
    fs::write(
        exe.join("OptiScaler.ini"),
        SCALER_INI
            .replace("Dx12Upscaler=auto", "Dx12Upscaler=fsr31")
            .replace("UpscalerIndex=auto", "UpscalerIndex=1"),
    )
    .unwrap();
    assert_eq!(hxscaler::current(&exe, GraphicsApi::Dx12), None);
    fs::write(
        exe.join("OptiScaler.ini"),
        SCALER_INI
            .replace("Dx12Upscaler=auto", "Dx12Upscaler=FFX")
            .replace("UpscalerIndex=auto", "UpscalerIndex=0"),
    )
    .unwrap();
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::Fsr4)
    );
    // missing keys read as auto: HLX DLSS
    fs::write(exe.join("OptiScaler.ini"), "[Menu]\nScale=auto\n").unwrap();
    assert_eq!(
        hxscaler::current(&exe, GraphicsApi::Dx12),
        Some(HxUpscaler::DlssE)
    );
}

#[test]
fn no_ini_means_no_upscaler_and_no_write() {
    let tmp = TestDir::new();
    let exe = tmp.join("game/bin");
    mkdir(&exe);
    assert_eq!(hxscaler::current(&exe, GraphicsApi::Dx12), None);
    assert!(matches!(
        hxscaler::write(&exe, HxUpscaler::DlssE),
        Err(hxscaler::HxScalerError::Read { .. })
    ));
    assert!(!exe.join("OptiScaler.ini").exists());
}

#[test]
fn hlx_fsr4_full_gpus() {
    // BC-250 and RDNA 1
    for id in [
        0x13FE, 0x143F, 0x7310, 0x731F, 0x7340, 0x734F, 0x7360, 0x736F,
    ] {
        assert!(hxscaler::full_gpu(id), "{id:#x}");
    }
    // RDNA 2, RDNA 3 and APUs, Steam Deck
    for id in [
        0x73A0, 0x73FF, 0x7420, 0x743F, 0x7440, 0x744C, 0x74FF, 0x163F, 0x1681, 0x1490,
    ] {
        assert!(hxscaler::full_gpu(id), "{id:#x}");
    }
    // RDNA 4 and others
    for id in [0x7550, 0x2684, 0x7300, 0x7320, 0x7500, 0x0000] {
        assert!(!hxscaler::full_gpu(id), "{id:#x}");
    }
    let amd = |id| Gpu::new(Vendor::Amd, id, Some(Gfx::new(11, 0, 0)));
    assert!(hxscaler::full_gpu_for(&[]));
    assert!(hxscaler::full_gpu_for(&[amd(0x744C)]));
    assert!(hxscaler::full_gpu_for(&[amd(0x743F)]));
    assert!(!hxscaler::full_gpu_for(&[Gpu::new(
        Vendor::Nvidia,
        0x2684,
        None
    )]));
    // an NVIDIA card with an id in AMD's range is still not AMD
    assert!(!hxscaler::full_gpu_for(&[Gpu::new(
        Vendor::Nvidia,
        0x744C,
        None
    )]));
    assert!(!hxscaler::full_gpu_for(&[amd(0x7550)]));
}

#[test]
fn upscaler_serialises_as_snake_case() {
    assert_eq!(
        serde_json::to_string(&HxUpscaler::DlssK).unwrap(),
        "\"dlss_k\""
    );
    assert_eq!(
        serde_json::to_string(&HxUpscaler::Fsr4Full).unwrap(),
        "\"fsr4_full\""
    );
    let back: HxUpscaler = serde_json::from_str("\"fsr4\"").unwrap();
    assert_eq!(back, HxUpscaler::Fsr4);
}

// ---- helixsr.ini ----

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

#[test]
fn settings_edit_keeps_other_lines() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    fs::write(
        &path,
        b"; mine\r\n[Sharpening]\r\n;Sharpener = nvidia\r\nSharpness = 0.3\r\n[Forwarding]\r\nDll = x.dll\r\n",
    )
    .unwrap();
    hxsettings::write(
        &path,
        &values(&[
            ("Sharpness", "default"),
            ("Sharpener", "NVIDIA"),
            ("Int8", "off"),
        ]),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "; mine\r\n[Sharpening]\r\nSharpener = nvidia\r\n;Sharpener = nvidia\r\n\
         [Forwarding]\r\nDll = x.dll\r\n\r\n[Upscaling]\r\nInt8 = off\r\n"
    );
    assert_eq!(
        hxsettings::read(&path).unwrap(),
        values(&[("Sharpener", "nvidia"), ("Int8", "off")])
    );
    hxsettings::write(
        &path,
        &values(&[("Sharpener", "bogus"), ("Sharpness", "7")]),
    )
    .unwrap();
    assert_eq!(
        hxsettings::read(&path).unwrap(),
        values(&[("Int8", "off"), ("Sharpness", "1.00")])
    );
}

#[test]
fn settings_own_file_disappears_when_empty() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    hxsettings::write(&path, &values(&[("WaveSize", "64")])).unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .starts_with(hxsettings::HEADER)
    );
    assert_eq!(
        hxsettings::read(&path).unwrap(),
        values(&[("WaveSize", "64")])
    );
    assert!(!hxsettings::is_empty(&path));
    hxsettings::write(&path, &values(&[("WaveSize", "default")])).unwrap();
    assert!(!path.exists());
    hxsettings::write(&path, &values(&[("WaveSize", "")])).unwrap();
    assert!(!path.exists());
    // editing the file again leaves no backup of a file that is gone
    hxsettings::write(&path, &values(&[("WaveSize", "32")])).unwrap();
    hxsettings::write(&path, &values(&[("WaveSize", "64")])).unwrap();
    hxsettings::write(&path, &values(&[("WaveSize", "default")])).unwrap();
    assert!(!path.exists() && !fgsa_core::fsx::backup_path(&path).exists());
}

#[test]
fn settings_is_empty_only_for_our_own_file() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    assert!(!hxsettings::is_empty(&path));
    fs::write(&path, format!("{}\r\n", hxsettings::HEADER)).unwrap();
    assert!(hxsettings::is_empty(&path));
    fs::write(
        &path,
        format!(
            "{}\r\n[Compatibility]\r\nWaveSize = 64\r\n",
            hxsettings::HEADER
        ),
    )
    .unwrap();
    assert!(!hxsettings::is_empty(&path));
    fs::write(&path, "[HelixSR]\r\n").unwrap();
    assert!(!hxsettings::is_empty(&path));
}

#[test]
fn settings_user_file_is_kept_and_backed_up() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    fs::write(&path, "[HelixSR]\nDeepReuse = Exact\n").unwrap();
    hxsettings::write(&path, &values(&[("WaveSize", "64")])).unwrap();
    // LF stays LF; the new section follows after a blank line
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[HelixSR]\nDeepReuse = Exact\n\n[Compatibility]\nWaveSize = 64\n"
    );
    assert_eq!(
        fs::read_to_string(fgsa_core::fsx::backup_path(&path)).unwrap(),
        "[HelixSR]\nDeepReuse = Exact\n"
    );
    // setting it back to default leaves the user's own file, not deletes it
    hxsettings::write(&path, &values(&[("WaveSize", "default")])).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[HelixSR]\nDeepReuse = Exact\n\n[Compatibility]\n"
    );
    assert!(hxsettings::read(&path).unwrap().is_empty());
}

#[test]
fn settings_replace_and_dedupe_lines_case_insensitively() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    fs::write(
        &path,
        "[sharpening]\nsharpener = RCAS\n# Sharpness = 0.9\nSHARPENER = off\n  Sharpness   =   0.5  \n[Other]\nSharpener = keep\n",
    )
    .unwrap();
    assert_eq!(
        hxsettings::read(&path).unwrap(),
        values(&[("Sharpener", "off"), ("Sharpness", "0.5")])
    );
    hxsettings::write(
        &path,
        &values(&[("sharpener", "nvidia"), ("Sharpness", "0.456")]),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[sharpening]\nSharpener = nvidia\n# Sharpness = 0.9\nSharpness = 0.46\n[Other]\nSharpener = keep\n"
    );
    // unknown keys are ignored
    hxsettings::write(&path, &values(&[("Nonsense", "1")])).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("Nonsense"));
}

#[test]
fn settings_keep_non_utf8_bytes() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.ini");
    let mut original = b"; \xe4\xbd\xa0 caf\xe9 \xff\n[X]\nA = b\xfe\n".to_vec();
    fs::write(&path, &original).unwrap();
    hxsettings::write(&path, &values(&[("WaveSize", "32")])).unwrap();
    original.extend_from_slice(b"\n[Compatibility]\nWaveSize = 32\n");
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn settings_normalize_and_table() {
    let by = |key: &str| hxsettings::SETTINGS.iter().find(|s| s.key == key).unwrap();
    assert_eq!(
        hxsettings::normalize(by("Sharpness"), " 0.456 ").as_deref(),
        Some("0.46")
    );
    assert_eq!(
        hxsettings::normalize(by("Sharpness"), "-3").as_deref(),
        Some("0.00")
    );
    assert_eq!(
        hxsettings::normalize(by("Sharpness"), "7").as_deref(),
        Some("1.00")
    );
    assert_eq!(
        hxsettings::normalize(by("Sharpness"), "nan").as_deref(),
        Some("0.00")
    );
    assert_eq!(hxsettings::normalize(by("Sharpness"), "abc"), None);
    assert_eq!(
        hxsettings::normalize(by("Sharpener"), "RCAS").as_deref(),
        Some("rcas")
    );
    assert_eq!(hxsettings::normalize(by("Sharpener"), "bogus"), None);
    assert_eq!(hxsettings::normalize(by("Sharpener"), "Default"), None);
    assert_eq!(
        hxsettings::normalize(by("WaveSize"), "64").as_deref(),
        Some("64")
    );
    assert_eq!(hxsettings::normalize(by("WaveSize"), "48"), None);

    let table = serde_json::to_value(hxsettings::SETTINGS).unwrap();
    let table = table.as_array().unwrap();
    assert_eq!(table.len(), 6);
    assert_eq!(table[0]["key"], "Sharpener");
    assert_eq!(table[0]["kind"], "choice");
    assert_eq!(
        table[0]["values"],
        serde_json::json!(["off", "nvidia", "rcas"])
    );
    assert_eq!(table[0]["default"], "default");
    assert_eq!(table[1]["kind"], "fraction");
    assert_eq!(table[3]["key"], "Int8");
    assert_eq!(table[3]["min_version"], serde_json::json!([1, 9, 0]));
    assert!(table[5]["min_version"].is_null());
}

// ---- helixsr.log ----

#[test]
fn log_summary() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.log");
    fs::write(
        &path,
        "HelixSR 1.9.0 started\nwave size: GPU 1002:744c, network kernels wave32, own kernels wave32\n\
         HelixSR ERROR: something failed\n",
    )
    .unwrap();
    let summary = hxlog::summarize(&path).unwrap();
    assert_eq!(summary.version.as_deref(), Some("1.9.0"));
    assert_eq!(summary.wave, Some(32));
    assert!(summary.wave_line.starts_with("wave size: GPU 1002:744c"));
    assert_eq!(summary.problems.len(), 1);
    assert_eq!(summary.problems[0].line, "HelixSR ERROR: something failed");
    assert_eq!(summary.problems[0].kind, ProblemKind::Error);
    assert!(!summary.ok());

    fs::write(&path, "wave size: network kernels wave64\n").unwrap();
    let summary = hxlog::summarize(&path).unwrap();
    assert_eq!(summary.wave, Some(64));
    assert!(summary.ok());
    assert_eq!(summary.version, None);

    fs::write(&path, "wave size: unknown\n").unwrap();
    let summary = hxlog::summarize(&path).unwrap();
    assert_eq!(
        (summary.wave, summary.wave_line.as_str()),
        (None, "wave size: unknown")
    );
    assert!(hxlog::summarize(&tmp.join("missing.log")).is_none());
}

#[test]
fn log_problem_kinds_dedupe_and_limit() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.log");
    fs::write(
        &path,
        "init FAILED here\r\nnetwork not running: no weights\nred border drawn\nRed Frame!\n\
         init FAILED here\nan error occurred\nterror alone is no problem\nall fine\n",
    )
    .unwrap();
    let summary = hxlog::summarize(&path).unwrap();
    let got: Vec<(ProblemKind, &str)> = summary
        .problems
        .iter()
        .map(|p| (p.kind, p.line.as_str()))
        .collect();
    // five distinct lines, the repeated one counted once; the newest four are kept
    assert_eq!(
        got,
        [
            (ProblemKind::NotRunning, "network not running: no weights"),
            (ProblemKind::RedFrame, "red border drawn"),
            (ProblemKind::RedFrame, "Red Frame!"),
            (ProblemKind::Error, "an error occurred"),
        ]
    );
    assert_eq!(
        serde_json::to_string(&ProblemKind::NotRunning).unwrap(),
        "\"not_running\""
    );
}

#[test]
fn log_reads_only_the_last_256_kib() {
    let tmp = TestDir::new();
    let path = tmp.join("helixsr.log");
    let mut text = String::from("HelixSR 9.9.9 old\nold error line\n");
    text.push_str(&"filler line\n".repeat(30_000));
    text.push_str("HelixSR 1.9.3 new\nwave size: network kernels wave64\n");
    fs::write(&path, &text).unwrap();
    assert!(text.len() > 300_000);
    let summary = hxlog::summarize(&path).unwrap();
    assert_eq!(summary.version.as_deref(), Some("1.9.3"));
    assert!(summary.ok());
    assert_eq!(summary.wave, Some(64));
}

#[test]
fn newest_log_wins() {
    let tmp = TestDir::new();
    let old = tmp.join("a/helixsr.log");
    let new = tmp.join("b/helixsr.log");
    write(&old, "wave size: network kernels wave32\n");
    write(&new, "wave size: network kernels wave64\n");
    let older = std::time::SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(older)
        .unwrap();
    let best = hxlog::newest([old.clone(), tmp.join("missing.log"), new.clone()]).unwrap();
    assert_eq!((best.path.as_path(), best.wave), (new.as_path(), Some(64)));
    let best = hxlog::newest([&new, &old]).unwrap();
    assert_eq!(best.path, new);
    assert!(hxlog::newest(Vec::<PathBuf>::new()).is_none());
    assert!(hxlog::newest([tmp.join("missing.log")]).is_none());
}

// ---- HelixSR 3.4 ----

fn hx34() -> HelixNgx {
    HelixNgx {
        version: "3.4.1".into(),
        scaler: "2.3.1".into(),
        hlx_builder: false,
        custom: true,
        frame_gen: true,
        ..HelixNgx::default()
    }
}

#[test]
fn helixsr_3_4_folder_inspect_and_frame_generation_kind() {
    use fgsa_testkit::helixsr::OPTI_INI_34;
    let tmp = TestDir::new();
    let folder = inspect(&make_helixsr_ngx(&tmp.join("hx34"), &hx34()));
    assert_eq!(folder.version.as_deref(), Some("3.4.1"));
    assert_eq!(folder.layout, Layout::Ngx);
    assert!(folder.ready() && folder.network_built && folder.hlx_built);
    assert_eq!(folder.frame_gen_kind(), helixsr::FrameGenKind::Custom);
    assert_eq!(
        folder.frame_gen,
        helixsr::FrameGenCaps {
            kind: helixsr::FrameGenKind::Custom,
            max_multiplier: 6,
            dynamic: true
        }
    );
    assert!(folder.fg_ready() && !folder.fg_available);
    assert!(folder.hlx_full && folder.vulkan_option && !folder.vulkan_built);
    assert_eq!(folder.scaler_version().as_deref(), Some("2.3.1"));
    assert!(folder.can_install(Way::Scaler) && folder.can_install(Way::Fsr));
    // HLX FSR 4 Full's own footer, not HLX FSR 4's
    let full = folder.scaler_pkg.join(helixsr::HLX_FULL_DLL);
    assert!(helixsr::hlx_full_built(&full) && !helixsr::hlx_built(&full));
    assert!(!helixsr::is_hlx(&full));
    let template = fs::read_to_string(folder.scaler_pkg.join("OptiScaler.ini")).unwrap();
    assert_eq!(template, OPTI_INI_34);
    // without the frame generation files in the package: no frame generation
    let bare = make_helixsr_ngx(
        &tmp.join("bare"),
        &HelixNgx {
            frame_gen: false,
            ..hx34()
        },
    );
    let folder = inspect(&bare);
    assert_eq!(folder.frame_gen_kind(), helixsr::FrameGenKind::None);
    assert_eq!(folder.frame_gen.max_multiplier, 0);
}

#[test]
fn older_releases_classify_as_before() {
    use helixsr::FrameGenKind;
    let tmp = TestDir::new();
    let ngx = |name: &str, version: &str| {
        inspect(&make_helixsr_ngx(
            &tmp.join(name),
            &HelixNgx {
                version: version.to_owned(),
                custom: true,
                ..HelixNgx::default()
            },
        ))
    };
    for (name, version) in [("a", "3.0.0"), ("b", "3.2.1"), ("c", "3.3.0")] {
        let folder = ngx(name, version);
        assert_eq!(folder.layout, Layout::Ngx, "{version}");
        assert_eq!(folder.frame_gen_kind(), FrameGenKind::None, "{version}");
        assert!(!folder.fg_ready(), "{version}");
    }
    // a 3.4 version number without the files is not frame generation either
    assert_eq!(ngx("d", "3.4.1").frame_gen_kind(), FrameGenKind::None);
    let modern = inspect(&make_helixsr_modern(
        &tmp.join("m"),
        &HelixModern::default(),
    ));
    assert_eq!(modern.layout, Layout::Modern);
    assert_eq!(modern.frame_gen_kind(), FrameGenKind::Dlssg);
    assert_eq!(modern.frame_gen.max_multiplier, 2);
    assert!(!modern.frame_gen.dynamic);
    let legacy = inspect(&make_helixsr(&tmp.join("l"), "1.9.0", true));
    assert_eq!(legacy.layout, Layout::Legacy);
    assert_eq!(legacy.frame_gen_kind(), FrameGenKind::None);
}

#[test]
fn bridge_arguments_follow_the_release() {
    let tmp = TestDir::new();
    let request = InstallRequest {
        game: PathBuf::from("/games/g"),
        way: InstallWay::Scaler,
        scaler_name: None,
        scaler_version: Some("2.3.1".to_owned()),
        anticheat_ok: false,
        fg: Some(true),
    };
    let args =
        |folder: &helixsr::HelixSrFolder| Command::Install(request.clone()).args(folder).join(" ");
    let v2 = inspect(&make_helixsr_modern(
        &tmp.join("v2"),
        &HelixModern::default(),
    ));
    let v33 = inspect(&make_helixsr_ngx(
        &tmp.join("v33"),
        &HelixNgx {
            version: "3.3.0".into(),
            ..HelixNgx::default()
        },
    ));
    let v34 = inspect(&make_helixsr_ngx(&tmp.join("v34"), &hx34()));
    // releases whose installer switches frame generation get `--fg`, 3.4's (which ignores it)
    // does not: its frame generation is switched in OptiScaler.ini
    assert!(args(&v2).ends_with("--fg on"), "{}", args(&v2));
    assert!(args(&v33).ends_with("--fg on"), "{}", args(&v33));
    let a34 = args(&v34);
    assert!(!a34.contains("--fg"), "{a34}");
    assert!(a34.contains("--scaler-version 2.3.1") && a34.contains("--way scaler"));
    assert!(a34.contains(&format!("--scaler {}", v34.scaler_pkg.display())));
}

// ---- HelixSR 3.4: settings ----

fn exe_34(tmp: &TestDir) -> PathBuf {
    use fgsa_testkit::helixsr::{FG_INI_34, OPTI_INI_34};
    let exe = tmp.join("game/bin");
    write(exe.join("OptiScaler.ini"), OPTI_INI_34);
    write(exe.join(helixsr::CUSTOM_FG_INI), FG_INI_34);
    write(exe.join(helixsr::CUSTOM_FG_DLL), "MZ fg");
    exe
}

fn ini_text(exe: &Path) -> String {
    fs::read_to_string(exe.join("OptiScaler.ini")).unwrap()
}

fn set_frame_gen_keys(exe: &Path, input: &str, provider: &str) {
    let text = ini_text(exe);
    let text = fgsa_scaler::ini::set_value(&text, "FrameGen", "FGInput", input).unwrap();
    let text =
        fgsa_scaler::ini::set_value(&text, "FrameGen", "FGNvngxReplacement", provider).unwrap();
    fs::write(exe.join("OptiScaler.ini"), text).unwrap();
}

#[test]
fn provider_names_are_read_leniently() {
    use hxscaler::FgChoice;
    let tmp = TestDir::new();
    let exe = exe_34(&tmp);
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Off));
    for provider in ["HelixSR-FG", "helixsr-fg", "HelixSR", "HELIXFG", "helixfg"] {
        set_frame_gen_keys(&exe, "nvngxfg", provider);
        assert_eq!(
            hxscaler::fg_choice(&exe),
            Some(FgChoice::HelixSr),
            "{provider}"
        );
    }
    // another provider or input is the user's
    set_frame_gen_keys(&exe, "nvngxfg", "Nukems");
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Other));
    set_frame_gen_keys(&exe, "fsrfg", "HelixSR-FG");
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Other));
    // the menu's "off" sets both keys to auto; auto input is off whatever the provider says
    set_frame_gen_keys(&exe, "auto", "auto");
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Off));
    set_frame_gen_keys(&exe, "auto", "HelixSR-FG");
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Off));
    set_frame_gen_keys(&exe, "nvngxfg", "auto");
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::Off));
    // no OptiScaler.ini
    assert_eq!(hxscaler::fg_choice(&tmp.join("nowhere")), None);
}

#[test]
fn frame_generation_switch_on_then_off_restores_the_template() {
    use hxscaler::FgChoice;
    let tmp = TestDir::new();
    let exe = exe_34(&tmp);
    let template = ini_text(&exe);
    hxscaler::set_fg(&exe, true).unwrap();
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::HelixSr));
    let on = ini_text(&exe);
    assert!(on.contains("FGInput=nvngxfg\n") && on.contains("FGNvngxReplacement=HelixSR-FG\n"));
    // exactly one line differs from the template
    assert_eq!(
        on.lines()
            .zip(template.lines())
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    hxscaler::set_fg(&exe, false).unwrap();
    assert_eq!(ini_text(&exe), template);
    assert!(!exe.join("OptiScaler.ini.fgsa.bak").exists());
    // the menu reset the provider to auto: switching on writes both keys again
    set_frame_gen_keys(&exe, "auto", "auto");
    hxscaler::set_fg(&exe, true).unwrap();
    assert_eq!(hxscaler::fg_choice(&exe), Some(FgChoice::HelixSr));
    assert!(ini_text(&exe).contains("FGNvngxReplacement=HelixSR-FG"));
    // an older provider name is written over with the 3.4 one; off leaves the provider alone
    set_frame_gen_keys(&exe, "nvngxfg", "HelixFG");
    hxscaler::set_fg(&exe, true).unwrap();
    assert!(ini_text(&exe).contains("FGNvngxReplacement=HelixSR-FG"));
    set_frame_gen_keys(&exe, "nvngxfg", "HelixFG");
    hxscaler::set_fg(&exe, false).unwrap();
    let text = ini_text(&exe);
    assert!(text.contains("FGInput=auto") && text.contains("FGNvngxReplacement=HelixFG"));
    // another frame generation the user picked is not touched by "off"
    set_frame_gen_keys(&exe, "fsrfg", "Nukems");
    let before = ini_text(&exe);
    hxscaler::set_fg(&exe, false).unwrap();
    assert_eq!(ini_text(&exe), before);
    // a missing file is an error, not a new file
    assert!(matches!(
        hxscaler::set_fg(&tmp.join("nowhere"), true),
        Err(hxscaler::HxScalerError::Read { .. })
    ));
}

#[test]
fn frame_generation_settings_round_trip() {
    let tmp = TestDir::new();
    let exe = exe_34(&tmp);
    let template = ini_text(&exe);
    let fg_template = fs::read(exe.join(helixsr::CUSTOM_FG_INI)).unwrap();
    // defaults read from the template, and from nothing at all
    assert_eq!(
        hxscaler::read_fg_config(&exe),
        hxscaler::FgConfig::default()
    );
    assert_eq!(
        hxscaler::read_fg_config(&tmp.join("empty")),
        hxscaler::FgConfig::default()
    );
    let config = hxscaler::FgConfig {
        multiplier: Some(4),
        dynamic: true,
        target_fps: Some(90),
        max_generated_frames: 4,
        scene_change: false,
        latency_pacing: false,
        pause_in_menu: true,
    };
    hxscaler::write_fg_config(&exe, &config).unwrap();
    assert_eq!(hxscaler::read_fg_config(&exe), config);
    let text = ini_text(&exe);
    // stored as the number of generated frames (multiplier - 1), unverified encoding
    assert!(text.contains("OverrideInterpolationCount=3\n"), "{text}");
    assert!(text.contains("OverrideForceDMFG=true\n") && text.contains("FramerateTargetDMFG=90\n"));
    assert!(text.contains("PauseFGInMenu=true\n"));
    let fg = fs::read_to_string(exe.join(helixsr::CUSTOM_FG_INI)).unwrap();
    // the file's own spacing and CRLF line ends stay
    assert!(fg.contains("MaxGeneratedFrames = 4\r\n") && fg.contains("SceneChange = off\r\n"));
    assert!(fg.contains("LatencyPacing = off\r\n") && fg.starts_with("; HelixSR frame"));
    // every multiplier 2..=6
    for m in 2..=6 {
        let c = hxscaler::FgConfig {
            multiplier: Some(m),
            ..hxscaler::FgConfig::default()
        };
        hxscaler::write_fg_config(&exe, &c).unwrap();
        assert_eq!(hxscaler::read_fg_config(&exe).multiplier, Some(m));
    }
    // the defaults written back give the template back, byte for byte
    hxscaler::write_fg_config(&exe, &hxscaler::FgConfig::default()).unwrap();
    assert_eq!(ini_text(&exe), template);
    assert_eq!(
        fs::read(exe.join(helixsr::CUSTOM_FG_INI)).unwrap(),
        fg_template
    );
    // tolerant reads: a missing key, junk and decimals
    let text =
        fgsa_scaler::ini::set_value(&template, "DLSSG", "OverrideInterpolationCount", "9").unwrap();
    let text = fgsa_scaler::ini::set_value(&text, "DLSSG", "FramerateTargetDMFG", "120.0").unwrap();
    fs::write(
        exe.join("OptiScaler.ini"),
        text.replace("OverrideForceDMFG=auto\n", ""),
    )
    .unwrap();
    let read = hxscaler::read_fg_config(&exe);
    assert_eq!(
        (read.multiplier, read.dynamic, read.target_fps),
        (None, false, Some(120))
    );
}

#[test]
fn frame_generation_settings_are_validated() {
    use hxscaler::{FgConfig, FgConfigError};
    let tmp = TestDir::new();
    let exe = exe_34(&tmp);
    let before = snapshot(&exe);
    let bad = |config: FgConfig| config.validate().unwrap_err();
    assert_eq!(
        bad(FgConfig {
            multiplier: Some(1),
            ..FgConfig::default()
        }),
        FgConfigError::Multiplier(1)
    );
    assert_eq!(
        bad(FgConfig {
            multiplier: Some(7),
            ..FgConfig::default()
        }),
        FgConfigError::Multiplier(7)
    );
    assert_eq!(
        bad(FgConfig {
            target_fps: Some(5),
            ..FgConfig::default()
        }),
        FgConfigError::TargetFps(5)
    );
    assert_eq!(
        bad(FgConfig {
            target_fps: Some(601),
            ..FgConfig::default()
        }),
        FgConfigError::TargetFps(601)
    );
    assert_eq!(
        bad(FgConfig {
            max_generated_frames: 0,
            ..FgConfig::default()
        }),
        FgConfigError::MaxGeneratedFrames(0)
    );
    assert_eq!(
        bad(FgConfig {
            max_generated_frames: 6,
            ..FgConfig::default()
        }),
        FgConfigError::MaxGeneratedFrames(6)
    );
    let invalid = FgConfig {
        multiplier: Some(9),
        ..FgConfig::default()
    };
    assert!(matches!(
        hxscaler::write_fg_config(&exe, &invalid),
        Err(hxscaler::HxScalerError::FgConfig(
            FgConfigError::Multiplier(9)
        ))
    ));
    assert_eq!(
        snapshot(&exe),
        before,
        "nothing is written for an invalid config"
    );
}

#[test]
fn typed_settings_table_versions_and_retired_names() {
    use hxscaler::SettingError;
    let tmp = TestDir::new();
    let exe = exe_34(&tmp);
    // minimum versions
    let names = |version: &[u32]| -> Vec<String> {
        hxscaler::settings_for(version)
            .map(hxscaler::setting_name)
            .collect()
    };
    assert!(names(&[3, 4, 1]).contains(&"HelixSR.DeepReuse".to_owned()));
    assert!(!names(&[3, 4, 0]).contains(&"HelixSR.DeepReuse".to_owned()));
    assert!(names(&[3, 4, 0]).contains(&"DLSSG.OverrideInterpolationCount".to_owned()));
    assert!(!names(&[3, 3, 0]).contains(&"DlssFrameGeneration.SceneChange".to_owned()));
    // what the files do not settle is labelled unverified
    let verified = |name: &str| hxscaler::setting(name).unwrap().verified;
    assert!(!verified("DLSSG.OverrideInterpolationCount"));
    assert!(!verified("DLSSG.OverrideForceDMFG"));
    assert!(!verified("DLSSG.FramerateTargetDMFG"));
    assert!(!verified("DlssFrameGeneration.MaxGeneratedFrames"));
    assert!(!verified("HelixSR.QuickFlow"));
    assert!(verified("HelixSR.DeepReuse") && verified("DlssFrameGeneration.SceneChange"));
    // write, read back, default
    let set = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    hxscaler::write_settings(
        &exe,
        &[3, 4, 1],
        &set(&[("HelixSR.DeepReuse", "1:2"), ("helixsr.int8", "ON")]),
    )
    .unwrap();
    let read = hxscaler::read_settings(&exe, &[3, 4, 1]);
    assert_eq!(read["HelixSR.DeepReuse"], "1:2");
    assert_eq!(read["HelixSR.Int8"], "on");
    assert_eq!(read["HelixSR.WaveSize"], "auto");
    hxscaler::write_settings(&exe, &[3, 4, 1], &set(&[("HelixSR.DeepReuse", "default")])).unwrap();
    assert_eq!(
        hxscaler::read_settings(&exe, &[3, 4, 1])["HelixSR.DeepReuse"],
        "auto"
    );
    // retired names are accepted and never written; unknown, wrong version and bad values refused
    let before = snapshot(&exe);
    hxscaler::write_settings(
        &exe,
        &[3, 4, 1],
        &set(&[("HelixSR.FGPreset", "c"), ("HelixSR.FrameGeneration", "on")]),
    )
    .unwrap();
    assert!(!ini_text(&exe).contains("FGPreset") && !ini_text(&exe).contains("FrameGeneration="));
    let refused = |version: &[u32], pairs: &[(&str, &str)]| {
        hxscaler::write_settings(&exe, version, &set(pairs)).unwrap_err()
    };
    assert!(matches!(
        refused(&[3, 4, 1], &[("HelixSR.Nope", "1")]),
        hxscaler::HxScalerError::Setting(SettingError::Unknown(_))
    ));
    assert!(matches!(
        refused(&[3, 3, 0], &[("HelixSR.DeepReuse", "exact")]),
        hxscaler::HxScalerError::Setting(SettingError::NotForVersion(_))
    ));
    assert!(matches!(
        refused(
            &[3, 4, 1],
            &[("HelixSR.WaveSize", "48"), ("HelixSR.DeepReuse", "exact")]
        ),
        hxscaler::HxScalerError::Setting(SettingError::BadValue { .. })
    ));
    assert_eq!(snapshot(&exe), before);
}

#[test]
fn helixsr_ini_knows_deep_reuse_from_3_4() {
    let tmp = TestDir::new();
    let path = tmp.join("game/HelixSR/helixsr.ini");
    write(
        &path,
        "[Upscaling]\r\nInt8 = auto\r\nDeepReuse = exact\r\n\r\n[Log]\r\nEnabled = true\r\n",
    );
    assert_eq!(
        hxsettings::SETTINGS.len(),
        6,
        "the older table is unchanged"
    );
    let version = |v: &[u32]| -> Vec<&str> { hxsettings::settings_for(v).map(|s| s.key).collect() };
    assert!(
        version(&[3, 4, 0]).contains(&"DeepReuse") && !version(&[3, 3, 0]).contains(&"DeepReuse")
    );
    assert!(version(&[3, 3, 0]).contains(&"Int8"));
    assert_eq!(hxsettings::read(&path).unwrap()["DeepReuse"], "exact");
    hxsettings::write(
        &path,
        &values(&[("DeepReuse", "1:4"), ("NetworkResolution", "fast")]),
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("DeepReuse = 1:4\r\n") && text.contains("NetworkResolution = fast"));
    assert!(text.contains("[Log]\r\nEnabled = true\r\n"));
    hxsettings::write(&path, &values(&[("DeepReuse", "bogus")])).unwrap();
    assert!(!hxsettings::read(&path).unwrap().contains_key("DeepReuse"));
}
