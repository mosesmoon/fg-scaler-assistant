#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::flatpak::*;
use fgsa_mako::install::{CommandSpec, HostArch, MakoEnv, Runner};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Fake flatpak
// ---------------------------------------------------------------------------

fn ok(stdout: &str) -> CommandOutput {
    CommandOutput {
        code: Some(0),
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn fail(stderr: &str) -> CommandOutput {
    CommandOutput {
        code: Some(1),
        stdout: String::new(),
        stderr: stderr.to_string(),
    }
}

/// A scripted `flatpak`: records argv, answers queries from tables and keeps a
/// per-app override store that the `override` commands change.
#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<Vec<String>>>,
    list_output: String,
    /// app id -> runtime reference.
    runtimes: BTreeMap<String, String>,
    /// runtime reference -> metadata.
    metadata: BTreeMap<String, String>,
    /// Installed extension refs.
    extensions: RefCell<BTreeSet<String>>,
    /// app id -> raw filesystem entries as `--show` prints them.
    filesystems: RefCell<BTreeMap<String, Vec<String>>>,
    env: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
    unset: RefCell<BTreeMap<String, BTreeSet<String>>>,
    /// Make `override` fail when its argument equals this.
    fail_override: Option<String>,
    /// Behave as if flatpak does not exist.
    missing: bool,
}

impl Fake {
    fn argvs(&self) -> Vec<Vec<String>> {
        self.calls.borrow().clone()
    }

    /// The `override` calls that change something (not `--show`).
    fn overrides_only(&self) -> Vec<Vec<String>> {
        self.argvs()
            .into_iter()
            .filter(|a| {
                a.get(1).map(String::as_str) == Some("override")
                    && !a.contains(&"--show".to_string())
            })
            .collect()
    }

    fn show(&self, app: &str) -> String {
        let fs = self
            .filesystems
            .borrow()
            .get(app)
            .cloned()
            .unwrap_or_default();
        let unset = self.unset.borrow().get(app).cloned().unwrap_or_default();
        let env = self.env.borrow().get(app).cloned().unwrap_or_default();
        let mut out = String::new();
        if !fs.is_empty() || !unset.is_empty() {
            out.push_str("[Context]\n");
            if !fs.is_empty() {
                out.push_str(&format!("filesystems={};\n", fs.join(";")));
            }
            if !unset.is_empty() {
                let list: Vec<_> = unset.iter().cloned().collect();
                out.push_str(&format!("unset-environment={};\n", list.join(";")));
            }
            out.push('\n');
        }
        if !env.is_empty() || !unset.is_empty() {
            out.push_str("[Environment]\n");
            for (k, v) in &env {
                out.push_str(&format!("{k}={v}\n"));
            }
            for k in &unset {
                out.push_str(&format!("{k}=\n"));
            }
        }
        out
    }

    fn apply_override(&self, app: &str, arg: &str) {
        let mut fs = self.filesystems.borrow_mut();
        let list = fs.entry(app.to_string()).or_default();
        let key = |entry: &str| {
            let e = entry.trim_start_matches('!');
            e.rsplit_once(':').map_or(e, |(p, _)| p).to_string()
        };
        if let Some(rest) = arg.strip_prefix("--filesystem=") {
            let path = key(rest);
            list.retain(|e| key(e) != path);
            list.push(rest.to_string());
        } else if let Some(path) = arg.strip_prefix("--nofilesystem=") {
            list.retain(|e| key(e) != path);
            list.push(format!("!{path}"));
        } else if let Some(rest) = arg.strip_prefix("--env=") {
            let (k, v) = rest.split_once('=').unwrap();
            self.unset
                .borrow_mut()
                .entry(app.to_string())
                .or_default()
                .remove(k);
            self.env
                .borrow_mut()
                .entry(app.to_string())
                .or_default()
                .insert(k.to_string(), v.to_string());
        } else if let Some(k) = arg.strip_prefix("--unset-env=") {
            self.env
                .borrow_mut()
                .entry(app.to_string())
                .or_default()
                .remove(k);
            self.unset
                .borrow_mut()
                .entry(app.to_string())
                .or_default()
                .insert(k.to_string());
        } else {
            panic!("unexpected override argument {arg}");
        }
    }
}

impl Runner for Fake {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        self.calls.borrow_mut().push(spec.argv.clone());
        if self.missing {
            return Err(HostError::Io(io::Error::from(io::ErrorKind::NotFound)));
        }
        let a: Vec<&str> = spec.argv.iter().map(String::as_str).collect();
        assert_eq!(a[0], "flatpak");
        Ok(match &a[1..] {
            ["--version"] => ok("Flatpak 1.16.0\n"),
            ["list", "--app", ..] => ok(&self.list_output),
            ["info", "--show-runtime", app] => match self.runtimes.get(*app) {
                Some(rt) => ok(&format!("{rt}\n")),
                None => fail("error: app not installed"),
            },
            ["info", "--show-metadata", rt] => match self.metadata.get(*rt) {
                Some(m) => ok(m),
                None => fail("error: runtime not installed"),
            },
            ["info", "--user", r] => {
                if self.extensions.borrow().contains(*r) {
                    ok("Ref: ...\n")
                } else {
                    fail("error: not installed")
                }
            }
            ["install", "--user", "--noninteractive", rest @ ..] => {
                let bundle = rest.last().unwrap();
                let name = Path::new(bundle)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                let branch = name
                    .strip_suffix(".flatpak")
                    .unwrap()
                    .rsplit('-')
                    .next()
                    .unwrap()
                    .to_string();
                self.extensions
                    .borrow_mut()
                    .insert(format!("{EXTENSION_ID}/x86_64/{branch}"));
                ok("")
            }
            ["uninstall", "--user", "--noninteractive", r] => {
                self.extensions.borrow_mut().remove(*r);
                ok("")
            }
            ["override", "--user", "--show", app] => ok(&self.show(app)),
            ["override", "--user", arg, app] => {
                if self.fail_override.as_deref() == Some(*arg) {
                    fail("error: override failed")
                } else {
                    self.apply_override(app, arg);
                    ok("")
                }
            }
            other => panic!("unexpected flatpak call {other:?}"),
        })
    }
}

