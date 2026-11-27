#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_core::procscan::ProcessInfo;
use fgsa_scaler::hxlog::{self, LogSummary};
use fgsa_scaler::issues::{HelixSrKind, InstallState, Issue};
use fgsa_scaler::records::{Fsr4Variant, ScalerUpscaler};
use fgsa_scaler::runtime::{DllRole, ExpectedDll, RunningGame, Watch, detect_running_at};
use fgsa_scaler::status::{
    Headline, InGameOption, LineKind, Note, Tone, UpscalerLabel, describe, wave32_problem,
};

const UP: &str = "amd_fidelityfx_upscaler_dx12.dll";

fn process(pid: u32, env: &[(&str, &str)], exe: Option<&str>, libs: &[&str]) -> ProcessInfo {
    ProcessInfo {
        pid,
        comm: "game.exe".into(),
        exe: exe.map(PathBuf::from),
        cmdline: exe.map(String::from).into_iter().collect(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>(),
        libraries: libs.iter().map(|l| l.to_string()).collect(),
        start_ticks: 500,
    }
}

fn dll(role: DllRole, path: impl AsRef<Path>) -> ExpectedDll {
    ExpectedDll {
        role,
        path: path.as_ref().to_path_buf(),
    }
}

fn watch(key: &str, app_id: Option<u32>, install: &Path, expected: Vec<ExpectedDll>) -> Watch {
    Watch {
        game_key: key.into(),
        app_id,
        install_dir: install.to_path_buf(),
        exe_dir: Some(install.join("bin")),
        expected,
        log: None,
    }
}

fn game(loaded: &[DllRole], not_loaded: &[DllRole]) -> RunningGame {
    RunningGame {
        pids: vec![7],
        loaded: loaded.to_vec(),
        not_loaded: not_loaded.to_vec(),
        log_fresh: true,
    }
}

fn log_with(text: &str) -> LogSummary {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("helixsr.log");
    fs::write(&path, text).unwrap();
    hxlog::summarize(&path).unwrap()
}

fn rdna3() -> Gpu {
    Gpu::new(Vendor::Amd, 0x744c, Some(Gfx::new(11, 0, 0)))
}

fn rdna2() -> Gpu {
    Gpu::new(Vendor::Amd, 0x163f, Some(Gfx::new(10, 3, 3)))
}

fn scaler() -> InstallState {
    InstallState::Scaler {
        upscaler: ScalerUpscaler::Fsr4,
        variant: Some(Fsr4Variant::Exact),
        legacy_variant: false,
        optiscaler_name: "dxgi.dll".into(),
        source: String::new(),
        optiscaler_version: String::new(),
        installed_by: String::new(),
        files: Default::default(),
        over_game_file: false,
    }
}

fn helix(kind: HelixSrKind) -> InstallState {
    InstallState::HelixSrPresent { kind }
}

// ---- runtime ----

#[test]
fn steam_games_by_app_id_and_tail_match() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("helixsr.log");
    fs::write(&log, "wave size: network kernels wave64\n").unwrap();
    let install = Path::new("/mnt/lib/steamapps/common/Game");
    let processes = [
        process(
            41,
            &[("SteamAppId", "100")],
            None,
            // Seen under another prefix inside Steam's runtime container.
            &["/other/steamapps/common/Game/bin/amd_fidelityfx_upscaler_dx12.dll"],
        ),
        process(42, &[("SteamAppId", "200")], None, &["/usr/lib/libc.so"]),
        process(43, &[("PATH", "/bin")], None, &[]),
    ];
    let mut w100 = watch(
        "steam:100",
        Some(100),
        install,
        vec![dll(DllRole::FsrUpscaler, install.join("bin").join(UP))],
    );
    w100.log = Some(log);
    let w200 = watch(
        "steam:200",
        Some(200),
        install,
        vec![dll(DllRole::FsrUpscaler, install.join("bin/x.dll"))],
    );
    let found = detect_running_at(&[w100, w200], &processes, None);
    assert_eq!(found.keys().collect::<Vec<_>>(), ["steam:100", "steam:200"]);
    let a = &found["steam:100"];
    assert_eq!(a.pids, [41]);
    assert_eq!(a.loaded, [DllRole::FsrUpscaler]);
    assert!(a.not_loaded.is_empty());
    assert!(a.log_fresh);
    let b = &found["steam:200"];
    assert!(b.loaded.is_empty());
    assert_eq!(b.not_loaded, [DllRole::FsrUpscaler]);
    assert!(!b.log_fresh, "no log");
}

