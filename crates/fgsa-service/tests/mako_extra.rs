#![allow(clippy::unwrap_used)]
//! MAKO's extra features through the service: vkBasalt shaders, Flatpak apps, Remote Play, frame
//! recording (read-only), diagnostics and Lossless Scaling.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::config::MakoConfigError;
use fgsa_mako::diagnostics::DiagnosticsError;
use fgsa_mako::flatpak::{EXTENSION_ID, FlatpakError};
use fgsa_mako::install::{CommandSpec, Runner};
use fgsa_mako::remote_play::RemotePlayError;
use fgsa_mako::shader_params::ParamError;
use fgsa_mako::shaders::ShaderError;
use fgsa_service::games::GameId;
use fgsa_service::launch_apply::SystemActions;
use fgsa_service::mako_extra::{
    DiagnosticConfigCheck, DiagnosticFinding, DiagnosticsSource, FlatpakExtensionState,
    FlatpakOverrideState, FlatpakProgress, MakoExtraError, RecordingMode, RemotePlayDisabled,
    RemotePlayReapplied, ShaderParamKind, UnsupportedFeature, flatpak_records, remote_play_record,
};
use fgsa_service::mako_ops::MakoBackends;
use fgsa_service::{Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::launchers::{FakeHeroic, HeroicGame, HeroicStore, heroic_native_root};
use fgsa_testkit::steam::{AppInfoEntry, FakeSteam, GameSpec};
use fgsa_testkit::{TestDir, mkdir, sha256_file, write};
use fgsa_updater::fetch::FetchError;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};

const USER: u32 = 42;
const WITCHER: u32 = 292030;
const BASIC_CONF: &str = "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\nflow_scale = 0.75\n";
const STEAM_APP: &str = "com.valvesoftware.Steam";
const OTHER_APP: &str = "org.gimp.GIMP";

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

/// A scripted `flatpak` (state of extensions and overrides) and other programs.
#[derive(Default)]
struct Sim {
    state: Mutex<SimState>,
}

#[derive(Default)]
struct SimState {
    missing: bool,
    extensions: BTreeSet<String>,
    /// Bundle files that existed when `flatpak install` ran.
    bundles_seen: Vec<bool>,
    filesystems: BTreeMap<String, String>,
    env: BTreeMap<String, String>,
    unset: BTreeSet<String>,
    calls: Vec<Vec<String>>,
    helper_code: i32,
}

impl Sim {
    fn with<R>(&self, change: impl FnOnce(&mut SimState) -> R) -> R {
        change(&mut self.state.lock().unwrap())
    }

    fn flatpak_calls(&self) -> Vec<Vec<String>> {
        self.with(|s| {
            s.calls
                .iter()
                .filter(|c| c[0] == "flatpak")
                .cloned()
                .collect()
        })
    }
}

