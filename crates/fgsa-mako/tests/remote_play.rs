//! Tests of `fgsa_mako::remote_play` (override, recording toggle) and
//! `fgsa_mako::diagnostics`.

#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use fgsa_core::fsx::sha256_file;
use fgsa_core::gpu::Vendor;
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::diagnostics::{
    self, ConfigCheck, DiagnosticsError, DiagnosticsOptions, Finding, HELPER_TIMEOUT, Preset,
    Session,
};
use fgsa_mako::install::{CommandSpec, DeckyPlugin, HostArch, MakoEnv};
use fgsa_mako::launch::{add_mako, remove_mako};
use fgsa_mako::remote_play::{
    self as rp, ConfigProblem, DisableOutcome, RecordMode, RecordingError, RemotePlayError,
    UnsupportedReason,
};
use fgsa_testkit::snapshot;
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const TEMPLATE: &str = "#!/usr/bin/python3\n\
# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3\n\
def main():\n\
    home = Path('__MAKO_USER_HOME__')\n\
    paths = dict(\n\
        config=Path('__MAKO_CONFIG_PATH__'),\n\
        runner=Path('__MAKO_RUNNER_PATH__'),\n\
        sdr_helper=Path('__MAKO_SDR_HELPER_PATH__'),\n\
    )\n";

const CONF: &str = "version = 2\ncurrent_profile = \"mako\"\n\n[[profile]]\nname = \"mako\"\n";

struct Sb {
    _tmp: TempDir,
    env: MakoEnv,
}

fn put(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn elf() -> Vec<u8> {
    let mut v = vec![0u8; 64];
    v[..6].copy_from_slice(b"\x7fELF\x02\x01");
    v[18] = 0x3e;
    v.extend_from_slice(b"steam original streaming client");
    v
}

fn sdr_helper() -> Vec<u8> {
    let mut v = vec![0u8; 64];
    v[..6].copy_from_slice(b"\x7fELF\x02\x01");
    v[16..20].copy_from_slice(b"\x03\0\x3e\0");
    v.extend_from_slice(b"MAKO_REMOTE_PLAY_SDR_HELPER_V1");
    v
}

impl Sb {
    /// A machine with a native MAKO install, Steam's client and a `conf.toml`.
    fn new() -> Self {
        Self::named("home")
    }

    fn named(home_dir: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join(home_dir);
        let root = tmp.path().join("root");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(root.join("proc")).unwrap();
        let env = MakoEnv {
            config_home: home.join(".config"),
            home,
            root,
            host_arch: HostArch::X86_64,
            installer_timeout: Duration::from_secs(5),
        };
        let sb = Self { _tmp: tmp, env };
        let prefix = sb.env.prefix();
        put(&prefix.join("bin/mako-launch"), b"#!/bin/sh\n");
        chmod(&prefix.join("bin/mako-launch"), 0o755);
        put(
            &prefix.join("share/mako-render/mako_remote_play/libmako-remote-play-sdr.so"),
            &sdr_helper(),
        );
        put(
            &prefix.join("share/mako-render/mako_remote_play/remote_play_launch.py"),
            TEMPLATE.as_bytes(),
        );
        put(&sb.client(), &elf());
        chmod(&sb.client(), 0o755);
        put(&sb.conf(), CONF.as_bytes());
        sb
    }

    fn home(&self) -> &Path {
        &self.env.home
    }

    fn client(&self) -> PathBuf {
        self.home()
            .join(".local/share/Steam/ubuntu12_64/streaming_client")
    }

    fn backup(&self) -> PathBuf {
        self.home()
            .join(".local/share/Steam/ubuntu12_64/streaming_client.mako-original")
    }

    fn conf(&self) -> PathBuf {
        self.home().join(".config/mako-render/conf.toml")
    }

    fn state(&self) -> PathBuf {
        self.home()
            .join(".config/mako-render/native-remote-play.json")
    }

    fn lock(&self) -> PathBuf {
        self.home()
            .join(".config/mako-render/native-remote-play.lock")
    }

    fn cache(&self) -> PathBuf {
        self.home()
            .join(".config/mako-render/vkbasalt/current-profile.conf")
    }

    fn snap(&self) -> BTreeMap<PathBuf, String> {
        snapshot(self._tmp.path())
    }

    /// Pretends a process runs `exe` (and optionally has an environment).
    fn proc(&self, pid: u32, exe: &Path, environ: &[u8]) {
        let dir = self.env.root.join("proc").join(pid.to_string());
        fs::create_dir_all(&dir).unwrap();
        let _ = fs::remove_file(dir.join("exe"));
        symlink(
            exe.canonicalize().unwrap_or(exe.to_path_buf()),
            dir.join("exe"),
        )
        .unwrap();
        fs::write(dir.join("environ"), environ).unwrap();
    }
}

fn out(code: i32, stdout: &str, stderr: &str) -> Result<CommandOutput, HostError> {
    Ok(CommandOutput {
        code: Some(code),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    })
}

type Calls = RefCell<Vec<CommandSpec>>;

/// A runner that records every call and answers `reply` for it.
fn scripted<'a>(
    calls: &'a Calls,
    reply: impl Fn(&CommandSpec) -> Result<CommandOutput, HostError> + 'a,
) -> impl Fn(&CommandSpec) -> Result<CommandOutput, HostError> + 'a {
    move |spec: &CommandSpec| {
        calls.borrow_mut().push(spec.clone());
        reply(spec)
    }
}

fn enable_ok(sb: &Sb) -> rp::RemotePlayRecord {
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    rp::enable(&sb.env, &runner).unwrap()
}