#[test]
fn lutris_game_found_by_directory_with_dlls_loaded() {
    let install = Path::new("/home/u/Games/lutris/Some Game");
    let expected = vec![
        dll(DllRole::OptiScaler, install.join("bin/dxgi.dll")),
        dll(DllRole::FsrUpscaler, install.join(format!("bin/{UP}"))),
        dll(DllRole::AnrFg, install.join("bin/anrfg.dll")),
    ];
    let wine = process(
        90,
        &[],
        Some("/opt/wine/bin/wine64-preloader"),
        &[
            "/home/u/Games/lutris/Some Game/bin/dxgi.dll",
            "/home/u/Games/lutris/Some Game/bin/amd_fidelityfx_upscaler_dx12.dll",
        ],
    );
    let mut wine = wine;
    wine.cmdline = vec!["Z:\\home\\u\\Games\\lutris\\Some Game\\bin\\game.exe".into()];
    let unrelated = process(91, &[], Some("/usr/bin/other"), &["/usr/lib/libc.so"]);
    // A game of another install dir whose name merely starts the same.
    let neighbour = process(
        92,
        &[],
        Some("/home/u/Games/lutris/Some Game 2/game.exe"),
        &[],
    );
    let found = detect_running_at(
        &[watch("lutris:1", None, install, expected)],
        &[wine, unrelated, neighbour],
        None,
    );
    let game = &found["lutris:1"];
    assert_eq!(game.pids, [90]);
    assert_eq!(game.loaded, [DllRole::OptiScaler, DllRole::FsrUpscaler]);
    assert_eq!(game.not_loaded, [DllRole::AnrFg]);
}

#[test]
fn game_without_app_id_found_by_exe_or_mapped_file_only() {
    let install = Path::new("/g/Game");
    let by_exe = process(1, &[], Some("/g/Game/bin/game.exe"), &[]);
    let by_map = process(2, &[], Some("/x/wine"), &["/g/game/data/a.pak"]);
    let steam_tagged = process(3, &[("SteamAppId", "5")], Some("/g/Game/g.exe"), &[]);
    let none = process(4, &[], Some("/x/other"), &["/g/Game2/a"]);
    let found = detect_running_at(
        &[watch("k", None, install, vec![])],
        &[by_exe, by_map, steam_tagged, none],
        None,
    );
    assert_eq!(found["k"].pids, [1, 2, 3]);
    // With an app id, directories do not count.
    let with_id = detect_running_at(
        &[watch("k", Some(9), install, vec![])],
        &[process(1, &[], Some("/g/Game/bin/game.exe"), &[])],
        None,
    );
    assert!(with_id.is_empty());
}

#[test]
fn tail_match_is_case_insensitive_and_follows_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("disk/SteamLibrary/steamapps/common/Game");
    fs::create_dir_all(real.join("bin")).unwrap();
    let link_root = tmp.path().join("home");
    fs::create_dir_all(&link_root).unwrap();
    let linked = link_root.join("Games");
    symlink(tmp.path().join("disk/SteamLibrary"), &linked).unwrap();
    // The watch is built from the symlinked spelling.
    let install = linked.join("steamapps/common/Game");
    let expected = vec![dll(DllRole::FsrUpscaler, install.join("bin").join(UP))];

    // Upper-case file name, as Windows code names it.
    let upper = real.join("bin").join(UP.to_uppercase());
    let p = process(1, &[("SteamAppId", "1")], None, &[upper.to_str().unwrap()]);
    let found = detect_running_at(
        &[watch("k", Some(1), &install, expected.clone())],
        &[p],
        None,
    );
    assert_eq!(found["k"].loaded, [DllRole::FsrUpscaler]);

    // A Wine `Z:` path.
    let z = format!(
        "Z:{}",
        real.join("bin")
            .join(UP)
            .to_string_lossy()
            .replace('/', "\\")
    );
    let p = process(1, &[("SteamAppId", "1")], None, &[&z]);
    let found = detect_running_at(
        &[watch("k", Some(1), &install, expected.clone())],
        &[p],
        None,
    );
    assert_eq!(found["k"].loaded, [DllRole::FsrUpscaler]);

    // Different name of the same game folder seen under the symlink.
    let via_link = install.join("bin").join(UP);
    let p = process(
        1,
        &[("SteamAppId", "1")],
        None,
        &[via_link.to_str().unwrap()],
    );
    let found = detect_running_at(&[watch("k", Some(1), &install, expected)], &[p], None);
    assert_eq!(found["k"].loaded, [DllRole::FsrUpscaler]);
}

