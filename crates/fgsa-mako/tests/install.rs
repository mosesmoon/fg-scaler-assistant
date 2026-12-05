#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::sha256_file;
use fgsa_core::hostenv::{CommandOutput, HostEnv, HostError};
use fgsa_mako::install::*;
use fgsa_mako::inventory::{self, FileRole, Group, INVENTORY};
use fgsa_mako::layers::{self, LayerOwner, LayerScope};
use tempfile::TempDir;

const LIB_MARKER: &str =
    "MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=";

// ---------------------------------------------------------------------------
// Sandbox helpers
// ---------------------------------------------------------------------------

struct Sandbox {
    _tmp: TempDir,
    env: MakoEnv,
}

impl Sandbox {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let root = tmp.path().join("root");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&root).unwrap();
        let env = MakoEnv {
            config_home: home.join(".config"),
            home,
            root,
            host_arch: HostArch::X86_64,
            installer_timeout: Duration::from_secs(5),
        };
        Self { _tmp: tmp, env }
    }

    fn prefix(&self) -> PathBuf {
        self.env.prefix()
    }

    fn staging(&self) -> PathBuf {
        self._tmp.path().join("staging")
    }

    fn work(&self) -> &Path {
        self._tmp.path()
    }
}

fn put(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn lib_with_version(version: &str) -> Vec<u8> {
    let mut bytes = b"\x7fELF junk before ".to_vec();
    bytes.extend_from_slice(LIB_MARKER.as_bytes());
    bytes.extend_from_slice(version.as_bytes());
    bytes.extend_from_slice(b"\0trailing bytes");
    bytes
}

fn layer_json(name: &str, library_path: &str) -> String {
    format!(
        r#"{{"file_format_version":"1.0.0","layer":{{"name":"{name}","type":"GLOBAL","library_path":"{library_path}","api_version":"1.3.0"}}}}"#
    )
}

const LEDGER_LINE: &str =
    "0000000000000000000000000000000000000000000000000000000000000000  bin/mako-launch\n";

/// A complete standalone install: every inventory file, a valid ledger, a
/// valid active-renderer record, a library with a build string and manifests
/// whose relative `library_path` resolves to `~/.local/lib`.
fn make_native(sb: &Sandbox, version: &str) {
    let prefix = sb.prefix();
    for entry in INVENTORY.iter().filter(|e| e.group != Group::Optional) {
        put(&entry.under(&prefix), b"x");
    }
    put(&prefix.join(inventory::LEDGER), LEDGER_LINE.as_bytes());
    put(&prefix.join(inventory::LIBRARY), &lib_with_version(version));
    put(
        &prefix.join(inventory::ACTIVE_RENDERER),
        format!(
            r#"{{"schema_version": 1, "owner": "standalone", "version": "{version}", "payload_sha256hash": "{}"}}"#,
            "a".repeat(64)
        )
        .as_bytes(),
    );
    put(
        &prefix.join("share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("VK_LAYER_MAKO_render", "../../../../lib/libmako-render.so").as_bytes(),
    );
    put(
        &prefix.join("share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("VK_LAYER_MAKO_render", "../../../lib/libmako-render.so").as_bytes(),
    );
}

/// A Decky-managed payload whose manifests select the Decky library.
fn make_decky(sb: &Sandbox, plugin_dir: Option<&str>, version: &str) {
    let prefix = sb.prefix();
    let lib = prefix.join("share/mako-render/lib/libmako-render.so");
    put(&lib, &lib_with_version(version));
    put(
        &prefix.join(inventory::INSTALLED_ENGINE),
        format!(
            r#"{{"archive":"a.tar.xz","version":"{version}","sha256hash":"{}"}}"#,
            "b".repeat(64)
        )
        .as_bytes(),
    );
    put(&prefix.join("bin/mako-run"), b"#!/bin/bash\n");
    select_decky_library(sb);
    if let Some(dir) = plugin_dir {
        let plugin = sb.env.home.join("homebrew/plugins").join(dir);
        put(&plugin.join("plugin.json"), b"{}");
    }
}

/// Points both user manifests at the Decky library (the last writer wins).
fn select_decky_library(sb: &Sandbox) {
    let prefix = sb.prefix();
    let lib = prefix.join("share/mako-render/lib/libmako-render.so");
    let json = layer_json("VK_LAYER_MAKO_render", lib.to_str().unwrap());
    for manifest in [
        "share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
    ] {
        put(&prefix.join(manifest), json.as_bytes());
    }
}

fn make_system(sb: &Sandbox, version: &str) {
    let root = &sb.env.root;
    put(&root.join("usr/bin/mako-launch"), b"#!/bin/sh\n");
    put(
        &root.join("usr/lib/libmako-render.so"),
        &lib_with_version(version),
    );
    put(
        &root.join("usr/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("VK_LAYER_MAKO_render", "../../../lib/libmako-render.so").as_bytes(),
    );
    put(
        &root.join("usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt"),
        format!("{version}\n").as_bytes(),
    );
}

fn ok_output(stdout: &str) -> CommandOutput {
    CommandOutput {
        code: Some(0),
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

fn fail_output(code: i32, stderr: &str) -> CommandOutput {
    CommandOutput {
        code: Some(code),
        stdout: String::new(),
        stderr: stderr.into(),
    }
}

// ---------------------------------------------------------------------------
// Fake runner
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Mode {
    /// Install every inventory file; uninstall removes them.
    Complete,
    /// Install everything except this relative path.
    DropFile(&'static str),
    /// Exit with this code and installed nothing.
    Fail(i32),
    /// Uninstall leaves this relative path in place ("preserving modified file").
    KeepOnUninstall(&'static str),
}

struct Call {
    spec: CommandSpec,
    /// For installer runs: the program existed and was executable when run.
    program_ready: bool,
}

struct FakeRunner {
    mode: Mode,
    pacman: Option<&'static str>,
    calls: RefCell<Vec<Call>>,
}

impl FakeRunner {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            pacman: None,
            calls: RefCell::new(Vec::new()),
        }
    }

    fn installer_calls(&self) -> Vec<CommandSpec> {
        self.calls
            .borrow()
            .iter()
            .filter(|c| c.spec.argv[0] != "pacman")
            .map(|c| c.spec.clone())
            .collect()
    }

    fn env_of(spec: &CommandSpec, key: &str) -> Option<String> {
        spec.env
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
}

impl Runner for FakeRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        use std::os::unix::fs::PermissionsExt;
        if spec.argv[0] == "pacman" {
            return Ok(match self.pacman {
                Some(out) => ok_output(out),
                None => fail_output(1, "error: package 'mako-renderer-bin' was not found"),
            });
        }
        let program = Path::new(&spec.argv[0]);
        let program_ready = program
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        self.calls.borrow_mut().push(Call {
            spec: spec.clone(),
            program_ready,
        });
        let prefix = PathBuf::from(Self::env_of(spec, "MAKO_INSTALL_PREFIX").unwrap());
        let uninstall = spec.argv.iter().any(|a| a == "--uninstall");
        match self.mode {
            Mode::Fail(code) => return Ok(fail_output(code, "boom")),
            Mode::Complete | Mode::DropFile(_) if !uninstall => {
                for entry in INVENTORY.iter().filter(|e| e.group != Group::Optional) {
                    if matches!(self.mode, Mode::DropFile(p) if p == entry.path) {
                        continue;
                    }
                    put(&entry.under(&prefix), b"installed");
                }
            }
            Mode::Complete | Mode::KeepOnUninstall(_) | Mode::DropFile(_) => {
                for entry in INVENTORY {
                    if matches!(self.mode, Mode::KeepOnUninstall(p) if p == entry.path) {
                        continue;
                    }
                    let _ = fs::remove_file(entry.under(&prefix));
                }
                if spec.argv.iter().any(|a| a == "--purge-configuration") {
                    let config = PathBuf::from(Self::env_of(spec, "XDG_CONFIG_HOME").unwrap());
                    let _ = fs::remove_dir_all(config.join("mako-render"));
                }
            }
        }
        Ok(ok_output(""))
    }
}

// ---------------------------------------------------------------------------
// Fake tarball
// ---------------------------------------------------------------------------

#[derive(Default)]
struct TarOpts {
    /// Change `bin/mako-launch` after the manifest was computed.
    corrupt_payload: bool,
    /// Make the archive-root installer differ from `bin/mako-installer`.
    different_installer: bool,
    /// Write a garbage manifest.
    bad_manifest: bool,
    /// Leave the version file out.
    no_version_file: bool,
}

fn sha_of(work: &Path, bytes: &[u8]) -> String {
    let path = work.join("sha-probe");
    fs::write(&path, bytes).unwrap();
    sha256_file(&path).unwrap()
}

const INSTALLER_BODY: &[u8] = b"#!/usr/bin/env bash\necho fake installer\n";

fn build_tarball(work: &Path, opts: &TarOpts) -> PathBuf {
    let payload: Vec<(&str, Vec<u8>, u32)> = vec![
        ("bin/mako-installer", INSTALLER_BODY.to_vec(), 0o755),
        (
            "bin/mako-launch",
            b"#!/bin/sh\nexec \"$@\"\n".to_vec(),
            0o755,
        ),
        ("lib/libmako-render.so", lib_with_version("5.0.0"), 0o644),
    ];
    let mut manifest = String::new();
    for (path, bytes, _) in &payload {
        manifest.push_str(&format!("{}  {path}\n", sha_of(work, bytes)));
    }
    if opts.bad_manifest {
        manifest = "not a manifest line\n".to_string();
    }
    let root_installer: Vec<u8> = if opts.different_installer {
        b"#!/usr/bin/env bash\necho evil\n".to_vec()
    } else {
        INSTALLER_BODY.to_vec()
    };

    let path = work.join("MAKO-Renderer-v5.0.0-linux.tar.xz");
    let encoder = xz2::write::XzEncoder::new(fs::File::create(&path).unwrap(), 1);
    let mut builder = tar::Builder::new(encoder);
    let mut add = |name: &str, bytes: &[u8], mode: u32| {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        builder
            .append_data(&mut header, format!("./{name}"), bytes)
            .unwrap();
    };
    // The archive root's installer is deliberately not executable here: the
    // code under test must make it executable itself.
    add("Install MAKO Renderer", &root_installer, 0o644);
    add("README.txt", b"readme\n", 0o644);
    if !opts.no_version_file {
        add("MAKO-Renderer-version.txt", b"5.0.0\n", 0o644);
    }
    add(
        "MAKO-Renderer-install-manifest.txt",
        manifest.as_bytes(),
        0o644,
    );
    for (name, bytes, mode) in &payload {
        if opts.corrupt_payload && *name == "bin/mako-launch" {
            add(name, b"tampered\n", *mode);
        } else {
            add(name, bytes, *mode);
        }
    }
    let encoder = builder.into_inner().unwrap();
    let mut file = encoder.finish().unwrap();
    file.flush().unwrap();
    path
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

#[test]
fn detects_nothing_on_a_clean_machine() {
    let sb = Sandbox::new();
    let detection = detect(&sb.env, None);
    assert!(detection.is_empty());
    assert_eq!(detection.ownership, None);
    assert_eq!(policy(&detection), InstallPolicy::CanInstall);
}

#[test]
fn detects_a_complete_native_install() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let detection = detect(&sb.env, None);
    assert_eq!(
        detection.installs,
        vec![MakoInstall::Native {
            prefix: sb.prefix(),
            version: Some("5.0.0".into()),
            complete: true,
            managed: true,
        }]
    );
    assert_eq!(detection.ownership, Some(LayerOwner::Standalone));
    assert_eq!(
        policy(&detection),
        InstallPolicy::CanUpdate {
            installed: Some("5.0.0".into())
        }
    );
}

#[test]
fn native_with_missing_files_is_incomplete_but_updatable() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    fs::remove_file(sb.prefix().join("bin/mako-ui")).unwrap();
    let detection = detect(&sb.env, None);
    assert!(matches!(
        detection.native(),
        Some(MakoInstall::Native {
            complete: false,
            managed: true,
            ..
        })
    ));
    assert!(matches!(
        policy(&detection),
        InstallPolicy::CanUpdate { .. }
    ));
}

#[test]
fn native_version_falls_back_to_the_library_build_string() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.0");
    fs::remove_file(sb.prefix().join(inventory::ACTIVE_RENDERER)).unwrap();
    let detection = detect(&sb.env, None);
    assert!(matches!(
        detection.native(),
        Some(MakoInstall::Native { version: Some(v), .. }) if v == "4.6.0"
    ));
}

#[test]
fn native_version_comes_from_the_state_file_first() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    // The state file says 4.9.9 while the library says 5.0.0: state wins.
    put(
        &sb.prefix().join(inventory::ACTIVE_RENDERER),
        br#"{"schema_version":1,"owner":"standalone","version":"4.9.9"}"#,
    );
    let detection = detect(&sb.env, None);
    assert!(matches!(
        detection.native(),
        Some(MakoInstall::Native { version: Some(v), .. }) if v == "4.9.9"
    ));
}

#[test]
fn a_standalone_state_file_without_a_ledger_is_ignored() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    fs::remove_file(sb.prefix().join(inventory::LEDGER)).unwrap();
    put(
        &sb.prefix().join(inventory::ACTIVE_RENDERER),
        br#"{"schema_version":1,"owner":"standalone","version":"9.9.9"}"#,
    );
    assert!(inventory::read_active_renderer(&sb.prefix()).is_none());
    let detection = detect(&sb.env, None);
    // Falls back to the library string, and the missing ledger means the
    // installer does not own the files.
    assert!(matches!(
        detection.native(),
        Some(MakoInstall::Native { version: Some(v), managed: false, .. }) if v == "5.0.0"
    ));
    assert_eq!(policy(&detection), InstallPolicy::UnknownOwner);
}

#[test]
fn detects_the_system_package_by_files_and_reads_its_version() {
    let sb = Sandbox::new();
    make_system(&sb, "5.0.0");
    let detection = detect(&sb.env, None);
    assert_eq!(
        detection.installs,
        vec![MakoInstall::SystemPackage {
            version: Some("5.0.0".into())
        }]
    );
    assert_eq!(detection.ownership, Some(LayerOwner::System));
    assert_eq!(
        policy(&detection),
        InstallPolicy::ManagedBySystemPackage {
            version: Some("5.0.0".into())
        }
    );
    let layer = &detection.layers[0];
    assert_eq!(layer.scope, LayerScope::System);
}

#[test]
fn the_system_package_version_comes_from_pacman_when_available() {
    let sb = Sandbox::new();
    let mut runner = FakeRunner::new(Mode::Complete);
    runner.pacman = Some("mako-renderer-bin 1:5.0.0-2\n");
    let detection = detect(&sb.env, Some(&runner));
    assert_eq!(
        detection.installs,
        vec![MakoInstall::SystemPackage {
            version: Some("5.0.0".into())
        }]
    );
    assert!(runner.installer_calls().is_empty());
}

#[test]
fn pacman_failure_means_no_system_package() {
    let sb = Sandbox::new();
    let runner = FakeRunner::new(Mode::Complete);
    assert!(detect(&sb.env, Some(&runner)).is_empty());
}

#[test]
fn detects_mako_decky_and_its_ownership() {
    let sb = Sandbox::new();
    make_decky(&sb, Some("Mako"), "5.0.0");
    let detection = detect(&sb.env, None);
    assert_eq!(
        detection.installs,
        vec![MakoInstall::DeckyManaged {
            plugin: DeckyPlugin::MakoDecky,
            version: Some("5.0.0".into()),
            payload_present: true,
        }]
    );
    assert_eq!(detection.ownership, Some(LayerOwner::Decky));
    assert_eq!(
        policy(&detection),
        InstallPolicy::ManagedByDecky {
            plugin: DeckyPlugin::MakoDecky
        }
    );
}

#[test]
fn distinguishes_decky_multiframegen_from_mako_decky() {
    let sb = Sandbox::new();
    make_decky(&sb, Some("Decky MultiFrameGen"), "5.0.0");
    let detection = detect(&sb.env, None);
    assert!(matches!(
        detection.decky(),
        Some(MakoInstall::DeckyManaged {
            plugin: DeckyPlugin::DeckyMultiFrameGen,
            ..
        })
    ));
}

#[test]
fn decky_payload_without_a_plugin_folder_is_still_decky_managed() {
    let sb = Sandbox::new();
    make_decky(&sb, None, "5.0.0");
    assert!(matches!(
        policy(&detect(&sb.env, None)),
        InstallPolicy::ManagedByDecky {
            plugin: DeckyPlugin::Unknown
        }
    ));
}

#[test]
fn a_decky_plugin_without_a_renderer_does_not_block_installing() {
    let sb = Sandbox::new();
    put(
        &sb.env.home.join("homebrew/plugins/Mako/plugin.json"),
        b"{}",
    );
    let detection = detect(&sb.env, None);
    assert!(matches!(
        detection.decky(),
        Some(MakoInstall::DeckyManaged {
            payload_present: false,
            version: None,
            ..
        })
    ));
    // Nothing of the plugin is installed, so there is nothing to protect.
    assert_eq!(policy(&detection), InstallPolicy::CanInstall);
    assert_eq!(idle_decky_plugin(&detection), Some(DeckyPlugin::MakoDecky));
}

#[test]
fn a_standalone_install_next_to_an_idle_decky_plugin_can_be_updated() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    put(
        &sb.env.home.join("homebrew/plugins/Mako/plugin.json"),
        b"{}",
    );
    let detection = detect(&sb.env, None);
    assert!(matches!(
        policy(&detection),
        InstallPolicy::CanUpdate { .. }
    ));
    assert_eq!(idle_decky_plugin(&detection), Some(DeckyPlugin::MakoDecky));
}