fn disable_ok(sb: &Sb, record: &rp::RemotePlayRecord) -> DisableOutcome {
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    rp::disable(&sb.env, &runner, record).unwrap()
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

#[test]
fn status_of_a_clean_machine() {
    let sb = Sb::new();
    let status = rp::status(&sb.env);
    assert!(!status.installed && !status.managed && !status.conflict);
    assert!(status.available);
    assert!(status.running.is_empty());
    assert_eq!(status.profile_name, None);
    assert_eq!(status.unsupported, None);
}

#[test]
fn status_without_a_native_client_or_on_other_hosts() {
    let mut sb = Sb::new();
    fs::remove_file(sb.client()).unwrap();
    assert!(!rp::status(&sb.env).available);
    fs::create_dir_all(sb.home().join(".var/app/com.valvesoftware.Steam")).unwrap();
    assert_eq!(
        rp::status(&sb.env).unsupported,
        Some(UnsupportedReason::FlatpakSteam)
    );
    sb.env.host_arch = HostArch::Aarch64;
    assert_eq!(
        rp::status(&sb.env).unsupported,
        Some(UnsupportedReason::HostArchitecture)
    );
}

#[test]
fn status_after_enable_reports_state_profile_and_targets() {
    let sb = Sb::new();
    let record = enable_ok(&sb);
    let status = rp::status(&sb.env);
    assert!(status.installed && status.managed && status.available && !status.conflict);
    assert_eq!(status.profile_name.as_deref(), Some("mako"));
    assert_eq!(status.launcher, Some(record.launcher.clone()));
    assert_eq!(status.configuration, Some(record.configuration.clone()));
    assert_eq!(record.launcher, sb.env.prefix().join("bin/mako-launch"));
    assert_eq!(record.configuration, sb.conf());
}

#[test]
fn status_finds_running_streams_and_the_profile_they_use() {
    let sb = Sb::new();
    enable_ok(&sb);
    // A stream of the original client, started for another profile that does not
    // follow the editor's selection: that profile is reported.
    sb.proc(300, &sb.backup(), b"A=b\0MAKO_PROFILE=Other\0");
    // An unrelated process.
    sb.proc(301, Path::new("/bin/sh"), b"");
    let status = rp::status(&sb.env);
    assert_eq!(status.running, vec![300]);
    assert_eq!(status.profile_name.as_deref(), Some("Other"));
    assert!(status.frame_generation_active(&[300]));
    assert!(!status.frame_generation_active(&[301]));
    // A stream that follows the editor's selection keeps the saved profile.
    sb.proc(
        300,
        &sb.backup(),
        b"MAKO_PROFILE=Other\0MAKO_FOLLOW_CURRENT_PROFILE=1\0",
    );
    assert_eq!(rp::status(&sb.env).profile_name.as_deref(), Some("mako"));
}

#[test]
fn status_sees_the_python_phase_of_the_wrapper() {
    let sb = Sb::new();
    enable_ok(&sb);
    let dir = sb.env.root.join("proc/400");
    fs::create_dir_all(&dir).unwrap();
    symlink("/usr/bin/python3.12", dir.join("exe")).unwrap();
    let mut cmdline = b"python3\0".to_vec();
    cmdline.extend_from_slice(sb.client().to_string_lossy().as_bytes());
    cmdline.push(0);
    fs::write(dir.join("cmdline"), cmdline).unwrap();
    assert_eq!(rp::status(&sb.env).running, vec![400]);
}

#[test]
fn status_reports_a_conflict_when_steam_replaced_the_wrapper() {
    let sb = Sb::new();
    enable_ok(&sb);
    put(&sb.client(), &elf());
    chmod(&sb.client(), 0o755);
    let status = rp::status(&sb.env);
    assert!(!status.installed);
    assert!(status.managed, "the state file still exists");
    assert!(status.conflict);
}

#[test]
fn selected_profile_follows_the_reference() {
    let sb = Sb::new();
    let name = |conf: &str| {
        put(&sb.conf(), conf.as_bytes());
        rp::selected_profile_name(&sb.conf())
    };
    let two = "[[profile]]\nname = \"a\"\n[[profile]]\nname = \"b\"\n";
    assert_eq!(
        name(&format!("version = 2\ncurrent_profile = \"b\"\n{two}")),
        Ok("b".into())
    );
    // Unknown selection: the legacy comment, then `mako`, then the first.
    assert_eq!(
        name(&format!(
            "version = 2\n# decky-current-profile = \"b\"\n{two}"
        )),
        Ok("b".into())
    );
    assert_eq!(
        name(&format!(
            "version = 2\ncurrent_profile = \"zz\"\n{two}[[profile]]\nname = \"mako\"\n"
        )),
        Ok("mako".into())
    );
    assert_eq!(name(&format!("version = 2\n{two}")), Ok("a".into()));
    assert_eq!(
        name("version = 1\n[[profile]]\nname = \"a\"\n"),
        Err(ConfigProblem::UnsupportedVersion)
    );
    assert_eq!(name("version = 2\n"), Err(ConfigProblem::NoProfile));
    assert_eq!(name("version = [\n"), Err(ConfigProblem::NotToml));
}

// ---------------------------------------------------------------------------
// Enable / disable
// ---------------------------------------------------------------------------

#[test]
fn enable_and_disable_round_trip_restores_every_file() {
    let sb = Sb::new();
    let before = sb.snap();
    let original = fs::read(sb.client()).unwrap();
    let original_hash = sha256_file(&sb.client()).unwrap();

    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let record = rp::enable(&sb.env, &runner).unwrap();

    // The interpreter probe MAKO uses, through the runner.
    let calls = calls.borrow().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].argv[0], "/usr/bin/python3");
    assert_eq!(&calls[0].argv[1..3], ["-I", "-c"]);
    assert!(calls[0].argv[3].contains("tomllib"));
    assert_eq!(calls[0].timeout, Duration::from_secs(5));

    // Files: original backup, checksum, state, profile cache, wrapper.
    assert_eq!(fs::read(sb.backup()).unwrap(), original);
    assert_eq!(
        fs::read_to_string(
            sb.client()
                .with_file_name("streaming_client.mako-original.sha256")
        )
        .unwrap(),
        format!("{original_hash}\n")
    );
    assert_eq!(record.original_sha256, original_hash);
    let wrapper = fs::read_to_string(sb.client()).unwrap();
    assert!(wrapper.starts_with("#!/usr/bin/python3\n# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3"));
    assert_eq!(sha256_file(&sb.client()).unwrap(), record.wrapper_sha256);
    assert!(wrapper.contains(&format!("home = Path('{}')", sb.home().display())));
    assert!(wrapper.contains(&format!("config=Path('{}')", sb.conf().display())));
    assert!(wrapper.contains(&format!(
        "runner=Path('{}')",
        sb.env.prefix().join("bin/mako-launch").display()
    )));
    assert!(wrapper.contains(&format!(
        "sdr_helper=Path('{}')",
        sb.env
            .prefix()
            .join("share/mako-render/mako_remote_play/libmako-remote-play-sdr.so")
            .display()
    )));
    assert!(!wrapper.contains("__MAKO_"));
    assert_eq!(fs::read_to_string(sb.cache()).unwrap(), "effects = none\n");
    // The wrapper keeps the client's permissions.
    assert_eq!(
        fs::metadata(sb.client()).unwrap().permissions().mode() & 0o777,
        0o755
    );
    // State file: MAKO's own format, mode 0600.
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(sb.state()).unwrap()).unwrap();
    assert_eq!(state["version"], 3);
    assert_eq!(state["enabled"], true);
    assert_eq!(state["wrapper_sha256"], record.wrapper_sha256.as_str());
    assert_eq!(state["launcher_path"], record.launcher.to_str().unwrap());
    assert_eq!(state["configuration_path"], sb.conf().to_str().unwrap());
    assert_eq!(
        fs::metadata(sb.state()).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(sb.lock()).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // Every created file and directory is listed in the (serialisable) record.
    for created in [sb.backup(), sb.state(), sb.lock(), sb.cache()] {
        assert!(record.created_files.contains(&created), "{created:?}");
    }
    assert!(
        record
            .created_files
            .iter()
            .any(|p| p.to_string_lossy().ends_with(".mako-original.sha256"))
    );
    assert_eq!(
        record.created_dirs,
        vec![sb.home().join(".config/mako-render/vkbasalt")]
    );
    assert!(record.replaced_files.is_empty());
    let json = serde_json::to_string(&record).unwrap();
    let record: rp::RemotePlayRecord = serde_json::from_str(&json).unwrap();

    // Everything in the state is exactly the declared records, nothing else.
    let after = sb.snap();
    let new: Vec<&PathBuf> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert_eq!(
        new.len(),
        record.created_files.len() + record.created_dirs.len(),
        "{new:?}"
    );

    assert_eq!(disable_ok(&sb, &record), DisableOutcome::Restored);
    assert_eq!(sb.snap(), before);
    assert_eq!(
        fs::metadata(sb.client()).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert!(!rp::status(&sb.env).managed);
}

#[test]
fn enable_uses_the_selected_profiles_vkbasalt_file_and_keeps_a_replaced_cache() {
    let sb = Sb::new();
    let dir = sb.home().join(".config/mako-render");
    put(
        &sb.conf(),
        b"version = 2\ncurrent_profile = \"game\"\n[[profile]]\nname = \"game\"\n[profile.handheld]\nscaling_enabled = true\n",
    );
    put(
        &dir.join("profile-wrapper-settings.json"),
        br#"{"version":1,"profiles":{"game":{"external_vulkan_layer":"vkbasalt"}}}"#,
    );
    put(
        &dir.join("profile-metadata.json"),
        br#"{"version":1,"profiles":{"game":{"steam_app_id":"12345"}}}"#,
    );
    put(&dir.join("vkbasalt/steam-12345.conf"), b"effects = cas\n");
    put(&sb.cache(), b"effects = old\n");
    let before = sb.snap();

    let record = enable_ok(&sb);
    assert_eq!(fs::read_to_string(sb.cache()).unwrap(), "effects = cas\n");
    assert_eq!(record.replaced_files.len(), 1);
    let replaced = &record.replaced_files[0];
    assert_eq!(replaced.path, sb.cache());
    assert_eq!(
        fs::read_to_string(&replaced.backup).unwrap(),
        "effects = old\n",
        "fsx kept a backup of the replaced file"
    );
    assert!(record.created_dirs.is_empty());
    assert_eq!(rp::status(&sb.env).profile_name.as_deref(), Some("game"));

    disable_ok(&sb, &record);
    assert_eq!(fs::read_to_string(sb.cache()).unwrap(), "effects = old\n");
    assert_eq!(sb.snap(), before);
}

#[test]
fn the_mako_profile_uses_the_global_vkbasalt_file() {
    let sb = Sb::new();
    let dir = sb.home().join(".config/mako-render");
    put(
        &dir.join("profile-wrapper-settings.json"),
        br#"{"version":1,"profiles":{"mako":{"external_vulkan_layer":"vkbasalt"}}}"#,
    );
    put(
        &sb.home().join(".config/vkBasalt/vkBasalt.conf"),
        b"effects = global\n",
    );
    enable_ok(&sb);
    assert_eq!(
        fs::read_to_string(sb.cache()).unwrap(),
        "effects = global\n"
    );
}

#[test]
fn paths_are_embedded_like_pythons_repr() {
    let sb = Sb::named("o'brien");
    enable_ok(&sb);
    let wrapper = fs::read_to_string(sb.client()).unwrap();
    assert!(
        wrapper.contains(&format!("home = Path(\"{}\")", sb.home().display())),
        "{wrapper}"
    );
}

/// Runs `enable` expecting an error and checks nothing on disk changed.
fn refused(
    sb: &Sb,
    reply: impl Fn(&CommandSpec) -> Result<CommandOutput, HostError>,
) -> RemotePlayError {
    let before = sb.snap();
    let calls = Calls::default();
    let runner = scripted(&calls, reply);
    let error = rp::enable(&sb.env, &runner).unwrap_err();
    assert_eq!(sb.snap(), before, "a refusal must not write anything");
    error
}

#[test]
fn enable_refuses_when_mako_is_not_installed() {
    let sb = Sb::new();
    fs::remove_file(sb.env.prefix().join("bin/mako-launch")).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::NotInstalled
    ));
}