fn reply(code: i32, stdout: &str, stderr: &str) -> Result<CommandOutput, HostError> {
    Ok(CommandOutput {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

impl SimState {
    fn flatpak(&mut self, args: &[&str]) -> Result<CommandOutput, HostError> {
        if self.missing {
            return reply(127, "", "not found");
        }
        match args {
            ["--version"] => reply(0, "Flatpak 1.16\n", ""),
            ["list", ..] => reply(
                0,
                &format!(
                    "Steam\t{STEAM_APP}\tstable\tx86_64\torg.freedesktop.Platform/x86_64/24.08\tuser\n\
                     GIMP\t{OTHER_APP}\tstable\tx86_64\torg.freedesktop.Platform/x86_64/24.08\tsystem\n"
                ),
                "",
            ),
            ["info", "--show-runtime", _] => {
                reply(0, "org.freedesktop.Platform/x86_64/24.08\n", "")
            }
            ["info", "--user", reference] => {
                let branch = reference.rsplit('/').next().unwrap();
                reply(i32::from(!self.extensions.contains(branch)), "", "")
            }
            ["install", rest @ ..] => {
                let bundle = rest.last().unwrap();
                self.bundles_seen.push(Path::new(bundle).is_file());
                let name = Path::new(bundle).file_name().unwrap().to_string_lossy();
                let branch = name
                    .strip_suffix(".flatpak")
                    .and_then(|n| n.rsplit('-').next())
                    .unwrap()
                    .to_string();
                self.extensions.insert(branch);
                reply(0, "", "")
            }
            ["override", "--user", "--show", _] => {
                let filesystems: String = self
                    .filesystems
                    .iter()
                    .map(|(path, mode)| format!("{path}:{mode};"))
                    .collect();
                let unset: String = self.unset.iter().map(|n| format!("{n};")).collect();
                let env: String = self.env.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
                reply(
                    0,
                    &format!(
                        "[Context]\nfilesystems={filesystems}\nunset-environment={unset}\n\n[Environment]\n{env}"
                    ),
                    "",
                )
            }
            ["override", "--user", arg, _] => {
                if let Some(rest) = arg.strip_prefix("--filesystem=") {
                    let (path, mode) = rest.rsplit_once(':').unwrap();
                    self.filesystems.insert(path.into(), mode.into());
                } else if let Some(path) = arg.strip_prefix("--nofilesystem=") {
                    self.filesystems.remove(path);
                } else if let Some(rest) = arg.strip_prefix("--env=") {
                    let (name, value) = rest.split_once('=').unwrap();
                    self.unset.remove(name);
                    self.env.insert(name.into(), value.into());
                } else if let Some(name) = arg.strip_prefix("--unset-env=") {
                    self.env.remove(name);
                    self.unset.insert(name.into());
                }
                reply(0, "", "")
            }
            other => panic!("unexpected flatpak call {other:?}"),
        }
    }
}

impl Runner for Sim {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(spec.argv.clone());
        let program = spec.argv[0].as_str();
        if program == "flatpak" {
            let args: Vec<&str> = spec.argv[1..].iter().map(String::as_str).collect();
            return state.flatpak(&args);
        }
        if program.ends_with("mako-diagnostics") {
            return match state.helper_code {
                0 => reply(
                    0,
                    "line one\nline two\n",
                    "MAKO Renderer diagnostics source: /tmp/mako.log\n",
                ),
                code => reply(code, "", "helper broke"),
            };
        }
        if program == "pacman" {
            return reply(1, "", "no such package");
        }
        reply(0, "", "")
    }
}

struct Fx {
    dir: TestDir,
    env: ServiceEnv,
    sim: Arc<Sim>,
    reject: Arc<AtomicBool>,
    downloads: Arc<AtomicUsize>,
    bundle: Arc<Mutex<Vec<u8>>>,
}

impl Fx {
    fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        Self {
            dir,
            env,
            sim: Arc::default(),
            reject: Arc::default(),
            downloads: Arc::default(),
            bundle: Arc::default(),
        }
    }

    fn home(&self) -> &Path {
        &self.env.home
    }

    fn steam_root(&self) -> PathBuf {
        self.home().join(".local/share/Steam")
    }

    fn mako_dir(&self) -> PathBuf {
        self.home().join(".config/mako-render")
    }

    fn conf(&self) -> PathBuf {
        self.mako_dir().join("conf.toml")
    }

    fn executable(&self, path: &Path) {
        write(path, "#!/bin/sh\n");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// MAKO installed for the home folder: `mako-launch` and `mako-cli`, `conf.toml` as given.
    fn mako(&self, conf: &str) {
        self.executable(&self.home().join(".local/bin/mako-launch"));
        self.executable(&self.home().join(".local/bin/mako-cli"));
        write(self.conf(), conf);
    }

    /// The Arch package at `version`, for the version detection.
    fn system_package(&self, version: &str) {
        write(
            self.env
                .root
                .join("usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt"),
            format!("{version}\n"),
        );
        write(self.env.root.join("usr/bin/mako-launch"), "#!/bin/sh\n");
    }

    fn witcher_with(&self, options: &str) {
        let mut steam = FakeSteam::new(self.steam_root());
        steam.add_game(
            GameSpec::new(WITCHER, "Witcher")
                .exe("bin/x64_dx12/witcher3.exe")
                .padding(9_000_000)
                .file("redprelauncher.exe", b"MZ".to_vec()),
        );
        steam.appinfo(
            AppInfoEntry::new(WITCHER, "The Witcher 3", "Game")
                .install_dir("Witcher")
                .launch("redprelauncher.exe", Some("windows")),
        );
        steam.launch_option(USER, WITCHER, options);
        steam.build();
    }

    fn witcher(&self) {
        self.witcher_with("FOO=1 %command%");
    }

    fn backends(&self) -> MakoBackends {
        let reject = self.reject.clone();
        let downloads = self.downloads.clone();
        let bundle = self.bundle.clone();
        MakoBackends {
            installer: self.sim.clone(),
            validator: Arc::new(move |_: &[String]| -> Result<CommandOutput, HostError> {
                let failed = reject.load(Ordering::SeqCst);
                reply(
                    i32::from(failed),
                    "",
                    if failed { "unsupported" } else { "" },
                )
            }),
            opener: Arc::new(move |_: &str| -> Result<Box<dyn Read>, FetchError> {
                downloads.fetch_add(1, Ordering::SeqCst);
                let bytes = bundle.lock().unwrap().clone();
                if bytes.is_empty() {
                    return Err(FetchError::Http("offline".into()));
                }
                Ok(Box::new(Cursor::new(bytes)))
            }),
        }
    }

    fn service(&self) -> Service {
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(Arc::new(Quiet));
        service.set_mako_backends(self.backends());
        service.scan().unwrap();
        service
    }

    /// A managed Witcher: installed MAKO, an enabled game.
    fn managed(&self) -> Service {
        self.witcher();
        self.mako(BASIC_CONF);
        let mut service = self.service();
        service.mako_enable(&witcher()).unwrap();
        service
    }

    fn downloads(&self) -> usize {
        self.downloads.load(Ordering::SeqCst)
    }

    /// Builds the Flatpak bundle archive the opener serves; returns the manifest component.
    fn flatpak_component(&self, version: &str) -> ComponentEntry {
        let work = self.dir.join("bundle-work");
        for branch in ["23.08", "24.08", "25.08", "26.08"] {
            write(
                work.join(format!("{EXTENSION_ID}-{branch}.flatpak")),
                format!("bundle {branch}"),
            );
        }
        let archive = self.dir.join("flatpaks.tar.xz");
        let status = Command::new("tar")
            .arg("-cJf")
            .arg(&archive)
            .arg("-C")
            .arg(&work)
            .arg(".")
            .status()
            .unwrap();
        assert!(status.success());
        *self.bundle.lock().unwrap() = fs::read(&archive).unwrap();
        ComponentEntry {
            version: version.into(),
            supported: None,
            notes: None,
            experimental: false,
            assets: vec![Asset {
                name: "MAKO-Renderer-flatpaks.tar.xz".into(),
                url: "https://example.invalid/flatpaks.tar.xz".into(),
                sha256: sha256_file(&archive),
                size: fs::metadata(&archive).unwrap().len(),
                archive: ArchiveKind::TarXz,
                members: Vec::new(),
                when: Some(BTreeMap::from([(
                    "kind".to_string(),
                    "flatpak".to_string(),
                )])),
            }],
        }
    }
}

struct Quiet;

impl SystemActions for Quiet {
    fn cef_available(&self) -> bool {
        false
    }

    fn cef_get_launch_options(&self, _: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        Ok(BTreeMap::new())
    }

    fn cef_set_launch_options(&self, app_id: u32, _: &str) -> Result<(), CefError> {
        Err(CefError::Mismatch { app_id })
    }

    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        Ok(false)
    }

    fn start_steam(&self) -> Result<(), ClientError> {
        Ok(())
    }

    fn launch_steam_game(&self, _: u64) -> Result<(), ClientError> {
        Ok(())
    }

    fn spawn(&self, _: &[String]) -> Result<(), HostError> {
        Ok(())
    }
}

fn witcher() -> GameId {
    GameId::steam(WITCHER)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Shaders
// ---------------------------------------------------------------------------------------------

fn shader_conf(fx: &Fx) -> PathBuf {
    fx.mako_dir().join("vkbasalt/steam-292030.conf")
}

fn ids(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_string()).collect()
}

#[test]
fn shaders_are_refused_for_an_unmanaged_or_unknown_game() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let service = fx.service();
    assert!(matches!(
        service.mako_shaders(&witcher()),
        Err(MakoExtraError::NotManaged(_))
    ));
    assert!(matches!(
        service.mako_set_shaders(&witcher(), &ids(&["vibrance"])),
        Err(MakoExtraError::NotManaged(_))
    ));
    assert!(matches!(
        service.mako_set_shader_params(&witcher(), &BTreeMap::new()),
        Err(MakoExtraError::NotManaged(_))
    ));
    assert!(matches!(
        service.mako_shaders(&GameId::steam(1)),
        Err(MakoExtraError::UnknownGame(_))
    ));
    assert!(!shader_conf(&fx).exists());
    assert!(!fx.home().join(".local/share/mako-render").exists());
}