#[test]
fn a_decky_plugin_with_its_renderer_is_not_idle() {
    let sb = Sandbox::new();
    make_decky(&sb, Some("Mako"), "5.0.0");
    assert_eq!(idle_decky_plugin(&detect(&sb.env, None)), None);
}

#[test]
fn native_and_decky_together_are_a_conflict_owned_by_the_last_writer() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    make_decky(&sb, Some("Mako"), "5.0.0");
    // make_decky ran last, so the manifests select the Decky library.
    let detection = detect(&sb.env, None);
    assert_eq!(detection.installs.len(), 2);
    assert_eq!(detection.ownership, Some(LayerOwner::Decky));
    assert_eq!(
        policy(&detection),
        InstallPolicy::Conflict {
            plugin: DeckyPlugin::MakoDecky,
            layer_owner: Some(LayerOwner::Decky),
        }
    );

    // The standalone installer runs afterwards: its relative manifests win.
    put(
        &sb.prefix()
            .join("share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("VK_LAYER_MAKO_render", "../../../../lib/libmako-render.so").as_bytes(),
    );
    let detection = detect(&sb.env, None);
    assert_eq!(detection.ownership, Some(LayerOwner::Standalone));
    assert!(matches!(
        policy(&detection),
        InstallPolicy::Conflict {
            layer_owner: Some(LayerOwner::Standalone),
            ..
        }
    ));
}