#[test]
fn enable_refuses_a_system_package() {
    let sb = Sb::new();
    fs::remove_file(sb.env.prefix().join("bin/mako-launch")).unwrap();
    put(&sb.env.root.join("usr/bin/mako-launch"), b"#!/bin/sh\n");
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Unsupported {
            reason: UnsupportedReason::SystemPackage
        }
    ));
}

#[test]
fn enable_refuses_when_a_decky_plugin_manages_mako() {
    let sb = Sb::new();
    put(&sb.home().join("homebrew/plugins/Mako/plugin.json"), b"{}");
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ManagedByDecky {
            plugin: DeckyPlugin::MakoDecky
        }
    ));
    // Decky MultiFrameGen too, and a Decky payload without a plugin folder.
    let sb = Sb::new();
    fs::create_dir_all(sb.home().join("homebrew/plugins/Decky MultiFrameGen")).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ManagedByDecky {
            plugin: DeckyPlugin::DeckyMultiFrameGen
        }
    ));
    let sb = Sb::new();
    put(&sb.env.prefix().join("bin/mako-run"), b"#!/bin/bash\n");
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ManagedByDecky {
            plugin: DeckyPlugin::Unknown
        }
    ));
}

#[test]
fn enable_refuses_unsupported_systems() {
    let mut sb = Sb::new();
    sb.env.host_arch = HostArch::Aarch64;
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Unsupported {
            reason: UnsupportedReason::HostArchitecture
        }
    ));
    // Flatpak Steam only.
    let sb = Sb::new();
    fs::remove_file(sb.client()).unwrap();
    fs::create_dir_all(sb.home().join(".var/app/com.valvesoftware.Steam")).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Unsupported {
            reason: UnsupportedReason::FlatpakSteam
        }
    ));
    // No Steam at all is not "unsupported", just unavailable.
    let sb = Sb::new();
    fs::remove_file(sb.client()).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ClientUnavailable(_)
    ));
    // A client that is not an x86-64 ELF.
    let sb = Sb::new();
    put(&sb.client(), b"#!/bin/sh\n");
    chmod(&sb.client(), 0o755);
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ClientUnavailable(_)
    ));
    // No usable Python.
    let sb = Sb::new();
    assert!(matches!(
        refused(&sb, |_| out(1, "", "ModuleNotFoundError")),
        RemotePlayError::Unsupported {
            reason: UnsupportedReason::PythonUnavailable
        }
    ));
    let sb = Sb::new();
    assert!(matches!(
        refused(&sb, |_| Err(HostError::Timeout)),
        RemotePlayError::Unsupported {
            reason: UnsupportedReason::PythonUnavailable
        }
    ));
}