fn ext(branch: &str) -> String {
    format!("{EXTENSION_ID}/x86_64/{branch}")
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn home_env() -> (TempDir, MakoEnv) {
    let tmp = tempfile::tempdir().unwrap();
    let mut env = MakoEnv::new(tmp.path().join("home"));
    env.host_arch = HostArch::X86_64;
    env.root = tmp.path().join("root");
    (tmp, env)
}

fn paths(env: &MakoEnv) -> OverridePaths {
    OverridePaths::from_env(env, None)
}

// ---------------------------------------------------------------------------
// Availability and app list
// ---------------------------------------------------------------------------

#[test]
fn flatpak_availability_uses_the_runner() {
    let fake = Fake::default();
    assert!(flatpak_available(&fake));
    assert_eq!(fake.argvs(), vec![s(&["flatpak", "--version"])]);

    let missing = Fake {
        missing: true,
        ..Fake::default()
    };
    assert!(!flatpak_available(&missing));
}

#[test]
fn a_missing_flatpak_is_a_typed_error_in_every_operation() {
    let (_tmp, env) = home_env();
    let fake = Fake {
        missing: true,
        ..Fake::default()
    };
    assert!(matches!(
        list_apps(&fake),
        Err(FlatpakError::FlatpakMissing)
    ));
    assert!(matches!(
        extension_status(&fake, "a.b.C"),
        Err(FlatpakError::FlatpakMissing)
    ));
    assert!(matches!(
        override_status(&fake, "a.b.C", &paths(&env)),
        Err(FlatpakError::FlatpakMissing)
    ));
    assert!(matches!(
        apply_overrides(&fake, "a.b.C", &paths(&env)),
        Err(FlatpakError::FlatpakMissing)
    ));
    assert!(matches!(
        uninstall_extension(&fake, "24.08"),
        Err(FlatpakError::FlatpakMissing)
    ));
}

#[test]
fn exit_code_127_also_means_flatpak_is_missing() {
    let runner = |_: &CommandSpec| {
        Ok(CommandOutput {
            code: Some(127),
            stdout: String::new(),
            stderr: "flatpak-spawn: command not found".into(),
        })
    };
    assert!(!flatpak_available(&runner));
    assert!(matches!(
        list_apps(&runner),
        Err(FlatpakError::FlatpakMissing)
    ));
}

#[test]
fn a_failing_command_carries_argv_code_and_stderr() {
    let runner = |_: &CommandSpec| Ok(fail("boom"));
    match list_apps(&runner) {
        Err(FlatpakError::CommandFailed { argv, code, stderr }) => {
            assert_eq!(&argv[..3], &s(&["flatpak", "list", "--app"])[..]);
            assert_eq!(code, Some(1));
            assert_eq!(stderr, "boom");
        }
        other => panic!("unexpected {other:?}"),
    }
}

const LIST: &str = "Steam\tcom.valvesoftware.Steam\tstable\tx86_64\torg.freedesktop.Platform/x86_64/24.08\tuser\n\
Heroic Games Launcher\tcom.heroicgameslauncher.hgl\tstable\tx86_64\torg.freedesktop.Platform/x86_64/24.08\tuser\n\
Some Text Editor\torg.example.Editor\tstable\tx86_64\torg.gnome.Platform/x86_64/47\tsystem\n\
Bottles\tcom.usebottles.bottles\tstable\tx86_64\torg.gnome.Platform/x86_64/47\tsystem\n\
\n\
Lutris\tnet.lutris.Lutris\tstable\tx86_64\torg.gnome.Platform/x86_64/47\tuser\n";

#[test]
fn app_list_is_parsed_with_names_that_contain_spaces_and_both_installations() {
    let fake = Fake {
        list_output: LIST.to_string(),
        ..Fake::default()
    };
    let apps = list_apps(&fake).unwrap();
    assert_eq!(
        fake.argvs(),
        vec![s(&[
            "flatpak",
            "list",
            "--app",
            "--columns=name,application,branch,arch,runtime,installation"
        ])]
    );
    assert_eq!(apps.len(), 5);
    assert_eq!(
        apps[1],
        FlatpakApp {
            app_id: "com.heroicgameslauncher.hgl".into(),
            name: "Heroic Games Launcher".into(),
            branch: "stable".into(),
            arch: "x86_64".into(),
            runtime: "org.freedesktop.Platform/x86_64/24.08".into(),
            installation: Installation::User,
        }
    );
    assert_eq!(apps[2].name, "Some Text Editor");
    assert_eq!(apps[2].installation, Installation::System);
    assert_eq!(apps[3].installation, Installation::System);
    assert_eq!(apps[4].installation, Installation::User);
}

#[test]
fn a_header_line_and_short_lines_are_skipped_or_padded() {
    let apps = parse_app_list(
        "Name\tApplication ID\tBranch\tArch\tRuntime\tInstallation\nlonely line\nX\tx.y.Z\n",
    );
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].app_id, "x.y.Z");
    assert_eq!(apps[0].runtime, "");
    assert_eq!(apps[0].installation, Installation::System);
}