#[test]
fn a_system_package_wins_over_everything_else() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    make_decky(&sb, Some("Mako"), "5.0.0");
    make_system(&sb, "5.0.0");
    let detection = detect(&sb.env, None);
    assert_eq!(detection.installs.len(), 3);
    assert!(matches!(
        policy(&detection),
        InstallPolicy::ManagedBySystemPackage { .. }
    ));
}

#[test]
fn a_manifest_pointing_somewhere_unknown_means_unknown_owner() {
    let sb = Sandbox::new();
    put(
        &sb.prefix()
            .join("share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("VK_LAYER_MAKO_render", "/opt/elsewhere/libmako-render.so").as_bytes(),
    );
    let detection = detect(&sb.env, None);
    assert!(detection.is_empty());
    assert_eq!(detection.ownership, Some(LayerOwner::Unknown));
    assert_eq!(policy(&detection), InstallPolicy::UnknownOwner);
}

// ---------------------------------------------------------------------------
// Layers
// ---------------------------------------------------------------------------

#[test]
fn layer_manifests_are_read_in_both_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let single = tmp.path().join("single.json");
    put(
        &single,
        layer_json("VK_LAYER_MAKO_render", "../lib.so").as_bytes(),
    );
    let parsed = layers::read_manifest(&single).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].library_path, "../lib.so");
    assert_eq!(parsed[0].library_arch, None);

    let many = tmp.path().join("many.json");
    put(
        &many,
        br#"{"file_format_version":"1.2.0","layers":[
            {"name":"VK_LAYER_MAKO_render","library_path":"a.so","library_arch":"32"},
            {"name":"VK_LAYER_other","library_path":"b.so"}]}"#,
    );
    let parsed = layers::read_manifest(&many).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].library_arch.as_deref(), Some("32"));

    let bad = tmp.path().join("bad.json");
    put(&bad, b"{ nope");
    assert!(layers::read_manifest(&bad).is_err());
    put(&bad, b"{}");
    assert!(layers::read_manifest(&bad).is_err());
}