#[test]
fn enable_refuses_broken_payloads_and_configuration() {
    let sb = Sb::new();
    fs::remove_file(sb.env.prefix().join("bin/mako-launch")).unwrap();
    put(&sb.env.prefix().join("bin/mako-launch"), b"#!/bin/sh\n"); // not executable
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::LauncherUnavailable(_)
    ));

    let sb = Sb::new();
    let helper = sb
        .env
        .prefix()
        .join("share/mako-render/mako_remote_play/libmako-remote-play-sdr.so");
    put(&helper, &elf()); // no helper marker: stale
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::SdrHelperInvalid(_)
    ));

    let sb = Sb::new();
    let template = sb
        .env
        .prefix()
        .join("share/mako-render/mako_remote_play/remote_play_launch.py");
    put(
        &template,
        b"# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3\nno placeholders\n",
    );
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::TemplateUnavailable(_)
    ));
    fs::remove_file(&template).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::TemplateUnavailable(_)
    ));

    let sb = Sb::new();
    put(&sb.conf(), b"version = 1\n[[profile]]\nname = \"mako\"\n");
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Configuration(ConfigProblem::UnsupportedVersion)
    ));
    fs::remove_file(sb.conf()).unwrap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Configuration(ConfigProblem::Missing)
    ));

    let sb = Sb::new();
    put(
        &sb.conf(),
        b"version = 2\n[[profile]]\nname = \"mako\"\nscaling_enabled = \"yes\"\n",
    );
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Configuration(ConfigProblem::InvalidSetting)
    ));

    let sb = Sb::new();
    put(
        &sb.home()
            .join(".config/mako-render/profile-wrapper-settings.json"),
        br#"{"version":1,"profiles":{"mako":{"external_vulkan_layer":"reshade"}}}"#,
    );
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::Configuration(ConfigProblem::InvalidSidecar)
    ));
}

#[test]
fn enable_refuses_leftovers_running_streams_and_double_enable() {
    let sb = Sb::new();
    put(&sb.backup(), b"leftover");
    assert!(
        matches!(refused(&sb, |_| out(0, "", "")), RemotePlayError::ExistingFiles(files) if files == vec![sb.backup()])
    );

    let sb = Sb::new();
    put(
        &sb.home()
            .join(".local/share/vulkan/implicit_layer.d/VkLayer_MAKO_native_remote_play.json"),
        b"{}",
    );
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::ExperimentalManifest(_)
    ));

    let sb = Sb::new();
    sb.proc(77, &sb.client(), b"");
    let before = sb.snap();
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::StreamRunning { pids } if pids == vec![77]
    ));
    assert_eq!(sb.snap(), before);

    let sb = Sb::new();
    enable_ok(&sb);
    assert!(matches!(
        refused(&sb, |_| out(0, "", "")),
        RemotePlayError::AlreadyEnabled
    ));
}

#[test]
fn enable_refuses_while_the_lock_is_held() {
    let sb = Sb::new();
    put(&sb.lock(), b"");
    let held = fs::File::open(sb.lock()).unwrap();
    held.lock().unwrap();
    let before = sb.snap();
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let error = rp::enable(&sb.env, &runner).unwrap_err();
    assert!(matches!(error, RemotePlayError::Busy), "{error:?}");
    assert_eq!(sb.snap(), before, "the lock file that existed stays");
}

#[test]
fn a_failure_part_way_rolls_back_what_was_written() {
    let sb = Sb::new();
    // A directory where the profile cache goes makes that write fail after the
    // backup, the checksum and the lock exist.
    fs::create_dir_all(sb.cache()).unwrap();
    let before = sb.snap();
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let error = rp::enable(&sb.env, &runner).unwrap_err();
    assert!(matches!(error, RemotePlayError::Fs(_)), "{error:?}");
    assert_eq!(sb.snap(), before);
    assert_eq!(fs::read(sb.client()).unwrap(), elf());
}

#[test]
fn disable_leaves_a_client_steam_replaced_alone() {
    let sb = Sb::new();
    let record = enable_ok(&sb);
    let mut updated = elf();
    updated.extend_from_slice(b" new steam version");
    put(&sb.client(), &updated);
    chmod(&sb.client(), 0o755);
    assert_eq!(
        disable_ok(&sb, &record),
        DisableOutcome::SteamReplacedClient
    );
    assert_eq!(
        fs::read(sb.client()).unwrap(),
        updated,
        "never restore over a Steam update"
    );
    assert!(
        !sb.backup().exists()
            && !sb.state().exists()
            && !sb.lock().exists()
            && !sb.cache().exists()
    );
    // Doing it again finds nothing left.
    assert_eq!(disable_ok(&sb, &record), DisableOutcome::NothingToRemove);
}

#[test]
fn disable_refuses_a_foreign_or_tampered_client_and_changes_nothing() {
    let sb = Sb::new();
    let record = enable_ok(&sb);
    let wrapper = fs::read(sb.client()).unwrap();
    // Somebody edited the wrapper.
    let mut edited = wrapper.clone();
    edited.extend_from_slice(b"# edited\n");
    put(&sb.client(), &edited);
    let before = sb.snap();
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let error = rp::disable(&sb.env, &runner, &record).unwrap_err();
    assert!(
        matches!(error, RemotePlayError::ClientChanged(_)),
        "{error:?}"
    );
    assert_eq!(sb.snap(), before);
    // The backup was altered.
    put(&sb.client(), &wrapper);
    let mut tampered = elf();
    tampered.push(1);
    put(&sb.backup(), &tampered);
    chmod(&sb.backup(), 0o755);
    let error = rp::disable(&sb.env, &runner, &record).unwrap_err();
    assert!(
        matches!(error, RemotePlayError::BackupInvalid(_)),
        "{error:?}"
    );
}