#[test]
fn the_catalogue_lists_every_shader_with_its_parameters() {
    let fx = Fx::new();
    let service = fx.managed();
    let shaders = service.mako_shaders(&witcher()).unwrap();
    assert!(shaders.available);
    assert_eq!(shaders.catalogue.len(), 20);
    assert!(shaders.enabled.is_empty() && shaders.values.is_empty());
    assert_eq!(shaders.conf_path, Some(shader_conf(&fx)));
    let deband = shaders.catalogue.iter().find(|s| s.id == "deband").unwrap();
    assert!(deband.built_in && deband.parameters.is_empty());
    let vibrance = shaders
        .catalogue
        .iter()
        .find(|s| s.id == "vibrance")
        .unwrap();
    assert!(!vibrance.built_in && !vibrance.parameters.is_empty());
    assert_eq!(vibrance.label_key, "shader.vibrance.label");
    let param = &vibrance.parameters[0];
    assert!(param.key.starts_with("makoShader_"));
    assert!(matches!(param.kind, ShaderParamKind::Float { .. }));
    assert!(param.label_key.starts_with("shader.vibrance.param."));
}

#[test]
fn shaders_enable_reorder_and_disable_in_the_games_own_profile() {
    let fx = Fx::new();
    let service = fx.managed();
    // The default profile's vkBasalt file is not this game's and stays as it is.
    let default_file = fx.home().join(".config/vkBasalt/vkBasalt.conf");
    write(&default_file, "effects = cas\n");

    let first = service
        .mako_set_shaders(&witcher(), &ids(&["vibrance", "clarity"]))
        .unwrap();
    assert_eq!(first.enabled, ["vibrance", "clarity"]);
    let dir = fx.home().join(".local/share/mako-render/vkbasalt-shaders");
    assert!(dir.join("Vibrance.fx").is_file() && dir.join("ReShade.fxh").is_file());
    let text = read(&shader_conf(&fx));
    assert!(
        text.contains("effects = makoVibrance:makoClarity"),
        "{text}"
    );
    assert!(text.contains(&format!("\"{}\"", dir.join("Vibrance.fx").display())));

    // Reordering writes the new order; installing again leaves the files alone.
    let stamp = fs::metadata(dir.join("Vibrance.fx"))
        .unwrap()
        .modified()
        .unwrap();
    let second = service
        .mako_set_shaders(&witcher(), &ids(&["clarity", "vibrance"]))
        .unwrap();
    assert_eq!(second.enabled, ["clarity", "vibrance"]);
    assert_eq!(
        fs::metadata(dir.join("Vibrance.fx"))
            .unwrap()
            .modified()
            .unwrap(),
        stamp
    );
    assert_eq!(
        service.mako_shaders(&witcher()).unwrap().enabled,
        ["clarity", "vibrance"]
    );

    // A bad id writes nothing.
    let before = read(&shader_conf(&fx));
    assert!(matches!(
        service.mako_set_shaders(&witcher(), &ids(&["clarity", "nope"])),
        Err(MakoExtraError::Shaders(ShaderError::UnknownShader(_)))
    ));
    assert!(matches!(
        service.mako_set_shaders(&witcher(), &ids(&["clarity", "clarity"])),
        Err(MakoExtraError::Shaders(ShaderError::DuplicateShader(_)))
    ));
    assert_eq!(read(&shader_conf(&fx)), before);

    assert!(
        service
            .mako_set_shaders(&witcher(), &[])
            .unwrap()
            .enabled
            .is_empty()
    );
    assert_eq!(read(&default_file), "effects = cas\n");
}