#[test]
fn only_mako_layers_are_reported_and_junk_is_skipped() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let dir = sb.env.home.join(".local/share/vulkan/implicit_layer.d");
    put(
        &dir.join("other.json"),
        layer_json("VK_LAYER_VKBASALT_post_processing", "x.so").as_bytes(),
    );
    put(&dir.join("broken.json"), b"{{{");
    put(&dir.join("notes.txt"), b"not json");
    let found = layers::scan_mako_layers(&sb.env.home, &sb.env.root);
    assert!(found.iter().all(|l| l.name.starts_with("VK_LAYER_MAKO_")));
    assert_eq!(found.len(), 2, "private and public render manifests");
    assert!(found.iter().all(|l| l.owner == LayerOwner::Standalone));
    assert!(found.iter().any(|l| l.private));
    assert!(found.iter().all(|l| l.scope == LayerScope::User));
}

#[test]
fn library_ownership_is_decided_by_where_the_library_lives() {
    let sb = Sandbox::new();
    let home = &sb.env.home;
    let root = &sb.env.root;
    let check = |lib: PathBuf| layers::classify(&lib, home, root);
    assert_eq!(
        check(home.join(".local/lib/libmako-render.so")),
        LayerOwner::Standalone
    );
    assert_eq!(
        check(home.join(".local/lib32/libmako-render.so")),
        LayerOwner::Standalone
    );
    assert_eq!(
        check(home.join(".local/share/mako-render/lib/libmako-render-scaling.so")),
        LayerOwner::Decky
    );
    assert_eq!(
        check(root.join("usr/lib/libmako-render.so")),
        LayerOwner::System
    );
    assert_eq!(
        check(PathBuf::from("/opt/x/libmako-render.so")),
        LayerOwner::Unknown
    );
    assert_eq!(check(home.join(".local/lib/other.so")), LayerOwner::Unknown);
}