#[test]
fn disable_only_touches_paths_the_record_may_name() {
    let sb = Sb::new();
    let mut record = enable_ok(&sb);
    let victim = sb._tmp.path().join("important.txt");
    put(&victim, b"keep me");
    record.created_files.push(victim.clone());
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let before = sb.snap();
    let error = rp::disable(&sb.env, &runner, &record).unwrap_err();
    assert!(
        matches!(error, RemotePlayError::RecordInvalid(_)),
        "{error:?}"
    );
    assert_eq!(sb.snap(), before);
    assert_eq!(fs::read(&victim).unwrap(), b"keep me");
    let mut record = enable_record_for_other_client(&sb);
    record.created_files.clear();
    assert!(matches!(
        rp::disable(&sb.env, &runner, &record).unwrap_err(),
        RemotePlayError::RecordInvalid(_)
    ));
}

fn enable_record_for_other_client(sb: &Sb) -> rp::RemotePlayRecord {
    let mut record = rp::RemotePlayRecord {
        client: sb._tmp.path().join("elsewhere/streaming_client"),
        original_sha256: "0".repeat(64),
        wrapper_sha256: "1".repeat(64),
        launcher: sb.env.prefix().join("bin/mako-launch"),
        configuration: sb.conf(),
        created_files: Vec::new(),
        created_dirs: Vec::new(),
        replaced_files: Vec::new(),
    };
    record
        .created_files
        .push(sb._tmp.path().join("elsewhere/x"));
    record
}

#[test]
fn disable_refuses_while_a_stream_runs() {
    let sb = Sb::new();
    let record = enable_ok(&sb);
    sb.proc(5, &sb.backup(), b"");
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    let before = sb.snap();
    assert!(matches!(
        rp::disable(&sb.env, &runner, &record).unwrap_err(),
        RemotePlayError::StreamRunning { pids } if pids == vec![5]
    ));
    assert_eq!(sb.snap(), before);
    assert!(calls.borrow().is_empty(), "disable runs no program");
}

#[test]
fn mako_cli_state_written_by_enable_is_what_the_reference_validates() {
    // The reference accepts version 3, enabled, a 64-hex hash, an absolute
    // launcher named mako-launch/mako-run and an absolute configuration path.
    let sb = Sb::new();
    let record = enable_ok(&sb);
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(sb.state()).unwrap()).unwrap();
    assert!(state["wrapper_sha256"].as_str().unwrap().len() == 64);
    assert!(Path::new(state["launcher_path"].as_str().unwrap()).is_absolute());
    assert!(Path::new(state["configuration_path"].as_str().unwrap()).is_absolute());
    assert!(fs::metadata(sb.state()).unwrap().len() <= 4096);
    assert_eq!(
        record.wrapper_sha256,
        state["wrapper_sha256"].as_str().unwrap()
    );
}

// ---------------------------------------------------------------------------
// Stream environment
// ---------------------------------------------------------------------------

fn env_of(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn passthrough_environment_removes_launcher_state_and_keeps_the_rest() {
    let helper = "/home/u/.local/share/mako-render/mako_remote_play/libmako-remote-play-sdr.so";
    let clean = rp::passthrough_environment(&env_of(&[
        ("HOME", "/home/u"),
        ("GALLIUM_DRIVER", "zink"),
        ("MAKO_PROFILE", "x"),
        ("MAKO_LAUNCH_WSI_REQUIRED", "1"),
        (
            "LD_PRELOAD",
            &format!("gameoverlayrenderer.so:{helper} /opt/other.so"),
        ),
        (
            "VK_INSTANCE_LAYERS",
            "VK_LAYER_MAKO_render:VK_LAYER_VALVE_steam_overlay_1:VK_LAYER_VKBASALT_post_processing",
        ),
    ]));
    assert_eq!(clean["HOME"], "/home/u");
    assert!(!clean.contains_key("GALLIUM_DRIVER"));
    assert!(!clean.contains_key("MAKO_PROFILE"));
    assert!(!clean.contains_key("MAKO_LAUNCH_WSI_REQUIRED"));
    assert_eq!(clean["LD_PRELOAD"], "gameoverlayrenderer.so /opt/other.so");
    assert_eq!(
        clean["VK_INSTANCE_LAYERS"],
        "VK_LAYER_VALVE_steam_overlay_1"
    );
    for key in [
        "DISABLE_MAKO",
        "DISABLE_MAKO_SPATIAL_SCALING",
        "DISABLE_GAMESCOPE_WSI",
        "DISABLE_VKBASALT",
        "DISABLE_MANGOHUD",
    ] {
        assert_eq!(clean[key], "1");
    }
    let only_helper = rp::passthrough_environment(&env_of(&[("LD_PRELOAD", helper)]));
    assert!(!only_helper.contains_key("LD_PRELOAD"));
    assert_eq!(rp::without_sdr_preload("a.so b.so"), "a.so b.so");
}

// ---------------------------------------------------------------------------
// Frame recording: launch-option fragment
// ---------------------------------------------------------------------------

const WRAPPER: &str = "~/.local/bin/mako-launch";
const DLL: &str = "WINEDLLOVERRIDES=\"dxgi=n,b\"";

fn arm(options: &str) -> String {
    rp::set_recording(options, Some(RecordMode::Burst))
}

fn disarm(options: &str) -> String {
    rp::set_recording(options, None)
}

#[test]
fn recording_fragment_goes_in_front_of_the_wrapper() {
    assert_eq!(arm(""), "MAKO_RECORD_FRAMES=1 %command%");
    assert_eq!(arm("%command%"), "MAKO_RECORD_FRAMES=1 %command%");
    assert_eq!(
        arm("%command% -dx11"),
        "MAKO_RECORD_FRAMES=1 %command% -dx11"
    );
    assert_eq!(arm("-dx11"), "MAKO_RECORD_FRAMES=1 %command% -dx11");
    assert_eq!(
        arm(&format!("{WRAPPER} %command%")),
        format!("MAKO_RECORD_FRAMES=1 {WRAPPER} %command%")
    );
    assert_eq!(
        arm(&format!("FOO=1 {WRAPPER} %command% -x")),
        format!("FOO=1 MAKO_RECORD_FRAMES=1 {WRAPPER} %command% -x")
    );
    // Whatever path spelling the wrapper has, and mako-run.
    assert_eq!(
        arm("\"/opt/my apps/mako-launch\" %command%"),
        "MAKO_RECORD_FRAMES=1 \"/opt/my apps/mako-launch\" %command%"
    );
    assert_eq!(
        arm("mako-run %command%"),
        "MAKO_RECORD_FRAMES=1 mako-run %command%"
    );
    // Arguments of the game after %command% are not ours.
    assert_eq!(recording_of("%command% MAKO_RECORD_FRAMES=1"), None);
}

fn recording_of(options: &str) -> Option<RecordMode> {
    rp::recording_mode(options)
}

#[test]
fn recording_mode_is_read_and_replaced_in_place() {
    assert_eq!(recording_of(""), None);
    assert_eq!(recording_of(&format!("{WRAPPER} %command%")), None);
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES=1 {WRAPPER} %command%")),
        Some(RecordMode::Burst)
    );
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES=ring {WRAPPER} %command%")),
        Some(RecordMode::Ring)
    );
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES=\"ring\" {WRAPPER} %command%")),
        Some(RecordMode::Ring)
    );
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES=0 {WRAPPER} %command%")),
        None
    );
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES_DELAY=3 {WRAPPER} %command%")),
        None
    );
    assert!(rp::recording_enabled(&format!(
        "A=1 MAKO_RECORD_FRAMES=1 {WRAPPER} %command%"
    )));
    assert_eq!(
        recording_of(&format!("MAKO_RECORD_FRAMES=1 {WRAPPER} \"/game\"")),
        Some(RecordMode::Burst)
    );

    let armed = format!("A=1 MAKO_RECORD_FRAMES=1 B=2 {WRAPPER} %command%");
    assert_eq!(
        rp::set_recording(&armed, Some(RecordMode::Ring)),
        format!("A=1 MAKO_RECORD_FRAMES=ring B=2 {WRAPPER} %command%")
    );
    assert_eq!(arm(&armed), armed, "arming twice changes nothing");
    assert_eq!(disarm(&armed), format!("A=1 B=2 {WRAPPER} %command%"));
    // Duplicates collapse into one.
    assert_eq!(
        arm(&format!(
            "MAKO_RECORD_FRAMES=ring MAKO_RECORD_FRAMES=0 {WRAPPER} %command%"
        )),
        format!("MAKO_RECORD_FRAMES=1 {WRAPPER} %command%")
    );
    // Any value is removed.
    assert_eq!(
        disarm(&format!("MAKO_RECORD_FRAMES=0 {WRAPPER} %command%")),
        format!("{WRAPPER} %command%")
    );
}