#[test]
fn shader_parameters_are_written_validated_and_reset() {
    let fx = Fx::new();
    let service = fx.managed();
    service
        .mako_set_shaders(&witcher(), &ids(&["vibrance"]))
        .unwrap();
    let shaders = service.mako_shaders(&witcher()).unwrap();
    let vibrance = shaders
        .catalogue
        .iter()
        .find(|s| s.id == "vibrance")
        .unwrap();
    let param = &vibrance.parameters[0];
    let ShaderParamKind::Float { min, max, .. } = param.kind else {
        panic!("a float parameter was expected");
    };
    let value = (min + max) / 2.0;

    let changed = service
        .mako_set_shader_params(
            &witcher(),
            &BTreeMap::from([(param.key.clone(), Some(value))]),
        )
        .unwrap();
    assert!(changed.values.contains_key(&param.key));
    assert_eq!(changed.enabled, ["vibrance"]);
    let text = read(&shader_conf(&fx));
    assert!(text.contains(&param.key), "{text}");

    // Unknown keys and out-of-range values are rejected and nothing is written.
    assert!(matches!(
        service.mako_set_shader_params(
            &witcher(),
            &BTreeMap::from([("makoShader_zz".to_string(), Some(1.0))])
        ),
        Err(MakoExtraError::Params(ParamError::UnknownKey(_)))
    ));
    assert!(
        service
            .mako_set_shader_params(
                &witcher(),
                &BTreeMap::from([(param.key.clone(), Some(max + 1000.0))])
            )
            .is_err()
    );
    assert_eq!(read(&shader_conf(&fx)), text);

    // `None` puts the default back.
    let reset = service
        .mako_set_shader_params(&witcher(), &BTreeMap::from([(param.key.clone(), None)]))
        .unwrap();
    assert!(reset.values.contains_key(&param.key));
}

// ---------------------------------------------------------------------------------------------
// Flatpak
// ---------------------------------------------------------------------------------------------

fn app<'a>(
    dto: &'a fgsa_service::mako_extra::FlatpakDto,
    id: &str,
) -> &'a fgsa_service::mako_extra::FlatpakAppDto {
    dto.apps.iter().find(|a| a.app_id == id).unwrap()
}

fn flatpak_service(fx: &Fx) -> Service {
    fx.witcher();
    fx.mako(BASIC_CONF);
    fx.system_package("5.0.0");
    let mut service = fx.service();
    service.set_mako_component(Some(fx.flatpak_component("5.0.0")));
    service
}

#[test]
fn flatpak_status_lists_apps_and_checks_the_supported_ones() {
    let fx = Fx::new();
    let service = flatpak_service(&fx);
    let status = service.flatpak_status();
    assert!(status.flatpak_available);
    assert_eq!(status.apps.len(), 2);
    let steam = app(&status, STEAM_APP);
    assert!(steam.relevant && !steam.applied_by_us);
    assert_eq!(steam.extension, FlatpakExtensionState::NotInstalled);
    assert_eq!(steam.overrides, FlatpakOverrideState::Absent);
    let other = app(&status, OTHER_APP);
    assert!(!other.relevant);
    assert_eq!(other.extension, FlatpakExtensionState::NotChecked);
    assert_eq!(other.overrides, FlatpakOverrideState::NotChecked);

    fx.sim.with(|s| s.missing = true);
    let gone = service.flatpak_status();
    assert!(!gone.flatpak_available && gone.apps.is_empty());
}

#[test]
fn flatpak_setup_installs_the_extension_applies_overrides_and_undo_removes_only_those() {
    let fx = Fx::new();
    let mut service = flatpak_service(&fx);
    // What the user had before stays.
    fx.sim.with(|s| {
        s.filesystems.insert("/games".into(), "rw".into());
        s.env.insert("FOO".into(), "bar".into());
    });

    let mut progress = Vec::new();
    let report = service
        .flatpak_setup(STEAM_APP, &mut |p| progress.push(p))
        .unwrap();
    assert_eq!(report.branch, "24.08");
    assert!(!report.extension_reinstalled);
    assert_eq!(report.filesystem_added, 5);
    assert!(report.environment_added > 0);
    assert!(matches!(
        progress.first(),
        Some(FlatpakProgress::Downloading { .. })
    ));
    assert!(progress.contains(&FlatpakProgress::InstallingExtension));
    assert_eq!(progress.last(), Some(&FlatpakProgress::ApplyingOverrides));
    assert_eq!(fx.downloads(), 1);
    // The bundle was on disk when Flatpak installed it, and the staging folder is gone.
    assert_eq!(fx.sim.with(|s| s.bundles_seen.clone()), [true]);
    assert!(!service.data_dir().join("mako-flatpak-staging").exists());

    let status = service.flatpak_status();
    let steam = app(&status, STEAM_APP);
    assert_eq!(
        steam.extension,
        FlatpakExtensionState::Installed {
            version: "24.08".into()
        }
    );
    assert_eq!(steam.overrides, FlatpakOverrideState::Complete);
    assert!(steam.applied_by_us);

    // The record is part of the state file and survives a reload.
    let reopened = Service::open(fx.env.clone()).unwrap();
    let records = flatpak_records(reopened.state());
    assert_eq!(records.len(), 1);
    assert_eq!(records[STEAM_APP].filesystem.len(), 5);
    assert!(reopened.state().extra.contains_key("mako_flatpak"));
    drop(reopened);

    // A second setup adds nothing, downloads nothing and keeps the record whole.
    let again = service.flatpak_setup(STEAM_APP, &mut |_| {}).unwrap();
    assert!(again.extension_reinstalled);
    assert_eq!((again.filesystem_added, again.environment_added), (0, 0));
    assert_eq!(fx.downloads(), 1);
    assert_eq!(
        flatpak_records(service.state())[STEAM_APP].filesystem.len(),
        5
    );

    // Undo works from the reloaded state and removes only what was recorded.
    let mut service = Service::open(fx.env.clone()).unwrap();
    service.set_mako_backends(fx.backends());
    let undone = service.flatpak_undo(STEAM_APP).unwrap();
    assert_eq!(undone.filesystem_removed, 5);
    assert!(undone.extension_left_installed);
    fx.sim.with(|s| {
        assert_eq!(
            s.filesystems,
            BTreeMap::from([("/games".into(), "rw".into())])
        );
        assert_eq!(s.env.get("FOO").map(String::as_str), Some("bar"));
        assert!(
            s.extensions.contains("24.08"),
            "the extension stays installed"
        );
    });
    assert!(
        fx.sim
            .flatpak_calls()
            .iter()
            .all(|c| !c.contains(&"--reset".to_string()))
    );
    assert!(flatpak_records(service.state()).is_empty());
    assert!(!service.state().extra.contains_key("mako_flatpak"));
    assert!(matches!(
        service.flatpak_undo(STEAM_APP),
        Err(MakoExtraError::NoFlatpakRecord(_))
    ));
}