#[test]
fn relative_library_paths_resolve_against_the_manifest_directory() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let found = layers::scan_mako_layers(&sb.env.home, &sb.env.root);
    let expected = layers::resolve(&sb.prefix().join("lib/libmako-render.so"));
    assert!(found.iter().all(|l| l.library == expected));
}

// ---------------------------------------------------------------------------
// Inventory
// ---------------------------------------------------------------------------

#[test]
fn inventory_roles_cover_the_expected_files() {
    let find = |path: &str| INVENTORY.iter().find(|e| e.path == path).unwrap().role;
    assert_eq!(find("bin/mako-launch"), FileRole::Launcher);
    assert_eq!(find("bin/mako-cli"), FileRole::Cli);
    assert_eq!(find("lib/libmako-render.so"), FileRole::Library);
    assert_eq!(
        find("share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        FileRole::LayerManifest
    );
    assert_eq!(find(inventory::LEDGER), FileRole::State);
    assert_eq!(find(inventory::ACTIVE_RENDERER), FileRole::State);
    let mut paths: Vec<_> = INVENTORY.iter().map(|e| e.path).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), INVENTORY.len(), "no duplicate paths");
}

#[test]
fn scanning_an_empty_prefix_reports_every_core_file_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let files = inventory::scan(tmp.path());
    assert!(files.present.is_empty());
    assert!(!files.is_complete());
    assert!(files.missing.iter().all(|e| e.group == Group::Core));
    assert!(files.missing.iter().any(|e| e.path == "bin/mako-launch"));
}

#[test]
fn multilib_files_are_all_or_nothing_and_optional_files_are_free() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    assert!(inventory::scan(&sb.prefix()).is_complete());

    // A 64-bit-only build is complete.
    for entry in INVENTORY.iter().filter(|e| e.group == Group::Multilib) {
        fs::remove_file(entry.under(&sb.prefix())).unwrap();
    }
    assert!(inventory::scan(&sb.prefix()).is_complete());

    // One stray 32-bit file makes the rest required.
    put(&sb.prefix().join("lib32/libmako-render.so"), b"x");
    let files = inventory::scan(&sb.prefix());
    assert!(!files.is_complete());
    assert!(
        files
            .missing
            .iter()
            .any(|e| e.path == "lib32/vkbasalt/libvkbasalt.so")
    );

    // The optional shader tool never counts as missing.
    assert!(
        files
            .missing
            .iter()
            .all(|e| e.path != "bin/mako-shader-tool")
    );
}

#[test]
fn active_renderer_validation_follows_the_document() {
    let sb = Sandbox::new();
    let prefix = sb.prefix();
    let path = prefix.join(inventory::ACTIVE_RENDERER);
    put(&prefix.join(inventory::LEDGER), LEDGER_LINE.as_bytes());

    let cases: [(&str, bool); 7] = [
        (
            r#"{"schema_version":1,"owner":"decky","version":"5.0.0"}"#,
            true,
        ),
        (
            r#"{"schema_version":2,"owner":"decky","version":"5.0.0"}"#,
            false,
        ),
        (
            r#"{"schema_version":1,"owner":"other","version":"5.0.0"}"#,
            false,
        ),
        (
            r#"{"schema_version":1,"owner":"decky","version":""}"#,
            false,
        ),
        (
            r#"{"schema_version":1,"owner":"decky","version":"5.0.0","sha256hash":"zz"}"#,
            false,
        ),
        (
            r#"{"schema_version":1,"owner":"decky","version":"5.0.0","payload_sha256hash":"zz"}"#,
            false,
        ),
        ("[1,2]", false),
    ];
    for (json, valid) in cases {
        put(&path, json.as_bytes());
        assert_eq!(
            inventory::read_active_renderer(&prefix).is_some(),
            valid,
            "{json}"
        );
    }
    put(
        &path,
        format!(
            r#"{{"schema_version":1,"owner":"standalone","version":"5.0.0","payload_sha256hash":"{}"}}"#,
            "AB".repeat(32)
        )
        .as_bytes(),
    );
    let record = inventory::read_active_renderer(&prefix).unwrap();
    assert_eq!(record.owner, inventory::StateOwner::Standalone);
    assert_eq!(
        record.payload_sha256.as_deref(),
        Some("ab".repeat(32).as_str())
    );
}

// ---------------------------------------------------------------------------
// Version extraction
// ---------------------------------------------------------------------------

#[test]
fn version_is_read_from_the_build_string_of_a_library() {
    let sb = Sandbox::new();
    let lib = sb.work().join("libmako-render.so");
    put(&lib, &lib_with_version("5.0.0"));
    assert_eq!(version_from_library(&lib).as_deref(), Some("5.0.0"));

    put(&lib, &lib_with_version("5.1.0-rc.2+build7"));
    assert_eq!(
        version_from_library(&lib).as_deref(),
        Some("5.1.0-rc.2+build7")
    );
}