#[test]
fn arming_commutes_with_the_wrapper_in_both_orders() {
    for start in [
        "",
        "%command%",
        "-dx11",
        "%command% -dx11",
        "FOO=1 %command%",
        "FOO=1 %command% -w",
    ] {
        let record_then_wrapper = add_mako(&arm(start), WRAPPER);
        let wrapper_then_record = arm(&add_mako(start, WRAPPER));
        assert_eq!(
            record_then_wrapper, wrapper_then_record,
            "adding to {start:?}"
        );
        let with_both = wrapper_then_record;
        assert!(rp::recording_enabled(&with_both));
        // Removing in both orders gives the same string, which is the start
        // with the wrapper but without the fragment.
        let wrapper_first = disarm(&remove_mako(&with_both));
        let record_first = remove_mako(&disarm(&with_both));
        assert_eq!(wrapper_first, record_first, "removing from {with_both:?}");
        assert_eq!(wrapper_first, remove_mako(&add_mako(start, WRAPPER)));
        assert_eq!(disarm(&with_both), add_mako(start, WRAPPER));
    }
}

#[test]
fn arming_commutes_with_a_winedlloverrides_prefix_in_both_orders() {
    for start in ["", "%command%", "-dx11", "SteamDeck=0 %command% -w"] {
        let with_wrapper = add_mako(start, WRAPPER);
        // The scaler's DLL fragment either lands in front of everything or is
        // already there; modelled as the leading assignment it is.
        let prefix = |options: &str| format!("{DLL} {options}");
        let dll_then_record = arm(&prefix(&with_wrapper));
        let record_then_dll = prefix(&arm(&with_wrapper));
        // `arm` puts its fragment right before the wrapper, after the DLL
        // fragment, whichever came first.
        assert_eq!(dll_then_record, record_then_dll, "{start:?}");
        assert!(dll_then_record.starts_with(DLL));
        assert!(dll_then_record.contains(&format!("MAKO_RECORD_FRAMES=1 {WRAPPER} %command%")));
        // Disarming leaves the DLL fragment and the wrapper untouched.
        assert_eq!(disarm(&dll_then_record), prefix(&with_wrapper));
        assert_eq!(remove_mako(&dll_then_record), prefix(&arm(start)));
    }
}

#[test]
fn disarming_never_disturbs_other_words() {
    let options =
        format!("{DLL}   FOO=\"a b\"   MAKO_RECORD_FRAMES=1   {WRAPPER}   %command%   -arg   ");
    assert_eq!(
        disarm(&options),
        format!("{DLL}   FOO=\"a b\"   {WRAPPER}   %command%   -arg")
    );
    assert_eq!(
        disarm(&arm(&format!("{DLL} FOO=1 {WRAPPER} %command% -w"))),
        format!("{DLL} FOO=1 {WRAPPER} %command% -w")
    );
    assert_eq!(disarm("MAKO_RECORD_FRAMES=1 %command%"), "");
    assert_eq!(disarm("%command% -x"), "%command% -x");
}

// ---------------------------------------------------------------------------
// Frame recording: armed games and the request file
// ---------------------------------------------------------------------------

const NOW: f64 = 1_700_000_000.0;

fn marker(sb: &Sb, name: &str, content: &str, age: f64) {
    let path = rp::captures_dir(&sb.env).join(name);
    put(&path, content.as_bytes());
    let time = UNIX_EPOCH + Duration::from_secs_f64(NOW - age);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

#[test]
fn armed_games_are_the_live_markers() {
    let sb = Sb::new();
    let captures = rp::captures_dir(&sb.env);
    assert_eq!(captures, sb.env.prefix().join("share/mako-render/captures"));
    assert!(rp::armed_games(&captures, NOW).is_empty());
    marker(
        &sb,
        "armed.4242",
        "process=game.exe\nmode=ring\nseconds=12\ndelay=2\n",
        1.0,
    );
    marker(&sb, "armed.4243", "process=other.exe\n", 4.0);
    marker(&sb, "armed.1", "process=stale.exe\n", 30.0);
    marker(&sb, "last-status", "ok", 0.0);
    let games = rp::armed_games(&captures, NOW);
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].pid, Some(4242));
    assert_eq!(games[0].process, "game.exe");
    assert_eq!(games[0].mode, RecordMode::Ring);
    assert_eq!((games[0].seconds, games[0].delay), (12.0, 2.0));
    assert_eq!(games[1].mode, RecordMode::Burst);
    assert_eq!((games[1].seconds, games[1].delay), (3.0, 5.0));
    assert!(
        captures.join("armed.1").exists(),
        "stale markers are ignored, not deleted"
    );
}