#[test]
fn flatpak_setup_refuses_before_downloading_anything() {
    let fx = Fx::new();
    let mut service = flatpak_service(&fx);
    assert!(matches!(
        service.flatpak_setup("org.nope.App", &mut |_| {}),
        Err(MakoExtraError::UnknownFlatpakApp(_))
    ));
    service.set_mako_component(None);
    assert!(matches!(
        service.flatpak_setup(STEAM_APP, &mut |_| {}),
        Err(MakoExtraError::NoManifestComponent)
    ));
    // The manifest pins another release than the installed renderer.
    service.set_mako_component(Some(fx.flatpak_component("5.1.0")));
    assert!(matches!(
        service.flatpak_setup(STEAM_APP, &mut |_| {}),
        Err(MakoExtraError::NoMatchingFlatpakBundle { .. })
    ));
    fx.sim.with(|s| s.missing = true);
    service.set_mako_component(Some(fx.flatpak_component("5.0.0")));
    assert!(matches!(
        service.flatpak_setup(STEAM_APP, &mut |_| {}),
        Err(MakoExtraError::Flatpak(FlatpakError::FlatpakMissing))
    ));
    assert_eq!(fx.downloads(), 0);
    assert!(flatpak_records(service.state()).is_empty());
    assert!(
        fx.sim
            .with(|s| s.extensions.is_empty() && s.filesystems.is_empty())
    );
}

#[test]
fn flatpak_setup_without_an_installed_renderer_is_refused() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let mut service = fx.service();
    service.set_mako_component(Some(fx.flatpak_component("5.0.0")));
    assert!(matches!(
        service.flatpak_setup(STEAM_APP, &mut |_| {}),
        Err(MakoExtraError::MakoNotInstalled)
    ));
    assert_eq!(fx.downloads(), 0);
}

// ---------------------------------------------------------------------------------------------
// Remote Play
// ---------------------------------------------------------------------------------------------

const TEMPLATE: &str = "#!/usr/bin/python3\n\
# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3\n\
def main():\n\
    home = Path('__MAKO_USER_HOME__')\n\
    paths = dict(\n\
        config=Path('__MAKO_CONFIG_PATH__'),\n\
        runner=Path('__MAKO_RUNNER_PATH__'),\n\
        sdr_helper=Path('__MAKO_SDR_HELPER_PATH__'),\n\
    )\n";

fn elf_header() -> Vec<u8> {
    let mut v = vec![0u8; 64];
    v[..6].copy_from_slice(b"\x7fELF\x02\x01");
    v
}

fn client_elf() -> Vec<u8> {
    let mut v = elf_header();
    v[18] = 0x3e;
    v.extend_from_slice(b"steam original streaming client");
    v
}

fn sdr_helper() -> Vec<u8> {
    let mut v = elf_header();
    v[16..20].copy_from_slice(b"\x03\0\x3e\0");
    v.extend_from_slice(b"MAKO_REMOTE_PLAY_SDR_HELPER_V1");
    v
}

fn client(fx: &Fx) -> PathBuf {
    fx.steam_root().join("ubuntu12_64/streaming_client")
}

/// A native MAKO install that Remote Play can be set up for, and Steam's streaming client.
fn remote_play_machine(fx: &Fx) {
    let prefix = fx.home().join(".local");
    fx.executable(&prefix.join("bin/mako-launch"));
    write(
        prefix.join("share/mako-render/mako_remote_play/libmako-remote-play-sdr.so"),
        sdr_helper(),
    );
    write(
        prefix.join("share/mako-render/mako_remote_play/remote_play_launch.py"),
        TEMPLATE,
    );
    write(client(fx), client_elf());
    fs::set_permissions(client(fx), fs::Permissions::from_mode(0o755)).unwrap();
    write(
        fx.conf(),
        "version = 2\ncurrent_profile = \"mako\"\n\n[[profile]]\nname = \"mako\"\n",
    );
}

#[test]
fn remote_play_enable_and_disable_round_trip_through_the_stored_record() {
    let fx = Fx::new();
    remote_play_machine(&fx);
    let mut service = fx.service();
    let original = fs::read(client(&fx)).unwrap();

    let before = service.remote_play_status();
    assert!(!before.installed && before.available && !before.recorded);
    assert_eq!(before.unsupported, None);

    let enabled = service.remote_play_enable().unwrap();
    assert_eq!(enabled.client, client(&fx));
    let status = service.remote_play_status();
    assert!(status.installed && status.managed && status.recorded);
    assert_ne!(fs::read(client(&fx)).unwrap(), original);
    assert!(remote_play_record(service.state()).is_some());
    assert!(service.state().extra.contains_key("mako_remote_play"));

    // Enabling twice is refused and leaves the record alone.
    assert!(matches!(
        service.remote_play_enable(),
        Err(MakoExtraError::RemotePlay(RemotePlayError::AlreadyEnabled))
    ));
    assert!(remote_play_record(service.state()).is_some());

    // The record survives a reload and disables exactly what was set up.
    let mut service = Service::open(fx.env.clone()).unwrap();
    service.set_mako_backends(fx.backends());
    assert!(service.remote_play_status().recorded);
    assert_eq!(
        service.remote_play_disable().unwrap(),
        RemotePlayDisabled::Restored
    );
    assert_eq!(fs::read(client(&fx)).unwrap(), original);
    assert!(remote_play_record(service.state()).is_none());
    assert!(!service.remote_play_status().installed);
    assert!(matches!(
        service.remote_play_disable(),
        Err(MakoExtraError::NoRemotePlayRecord)
    ));
}