#[test]
fn version_extraction_rejects_what_is_not_a_version() {
    assert_eq!(version_from_library_bytes(b"no marker here"), None);
    let mut format_string = LIB_MARKER.as_bytes().to_vec();
    format_string.extend_from_slice(b"%s\0");
    assert_eq!(version_from_library_bytes(&format_string), None);
    // A truncated marker followed by a real one still finds the real one.
    let mut bytes = LIB_MARKER.as_bytes()[..20].to_vec();
    bytes.extend_from_slice(&lib_with_version("4.0.0"));
    assert_eq!(version_from_library_bytes(&bytes).as_deref(), Some("4.0.0"));
    assert_eq!(version_from_library(Path::new("/nonexistent/lib.so")), None);
}

// ---------------------------------------------------------------------------
// Host architecture
// ---------------------------------------------------------------------------

fn elf_header(machine: u16) -> Vec<u8> {
    let mut header = vec![0u8; 20];
    header[..4].copy_from_slice(b"\x7fELF");
    header[4] = 2;
    header[5] = 1;
    header[18..20].copy_from_slice(&machine.to_le_bytes());
    header
}

#[test]
fn host_architecture_comes_from_the_elf_machine() {
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("armada");
    let exe = tmp.path().join("exe");
    put(&exe, &elf_header(62));
    assert_eq!(HostArch::detect(&exe, &marker), HostArch::X86_64);
    put(&exe, &elf_header(183));
    assert_eq!(HostArch::detect(&exe, &marker), HostArch::Aarch64);
    put(&exe, &elf_header(40));
    assert_eq!(HostArch::detect(&exe, &marker), HostArch::Other);
    // The Armada marker decides first.
    put(&exe, &elf_header(62));
    put(&marker, b"");
    assert_eq!(HostArch::detect(&exe, &marker), HostArch::Aarch64);
}

#[test]
fn unreadable_elf_falls_back_to_the_build_architecture() {
    let tmp = tempfile::tempdir().unwrap();
    let detected = HostArch::detect(&tmp.path().join("missing"), &tmp.path().join("armada"));
    let expected = match std::env::consts::ARCH {
        "x86_64" => HostArch::X86_64,
        "aarch64" => HostArch::Aarch64,
        _ => HostArch::Other,
    };
    assert_eq!(detected, expected);
}

// ---------------------------------------------------------------------------
// install_native
// ---------------------------------------------------------------------------

#[test]
fn install_runs_the_installer_non_interactively_and_cleans_up() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Complete);

    let report = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap();

    assert_eq!(report.version, "5.0.0");
    assert_eq!(report.prefix, sb.prefix());
    assert!(report.files.is_complete());
    assert_eq!(report.config, ConfigStatus::NeedsFirstRunOfMakoUi);
    assert!(!sb.staging().exists(), "staging directory is removed");

    let calls = runner.installer_calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert!(call.argv[0].starts_with(sb.staging().to_str().unwrap()));
    assert!(call.argv[0].ends_with("Install MAKO Renderer"));
    assert_eq!(call.argv.len(), 1);
    assert_eq!(
        FakeRunner::env_of(call, "MAKO_INSTALLER_ASSUME_YES").as_deref(),
        Some("1")
    );
    assert_eq!(
        FakeRunner::env_of(call, "MAKO_INSTALLER_NO_LAUNCH").as_deref(),
        Some("1")
    );
    assert_eq!(
        FakeRunner::env_of(call, "MAKO_INSTALL_PREFIX").as_deref(),
        Some(sb.prefix().to_str().unwrap())
    );
    assert_eq!(
        FakeRunner::env_of(call, "HOME").as_deref(),
        Some(sb.env.home.to_str().unwrap())
    );
    assert_eq!(call.timeout, Duration::from_secs(5));
    assert!(
        runner.calls.borrow()[0].program_ready,
        "installer was executable when run"
    );
}

#[test]
fn update_over_a_managed_native_install_is_allowed() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.0");
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Complete);
    let report = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap();
    assert_eq!(report.version, "5.0.0");
    assert_eq!(runner.installer_calls().len(), 1);
    assert!(!sb.staging().exists());
}

#[test]
fn checksum_mismatch_refuses_before_the_runner_is_called() {
    let sb = Sandbox::new();
    let tarball = build_tarball(
        sb.work(),
        &TarOpts {
            corrupt_payload: true,
            ..TarOpts::default()
        },
    );
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(&err, MakoInstallError::PayloadMismatch(p) if p == "bin/mako-launch"),
        "{err:?}"
    );
    assert!(runner.installer_calls().is_empty());
    assert!(!sb.staging().exists());
    assert!(!sb.prefix().exists());
}

#[test]
fn an_installer_that_differs_from_the_manifest_entry_is_refused() {
    let sb = Sandbox::new();
    let tarball = build_tarball(
        sb.work(),
        &TarOpts {
            different_installer: true,
            ..TarOpts::default()
        },
    );
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(err, MakoInstallError::InstallerMismatch),
        "{err:?}"
    );
    assert!(runner.installer_calls().is_empty());
    assert!(!sb.staging().exists());
}

#[test]
fn a_malformed_manifest_is_refused() {
    let sb = Sandbox::new();
    let tarball = build_tarball(
        sb.work(),
        &TarOpts {
            bad_manifest: true,
            ..TarOpts::default()
        },
    );
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(err, MakoInstallError::InvalidManifest { line: 1 }),
        "{err:?}"
    );
    assert!(runner.installer_calls().is_empty());
    assert!(!sb.staging().exists());
}

#[test]
fn a_tarball_without_a_version_file_is_refused() {
    let sb = Sandbox::new();
    let tarball = build_tarball(
        sb.work(),
        &TarOpts {
            no_version_file: true,
            ..TarOpts::default()
        },
    );
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(&err, MakoInstallError::MissingFile(n) if n == "MAKO-Renderer-version.txt"),
        "{err:?}"
    );
    assert!(runner.installer_calls().is_empty());
    assert!(!sb.staging().exists());
}