#[test]
fn a_recording_is_requested_only_from_an_armed_game() {
    let sb = Sb::new();
    assert!(matches!(
        rp::request_recording(&sb.env, NOW),
        Err(RecordingError::NotArmed)
    ));
    marker(&sb, "armed.9", "process=g\n", 40.0);
    let before = sb.snap();
    assert!(matches!(
        rp::request_recording(&sb.env, NOW),
        Err(RecordingError::NotArmed)
    ));
    assert_eq!(sb.snap(), before);

    marker(&sb, "armed.9", "process=g\n", 1.0);
    let request = rp::request_recording(&sb.env, NOW).unwrap();
    assert_eq!(request, rp::captures_dir(&sb.env).join("request"));
    assert_eq!(
        fs::read_to_string(&request).unwrap(),
        "requested=1700000000.000\n"
    );
    let leftovers: Vec<_> = fs::read_dir(rp::captures_dir(&sb.env))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let now = rp::now_unix();
    assert!(now > NOW);
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

fn install_helper(sb: &Sb) -> PathBuf {
    let helper = sb.env.prefix().join("bin/mako-diagnostics");
    put(&helper, b"#!/bin/bash\n");
    chmod(&helper, 0o755);
    helper
}

#[test]
fn locate_finds_the_installed_helper() {
    let sb = Sb::new();
    assert_eq!(diagnostics::locate(&sb.env), None);
    let helper = sb.env.prefix().join("bin/mako-diagnostics");
    put(&helper, b"#!/bin/bash\n");
    assert_eq!(diagnostics::locate(&sb.env), None, "not executable");
    chmod(&helper, 0o755);
    assert_eq!(diagnostics::locate(&sb.env), Some(helper));
    let sb = Sb::new();
    let system = sb.env.root.join("usr/bin/mako-diagnostics");
    put(&system, b"#!/bin/bash\n");
    chmod(&system, 0o755);
    assert_eq!(diagnostics::locate(&sb.env), Some(system));
}

#[test]
fn run_invokes_the_helper_with_the_documented_arguments_and_a_timeout() {
    let sb = Sb::new();
    let helper = install_helper(&sb);
    let out_dir = sb._tmp.path().join("out");
    let calls = Calls::default();
    let runner = scripted(&calls, |_| {
        out(
            0,
            "MAKO Renderer: render layer active\n\nMAKO Renderer: x failed: y\n",
            "MAKO Renderer diagnostics source: /home/u/.config/mako-render/present-diagnostics.log\n",
        )
    });
    let report = diagnostics::run(&sb.env, &runner, &out_dir).unwrap();
    let calls = calls.borrow().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].argv,
        [
            helper.to_str().unwrap(),
            "--session",
            "latest",
            "--lines",
            "5000",
            "all"
        ]
    );
    assert_eq!(calls[0].timeout, HELPER_TIMEOUT);
    assert!(calls[0].env.is_empty(), "no environment is passed on");
    assert_eq!(report.archive_or_file, out_dir.join("mako-diagnostics.txt"));
    let text = fs::read_to_string(&report.archive_or_file).unwrap();
    assert!(text.starts_with("MAKO Renderer: render layer active"));
    assert!(text.contains("diagnostics source:"));
    assert_eq!(
        report.summary,
        vec![
            Finding::LogSource {
                path: "/home/u/.config/mako-render/present-diagnostics.log".into()
            },
            Finding::ReportLines { count: 2 },
        ]
    );
}

#[test]
fn run_with_passes_every_option_and_keeps_an_older_report() {
    let sb = Sb::new();
    let helper = install_helper(&sb);
    let out_dir = sb._tmp.path().join("out");
    put(&out_dir.join("mako-diagnostics.txt"), b"older");
    let options = DiagnosticsOptions {
        presets: vec![Preset::Hdr, Preset::Errors],
        session: Session::PreviousTwo,
        lines: std::num::NonZeroU32::new(200).unwrap(),
        log: Some("/tmp/my log.txt".into()),
    };
    assert_eq!(
        options.argv(&helper),
        [
            helper.to_str().unwrap(),
            "--log",
            "/tmp/my log.txt",
            "--session",
            "previous-two",
            "--lines",
            "200",
            "hdr",
            "errors"
        ]
    );
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "line\n", ""));
    let report = diagnostics::run_with(&sb.env, &runner, &out_dir, &options).unwrap();
    assert_eq!(calls.borrow()[0].argv.len(), 9);
    assert_eq!(report.summary, vec![Finding::ReportLines { count: 1 }]);
    assert_eq!(
        fs::read(out_dir.join("mako-diagnostics.txt.fgsa.bak")).unwrap(),
        b"older"
    );
}

#[test]
fn run_reports_a_missing_log_and_helper_failures() {
    let sb = Sb::new();
    let out_dir = sb._tmp.path().join("out");
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(0, "", ""));
    assert!(matches!(
        diagnostics::run(&sb.env, &runner, &out_dir),
        Err(DiagnosticsError::HelperMissing)
    ));
    assert!(calls.borrow().is_empty());
    assert!(!out_dir.exists());

    install_helper(&sb);
    let no_log = scripted(&calls, |_| out(1, "", "Diagnostics log not found: /x\n"));
    let report = diagnostics::run(&sb.env, &no_log, &out_dir).unwrap();
    assert_eq!(report.summary, vec![Finding::NoLogFound]);
    assert!(
        fs::read_to_string(&report.archive_or_file)
            .unwrap()
            .contains("not found")
    );

    fs::remove_dir_all(&out_dir).unwrap();
    let bad = scripted(&calls, |_| {
        out(2, "", "--lines must be a positive integer\n")
    });
    assert!(matches!(
        diagnostics::run(&sb.env, &bad, &out_dir),
        Err(DiagnosticsError::HelperFailed { code: Some(2), stderr }) if stderr.contains("--lines")
    ));
    let timeout = scripted(&calls, |_| Err(HostError::Timeout));
    assert!(matches!(
        diagnostics::run(&sb.env, &timeout, &out_dir),
        Err(DiagnosticsError::TimedOut)
    ));
    let killed = scripted(&calls, |_| {
        Ok(CommandOutput {
            code: None,
            stdout: String::new(),
            stderr: String::new(),
        })
    });
    assert!(matches!(
        diagnostics::run(&sb.env, &killed, &out_dir),
        Err(DiagnosticsError::HelperFailed { code: None, .. })
    ));
    assert!(!out_dir.exists(), "failures write no report");
}

