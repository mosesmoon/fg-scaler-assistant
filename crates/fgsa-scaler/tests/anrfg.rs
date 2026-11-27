#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::hostenv::{HostEnv, HostError};
use fgsa_scaler::anrfg::{
    self, AnrError, AnrRunner, AnrUnavailable, Difference, DifferenceKind, HostRunner, ModelSize,
    ScriptOutput,
};
use fgsa_scaler::layout::{Api, GameLayout, Platform};
use fgsa_testkit::{TestDir, mkdir, snapshot, write};

const INSTALL: &str = r#"#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd); game=$1
opti="$game/OptiScaler"
mkdir -p "$opti/custom/Apex Neural Rendering FG/dlssg"
[ -e "$opti/nr_fg_install.json" ] || printf '{"originals": {}, "proxy": "dxgi.dll"}\n' > "$opti/nr_fg_install.json"
cfg="$opti/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini"
[ -e "$cfg" ] || cp "$here/game/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini" "$cfg"
cp "$here/game/dxgi.dll" "$game/dxgi.dll"; cp "$here/game/OptiScaler.ini" "$game/OptiScaler.ini"
echo "ANR FG installed in $game"
"#;
const UNINSTALL: &str = r#"#!/bin/sh
set -eu
game=$1
[ -e "$game/OptiScaler/nr_fg_install.json" ] || { echo "no install of ours in $game"; exit 1; }
rm -f "$game/dxgi.dll" "$game/OptiScaler.ini"; rm -rf "$game/OptiScaler"
echo "ANR FG uninstalled from $game"
"#;
const INSTALL_FAILS: &str = "#!/bin/sh\nmkdir -p \"$1/OptiScaler\"\necho half done\nexit 3\n";
const UNINSTALL_LEAVES: &str = r#"#!/bin/sh
set -eu
game=$1
rm -f "$game/OptiScaler.ini"; rm -rf "$game/OptiScaler"
echo left dxgi behind
"#;

fn package(tmp: &TestDir, install: &str, uninstall: &str) -> PathBuf {
    let pkg = tmp.join("package");
    write(pkg.join("install.sh"), install);
    write(pkg.join("uninstall.sh"), uninstall);
    write(pkg.join("game/dxgi.dll"), b"MZ OptiScaler (Apex)");
    write(
        pkg.join("game/OptiScaler.ini"),
        "[FrameGen]\nFGInput=nvngxfg\n",
    );
    write(
        pkg.join("game/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini"),
        "; ANR FG\nbuild = user\npath = auto\nmodel_size = large\nmax_generated = 5\n",
    );
    write(
        pkg.join("nr_fg_package.json"),
        r#"{"product": "ANR FG Beta", "version": "V.B14", "kind": "full"}"#,
    );
    pkg
}

fn game(tmp: &TestDir) -> (PathBuf, GameLayout) {
    let exe_dir = tmp.join("game/Bin");
    write(exe_dir.join("Game.exe"), b"MZ d3d12.dll");
    write(exe_dir.join("sl.dlss_g.dll"), b"MZ streamline");
    write(exe_dir.join("data.pak"), b"game data");
    let layout = GameLayout {
        exe_dir: Some(exe_dir.clone()),
        api: Some(Api::Dx12),
        dlss_fg: true,
        ..GameLayout::default()
    };
    (exe_dir, layout)
}

fn runner() -> HostRunner {
    HostRunner::new(HostEnv::default())
}

fn diff_of(path: &str, kind: DifferenceKind) -> Difference {
    Difference {
        path: path.to_owned(),
        kind,
    }
}

#[test]
fn applicability_table() {
    let (_, ok) = game(&TestDir::new());
    assert_eq!(anrfg::applicable(&ok), Ok(()));
    let unknown_api = GameLayout {
        api: None,
        ..ok.clone()
    };
    assert_eq!(anrfg::applicable(&unknown_api), Ok(()));
    let cases = [
        (
            GameLayout {
                platform: Platform::NativeLinux,
                ..ok.clone()
            },
            AnrUnavailable::NotWindows,
        ),
        (
            GameLayout {
                exe_dir: None,
                ..ok.clone()
            },
            AnrUnavailable::NoExeFolder,
        ),
        (
            GameLayout {
                api: Some(Api::Dx11),
                ..ok.clone()
            },
            AnrUnavailable::NotDirectX12,
        ),
        (
            GameLayout {
                api: Some(Api::Vulkan),
                ..ok.clone()
            },
            AnrUnavailable::NotDirectX12,
        ),
        (
            GameLayout {
                dlss_fg: false,
                ..ok.clone()
            },
            AnrUnavailable::NoDlssFrameGeneration,
        ),
    ];
    for (layout, reason) in cases {
        assert_eq!(anrfg::applicable(&layout), Err(reason));
    }
}