#[test]
fn relevant_apps_keeps_launchers_and_runners_only() {
    let apps = parse_app_list(LIST);
    let ids: Vec<&str> = relevant_apps(&apps)
        .into_iter()
        .map(|a| a.app_id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "com.valvesoftware.Steam",
            "com.heroicgameslauncher.hgl",
            "com.usebottles.bottles",
            "net.lutris.Lutris"
        ]
    );
    assert!(is_per_game_wrapper("net.lutris.Lutris"));
    assert!(is_per_game_wrapper("com.heroicgameslauncher.hgl"));
    assert!(!is_per_game_wrapper("com.valvesoftware.Steam"));
}

// ---------------------------------------------------------------------------
// Runtime branch and extension status
// ---------------------------------------------------------------------------

const KDE_METADATA: &str = "[Runtime]\nname=org.kde.Platform\n\n\
[Extension org.freedesktop.Platform.GL]\nversion=1.4\n\n\
[Extension org.freedesktop.Platform.VulkanLayer]\nversions=25.08;24.08\nno-autodownload=true\n\n\
[Extension org.kde.Platform.Locale]\nversion=6.10\n";

fn fake_with_apps() -> Fake {
    let mut fake = Fake::default();
    for (app, rt) in [
        (
            "com.valvesoftware.Steam",
            "org.freedesktop.Platform/x86_64/24.08",
        ),
        ("com.old.App", "org.freedesktop.Platform/x86_64/22.08"),
        ("org.kde.App", "org.kde.Platform/x86_64/6.10"),
        ("org.odd.App", "org.gnome.Platform/x86_64/47"),
    ] {
        fake.runtimes.insert(app.into(), rt.into());
    }
    fake.metadata
        .insert("org.kde.Platform/x86_64/6.10".into(), KDE_METADATA.into());
    fake.metadata.insert(
        "org.gnome.Platform/x86_64/47".into(),
        "[Runtime]\nname=org.gnome.Platform\n".into(),
    );
    fake.metadata.insert(
        "org.freedesktop.Platform/x86_64/22.08".into(),
        "[Extension org.freedesktop.Platform.VulkanLayer]\nversion=21.08\n".into(),
    );
    fake
}

#[test]
fn branch_comes_from_the_freedesktop_runtime_directly() {
    let fake = fake_with_apps();
    assert_eq!(
        needed_branch(&fake, "com.valvesoftware.Steam").unwrap(),
        "24.08"
    );
    assert_eq!(
        fake.argvs(),
        vec![s(&[
            "flatpak",
            "info",
            "--show-runtime",
            "com.valvesoftware.Steam"
        ])]
    );
}