fn newer_client(fx: &Fx) -> PathBuf {
    fx.steam_root().join("steamrt64/streaming_client")
}

/// MAKO 5.5's core in the install: the newer client and the reapply are in use.
fn mako_55_renderer(fx: &Fx) {
    write(
        fx.home()
            .join(".local/share/mako-render/mako_remote_play/remote_play_core.py"),
        "CONTAINER_CLIENT_DIRECTORY = \"steamrt64\"\n",
    );
}

fn steam_ships_the_newer_client(fx: &Fx) {
    let mut bytes = client_elf();
    bytes.extend_from_slice(b" steamrt64");
    write(newer_client(fx), bytes);
    fs::set_permissions(newer_client(fx), fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn remote_play_follows_steams_newer_client_through_the_stored_record() {
    let fx = Fx::new();
    remote_play_machine(&fx);
    mako_55_renderer(&fx);
    let mut service = fx.service();
    // Nothing to do without an override, and no record to move.
    assert!(matches!(
        service.remote_play_reapply(),
        Err(MakoExtraError::NoRemotePlayRecord)
    ));
    let legacy_original = fs::read(client(&fx)).unwrap();
    assert_eq!(service.remote_play_enable().unwrap().client, client(&fx));
    let status = service.remote_play_status();
    assert!(status.installed && !status.newer_client && !status.steam_updated);
    assert_eq!(
        service.remote_play_reapply().unwrap(),
        RemotePlayReapplied::Unchanged
    );

    // Steam starts launching steamrt64: the override moves, the record follows.
    steam_ships_the_newer_client(&fx);
    let status = service.remote_play_status();
    assert!(status.installed && status.newer_client && status.recorded);
    assert_eq!(
        service.remote_play_reapply().unwrap(),
        RemotePlayReapplied::MovedToNewerClient
    );
    assert_eq!(fs::read(client(&fx)).unwrap(), legacy_original);
    let record = remote_play_record(service.state()).unwrap();
    assert_eq!(record.client, newer_client(&fx));
    assert!(
        fs::read_to_string(newer_client(&fx))
            .unwrap()
            .starts_with("#!/bin/sh\n# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3\n")
    );
    let status = service.remote_play_status();
    assert!(status.installed && !status.newer_client && !status.steam_updated);
    assert_eq!(
        service.remote_play_reapply().unwrap(),
        RemotePlayReapplied::Unchanged
    );

    // Steam updates the client again: the status says so, enabling again (or reapplying)
    // installs the override over it, and the record still undoes it.
    let updated: Vec<u8> = client_elf()
        .into_iter()
        .chain(b" update".to_vec())
        .collect();
    fs::remove_file(newer_client(&fx)).unwrap();
    write(newer_client(&fx), &updated);
    fs::set_permissions(newer_client(&fx), fs::Permissions::from_mode(0o755)).unwrap();
    let status = service.remote_play_status();
    assert!(!status.installed && status.conflict && status.steam_updated);
    let enabled = service.remote_play_enable().unwrap();
    assert_eq!(enabled.client, newer_client(&fx));
    assert!(service.remote_play_status().installed);
    assert_eq!(
        service.remote_play_disable().unwrap(),
        RemotePlayDisabled::Restored
    );
    assert_eq!(fs::read(newer_client(&fx)).unwrap(), updated);
    assert!(remote_play_record(service.state()).is_none());

    // The explicit action after an update says what it did.
    assert_eq!(
        service.remote_play_enable().unwrap().client,
        newer_client(&fx)
    );
    let again: Vec<u8> = client_elf()
        .into_iter()
        .chain(b" update two".to_vec())
        .collect();
    fs::remove_file(newer_client(&fx)).unwrap();
    write(newer_client(&fx), &again);
    fs::set_permissions(newer_client(&fx), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        service.remote_play_reapply().unwrap(),
        RemotePlayReapplied::AfterSteamUpdate
    );
    assert_eq!(
        service.remote_play_disable().unwrap(),
        RemotePlayDisabled::Restored
    );
    assert_eq!(fs::read(newer_client(&fx)).unwrap(), again);
}

#[test]
fn remote_play_reapply_refusals_leave_the_record_and_the_files_alone() {
    let fx = Fx::new();
    remote_play_machine(&fx);
    mako_55_renderer(&fx);
    let mut service = fx.service();
    service.remote_play_enable().unwrap();
    steam_ships_the_newer_client(&fx);
    let record = remote_play_record(service.state()).unwrap();
    let wrapper = fs::read(client(&fx)).unwrap();
    // A stream of the newer client runs: refused, nothing changes.
    let dir = fx.env.root.join("proc/77");
    fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(newer_client(&fx), dir.join("exe")).unwrap();
    let err = service.remote_play_reapply().unwrap_err();
    assert!(
        matches!(
            err,
            MakoExtraError::RemotePlay(RemotePlayError::StreamRunning { .. })
        ),
        "{err:?}"
    );
    assert_eq!(remote_play_record(service.state()), Some(record));
    assert_eq!(fs::read(client(&fx)).unwrap(), wrapper);
}

#[test]
fn remote_play_refusals_are_typed_and_change_nothing() {
    let fx = Fx::new();
    let mut service = fx.service();
    assert!(matches!(
        service.remote_play_enable(),
        Err(MakoExtraError::RemotePlay(RemotePlayError::NotInstalled))
    ));
    assert!(matches!(
        service.remote_play_disable(),
        Err(MakoExtraError::NoRemotePlayRecord)
    ));
    assert!(remote_play_record(service.state()).is_none());

    // The Arch package is not managed by this tool: Remote Play is unsupported there.
    fx.system_package("5.0.0");
    write(client(&fx), client_elf());
    let mut service = fx.service();
    let err = service.remote_play_enable().unwrap_err();
    assert!(
        matches!(
            err,
            MakoExtraError::RemotePlay(RemotePlayError::Unsupported { .. })
        ),
        "{err:?}"
    );
    assert_eq!(fs::read(client(&fx)).unwrap(), client_elf());
    assert!(!service.state().extra.contains_key("mako_remote_play"));
}

// ---------------------------------------------------------------------------------------------
// Frame recording
// ---------------------------------------------------------------------------------------------

#[test]
fn recording_mode_reads_the_launch_options() {
    let fx = Fx::new();
    fx.witcher_with("MAKO_RECORD_FRAMES=ring FOO=1 ~/.local/bin/mako-launch %command%");
    let service = fx.service();
    assert_eq!(
        service.recording_mode(&witcher()).unwrap(),
        Some(RecordingMode::Ring)
    );

    let fx = Fx::new();
    fx.witcher_with("MAKO_RECORD_FRAMES=1 %command%");
    assert_eq!(
        fx.service().recording_mode(&witcher()).unwrap(),
        Some(RecordingMode::Burst)
    );

    let fx = Fx::new();
    fx.witcher();
    let service = fx.service();
    assert_eq!(service.recording_mode(&witcher()).unwrap(), None);
    assert!(matches!(
        service.recording_mode(&GameId::steam(1)),
        Err(MakoExtraError::UnknownGame(_))
    ));
}

#[test]
fn writing_the_recording_mode_edits_the_launch_options_and_keeps_the_rest() {
    let fx = Fx::new();
    fx.witcher();
    let mut service = fx.service();
    let localconfig = fx
        .steam_root()
        .join(format!("userdata/{USER}/config/localconfig.vdf"));
    let before = read(&localconfig);
    service
        .set_recording(&witcher(), Some(RecordingMode::Burst))
        .unwrap();
    assert!(read(&localconfig).contains("MAKO_RECORD_FRAMES=1"));
    assert_eq!(
        service.recording_mode(&witcher()).unwrap(),
        Some(RecordingMode::Burst)
    );
    service
        .set_recording(&witcher(), Some(RecordingMode::Ring))
        .unwrap();
    assert_eq!(
        service.recording_mode(&witcher()).unwrap(),
        Some(RecordingMode::Ring)
    );
    service.set_recording(&witcher(), None).unwrap();
    assert_eq!(service.recording_mode(&witcher()).unwrap(), None);
    assert_eq!(read(&localconfig), before);
    assert!(matches!(
        service.set_recording(&GameId::steam(1), None),
        Err(MakoExtraError::UnknownGame(_))
    ));
}

#[test]
fn heroic_games_have_no_raw_options_to_read_or_write() {
    let fx = Fx::new();
    let mut heroic = FakeHeroic::new(heroic_native_root(fx.home()));
    heroic.add_game(
        HeroicGame::new(
            HeroicStore::Epic,
            "Fortnite",
            "Heroic Fortnite",
            &fx.home().join("Games/Heroic/Fortnite"),
        )
        .exe("bin/game.exe"),
    );
    heroic.build();
    let mut service = fx.service();
    let id = GameId::parse("heroic:epic:Fortnite").unwrap();
    assert!(matches!(
        service.recording_mode(&id),
        Err(MakoExtraError::Unsupported {
            reason: UnsupportedFeature::LauncherHasNoRawOptions
        })
    ));
    assert!(matches!(
        service.set_recording(&id, Some(RecordingMode::Ring)),
        Err(MakoExtraError::Unsupported {
            reason: UnsupportedFeature::LauncherHasNoRawOptions
        })
    ));
}

// ---------------------------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------------------------

#[test]
fn diagnostics_without_the_helper_is_the_basic_report() {
    let fx = Fx::new();
    let service = fx.service();
    let out = fx.dir.join("out");
    let report = service.mako_diagnostics(&out).unwrap();
    assert_eq!(report.source, DiagnosticsSource::Basic);
    assert!(report.may_contain_paths);
    assert_eq!(report.report_file, None);
    assert!(matches!(
        report.findings.first(),
        Some(DiagnosticFinding::Architecture { .. })
    ));
    assert!(report.findings.contains(&DiagnosticFinding::NotInstalled));
    assert!(report.findings.contains(&DiagnosticFinding::Config {
        check: DiagnosticConfigCheck::Missing
    }));
    assert!(
        report
            .findings
            .contains(&DiagnosticFinding::DiagnosticsHelper { installed: false })
    );
    assert!(!out.exists(), "the basic report writes no file");

    // With MAKO installed the report says so and validates the configuration.
    fx.mako(BASIC_CONF);
    let report = service.mako_diagnostics(&out).unwrap();
    assert!(report.findings.iter().any(|f| matches!(
        f,
        DiagnosticFinding::NativeInstall {
            complete: false,
            ..
        }
    )));
    assert!(report.findings.contains(&DiagnosticFinding::Config {
        check: DiagnosticConfigCheck::Valid
    }));
}

#[test]
fn diagnostics_with_the_helper_writes_its_report() {
    let fx = Fx::new();
    fx.mako(BASIC_CONF);
    fx.executable(&fx.home().join(".local/bin/mako-diagnostics"));
    let service = fx.service();
    let out = fx.dir.join("out");
    let report = service.mako_diagnostics(&out).unwrap();
    assert_eq!(report.source, DiagnosticsSource::Helper);
    assert!(report.may_contain_paths);
    let file = report.report_file.unwrap();
    assert_eq!(file, out.join("mako-diagnostics.txt"));
    assert!(read(&file).contains("line one"));
    assert_eq!(
        report.findings,
        [
            DiagnosticFinding::LogSource {
                path: PathBuf::from("/tmp/mako.log")
            },
            DiagnosticFinding::ReportLines { count: 2 },
        ]
    );

    fx.sim.with(|s| s.helper_code = 2);
    assert!(matches!(
        service.mako_diagnostics(&out),
        Err(MakoExtraError::Diagnostics(
            DiagnosticsError::HelperFailed { code: Some(2), .. }
        ))
    ));
}

// ---------------------------------------------------------------------------------------------
// Lossless Scaling
// ---------------------------------------------------------------------------------------------

fn lossless_dll(fx: &Fx) -> PathBuf {
    fx.steam_root()
        .join("steamapps/common/Lossless Scaling/Lossless.dll")
}

#[test]
fn lossless_scaling_is_detected_and_configured() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let service = fx.service();

    let none = service.lossless_scaling_status();
    assert_eq!((none.found, none.configured_in_mako), (None, false));
    assert!(matches!(
        service.configure_lossless_scaling(),
        Err(MakoExtraError::LosslessScalingNotFound)
    ));
    assert_eq!(read(&fx.conf()), BASIC_CONF);

    write(lossless_dll(&fx), b"MZ");
    let found = service.lossless_scaling_status();
    assert_eq!(found.found, Some(lossless_dll(&fx)));
    assert!(!found.configured_in_mako);

    let done = service.configure_lossless_scaling().unwrap();
    assert!(done.changed);
    assert_eq!(done.dll, lossless_dll(&fx));
    let text = read(&fx.conf());
    assert!(
        text.contains(&format!("dll = \"{}\"", lossless_dll(&fx).display())),
        "{text}"
    );
    assert!(text.contains("allow_fp16 = true") && text.contains("multiplier = 2"));
    assert!(service.lossless_scaling_status().configured_in_mako);

    // Configuring again changes nothing.
    assert!(!service.configure_lossless_scaling().unwrap().changed);
    assert_eq!(read(&fx.conf()), text);

    // A path to a file that is gone is not "configured".
    fs::remove_file(lossless_dll(&fx)).unwrap();
    let gone = service.lossless_scaling_status();
    assert_eq!((gone.found, gone.configured_in_mako), (None, false));
}

#[test]
fn a_rejected_configuration_leaves_conf_toml_unchanged() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    write(lossless_dll(&fx), b"MZ");
    let service = fx.service();
    fx.reject.store(true, Ordering::SeqCst);
    let err = service.configure_lossless_scaling().unwrap_err();
    assert!(
        matches!(
            err,
            MakoExtraError::Config(MakoConfigError::Rejected { .. })
        ),
        "{err:?}"
    );
    assert_eq!(read(&fx.conf()), BASIC_CONF);
    assert!(!service.lossless_scaling_status().configured_in_mako);
}