#[test]
fn a_role_is_loaded_when_any_of_its_dlls_is() {
    let install = Path::new("/g/Game");
    let expected = vec![
        dll(DllRole::FsrUpscaler, install.join("a/up.dll")),
        dll(DllRole::FsrUpscaler, install.join("b/up.dll")),
    ];
    let p = process(1, &[("SteamAppId", "1")], None, &["/g/Game/b/up.dll"]);
    let found = detect_running_at(&[watch("k", Some(1), install, expected)], &[p], None);
    assert_eq!(found["k"].loaded, [DllRole::FsrUpscaler]);
    assert!(found["k"].not_loaded.is_empty());
}

#[test]
fn log_freshness_uses_the_start_of_the_game() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("helixsr.log");
    fs::write(&log, "x\n").unwrap();
    let mtime = fs::metadata(&log).unwrap().modified().unwrap();
    let mut w = watch("k", Some(1), Path::new("/g/Game"), vec![]);
    w.log = Some(log);
    let mut p = process(1, &[("SteamAppId", "1")], None, &[]);
    // Started 1 s after the log was written: boot + 5.00 s = mtime + 1 s.
    p.start_ticks = 500;
    let boot = mtime + Duration::from_secs(1) - Duration::from_secs(5);
    let fresh = |boot| detect_running_at(&[w.clone()], &[p.clone()], boot)["k"].log_fresh;
    assert!(fresh(Some(boot)));
    // Started 10 s after: the log is from an earlier run.
    let later = mtime + Duration::from_secs(10) - Duration::from_secs(5);
    assert!(!fresh(Some(later)));
    // Within the 2 s slack.
    let slack = mtime + Duration::from_secs(2) - Duration::from_secs(5);
    assert!(fresh(Some(slack)));
    // Unknown boot time: an existing log counts.
    assert!(fresh(None));
    let _ = SystemTime::now();
}

// ---- status ----

#[test]
fn fsr_not_loaded_hints_which_option_to_pick() {
    let running = game(&[], &[DllRole::FsrUpscaler]);
    let s = describe(&scaler(), &[], Some(&running), None, None);
    let upscaler = UpscalerLabel::Fsr {
        choice: fgsa_scaler::records::ScalerChoice::Fsr4(Fsr4Variant::Exact),
    };
    assert_eq!(
        s.headline,
        Headline::NotLoadedYet {
            upscaler,
            select: InGameOption::DlssFsrOrXess
        }
    );
    assert_eq!(s.tone, Tone::Warning);
    assert_eq!(s.lines.len(), 1);
    assert_eq!(
        s.lines[0].kind,
        LineKind::OptiScaler {
            name: Some("dxgi.dll".into())
        }
    );
    assert!(!s.lines[0].active);
    assert_eq!(s.pids, [7]);
}

#[test]
fn fsr_loaded_is_good_and_issues_downgrade_it() {
    let running = game(&[DllRole::FsrUpscaler, DllRole::OptiScaler], &[]);
    let s = describe(&scaler(), &[], Some(&running), None, None);
    assert!(matches!(s.headline, Headline::Loaded { .. }));
    assert_eq!(s.tone, Tone::Good);
    assert!(s.lines[0].active);
    let s = describe(&scaler(), &[Issue::GameUpdated], Some(&running), None, None);
    assert_eq!(s.tone, Tone::Warning);
    assert_eq!(
        s.notes,
        [Note::Issue {
            issue: Issue::GameUpdated
        }]
    );
}