#[test]
fn branch_of_a_derived_runtime_comes_from_its_vulkan_layer_metadata() {
    let fake = fake_with_apps();
    // versions=25.08;24.08: the first supported candidate wins.
    assert_eq!(needed_branch(&fake, "org.kde.App").unwrap(), "25.08");
    assert_eq!(
        fake.argvs()[1],
        s(&[
            "flatpak",
            "info",
            "--show-metadata",
            "org.kde.Platform/x86_64/6.10"
        ])
    );
}

#[test]
fn an_unsupported_runtime_is_a_typed_error() {
    let fake = fake_with_apps();
    for app in ["org.odd.App", "com.old.App"] {
        match needed_branch(&fake, app) {
            Err(FlatpakError::UnsupportedRuntime { app_id, runtime }) => {
                assert_eq!(app_id, app);
                assert!(runtime.contains('/'));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(matches!(
        needed_branch(&fake, "not.installed.App"),
        Err(FlatpakError::CommandFailed { .. })
    ));
}

#[test]
fn metadata_parsing_reads_version_and_versions() {
    let m = |body: &str| {
        inherited_vulkan_layer_branch(&format!(
            "[Extension org.freedesktop.Platform.VulkanLayer]\n{body}\n[Other]\nversion=26.08\n"
        ))
    };
    assert_eq!(m("version=23.08").as_deref(), Some("23.08"));
    assert_eq!(m("versions=21.08;26.08").as_deref(), Some("26.08"));
    assert_eq!(m("version=21.08").as_deref(), None);
    assert_eq!(
        inherited_vulkan_layer_branch("[Runtime]\nversion=24.08\n"),
        None
    );
}

#[test]
fn extension_status_not_installed() {
    let fake = fake_with_apps();
    assert_eq!(
        extension_status(&fake, "com.valvesoftware.Steam").unwrap(),
        ExtensionStatus::NotInstalled
    );
    assert_eq!(
        fake.argvs()[1],
        s(&["flatpak", "info", "--user", &ext("24.08")])
    );
}

#[test]
fn extension_status_installed() {
    let fake = fake_with_apps();
    fake.extensions.borrow_mut().insert(ext("24.08"));
    assert_eq!(
        extension_status(&fake, "com.valvesoftware.Steam").unwrap(),
        ExtensionStatus::Installed {
            version: "24.08".into()
        }
    );
}

#[test]
fn extension_status_mismatch_lists_the_other_installed_branches() {
    let fake = fake_with_apps();
    fake.extensions.borrow_mut().insert(ext("23.08"));
    fake.extensions.borrow_mut().insert(ext("26.08"));
    assert_eq!(
        extension_status(&fake, "com.valvesoftware.Steam").unwrap(),
        ExtensionStatus::Mismatch {
            installed: vec!["23.08".into(), "26.08".into()],
            needed: "24.08".into()
        }
    );
}

// ---------------------------------------------------------------------------
// Install and uninstall extensions
// ---------------------------------------------------------------------------

fn bundle_dir(branches: &[&str]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for b in branches {
        fs::write(
            dir.path().join(format!("{EXTENSION_ID}-{b}.flatpak")),
            format!("bundle {b}"),
        )
        .unwrap();
    }
    dir
}

#[test]
fn install_runs_the_documented_command_per_branch() {
    let dir = bundle_dir(&["24.08", "25.08"]);
    let fake = Fake::default();
    let done = install_extensions(dir.path(), &s(&["24.08", "25.08"]), &fake).unwrap();
    assert_eq!(
        done,
        vec![
            InstalledExtension {
                branch: "24.08".into(),
                reinstalled: false
            },
            InstalledExtension {
                branch: "25.08".into(),
                reinstalled: false
            }
        ]
    );
    let bundle = |b: &str| {
        dir.path()
            .join(format!("{EXTENSION_ID}-{b}.flatpak"))
            .display()
            .to_string()
    };
    assert_eq!(
        fake.argvs(),
        vec![
            s(&["flatpak", "info", "--user", &ext("24.08")]),
            s(&[
                "flatpak",
                "install",
                "--user",
                "--noninteractive",
                &bundle("24.08")
            ]),
            s(&["flatpak", "info", "--user", &ext("25.08")]),
            s(&[
                "flatpak",
                "install",
                "--user",
                "--noninteractive",
                &bundle("25.08")
            ]),
        ]
    );
}

#[test]
fn install_over_an_existing_extension_reinstalls_in_place() {
    let dir = bundle_dir(&["24.08"]);
    let fake = Fake::default();
    fake.extensions.borrow_mut().insert(ext("24.08"));
    let done = install_extensions(dir.path(), &s(&["24.08"]), &fake).unwrap();
    assert!(done[0].reinstalled);
    let install = fake.argvs().pop().unwrap();
    assert_eq!(
        &install[..5],
        &s(&[
            "flatpak",
            "install",
            "--user",
            "--noninteractive",
            "--reinstall"
        ])[..]
    );
}

#[test]
fn install_checks_every_bundle_before_running_anything() {
    let dir = bundle_dir(&["24.08"]);
    let fake = Fake::default();
    match install_extensions(dir.path(), &s(&["24.08", "25.08"]), &fake) {
        Err(FlatpakError::BundleMissing(p)) => {
            assert!(p.ends_with(format!("{EXTENSION_ID}-25.08.flatpak")))
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(
        install_extensions(dir.path(), &s(&["22.08"]), &fake),
        Err(FlatpakError::UnsupportedBranch(b)) if b == "22.08"
    ));
    assert!(fake.argvs().is_empty());
}

#[test]
fn a_failed_install_reports_stderr() {
    let dir = bundle_dir(&["24.08"]);
    let runner = |spec: &CommandSpec| {
        Ok(if spec.argv[1] == "install" {
            fail("error: no space left")
        } else {
            fail("not installed")
        })
    };
    match install_extensions(dir.path(), &s(&["24.08"]), &runner) {
        Err(FlatpakError::CommandFailed { stderr, .. }) => {
            assert_eq!(stderr, "error: no space left")
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn uninstall_runs_the_documented_command() {
    let fake = Fake::default();
    fake.extensions.borrow_mut().insert(ext("25.08"));
    uninstall_extension(&fake, "25.08").unwrap();
    assert_eq!(
        fake.argvs(),
        vec![s(&[
            "flatpak",
            "uninstall",
            "--user",
            "--noninteractive",
            &ext("25.08")
        ])]
    );
    assert!(fake.extensions.borrow().is_empty());
    assert!(matches!(
        uninstall_extension(&fake, "1.0"),
        Err(FlatpakError::UnsupportedBranch(_))
    ));
}

fn flatpak_asset(path: &Path, nested: Option<&str>, branches: &[&str]) {
    let encoder = xz2::write::XzEncoder::new(fs::File::create(path).unwrap(), 1);
    let mut builder = tar::Builder::new(encoder);
    for b in branches {
        let bytes = format!("bundle {b}");
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        let name = format!("{EXTENSION_ID}-{b}.flatpak");
        let name = match nested {
            Some(dir) => format!("{dir}/{name}"),
            None => format!("./{name}"),
        };
        builder
            .append_data(&mut header, name, bytes.as_bytes())
            .unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();
}

#[test]
fn archive_install_extracts_installs_and_removes_staging() {
    for nested in [None, Some("MAKO-Renderer-flatpaks")] {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("MAKO-Renderer-v5.0.0-flatpaks.tar.xz");
        flatpak_asset(&archive, nested, &["23.08", "24.08", "25.08", "26.08"]);
        let staging = tmp.path().join("staging");
        let fake = Fake::default();
        let done =
            install_extensions_from_archive(&archive, &staging, &s(&["25.08"]), &fake).unwrap();
        assert_eq!(done.len(), 1);
        let install = fake.argvs().pop().unwrap();
        let bundle = install.last().unwrap();
        assert!(bundle.starts_with(staging.to_str().unwrap()));
        assert!(bundle.ends_with(&format!("{EXTENSION_ID}-25.08.flatpak")));
        assert!(!staging.exists(), "staging is removed");
        assert!(fake.extensions.borrow().contains(&ext("25.08")));
    }
}

#[test]
fn archive_install_removes_staging_on_failure_and_refuses_a_used_one() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("assets.tar.xz");
    flatpak_asset(&archive, None, &["24.08"]);
    let staging = tmp.path().join("staging");
    let fake = Fake::default();

    // 25.08 is not in the archive.
    assert!(matches!(
        install_extensions_from_archive(&archive, &staging, &s(&["25.08"]), &fake),
        Err(FlatpakError::BundleMissing(_))
    ));
    assert!(!staging.exists());

    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("keep"), "x").unwrap();
    assert!(matches!(
        install_extensions_from_archive(&archive, &staging, &s(&["24.08"]), &fake),
        Err(FlatpakError::StagingNotEmpty(_))
    ));
    assert!(
        staging.join("keep").exists(),
        "a foreign directory is left alone"
    );

    let broken = tmp.path().join("broken.tar.xz");
    fs::write(&broken, "not an archive").unwrap();
    let staging2 = tmp.path().join("staging2");
    assert!(matches!(
        install_extensions_from_archive(&broken, &staging2, &s(&["24.08"]), &fake),
        Err(FlatpakError::Extract(_))
    ));
    assert!(!staging2.exists());
}

// ---------------------------------------------------------------------------
// Overrides
// ---------------------------------------------------------------------------

const STEAM: &str = "com.valvesoftware.Steam";
const HEROIC: &str = "com.heroicgameslauncher.hgl";

fn home(env: &MakoEnv, rel: &str) -> String {
    env.home.join(rel).display().to_string()
}

fn expected_fs_args(env: &MakoEnv) -> Vec<String> {
    vec![
        format!("--filesystem={}:rw", home(env, ".config/mako-render")),
        format!(
            "--filesystem={}:ro",
            home(env, ".local/share/Steam/steamapps/common")
        ),
        format!("--filesystem={}:ro", home(env, ".local/bin/mako-launch")),
        format!(
            "--filesystem={}:ro",
            home(
                env,
                ".local/share/mako-render/vulkan/gamescope_wsi_compatibility.d"
            )
        ),
        format!("--filesystem={}:rw", home(env, ".config/vkBasalt")),
    ]
}

/// The argument of every state-changing override call, checking the frame.
fn override_calls(fake: &Fake, app: &str) -> Vec<String> {
    fake.overrides_only()
        .into_iter()
        .map(|a| {
            assert_eq!(&a[..3], &s(&["flatpak", "override", "--user"])[..]);
            assert_eq!(a.last().unwrap(), app);
            a[3].clone()
        })
        .collect()
}

fn set_fs(fake: &Fake, app: &str, entries: Vec<String>) {
    fake.filesystems.borrow_mut().insert(app.into(), entries);
}

fn set_env(fake: &Fake, app: &str, name: &str, value: &str) {
    fake.env
        .borrow_mut()
        .entry(app.into())
        .or_default()
        .insert(name.into(), value.into());
}

fn set_unset(fake: &Fake, app: &str, name: &str) {
    fake.unset
        .borrow_mut()
        .entry(app.into())
        .or_default()
        .insert(name.into());
}

#[test]
fn applying_to_a_direct_app_adds_exactly_the_documented_entries() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    let applied = apply_overrides(&fake, STEAM, &paths(&env)).unwrap();

    let mut expected = expected_fs_args(&env);
    expected.extend(s(&[
        &format!(
            "--env=MAKO_CONFIG={}",
            home(&env, ".config/mako-render/conf.toml")
        ),
        "--env=ENABLE_MAKO=1",
        "--env=DISABLE_LSFG=1",
        "--env=DISABLE_LSFGVK=1",
        "--env=DISABLE_GAMESCOPE_WSI=1",
        "--unset-env=ENABLE_GAMESCOPE_WSI",
        "--env=MAKO_DISABLE_HDR_EXPOSURE=1",
        "--unset-env=DXVK_HDR",
        "--unset-env=VKBASALT_CONFIG_FILE",
        "--unset-env=ENABLE_VKBASALT",
        "--env=DISABLE_VKBASALT=1",
        "--env=VK_IMPLICIT_LAYER_PATH=/usr/lib/extensions/vulkan/makorender/share/vulkan/implicit_layer.d",
        "--unset-env=VK_ADD_IMPLICIT_LAYER_PATH",
    ]));
    assert_eq!(override_calls(&fake, STEAM), expected);
    // The first call reads the current state.
    assert_eq!(
        fake.argvs()[0],
        s(&["flatpak", "override", "--user", "--show", STEAM])
    );
    assert_eq!(applied.app_id, STEAM);
    assert_eq!(applied.filesystem.len(), 5);
    assert_eq!(applied.environment.len(), 13);
    assert!(applied.filesystem.iter().all(|f| f.previous_mode.is_none()));
    assert!(
        override_status(&fake, STEAM, &paths(&env))
            .unwrap()
            .is_complete()
    );
}

#[test]
fn heroic_and_lutris_only_get_the_layer_variables_cleared() {
    let (_tmp, env) = home_env();
    for app in [HEROIC, "net.lutris.Lutris"] {
        let fake = Fake::default();
        apply_overrides(&fake, app, &paths(&env)).unwrap();
        let mut expected = expected_fs_args(&env);
        expected.extend(LAYER_ENV_VARS.iter().map(|v| format!("--unset-env={v}")));
        assert_eq!(expected.len(), 18);
        assert_eq!(override_calls(&fake, app), expected);
        assert!(
            override_status(&fake, app, &paths(&env))
                .unwrap()
                .is_complete()
        );
    }
    assert_eq!(LAYER_ENV_VARS.len(), 13);
}

#[test]
fn status_reports_present_and_missing_entries() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    let p = paths(&env);

    let status = override_status(&fake, STEAM, &p).unwrap();
    assert!(status.present.is_empty() && !status.is_complete() && !status.is_partial());
    assert_eq!(status.missing.len(), 18);
    assert_eq!(
        fake.argvs(),
        vec![s(&["flatpak", "override", "--user", "--show", STEAM])]
    );

    set_fs(
        &fake,
        STEAM,
        vec![
            "~/.config/mako-render".into(),
            "~/.config/vkBasalt:rw".into(),
        ],
    );
    set_env(&fake, STEAM, "ENABLE_MAKO", "1");
    let status = override_status(&fake, STEAM, &p).unwrap();
    assert!(status.is_partial());
    assert_eq!(status.present.len(), 3);
    assert!(status.present.contains(&OverrideEntry::Filesystem {
        path: home(&env, ".config/mako-render"),
        mode: FsMode::ReadWrite
    }));
    assert!(status.present.contains(&OverrideEntry::Env {
        name: "ENABLE_MAKO".into(),
        value: EnvValue::Set("1".into())
    }));
    assert_eq!(status.missing.len(), 15);
}

#[test]
fn status_treats_home_and_absolute_spellings_as_equal_and_denials_as_absent() {
    let (_tmp, env) = home_env();
    let p = paths(&env);
    let fake = Fake::default();
    set_fs(
        &fake,
        STEAM,
        vec![
            home(&env, ".config/mako-render/"),
            "xdg-config/vkBasalt".into(),
            format!("!{}", home(&env, ".local/bin/mako-launch")),
            "~/.local/share/Steam/steamapps/common:ro".into(),
        ],
    );
    let status = override_status(&fake, STEAM, &p).unwrap();
    let fs_present = status
        .present
        .iter()
        .filter(|e| matches!(e, OverrideEntry::Filesystem { .. }))
        .count();
    assert_eq!(fs_present, 3);
    assert!(status.missing.iter().any(|e| matches!(
        e,
        OverrideEntry::Filesystem { path, .. } if path.ends_with("mako-launch")
    )));
}

#[test]
fn a_custom_dll_directory_is_used() {
    let (_tmp, env) = home_env();
    let p = OverridePaths::from_env(&env, Some("/games/LS".into()));
    let fake = Fake::default();
    apply_overrides(&fake, STEAM, &p).unwrap();
    assert!(override_calls(&fake, STEAM).contains(&"--filesystem=/games/LS:ro".to_string()));
}

#[test]
fn entries_the_user_already_had_are_not_applied_or_recorded() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    // The user already shares the config dir and clears DXVK_HDR.
    let config_entry = format!("{}:rw", home(&env, ".config/mako-render"));
    set_fs(&fake, STEAM, vec![config_entry.clone()]);
    set_unset(&fake, STEAM, "DXVK_HDR");
    let applied = apply_overrides(&fake, STEAM, &paths(&env)).unwrap();

    let calls = override_calls(&fake, STEAM);
    assert_eq!(calls.len(), 16);
    assert!(!calls.contains(&format!("--filesystem={config_entry}")));
    assert!(!calls.contains(&"--unset-env=DXVK_HDR".to_string()));
    assert_eq!(applied.filesystem.len(), 4);
    assert_eq!(applied.environment.len(), 12);
    assert!(!applied.environment.iter().any(|e| e.name == "DXVK_HDR"));

    // A second apply finds everything in place and does nothing.
    let before = fake.overrides_only().len();
    let again = apply_overrides(&fake, STEAM, &paths(&env)).unwrap();
    assert!(again.is_empty());
    assert_eq!(fake.overrides_only().len(), before);
}

#[test]
fn undo_touches_only_the_recorded_entries() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    set_fs(
        &fake,
        STEAM,
        vec![home(&env, ".config/mako-render"), "/mnt/games:ro".into()],
    );
    set_unset(&fake, STEAM, "DXVK_HDR");
    set_env(&fake, STEAM, "MY_VAR", "keep");

    let applied = apply_overrides(&fake, STEAM, &paths(&env)).unwrap();
    let calls_before = fake.overrides_only().len();
    remove_overrides(&fake, STEAM, &applied).unwrap();

    let undo: Vec<String> = override_calls(&fake, STEAM).split_off(calls_before);
    let mut expected: Vec<String> = [
        ".local/share/Steam/steamapps/common",
        ".local/bin/mako-launch",
        ".local/share/mako-render/vulkan/gamescope_wsi_compatibility.d",
        ".config/vkBasalt",
    ]
    .iter()
    .map(|p| format!("--nofilesystem={}", home(&env, p)))
    .collect();
    expected.extend(
        applied
            .environment
            .iter()
            .map(|e| format!("--unset-env={}", e.name)),
    );
    assert_eq!(undo, expected);
    assert_eq!(applied.environment.len(), 12);
    // The pre-existing entries were never touched.
    assert!(!undo.iter().any(|c| c.contains(".config/mako-render")));
    assert!(!undo.iter().any(|c| c.contains("/mnt/games")));
    assert!(!undo.contains(&"--unset-env=MY_VAR".to_string()));
    let shown = fake.show(STEAM);
    assert!(shown.contains("/mnt/games:ro"));
    assert!(shown.contains("MY_VAR=keep"));
    assert!(shown.contains(&home(&env, ".config/mako-render")));
    // Never a full reset.
    assert!(
        !fake
            .argvs()
            .iter()
            .any(|a| a.iter().any(|x| x == "--reset"))
    );
    // MAKO's entries are no longer in force.
    let status = override_status(&fake, STEAM, &paths(&env)).unwrap();
    assert!(!status.is_complete());
}

#[test]
fn a_weaker_user_mode_is_restored_by_undo() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    set_fs(
        &fake,
        STEAM,
        vec![format!("{}:ro", home(&env, ".config/vkBasalt"))],
    );
    set_env(&fake, STEAM, "ENABLE_MAKO", "0");
    let applied = apply_overrides(&fake, STEAM, &paths(&env)).unwrap();
    let vk = applied
        .filesystem
        .iter()
        .find(|f| f.path.ends_with("vkBasalt"))
        .unwrap();
    assert_eq!(vk.previous_mode, Some(FsMode::ReadOnly));
    let en = applied
        .environment
        .iter()
        .find(|e| e.name == "ENABLE_MAKO")
        .unwrap();
    assert_eq!(en.previous, Some(EnvValue::Set("0".into())));

    let calls_before = fake.overrides_only().len();
    remove_overrides(&fake, STEAM, &applied).unwrap();
    let undo = override_calls(&fake, STEAM).split_off(calls_before);
    assert!(undo.contains(&format!(
        "--filesystem={}:ro",
        home(&env, ".config/vkBasalt")
    )));
    assert!(undo.contains(&"--env=ENABLE_MAKO=0".to_string()));
    assert!(
        !undo
            .iter()
            .any(|c| c.starts_with("--nofilesystem=") && c.ends_with("vkBasalt"))
    );
}

#[test]
fn the_record_survives_serialisation() {
    let (_tmp, env) = home_env();
    let fake = Fake::default();
    let applied = apply_overrides(&fake, HEROIC, &paths(&env)).unwrap();
    let json = serde_json::to_string(&applied).unwrap();
    let back: AppliedOverrides = serde_json::from_str(&json).unwrap();
    assert_eq!(back, applied);
    remove_overrides(&fake, HEROIC, &back).unwrap();
    assert!(matches!(
        remove_overrides(&fake, STEAM, &back),
        Err(FlatpakError::AppMismatch { .. })
    ));
}

#[test]
fn a_failure_rolls_back_what_was_added() {
    let (_tmp, env) = home_env();
    let fake = Fake {
        fail_override: Some("--env=DISABLE_LSFG=1".into()),
        ..Fake::default()
    };
    match apply_overrides(&fake, STEAM, &paths(&env)) {
        Err(FlatpakError::CommandFailed { stderr, .. }) => {
            assert_eq!(stderr, "error: override failed")
        }
        other => panic!("unexpected {other:?}"),
    }
    let calls = override_calls(&fake, STEAM);
    // 5 filesystem + MAKO_CONFIG + ENABLE_MAKO + the failing call, then the undo.
    assert_eq!(calls.len(), 8 + 7);
    assert!(
        calls[8..13]
            .iter()
            .all(|c| c.starts_with("--nofilesystem="))
    );
    assert_eq!(calls[13], "--unset-env=MAKO_CONFIG");
    assert_eq!(calls[14], "--unset-env=ENABLE_MAKO");
}

#[test]
fn undo_attempts_every_entry_and_reports_the_first_failure() {
    let (_tmp, env) = home_env();
    let applied = {
        let fake = Fake::default();
        apply_overrides(&fake, HEROIC, &paths(&env)).unwrap()
    };
    let fake = Fake {
        fail_override: Some("--nofilesystem=".to_string() + &home(&env, ".config/vkBasalt")),
        ..Fake::default()
    };
    let expected_calls = applied.filesystem.len() + applied.environment.len();
    assert!(matches!(
        remove_overrides(&fake, HEROIC, &applied),
        Err(FlatpakError::CommandFailed { .. })
    ));
    assert_eq!(fake.overrides_only().len(), expected_calls);
}

#[test]
fn commands_carry_a_timeout_and_no_extra_environment() {
    let runner = |spec: &CommandSpec| {
        assert!(spec.timeout >= Duration::from_secs(30));
        assert!(spec.env.is_empty());
        Ok(ok(""))
    };
    assert!(flatpak_available(&runner));
    assert_eq!(list_apps(&runner).unwrap(), vec![]);
}