#[test]
fn an_incomplete_install_is_an_error_listing_the_missing_files() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::DropFile("bin/mako-ui"));
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    match err {
        MakoInstallError::Incomplete { missing } => assert_eq!(missing, vec!["bin/mako-ui"]),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(runner.installer_calls().len(), 1);
    assert!(!sb.staging().exists());
}

#[test]
fn a_failing_installer_is_reported_with_its_stderr() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Fail(3));
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(&err, MakoInstallError::InstallerFailed { code: Some(3), stderr } if stderr == "boom"),
        "{err:?}"
    );
    assert!(!sb.staging().exists());
}

#[test]
fn a_timeout_from_the_runner_is_passed_through_and_staging_is_removed() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = |spec: &CommandSpec| -> Result<CommandOutput, HostError> {
        if spec.argv[0] == "pacman" {
            return Ok(fail_output(1, ""));
        }
        Err(HostError::Timeout)
    };
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(err, MakoInstallError::Runner(HostError::Timeout)),
        "{err:?}"
    );
    assert!(!sb.staging().exists());
}

#[test]
fn a_corrupt_tarball_fails_and_leaves_no_staging_directory() {
    let sb = Sandbox::new();
    let tarball = sb.work().join("broken.tar.xz");
    put(&tarball, b"this is not an xz stream");
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(matches!(err, MakoInstallError::Extract(_)), "{err:?}");
    assert!(!sb.staging().exists());
}

#[test]
fn a_non_empty_staging_directory_is_left_untouched() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    put(&sb.staging().join("precious.txt"), b"keep me");
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(err, MakoInstallError::StagingNotEmpty(_)),
        "{err:?}"
    );
    assert!(sb.staging().join("precious.txt").exists());
    assert!(runner.installer_calls().is_empty());
}

#[test]
fn an_empty_staging_directory_is_accepted_and_removed() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    fs::create_dir_all(sb.staging()).unwrap();
    let runner = FakeRunner::new(Mode::Complete);
    install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap();
    assert!(!sb.staging().exists());
}

fn assert_refused(sb: &Sandbox, expected: impl Fn(&InstallPolicy) -> bool) {
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    match err {
        MakoInstallError::Refused(policy) => assert!(expected(&policy), "{policy:?}"),
        other => panic!("unexpected {other:?}"),
    }
    assert!(runner.installer_calls().is_empty());
    assert!(!sb.staging().exists(), "nothing was extracted");
}

#[test]
fn install_is_refused_over_a_system_package() {
    let sb = Sandbox::new();
    make_system(&sb, "5.0.0");
    assert_refused(&sb, |p| {
        matches!(p, InstallPolicy::ManagedBySystemPackage { .. })
    });
}

#[test]
fn install_is_refused_over_a_decky_managed_renderer() {
    let sb = Sandbox::new();
    make_decky(&sb, Some("Decky MultiFrameGen"), "5.0.0");
    assert_refused(&sb, |p| {
        matches!(
            p,
            InstallPolicy::ManagedByDecky {
                plugin: DeckyPlugin::DeckyMultiFrameGen
            }
        )
    });
}

#[test]
fn install_is_refused_on_a_native_decky_conflict() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    make_decky(&sb, Some("Mako"), "5.0.0");
    assert_refused(&sb, |p| matches!(p, InstallPolicy::Conflict { .. }));
}

#[test]
fn install_is_refused_over_files_of_unknown_origin() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    fs::remove_file(sb.prefix().join(inventory::LEDGER)).unwrap();
    assert_refused(&sb, |p| matches!(p, InstallPolicy::UnknownOwner));
}

#[test]
fn install_is_refused_on_a_non_x86_64_host() {
    let mut sb = Sandbox::new();
    sb.env.host_arch = HostArch::Aarch64;
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Complete);
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(
            err,
            MakoInstallError::UnsupportedArchitecture(HostArch::Aarch64)
        ),
        "{err:?}"
    );
    assert!(runner.calls.borrow().is_empty());
    assert!(!sb.staging().exists());
}

#[test]
fn pacman_is_consulted_before_installing() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let mut runner = FakeRunner::new(Mode::Complete);
    runner.pacman = Some("mako-renderer-bin 5.0.0-1\n");
    let err = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap_err();
    assert!(
        matches!(
            err,
            MakoInstallError::Refused(InstallPolicy::ManagedBySystemPackage { .. })
        ),
        "{err:?}"
    );
}

// ---------------------------------------------------------------------------
// Configuration state
// ---------------------------------------------------------------------------

fn write_conf(sb: &Sandbox, text: &str) {
    put(&sb.env.config_dir().join("conf.toml"), text.as_bytes());
}

#[test]
fn config_state_reports_without_ever_writing() {
    let sb = Sandbox::new();
    assert_eq!(
        ensure_default_config(&sb.env),
        ConfigStatus::NeedsFirstRunOfMakoUi
    );
    assert!(!sb.env.config_dir().exists(), "nothing was created");

    write_conf(
        &sb,
        "version = 2\ncurrent_profile = \"mako\"\n[[profile]]\nname = \"mako\"\n",
    );
    assert_eq!(
        ensure_default_config(&sb.env),
        ConfigStatus::DefaultProfilePresent
    );

    write_conf(
        &sb,
        "version = 2\n[[profile]]\nname = \"4x FG / 85% [Performance]\"\n[[profile]]\nname = \"2x FG\"\n",
    );
    assert_eq!(
        ensure_default_config(&sb.env),
        ConfigStatus::DefaultProfileAbsent
    );

    write_conf(&sb, "version = 2\n");
    assert_eq!(
        ensure_default_config(&sb.env),
        ConfigStatus::DefaultProfileAbsent
    );

    write_conf(&sb, "this is = = not toml");
    assert_eq!(ensure_default_config(&sb.env), ConfigStatus::Unreadable);
}