#[test]
fn configuring_lossless_scaling_needs_mako_configuration() {
    let fx = Fx::new();
    fx.witcher();
    write(lossless_dll(&fx), b"MZ");
    let service = fx.service();
    assert!(matches!(
        service.configure_lossless_scaling(),
        Err(MakoExtraError::ConfigMissing { .. })
    ));
    assert!(!fx.conf().exists());
    assert!(!service.lossless_scaling_status().configured_in_mako);
}

// ---------------------------------------------------------------------------------------------
// Generated TypeScript
// ---------------------------------------------------------------------------------------------

macro_rules! assert_bindings_current {
    ($($ty:ty),* $(,)?) => {{
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/src/generated");
        let cfg = ts_rs::Config::default();
        $(
            let name = <$ty as ts_rs::TS>::ident(&cfg);
            let expected = <$ty as ts_rs::TS>::export_to_string(&cfg).unwrap();
            let path = dir.join(format!("{name}.ts"));
            let actual = std::fs::read_to_string(&path).unwrap_or_default();
            assert_eq!(
                actual, expected,
                "{} is out of date: run `cargo test -p fgsa-service` and commit",
                path.display()
            );
        )*
    }};
}

#[test]
fn generated_typescript_of_the_mako_extra_types_is_current() {
    use fgsa_service::mako_extra::*;
    assert_bindings_current!(
        UnsupportedFeature,
        ShaderParamKind,
        ShaderParamDto,
        ShaderDto,
        ShadersDto,
        FlatpakExtensionState,
        FlatpakOverrideState,
        FlatpakAppDto,
        FlatpakDto,
        FlatpakProgress,
        FlatpakSetupReport,
        FlatpakUndoReport,
        RemotePlayUnsupported,
        RemotePlayDto,
        RemotePlayEnabled,
        RemotePlayDisabled,
        RecordingMode,
        DiagnosticConfigCheck,
        DiagnosticArch,
        DiagnosticLayerOwner,
        DiagnosticLayerScope,
        DiagnosticGpuVendor,
        DiagnosticFinding,
        DiagnosticsSource,
        DiagnosticsDto,
        LosslessScalingStatus,
        LosslessScalingConfigured,
    );
}