#[test]
fn not_running_and_not_installed() {
    let s = describe(&InstallState::NotInstalled, &[], None, None, None);
    assert_eq!(s.headline, Headline::NotInstalled);
    let s = describe(
        &InstallState::NotInstalled,
        &[],
        Some(&game(&[], &[])),
        None,
        None,
    );
    assert_eq!(s.headline, Headline::RunningWithout);
    assert_eq!(s.tone, Tone::Info);
    let s = describe(&scaler(), &[Issue::NoBackup], None, None, None);
    assert!(matches!(s.headline, Headline::Installed { .. }));
    assert_eq!(s.tone, Tone::Warning);
    assert!(s.pids.is_empty());
}

#[test]
fn helixsr_ways_name_the_in_game_option() {
    let not_loaded = game(&[], &[DllRole::HelixSr]);
    for (kind, option) in [
        (HelixSrKind::Direct, InGameOption::AmdFsr),
        (HelixSrKind::OptiScaler, InGameOption::DlssFsrOrXess),
        (HelixSrKind::Dlss, InGameOption::Dlss),
        (HelixSrKind::Scaler, InGameOption::Dlss),
    ] {
        let s = describe(&helix(kind), &[], Some(&not_loaded), None, None);
        let Headline::NotLoadedYet { select, .. } = s.headline else {
            panic!("expected not loaded");
        };
        assert_eq!(select, option);
    }
    let s = describe(
        &helix(HelixSrKind::Dlss),
        &[],
        Some(&not_loaded),
        None,
        None,
    );
    assert_eq!(s.lines[0].kind, LineKind::DlssLoader);
}

#[test]
fn helixsr_loaded_with_log_wave_and_problems() {
    let log = log_with(
        "HelixSR 1.9.0 started\nwave size: GPU 1002:744c, network kernels wave64\nHelixSR ERROR: something failed\n",
    );
    let running = game(&[DllRole::HelixSr, DllRole::OptiScaler], &[]);
    let s = describe(
        &helix(HelixSrKind::OptiScaler),
        &[],
        Some(&running),
        Some(&log),
        Some(&rdna3()),
    );
    assert_eq!(
        s.headline,
        Headline::Loaded {
            upscaler: UpscalerLabel::HelixSr {
                way: HelixSrKind::OptiScaler,
                version: Some("1.9.0".into())
            }
        }
    );
    assert_eq!(s.tone, Tone::Error, "problems while loaded");
    assert!(
        s.lines
            .iter()
            .any(|l| l.kind == LineKind::WaveSize { lanes: 64 } && l.active)
    );
    assert!(s.notes.iter().any(|n| matches!(n, Note::LogProblem { .. })));
    assert!(!s.notes.iter().any(|n| matches!(n, Note::Wave32 { .. })));
    // The log of a game that is not running is not shown.
    let idle = describe(&helix(HelixSrKind::OptiScaler), &[], None, Some(&log), None);
    assert!(idle.notes.is_empty());
}

#[test]
fn wave32_problem_needs_optiscaler_way_rdna3_and_wave32() {
    let wave32 = log_with("wave size: network kernels wave32, own kernels wave32\n");
    let wave64 = log_with("wave size: network kernels wave64\n");
    let running = game(&[DllRole::HelixSr], &[]);
    let opti = helix(HelixSrKind::OptiScaler);
    let check = |install: &InstallState, log: &LogSummary, gpu: Option<&Gpu>| {
        wave32_problem(install, Some(&running), Some(log), gpu)
    };
    assert!(check(&opti, &wave32, Some(&rdna3())));
    assert!(!check(&opti, &wave64, Some(&rdna3())));
    assert!(!check(&opti, &wave32, Some(&rdna2())));
    assert!(!check(&opti, &wave32, None));
    assert!(!check(&helix(HelixSrKind::Direct), &wave32, Some(&rdna3())));
    assert!(!wave32_problem(&opti, None, Some(&wave32), Some(&rdna3())));

    let s = describe(&opti, &[], Some(&running), Some(&wave32), Some(&rdna3()));
    assert!(s.notes.contains(&Note::Wave32 {
        suggest_wave_size: 64
    }));
    assert!(
        s.lines
            .iter()
            .any(|l| l.kind == LineKind::WaveSize { lanes: 32 })
    );
}