#[test]
fn install_report_includes_the_state_of_an_existing_config() {
    let sb = Sandbox::new();
    write_conf(&sb, "version = 2\n[[profile]]\nname = \"mako\"\n");
    let before = fs::read(sb.env.config_dir().join("conf.toml")).unwrap();
    let tarball = build_tarball(sb.work(), &TarOpts::default());
    let runner = FakeRunner::new(Mode::Complete);
    let report = install_native(&sb.env, &tarball, &sb.staging(), &runner).unwrap();
    assert_eq!(report.config, ConfigStatus::DefaultProfilePresent);
    assert_eq!(
        fs::read(sb.env.config_dir().join("conf.toml")).unwrap(),
        before
    );
}

// ---------------------------------------------------------------------------
// uninstall_native
// ---------------------------------------------------------------------------

#[test]
fn uninstall_runs_the_installed_uninstaller_and_keeps_the_configuration() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    write_conf(&sb, "version = 2\n");
    let runner = FakeRunner::new(Mode::Complete);

    let report = uninstall_native(&sb.env, &runner, false).unwrap();

    assert!(report.configuration_kept);
    assert!(sb.env.config_dir().join("conf.toml").exists());
    assert!(inventory::scan(&sb.prefix()).present.is_empty());
    let calls = runner.installer_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].argv,
        vec![
            sb.prefix().join("bin/mako-installer").display().to_string(),
            "--uninstall".to_string()
        ]
    );
    assert_eq!(
        FakeRunner::env_of(&calls[0], "MAKO_INSTALLER_ASSUME_YES").as_deref(),
        Some("1")
    );
}

#[test]
fn uninstall_passes_the_purge_flag_only_when_asked() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    write_conf(&sb, "version = 2\n");
    let runner = FakeRunner::new(Mode::Complete);
    let report = uninstall_native(&sb.env, &runner, true).unwrap();
    assert!(!report.configuration_kept);
    assert_eq!(
        runner.installer_calls()[0].argv.last().map(String::as_str),
        Some("--purge-configuration")
    );
}

#[test]
fn uninstall_reports_files_the_installer_preserved() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::new(Mode::KeepOnUninstall("bin/mako-cli"));
    let err = uninstall_native(&sb.env, &runner, false).unwrap_err();
    match err {
        MakoInstallError::UninstallIncomplete { remaining } => {
            assert_eq!(remaining, vec!["bin/mako-cli"]);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn uninstall_reports_a_failing_uninstaller() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::new(Mode::Fail(1));
    let err = uninstall_native(&sb.env, &runner, false).unwrap_err();
    assert!(
        matches!(err, MakoInstallError::InstallerFailed { code: Some(1), .. }),
        "{err:?}"
    );
    assert!(
        inventory::scan(&sb.prefix()).is_complete(),
        "nothing was removed"
    );
}

#[test]
fn uninstall_refuses_without_a_managed_native_install() {
    let sb = Sandbox::new();
    let runner = FakeRunner::new(Mode::Complete);
    assert!(matches!(
        uninstall_native(&sb.env, &runner, false).unwrap_err(),
        MakoInstallError::NotInstalled
    ));

    make_native(&sb, "5.0.0");
    fs::remove_file(sb.prefix().join(inventory::LEDGER)).unwrap();
    assert!(matches!(
        uninstall_native(&sb.env, &runner, false).unwrap_err(),
        MakoInstallError::NotManaged
    ));
    assert!(runner.installer_calls().is_empty());
}

#[test]
fn uninstall_refuses_when_a_decky_renderer_is_present() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    make_decky(&sb, Some("Mako"), "5.0.0");
    let runner = FakeRunner::new(Mode::Complete);
    assert!(matches!(
        uninstall_native(&sb.env, &runner, false).unwrap_err(),
        MakoInstallError::DeckyPresent
    ));
    assert!(runner.installer_calls().is_empty());
}

#[test]
fn uninstall_needs_the_installed_uninstaller() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    fs::remove_file(sb.prefix().join("bin/mako-installer")).unwrap();
    let runner = FakeRunner::new(Mode::Complete);
    assert!(matches!(
        uninstall_native(&sb.env, &runner, false).unwrap_err(),
        MakoInstallError::UninstallerMissing
    ));
}

// ---------------------------------------------------------------------------
// Runner and Lossless Scaling
// ---------------------------------------------------------------------------

#[test]
fn the_host_runner_passes_environment_variables() {
    let runner = HostCommandRunner {
        host: HostEnv::default(),
    };
    let spec = CommandSpec {
        argv: vec!["printenv".into(), "FGSA_TEST_VALUE".into()],
        env: vec![("FGSA_TEST_VALUE".into(), "hello".into())],
        timeout: Duration::from_secs(10),
    };
    let out = runner.run(&spec).unwrap();
    assert!(out.success());
    assert_eq!(out.stdout.trim(), "hello");
}

#[test]
fn finds_lossless_scaling_in_any_steam_library() {
    let tmp = tempfile::tempdir().unwrap();
    let first = tmp.path().join("lib1");
    let second = tmp.path().join("lib2");
    fs::create_dir_all(first.join("steamapps/common")).unwrap();
    let dll = second.join("steamapps/common/Lossless Scaling/Lossless.dll");
    put(&dll, b"MZ");
    assert_eq!(
        find_lossless_scaling(&[first.clone(), second.clone()]),
        Some(dll)
    );
    assert_eq!(find_lossless_scaling(&[first]), None);
    assert_eq!(find_lossless_scaling(&[] as &[PathBuf]), None);
}