#[test]
fn applicability_refuses_other_upscaler_installs() {
    let tmp = TestDir::new();
    let (exe_dir, layout) = game(&tmp);
    write(exe_dir.join("HelixSR/helixsr-install.json"), "{}");
    assert_eq!(
        anrfg::applicable(&layout),
        Err(AnrUnavailable::HelixSrInstalled)
    );
}

#[test]
fn plan_names_proxy_and_confirmations() {
    let (_, layout) = game(&TestDir::new());
    let plan = anrfg::plan(&layout, Path::new("/pkg"));
    assert_eq!(plan.proxy, "dxgi.dll");
    assert_eq!(plan.override_entry, "dxgi=n,b");
    assert!(plan.requires_experimental_confirmation && plan.requires_anticheat_confirmation);
    let vulkan = GameLayout {
        api: Some(Api::Vulkan),
        ..layout
    };
    let plan = anrfg::plan(&vulkan, Path::new("/pkg"));
    assert_eq!(plan.proxy, "winmm.dll");
    assert_eq!(plan.override_entry, "winmm=n,b");
}

#[test]
fn install_records_the_change_list() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    let outcome = anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap();
    assert_eq!(outcome.proxy, "dxgi.dll");
    assert_eq!(outcome.override_add, "dxgi.dll");
    assert!(outcome.message.starts_with("ANR FG installed"));
    let added: Vec<_> = outcome.changes.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(
        added,
        [
            "OptiScaler",
            "OptiScaler.ini",
            "OptiScaler/custom",
            "OptiScaler/custom/Apex Neural Rendering FG",
            "OptiScaler/custom/Apex Neural Rendering FG/dlssg",
            "OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini",
            "OptiScaler/nr_fg_install.json",
            "dxgi.dll",
        ]
    );
    assert!(
        outcome
            .changes
            .iter()
            .all(|d| d.kind == DifferenceKind::Added)
    );
    let state = anrfg::state(&layout).unwrap();
    assert!(state.package_record && state.proxy == "dxgi.dll");
    let record = state.record.unwrap();
    assert_eq!(record.changes, outcome.changes);
    assert_eq!(record.package_version.as_deref(), Some("V.B14"));
    assert!(record.clean_baseline && record.baseline.contains_key("Game.exe"));
    assert!(exe_dir.join("fgsa-anrfg.json").is_file());
}

#[test]
fn state_is_none_without_records() {
    let (_, layout) = game(&TestDir::new());
    assert_eq!(anrfg::state(&layout), None);
}

#[test]
fn remove_restores_the_snapshot() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    let before = snapshot(&exe_dir);
    let plan = anrfg::plan(&layout, &pkg);
    anrfg::install(&plan, &runner()).unwrap();
    assert_ne!(snapshot(&exe_dir), before);
    // an update keeps the original baseline
    let again = anrfg::install(&plan, &runner()).unwrap();
    assert_eq!(again.changes.len(), 8);
    let out = anrfg::remove(&layout, &runner()).unwrap();
    assert!(out.differences.is_empty() && out.verified);
    assert_eq!(out.override_remove.as_deref(), Some("dxgi.dll"));
    assert_eq!(snapshot(&exe_dir), before);
    assert_eq!(anrfg::state(&layout), None);
    assert!(matches!(
        anrfg::remove(&layout, &runner()),
        Err(AnrError::NotInstalled)
    ));
}

#[test]
fn uninstall_that_leaves_a_file_reports_differences() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL_LEAVES);
    let (exe_dir, layout) = game(&tmp);
    anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap();
    let out = anrfg::remove(&layout, &runner()).unwrap();
    assert_eq!(
        out.differences,
        [diff_of("dxgi.dll", DifferenceKind::Added)]
    );
    assert!(exe_dir.join("dxgi.dll").is_file());
    assert!(out.verified);
}

#[test]
fn modified_game_file_is_reported_on_removal() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap();
    write(exe_dir.join("data.pak"), b"patched");
    let out = anrfg::remove(&layout, &runner()).unwrap();
    assert_eq!(
        out.differences,
        [diff_of("data.pak", DifferenceKind::Modified)]
    );
}