fn gpu_tree(sb: &Sb) {
    let device = sb.env.root.join("sys/class/drm/card0/device");
    put(&device.join("vendor"), b"0x1002\n");
    put(&device.join("device"), b"0x744c\n");
}

#[test]
fn collect_basic_reports_what_the_project_detects() {
    let sb = Sb::new();
    let prefix = sb.env.prefix();
    // A native install with a layer manifest whose library exists.
    put(&prefix.join("lib/libmako-render.so"), b"x");
    put(
        &prefix.join("share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        br#"{"file_format_version":"1.2.0","layer":{"name":"VK_LAYER_MAKO_render","library_path":"../../../../lib/libmako-render.so"}}"#,
    );
    let cli = prefix.join("bin/mako-cli");
    put(&cli, b"#!/bin/sh\n");
    chmod(&cli, 0o755);
    gpu_tree(&sb);
    put(&sb.env.root.join("usr/lib/libvulkan.so.1"), b"x");

    let calls = Calls::default();
    let runner = scripted(&calls, |spec| {
        if spec.argv[0] == "pacman" {
            return out(1, "", "error: package not found");
        }
        out(0, "", "Configuration valid")
    });
    let report = diagnostics::collect_basic(&sb.env, &runner);
    let findings = &report.findings;

    assert_eq!(
        findings[0],
        Finding::Architecture {
            arch: HostArch::X86_64
        }
    );
    assert!(findings.iter().any(|f| matches!(
        f,
        Finding::NativeInstall {
            complete: false,
            managed: false,
            ..
        }
    )));
    assert!(findings.iter().any(|f| matches!(
        f,
        Finding::LayerManifest { name, private: true, library_exists: true, .. } if name == "VK_LAYER_MAKO_render"
    )));
    assert!(findings.contains(&Finding::Config {
        check: ConfigCheck::Valid
    }));
    assert!(findings.iter().any(|f| matches!(
        f,
        Finding::Gpu {
            vendor: Vendor::Amd,
            device_id: 0x744c,
            ..
        }
    )));
    assert!(findings.contains(&Finding::VulkanLoader { found: true }));
    assert!(findings.contains(&Finding::DiagnosticsHelper { installed: false }));
    assert!(!findings.contains(&Finding::NotInstalled));

    // The only programs run: pacman (install detection) and the validator.
    let calls = calls.borrow().clone();
    let validate: Vec<_> = calls
        .iter()
        .filter(|c| c.argv.get(1).map(String::as_str) == Some("validate"))
        .collect();
    assert_eq!(validate.len(), 1);
    assert_eq!(
        validate[0].argv,
        [
            cli.to_str().unwrap(),
            "validate",
            "-c",
            sb.conf().to_str().unwrap()
        ]
    );
    assert!(
        calls
            .iter()
            .all(|c| c.argv[0] == "pacman" || c.argv[1] == "validate")
    );
}

#[test]
fn collect_basic_on_a_bare_machine_still_reports() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let env = MakoEnv {
        config_home: home.join(".config"),
        home,
        root: tmp.path().join("root"),
        host_arch: HostArch::Aarch64,
        installer_timeout: Duration::from_secs(1),
    };
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(1, "", ""));
    let report = diagnostics::collect_basic(&env, &runner);
    assert_eq!(
        report.findings,
        vec![
            Finding::Architecture {
                arch: HostArch::Aarch64
            },
            Finding::NotInstalled,
            Finding::ActiveLayerOwner { owner: None },
            Finding::Config {
                check: ConfigCheck::Missing
            },
            Finding::NoGpu,
            Finding::VulkanLoader { found: false },
            Finding::DiagnosticsHelper { installed: false },
        ]
    );
}

#[test]
fn collect_basic_reports_rejected_and_unrunnable_validation() {
    let sb = Sb::new();
    let find_config = |report: &diagnostics::BasicReport| {
        report.findings.iter().find_map(|f| match f {
            Finding::Config { check } => Some(check.clone()),
            _ => None,
        })
    };
    // No CLI installed.
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(1, "", ""));
    assert_eq!(
        find_config(&diagnostics::collect_basic(&sb.env, &runner)),
        Some(ConfigCheck::ValidatorUnavailable)
    );
    let cli = sb.env.prefix().join("bin/mako-cli");
    put(&cli, b"#!/bin/sh\n");
    chmod(&cli, 0o755);
    let rejecting = scripted(&calls, |spec| {
        if spec.argv[0] == "pacman" {
            return out(1, "", "");
        }
        out(1, "", "Configuration validation failed: bad range\n")
    });
    assert_eq!(
        find_config(&diagnostics::collect_basic(&sb.env, &rejecting)),
        Some(ConfigCheck::Rejected {
            output: "Configuration validation failed: bad range".into()
        })
    );
    let broken = scripted(&calls, |spec| {
        if spec.argv[0] == "pacman" {
            return out(1, "", "");
        }
        Err(HostError::Timeout)
    });
    assert_eq!(
        find_config(&diagnostics::collect_basic(&sb.env, &broken)),
        Some(ConfigCheck::ValidatorFailed)
    );
}

#[test]
fn the_basic_report_holds_no_environment_or_foreign_data() {
    // Whatever the machine's environment holds, nothing of it can reach the
    // findings: they are built only from the values asserted above. This
    // pins the shape: every finding is one of the documented variants and
    // the strings in them are MAKO layer names, GPU names, versions and the
    // validator's message.
    let sb = Sb::new();
    gpu_tree(&sb);
    put(
        &sb.env.root.join("sys/class/drm/card0/device/product_name"),
        b"ignored",
    );
    let calls = Calls::default();
    let runner = scripted(&calls, |_| out(1, "", ""));
    let report = diagnostics::collect_basic(&sb.env, &runner);
    let text = format!("{report:?}");
    assert!(
        !text.contains(sb.home().to_str().unwrap()),
        "no home paths: {text}"
    );
    assert!(!text.contains("PATH="));
}