#[test]
fn failing_install_script_is_a_typed_error_with_changes() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL_FAILS, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    let err = anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap_err();
    match err {
        AnrError::ScriptFailed {
            code,
            output,
            changes,
        } => {
            assert_eq!(code, Some(3));
            assert!(output.contains("half done"));
            assert_eq!(changes, [diff_of("OptiScaler", DifferenceKind::Added)]);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(!exe_dir.join("fgsa-anrfg.json").exists());
}

#[test]
fn script_without_package_record_is_reported() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, "#!/bin/sh\nexit 0\n", UNINSTALL);
    let (_, layout) = game(&tmp);
    let err = anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap_err();
    assert!(matches!(err, AnrError::RecordMissing { ref changes } if changes.is_empty()));
}

#[test]
fn incomplete_package_and_missing_folder_are_refused() {
    let tmp = TestDir::new();
    let (_, layout) = game(&tmp);
    let empty = tmp.join("empty");
    mkdir(&empty);
    assert!(matches!(
        anrfg::install(&anrfg::plan(&layout, &empty), &runner()),
        Err(AnrError::PackageIncomplete(_))
    ));
    let none = GameLayout::default();
    assert!(matches!(
        anrfg::install(&anrfg::plan(&none, &empty), &runner()),
        Err(AnrError::NoExeFolder)
    ));
}

struct Never;
impl AnrRunner for Never {
    fn run(&self, _: &Path, _: &Path) -> Result<ScriptOutput, HostError> {
        Err(HostError::Timeout)
    }
}

#[test]
fn runner_failure_is_typed() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (_, layout) = game(&tmp);
    let err = anrfg::install(&anrfg::plan(&layout, &pkg), &Never).unwrap_err();
    assert!(matches!(err, AnrError::Run { .. }));
}

#[test]
fn removal_of_a_foreign_install_runs_the_script_unverified() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    // installed by another tool: the package record exists, ours does not
    write(
        exe_dir.join("OptiScaler/nr_fg_install.json"),
        r#"{"proxy": "winmm.dll"}"#,
    );
    assert!(matches!(
        anrfg::remove(&layout, &runner()),
        Err(AnrError::NoRecord)
    ));
    let out = anrfg::remove_with_package(&layout, &pkg, &runner()).unwrap();
    assert!(!out.verified && out.differences.is_empty());
    assert_eq!(out.override_remove.as_deref(), Some("winmm.dll"));
    assert!(!exe_dir.join("OptiScaler").exists());
}

#[test]
fn model_size_get_and_set() {
    let tmp = TestDir::new();
    let pkg = package(&tmp, INSTALL, UNINSTALL);
    let (exe_dir, layout) = game(&tmp);
    assert!(matches!(
        anrfg::model_size(&layout),
        Err(AnrError::NotInstalled)
    ));
    anrfg::install(&anrfg::plan(&layout, &pkg), &runner()).unwrap();
    assert_eq!(anrfg::model_size(&layout).unwrap(), Some(ModelSize::Large));
    anrfg::set_model_size(&layout, ModelSize::Small).unwrap();
    let ini = exe_dir.join(anrfg::SETTINGS_FILE);
    assert_eq!(
        fs::read_to_string(&ini).unwrap(),
        "; ANR FG\nbuild = user\npath = auto\nmodel_size = small\nmax_generated = 5\n"
    );
    assert_eq!(anrfg::model_size(&layout).unwrap(), Some(ModelSize::Small));
}

#[test]
fn model_size_preserves_line_endings_and_appends() {
    let tmp = TestDir::new();
    let (exe_dir, layout) = game(&tmp);
    let ini = exe_dir.join(anrfg::SETTINGS_FILE);
    write(&ini, "; c\r\nmodel_size=auto\r\nother = 1\r\n");
    assert_eq!(anrfg::model_size(&layout).unwrap(), Some(ModelSize::Auto));
    anrfg::set_model_size(&layout, ModelSize::Large).unwrap();
    assert_eq!(
        fs::read_to_string(&ini).unwrap(),
        "; c\r\nmodel_size = large\r\nother = 1\r\n"
    );
    write(&ini, "; ANR\nbuild = user");
    assert_eq!(anrfg::model_size(&layout).unwrap(), None);
    anrfg::set_model_size(&layout, ModelSize::Auto).unwrap();
    assert_eq!(
        fs::read_to_string(&ini).unwrap(),
        "; ANR\nbuild = user\nmodel_size = auto\n"
    );
    write(&ini, "model_size = huge\n");
    assert!(matches!(
        anrfg::model_size(&layout),
        Err(AnrError::InvalidModelSize(v)) if v == "huge"
    ));
    assert_eq!(ModelSize::parse("small"), Some(ModelSize::Small));
    assert_eq!(ModelSize::parse("Huge"), None);
}
