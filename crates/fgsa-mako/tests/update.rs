#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::sha256_file;
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::config::{GameKey, MakoConfig};
use fgsa_mako::install::{
    CommandSpec, DeckyPlugin, Detection, HostArch, InstallPolicy, MakoEnv, MakoInstall,
    MakoInstallError, Runner, detect,
};
use fgsa_mako::inventory::{self, Group, INVENTORY};
use fgsa_mako::layers::LayerOwner;
use fgsa_mako::settings::Generation;
use fgsa_mako::update::*;
use fgsa_mako::version::{Capabilities, MakoVersion, installed_version};
use fgsa_updater::fetch::{FetchError, Opener};
use fgsa_updater::github::Release;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};
use tempfile::TempDir;

const LIB_MARKER: &str =
    "MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=";
const INSTALLER_BODY: &[u8] = b"#!/usr/bin/env bash\necho fake installer\n";

// ---------------------------------------------------------------------------
// Sandbox
// ---------------------------------------------------------------------------

struct Sandbox {
    tmp: TempDir,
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
        Self { tmp, env }
    }

    fn prefix(&self) -> PathBuf {
        self.env.prefix()
    }

    fn conf(&self) -> PathBuf {
        self.env.config_dir().join("conf.toml")
    }

    fn data_dir(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn work(&self) -> &Path {
        self.tmp.path()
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

fn layer_json(library_path: &str) -> String {
    format!(
        r#"{{"file_format_version":"1.0.0","layer":{{"name":"VK_LAYER_MAKO_render","type":"GLOBAL","library_path":"{library_path}","api_version":"1.3.0"}}}}"#
    )
}

const LEDGER_LINE: &str =
    "0000000000000000000000000000000000000000000000000000000000000000  bin/mako-launch\n";

fn write_standalone_state(prefix: &Path, version: &str) {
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
        layer_json("../../../../lib/libmako-render.so").as_bytes(),
    );
    put(
        &prefix.join("share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
        layer_json("../../../lib/libmako-render.so").as_bytes(),
    );
}

/// A complete standalone install of `version`.
fn make_native(sb: &Sandbox, version: &str) {
    let prefix = sb.prefix();
    for entry in INVENTORY.iter().filter(|e| e.group != Group::Optional) {
        put(&entry.under(&prefix), b"x");
    }
    write_standalone_state(&prefix, version);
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
        layer_json("../../../lib/libmako-render.so").as_bytes(),
    );
    put(
        &root.join("usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt"),
        format!("{version}\n").as_bytes(),
    );
}

fn make_decky(sb: &Sandbox, version: &str) {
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
    let json = layer_json(lib.to_str().unwrap());
    for manifest in [
        "share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
    ] {
        put(&prefix.join(manifest), json.as_bytes());
    }
    put(
        &sb.env.home.join("homebrew/plugins/Mako/plugin.json"),
        b"{}",
    );
}

fn output(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

// ---------------------------------------------------------------------------
// Fake runner: pacman, MAKO's installer and mako-cli
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Installer {
    /// Install every inventory file plus version state for 5.0.0.
    Complete,
    /// Exit with this code and install nothing.
    Fail(i32),
}

#[derive(Clone)]
enum Validator {
    Accept,
    Reject(&'static str),
    CannotRun,
}

struct FakeRunner {
    installer: Installer,
    validator: Validator,
    installer_runs: Cell<usize>,
    /// (argv, content of the file at validation time).
    validations: RefCell<Vec<(Vec<String>, String)>>,
}

impl FakeRunner {
    fn new(installer: Installer, validator: Validator) -> Self {
        Self {
            installer,
            validator,
            installer_runs: Cell::new(0),
            validations: RefCell::new(Vec::new()),
        }
    }

    fn ok() -> Self {
        Self::new(Installer::Complete, Validator::Accept)
    }
}

impl Runner for FakeRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        if spec.argv[0] == "pacman" {
            return Ok(output(1, "", "error: package not found"));
        }
        if spec.argv.get(1).map(String::as_str) == Some("validate") {
            let conf = spec.argv.last().unwrap();
            let text = fs::read_to_string(conf).unwrap_or_default();
            self.validations
                .borrow_mut()
                .push((spec.argv.clone(), text));
            return match &self.validator {
                Validator::Accept => Ok(output(0, "", "ok")),
                Validator::Reject(message) => Ok(output(1, "", message)),
                Validator::CannotRun => Err(HostError::Timeout),
            };
        }
        self.installer_runs.set(self.installer_runs.get() + 1);
        if let Installer::Fail(code) = self.installer {
            return Ok(output(code, "", "boom"));
        }
        let prefix = PathBuf::from(
            spec.env
                .iter()
                .find(|(k, _)| k == "MAKO_INSTALL_PREFIX")
                .map(|(_, v)| v.clone())
                .unwrap(),
        );
        for entry in INVENTORY.iter().filter(|e| e.group != Group::Optional) {
            put(&entry.under(&prefix), b"installed");
        }
        write_standalone_state(&prefix, "5.0.0");
        Ok(output(0, "", ""))
    }
}

// ---------------------------------------------------------------------------
// Fake tarball and manifest component
// ---------------------------------------------------------------------------

fn sha_of(work: &Path, bytes: &[u8]) -> String {
    let path = work.join("sha-probe");
    fs::write(&path, bytes).unwrap();
    sha256_file(&path).unwrap()
}

fn build_tarball(work: &Path) -> PathBuf {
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
    add("Install MAKO Renderer", INSTALLER_BODY, 0o644);
    add("MAKO-Renderer-version.txt", b"5.0.0\n", 0o644);
    add(
        "MAKO-Renderer-install-manifest.txt",
        manifest.as_bytes(),
        0o644,
    );
    for (name, bytes, mode) in &payload {
        add(name, bytes, *mode);
    }
    builder
        .into_inner()
        .unwrap()
        .finish()
        .unwrap()
        .flush()
        .unwrap();
    path
}

fn asset(name: &str, kind: &str, bytes_hash: &str, size: u64) -> Asset {
    Asset {
        name: name.into(),
        url: format!("https://example.invalid/{name}"),
        sha256: bytes_hash.into(),
        size,
        archive: ArchiveKind::TarXz,
        members: Vec::new(),
        when: Some(BTreeMap::from([("kind".to_string(), kind.to_string())])),
    }
}

/// A manifest component whose native asset describes `tarball`.
fn component_for(tarball: &Path, version: &str) -> ComponentEntry {
    let size = fs::metadata(tarball).unwrap().len();
    let hash = sha256_file(tarball).unwrap();
    ComponentEntry {
        version: version.into(),
        supported: None,
        notes: None,
        experimental: false,
        assets: vec![
            asset("MAKO-Renderer-v5.0.0-linux.tar.xz", "native", &hash, size),
            asset(
                "MAKO-Renderer-v5.0.0-flatpaks.tar.xz",
                "flatpak",
                &"f".repeat(64),
                100,
            ),
            asset(
                "mako-renderer-bin.pkg.tar.zst",
                "arch",
                &"e".repeat(64),
                100,
            ),
        ],
    }
}

/// A component for the check tests, which never download.
fn plain_component(version: &str) -> ComponentEntry {
    ComponentEntry {
        version: version.into(),
        supported: None,
        notes: None,
        experimental: false,
        assets: vec![
            asset("native.tar.xz", "native", &"a".repeat(64), 10),
            asset("flatpaks.tar.xz", "flatpak", &"b".repeat(64), 10),
        ],
    }
}

struct BytesOpener {
    bytes: Vec<u8>,
    opened: Cell<usize>,
}

impl BytesOpener {
    fn serving(path: &Path) -> Self {
        Self {
            bytes: fs::read(path).unwrap(),
            opened: Cell::new(0),
        }
    }
}

impl Opener for BytesOpener {
    fn open(&self, _url: &str) -> Result<Box<dyn std::io::Read>, FetchError> {
        self.opened.set(self.opened.get() + 1);
        Ok(Box::new(Cursor::new(self.bytes.clone())))
    }
}

fn release(tag: &str, draft: bool, prerelease: bool) -> Release {
    Release {
        tag: tag.into(),
        name: tag.into(),
        draft,
        prerelease,
        published_at: None,
        assets: Vec::new(),
    }
}

fn native_detection(version: Option<&str>, managed: bool) -> Detection {
    Detection {
        installs: vec![MakoInstall::Native {
            prefix: PathBuf::from("/home/u/.local"),
            version: version.map(str::to_string),
            complete: true,
            managed,
        }],
        ownership: Some(LayerOwner::Standalone),
        layers: Vec::new(),
    }
}

fn v(major: u32, minor: u32, patch: u32) -> MakoVersion {
    MakoVersion::new(major, minor, patch)
}

// ---------------------------------------------------------------------------
// Versions
// ---------------------------------------------------------------------------

#[test]
fn parses_tags_and_plain_versions() {
    assert_eq!(MakoVersion::parse("render-v5.0.0"), Some(v(5, 0, 0)));
    assert_eq!(MakoVersion::parse("5.0.0"), Some(v(5, 0, 0)));
    assert_eq!(MakoVersion::parse("4.6.2"), Some(v(4, 6, 2)));
    assert_eq!(MakoVersion::parse("v4.5.0"), Some(v(4, 5, 0)));
    assert_eq!(MakoVersion::parse(" 5.0.0\n"), Some(v(5, 0, 0)));
    assert_eq!(MakoVersion::parse("4.6"), Some(v(4, 6, 0)));
    assert_eq!(MakoVersion::parse("5.0.0-1"), Some(v(5, 0, 0)));
}

#[test]
fn rejects_non_renderer_text() {
    for text in [
        "",
        "plugin-v5.0.0",
        "render-v",
        "latest",
        "5.0.0beta",
        "1.2.3.4",
        "5..0",
        "a.b.c",
        "99999999999.0.0",
    ] {
        assert_eq!(MakoVersion::parse(text), None, "{text:?}");
    }
}

#[test]
fn render_tags_exclude_plugin_tags() {
    assert_eq!(
        MakoVersion::from_render_tag("render-v4.6.0"),
        Some(v(4, 6, 0))
    );
    assert_eq!(MakoVersion::from_render_tag("plugin-v5.0.0"), None);
    assert_eq!(MakoVersion::from_render_tag("5.0.0"), None);
}

#[test]
fn versions_order_numerically() {
    assert!(v(4, 6, 2) < v(5, 0, 0));
    assert!(v(4, 10, 0) > v(4, 9, 9));
    assert!(v(5, 0, 1) > v(5, 0, 0));
    let mut versions = [v(5, 0, 0), v(3, 3, 0), v(4, 6, 0), v(4, 5, 0)];
    versions.sort();
    assert_eq!(versions, [v(3, 3, 0), v(4, 5, 0), v(4, 6, 0), v(5, 0, 0)]);
    assert_eq!(v(4, 6, 2).to_string(), "4.6.2");
}

#[test]
fn maps_versions_to_generations() {
    assert_eq!(v(3, 3, 0).generation(), Generation::V4_0);
    assert_eq!(v(4, 0, 0).generation(), Generation::V4_0);
    assert_eq!(v(4, 4, 9).generation(), Generation::V4_0);
    assert_eq!(v(4, 5, 0).generation(), Generation::V4_5);
    assert_eq!(v(4, 5, 9).generation(), Generation::V4_5);
    assert_eq!(v(4, 6, 0).generation(), Generation::V4_6);
    assert_eq!(v(4, 9, 0).generation(), Generation::V4_6);
    assert_eq!(v(5, 0, 0).generation(), Generation::V5_0);
    assert_eq!(v(5, 4, 9).generation(), Generation::V5_0);
    assert_eq!(v(5, 5, 0).generation(), Generation::V5_5);
    assert_eq!(v(6, 1, 0).generation(), Generation::V5_5);
}

#[test]
fn capabilities_follow_the_generation() {
    let c40 = v(4, 0, 0).capabilities();
    assert!(!c40.mako_fg && !c40.power_sets && !c40.gpu_headroom && !c40.hdr_quality);
    assert_eq!(c40, Capabilities::baseline());

    let c45 = v(4, 5, 0).capabilities();
    assert!(c45.power_sets && c45.gpu_headroom);
    assert!(!c45.mako_fg && !c45.adaptive_target_refresh_rate && !c45.hdr_quality);

    let c46 = v(4, 6, 2).capabilities();
    assert!(c46.power_sets && c46.adaptive_target_refresh_rate && c46.hdr_quality);
    assert!(!c46.mako_fg && !c46.mailbox_presentation_compatibility);

    let c50 = v(5, 0, 0).capabilities();
    assert!(c50.mako_fg && c50.power_sets && c50.mailbox_presentation_compatibility);
}

#[test]
fn installed_version_comes_from_detection() {
    let sb = Sandbox::new();
    assert_eq!(installed_version(&detect(&sb.env, None)), None);

    make_native(&sb, "4.6.2");
    assert_eq!(installed_version(&detect(&sb.env, None)), Some(v(4, 6, 2)));
}

#[test]
fn installed_version_of_system_and_decky_installs() {
    let sb = Sandbox::new();
    make_system(&sb, "4.5.0");
    assert_eq!(installed_version(&detect(&sb.env, None)), Some(v(4, 5, 0)));

    let sb = Sandbox::new();
    make_decky(&sb, "5.0.0");
    assert_eq!(installed_version(&detect(&sb.env, None)), Some(v(5, 0, 0)));
}

#[test]
fn installed_version_prefers_decky_only_when_it_owns_the_layer() {
    let detection = |ownership| Detection {
        installs: vec![
            MakoInstall::Native {
                prefix: PathBuf::from("/h/.local"),
                version: Some("4.6.0".into()),
                complete: true,
                managed: true,
            },
            MakoInstall::DeckyManaged {
                plugin: DeckyPlugin::MakoDecky,
                version: Some("5.0.0".into()),
                payload_present: true,
            },
        ],
        ownership,
        layers: Vec::new(),
    };
    assert_eq!(
        installed_version(&detection(Some(LayerOwner::Decky))),
        Some(v(5, 0, 0))
    );
    assert_eq!(
        installed_version(&detection(Some(LayerOwner::Standalone))),
        Some(v(4, 6, 0))
    );
}

#[test]
fn unparsable_installed_version_is_none() {
    let detection = native_detection(Some("weird"), true);
    assert_eq!(installed_version(&detection), None);
    assert_eq!(installed_version(&native_detection(None, true)), None);
}

// ---------------------------------------------------------------------------
// check
// ---------------------------------------------------------------------------

#[test]
fn not_installed_reports_whether_installing_is_possible() {
    let component = plain_component("5.0.0");
    assert_eq!(
        check(&Detection::default(), &component, None),
        UpdateStatus::NotInstalled { can_install: true }
    );
    let mut without_native = plain_component("5.0.0");
    without_native.assets.retain(|a| {
        a.when
            .as_ref()
            .and_then(|w| w.get("kind"))
            .map(String::as_str)
            != Some("native")
    });
    assert_eq!(
        check(&Detection::default(), &without_native, None),
        UpdateStatus::NotInstalled { can_install: false }
    );
}

#[test]
fn up_to_date_when_versions_match() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("5.0.0"), true);
    assert_eq!(check(&detection, &component, None), UpdateStatus::UpToDate);
}

#[test]
fn newer_installed_than_manifest_is_up_to_date_not_a_downgrade() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("5.1.0"), true);
    assert_eq!(check(&detection, &component, None), UpdateStatus::UpToDate);
}

#[test]
fn update_available_targets_the_manifest_version() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("4.6.2"), true);
    assert_eq!(
        check(&detection, &component, None),
        UpdateStatus::UpdateAvailable {
            installed: Some(v(4, 6, 2)),
            target: v(5, 0, 0)
        }
    );
}

#[test]
fn unknown_installed_version_counts_as_update_available() {
    let component = plain_component("5.0.0");
    let detection = native_detection(None, true);
    assert_eq!(
        check(&detection, &component, None),
        UpdateStatus::UpdateAvailable {
            installed: None,
            target: v(5, 0, 0)
        }
    );
}

#[test]
fn newer_upstream_is_informational_and_ignores_plugin_tags() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("5.0.0"), true);
    let releases = [
        release("plugin-v9.0.0", false, false),
        release("render-v5.1.0", false, false),
        release("render-v6.0.0", true, false),
        release("render-v7.0.0-rc", false, true),
        release("render-v4.6.0", false, false),
    ];
    assert_eq!(
        check(&detection, &component, Some(&releases)),
        UpdateStatus::NewerUpstream { latest: v(5, 1, 0) }
    );
}

#[test]
fn upstream_without_anything_newer_is_up_to_date() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("5.0.0"), true);
    let same = [
        release("render-v5.0.0", false, false),
        release("render-v4.6.0", false, false),
    ];
    assert_eq!(
        check(&detection, &component, Some(&same)),
        UpdateStatus::UpToDate
    );
    let only_plugins = [release("plugin-v6.0.0", false, false)];
    assert_eq!(
        check(&detection, &component, Some(&only_plugins)),
        UpdateStatus::UpToDate
    );
    assert_eq!(
        check(&detection, &component, Some(&[])),
        UpdateStatus::UpToDate
    );
}

#[test]
fn manifest_update_wins_over_newer_upstream() {
    let component = plain_component("5.0.0");
    let detection = native_detection(Some("4.6.0"), true);
    let releases = [release("render-v5.1.0", false, false)];
    assert!(matches!(
        check(&detection, &component, Some(&releases)),
        UpdateStatus::UpdateAvailable { target, .. } if target == v(5, 0, 0)
    ));
}

#[test]
fn system_package_is_managed_elsewhere_with_a_package_manager_hint() {
    let sb = Sandbox::new();
    make_system(&sb, "5.0.0");
    let detection = detect(&sb.env, None);
    assert_eq!(
        check(&detection, &plain_component("5.0.0"), None),
        UpdateStatus::ManagedElsewhere {
            by: ManagedBy::SystemPackage {
                package: "mako-renderer-bin",
                manager: PackageManager::Pacman,
                installed: Some(v(5, 0, 0)),
            }
        }
    );
}

#[test]
fn decky_install_is_managed_elsewhere() {
    let sb = Sandbox::new();
    make_decky(&sb, "4.6.0");
    let detection = detect(&sb.env, None);
    assert_eq!(
        check(&detection, &plain_component("5.0.0"), None),
        UpdateStatus::ManagedElsewhere {
            by: ManagedBy::Decky {
                plugin: DeckyPlugin::MakoDecky,
                installed: Some(v(4, 6, 0)),
            }
        }
    );
}

#[test]
fn conflict_and_unknown_owner_are_blocked() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    make_decky(&sb, "5.0.0");
    let detection = detect(&sb.env, None);
    let status = check(&detection, &plain_component("5.0.0"), None);
    assert!(matches!(
        status,
        UpdateStatus::Blocked {
            policy: InstallPolicy::Conflict { .. }
        }
    ));

    let unmanaged = native_detection(Some("5.0.0"), false);
    assert_eq!(
        check(&unmanaged, &plain_component("5.0.0"), None),
        UpdateStatus::Blocked {
            policy: InstallPolicy::UnknownOwner
        }
    );
}

#[test]
fn invalid_manifest_version_is_reported() {
    let detection = native_detection(Some("4.6.0"), true);
    assert_eq!(
        check(&detection, &plain_component("not-a-version"), None),
        UpdateStatus::ManifestVersionInvalid {
            version: "not-a-version".into()
        }
    );
}

#[test]
fn check_works_on_real_detection() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.2");
    let detection = detect(&sb.env, None);
    assert_eq!(
        check(&detection, &plain_component("5.0.0"), None),
        UpdateStatus::UpdateAvailable {
            installed: Some(v(4, 6, 2)),
            target: v(5, 0, 0)
        }
    );
}

#[test]
fn flatpak_asset_matches_only_the_pinned_release() {
    let component = plain_component("5.0.0");
    let found = flatpak_asset(&component, &v(5, 0, 0)).unwrap();
    assert_eq!(found.name, "flatpaks.tar.xz");
    assert!(flatpak_asset(&component, &v(4, 6, 2)).is_none());

    let mut none = plain_component("5.0.0");
    none.assets.retain(|a| a.name != "flatpaks.tar.xz");
    assert!(flatpak_asset(&none, &v(5, 0, 0)).is_none());
}

#[test]
fn latest_render_version_filters_tags() {
    assert_eq!(latest_render_version(&[]), None);
    let releases = [
        release("plugin-v5.0.0", false, false),
        release("render-v4.6.0", false, false),
        release("render-v5.0.0", false, false),
        release("render-v9.0.0", true, false),
    ];
    assert_eq!(latest_render_version(&releases), Some(v(5, 0, 0)));
}

// ---------------------------------------------------------------------------
// update_native
// ---------------------------------------------------------------------------

#[test]
fn fresh_install_downloads_installs_and_creates_the_configuration() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let opener = BytesOpener::serving(&tarball);
    let runner = FakeRunner::ok();
    let mut events = Vec::new();

    let report = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &opener,
        &runner,
        &mut |p| events.push(p),
    )
    .unwrap();

    assert_eq!(report.from, None);
    assert_eq!(report.to, v(5, 0, 0));
    assert_eq!(report.prefix, sb.prefix());
    assert_eq!(
        report.config.unwrap(),
        ConfigInit::Created { path: sb.conf() }
    );
    assert!(sb.conf().is_file());
    assert_eq!(runner.installer_runs.get(), 1);
    assert_eq!(opener.opened.get(), 1);

    assert!(
        events
            .iter()
            .any(|e| matches!(e, UpdateProgress::Downloading { done, total } if done == total))
    );
    let order: Vec<&str> = events
        .iter()
        .map(|e| match e {
            UpdateProgress::Downloading { .. } => "download",
            UpdateProgress::Installing => "install",
            UpdateProgress::Configuring => "configure",
        })
        .collect();
    let first_install = order.iter().position(|e| *e == "install").unwrap();
    assert!(order[..first_install].iter().all(|e| *e == "download"));
    assert_eq!(order.last(), Some(&"configure"));

    // Nothing is left in the data directory.
    let leftovers = |name: &str| {
        fs::read_dir(sb.data_dir().join(name))
            .map(|d| d.count())
            .unwrap_or(0)
    };
    assert_eq!(leftovers("mako-download"), 0);
    assert!(!sb.data_dir().join("mako-staging").exists());
}

#[test]
fn update_reports_old_and_new_version_and_keeps_an_existing_configuration() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.2");
    let existing = "version = 2\n\n[[profile]]\nname = \"mine\"\n";
    put(&sb.conf(), existing.as_bytes());
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let runner = FakeRunner::ok();

    let report = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &runner,
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(report.from, Some(v(4, 6, 2)));
    assert_eq!(report.to, v(5, 0, 0));
    assert_eq!(
        report.config.unwrap(),
        ConfigInit::AlreadyExists { path: sb.conf() }
    );
    assert_eq!(fs::read_to_string(sb.conf()).unwrap(), existing);
    assert!(runner.validations.borrow().is_empty());
}

#[test]
fn a_stale_staging_directory_does_not_block_the_update() {
    let sb = Sandbox::new();
    put(&sb.data_dir().join("mako-staging/leftover"), b"x");
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let result = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &FakeRunner::ok(),
        &mut |_| {},
    );
    assert!(result.is_ok());
}

#[test]
fn failed_installer_surfaces_the_typed_error_and_keeps_the_old_install() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.2");
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let runner = FakeRunner::new(Installer::Fail(3), Validator::Accept);

    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &runner,
        &mut |_| {},
    )
    .unwrap_err();

    assert!(matches!(
        err,
        UpdateError::Install(MakoInstallError::InstallerFailed { code: Some(3), .. })
    ));
    assert_eq!(installed_version(&detect(&sb.env, None)), Some(v(4, 6, 2)));
    assert!(!sb.conf().exists());
    assert!(!sb.data_dir().join("mako-staging").exists());
    assert!(runner.validations.borrow().is_empty());
}

#[test]
fn a_download_that_fails_verification_never_reaches_the_installer() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work());
    let mut component = component_for(&tarball, "5.0.0");
    component.assets[0].sha256 = "0".repeat(64);
    let runner = FakeRunner::ok();

    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &runner,
        &mut |_| {},
    )
    .unwrap_err();

    assert!(matches!(
        err,
        UpdateError::Download(FetchError::HashMismatch { .. })
    ));
    assert_eq!(runner.installer_runs.get(), 0);
    assert!(!sb.prefix().join("bin/mako-launch").exists());
}

#[test]
fn a_download_of_the_wrong_size_is_rejected() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work());
    let mut component = component_for(&tarball, "5.0.0");
    component.assets[0].size -= 1;
    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &FakeRunner::ok(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(
        err,
        UpdateError::Download(FetchError::SizeMismatch { .. })
    ));
}

#[test]
fn refused_policy_stops_before_downloading() {
    let sb = Sandbox::new();
    make_system(&sb, "5.0.0");
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let opener = BytesOpener::serving(&tarball);
    let runner = FakeRunner::ok();

    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &opener,
        &runner,
        &mut |_| {},
    )
    .unwrap_err();

    assert!(matches!(
        err,
        UpdateError::Install(MakoInstallError::Refused(
            InstallPolicy::ManagedBySystemPackage { .. }
        ))
    ));
    assert_eq!(opener.opened.get(), 0);
    assert_eq!(runner.installer_runs.get(), 0);
}

#[test]
fn unsupported_architecture_stops_before_downloading() {
    let mut sb = Sandbox::new();
    sb.env.host_arch = HostArch::Aarch64;
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let opener = BytesOpener::serving(&tarball);
    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &opener,
        &FakeRunner::ok(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(
        err,
        UpdateError::Install(MakoInstallError::UnsupportedArchitecture(HostArch::Aarch64))
    ));
    assert_eq!(opener.opened.get(), 0);
}

#[test]
fn missing_native_asset_and_bad_manifest_version_are_typed_errors() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work());
    let opener = BytesOpener::serving(&tarball);

    let mut component = component_for(&tarball, "5.0.0");
    component.assets.remove(0);
    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &opener,
        &FakeRunner::ok(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, UpdateError::NoNativeAsset));

    let component = component_for(&tarball, "garbage");
    let err = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &opener,
        &FakeRunner::ok(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, UpdateError::InvalidManifestVersion(v) if v == "garbage"));
    assert_eq!(opener.opened.get(), 0);
}

#[test]
fn rejected_initial_configuration_does_not_fail_the_install() {
    let sb = Sandbox::new();
    let tarball = build_tarball(sb.work());
    let component = component_for(&tarball, "5.0.0");
    let runner = FakeRunner::new(Installer::Complete, Validator::Reject("bad profile"));

    let report = update_native(
        &sb.env,
        &component,
        &sb.data_dir(),
        &BytesOpener::serving(&tarball),
        &runner,
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(report.to, v(5, 0, 0));
    assert!(matches!(
        report.config,
        Err(ConfigInitError::Rejected { ref details }) if details == "bad profile"
    ));
    assert!(!sb.conf().exists());
    assert_eq!(installed_version(&detect(&sb.env, None)), Some(v(5, 0, 0)));
}

// ---------------------------------------------------------------------------
// Initial configuration
// ---------------------------------------------------------------------------

fn parse_doc(text: &str) -> toml_edit::DocumentMut {
    text.parse().unwrap()
}

#[test]
fn initial_configuration_has_the_decky_shape_and_a_default_profile_named_mako() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::ok();

    let result = ensure_initial_config(&sb.env, &runner).unwrap();
    assert_eq!(result, ConfigInit::Created { path: sb.conf() });

    let text = fs::read_to_string(sb.conf()).unwrap();
    let doc = parse_doc(&text);
    assert_eq!(doc["version"].as_integer(), Some(2));
    assert_eq!(doc["current_profile"].as_str(), Some("mako"));
    assert_eq!(doc["global"]["allow_fp16"].as_bool(), Some(true));
    assert!(doc["global"].get("dll").is_none());

    let profiles = doc["profile"].as_array_of_tables().unwrap();
    assert_eq!(profiles.len(), 1);
    let profile = profiles.get(0).unwrap();
    assert_eq!(profile["name"].as_str(), Some("mako"));
    assert!(profile.get("active_in").is_none());
    assert!(profile.get("gpu").is_none());
    assert_eq!(profile["frame_generation_model"].as_str(), Some("mako-fg"));
    assert_eq!(profile["mako_fg_mode"].as_str(), Some("balanced"));
    assert_eq!(profile["multiplier"].as_integer(), Some(2));
    assert_eq!(profile["target_fps"].as_integer(), Some(120));
    assert_eq!(profile["flow_scale"].as_float(), Some(0.8));
    assert_eq!(
        profile["dynamic_cadence_probe_interval_seconds"].as_float(),
        Some(2.0)
    );
    assert_eq!(profile["adaptive_auto_base_fps_cap"].as_bool(), Some(false));
    assert_eq!(profile["scaling_method"].as_str(), Some("mako"));
    assert_eq!(profile["pacing"].as_str(), Some("none"));
    assert!(profile.get("handheld").is_none());

    // Schema order: name, then provisioning, then model.
    let keys: Vec<&str> = profile.iter().map(|(k, _)| k).collect();
    assert_eq!(
        &keys[..4],
        [
            "name",
            "frame_generation_provisioned",
            "frame_generation_enabled",
            "frame_generation_model"
        ]
    );
    assert_eq!(keys.last(), Some(&"pacing"));
}

#[test]
fn initial_configuration_is_validated_with_mako_cli_before_it_stays() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::ok();
    ensure_initial_config(&sb.env, &runner).unwrap();

    let validations = runner.validations.borrow();
    assert_eq!(validations.len(), 1);
    let (argv, seen) = &validations[0];
    assert_eq!(
        argv,
        &vec![
            sb.prefix().join("bin/mako-cli").display().to_string(),
            "validate".to_string(),
            "-c".to_string(),
            sb.conf().display().to_string(),
        ]
    );
    assert_eq!(seen, &fs::read_to_string(sb.conf()).unwrap());
    // No backup or temp files next to the new file.
    let names: Vec<String> = fs::read_dir(sb.env.config_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["conf.toml"]);
}

#[test]
fn initial_configuration_is_usable_by_the_config_store() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    ensure_initial_config(&sb.env, &FakeRunner::ok()).unwrap();

    let mut config = MakoConfig::open(sb.env.config_dir()).unwrap();
    assert_eq!(ensure_default_profile(&config), DefaultProfile::Present);
    let (name, created) = config
        .upsert_game(
            &GameKey::Steam(42),
            "Some Game",
            &["Game.exe".to_string()],
            None,
        )
        .unwrap();
    assert!(created);
    let doc = parse_doc(&config.to_toml());
    let copied = doc["profile"]
        .as_array_of_tables()
        .unwrap()
        .iter()
        .find(|t| t["name"].as_str() == Some(name.as_str()))
        .unwrap();
    assert_eq!(copied["frame_generation_model"].as_str(), Some("mako-fg"));
}

#[test]
fn validator_rejection_leaves_nothing_behind() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::new(
        Installer::Complete,
        Validator::Reject("unsupported configuration version"),
    );

    let err = ensure_initial_config(&sb.env, &runner).unwrap_err();
    assert!(matches!(
        err,
        ConfigInitError::Rejected { ref details } if details == "unsupported configuration version"
    ));
    assert!(!sb.conf().exists());
    assert!(!sb.env.config_dir().exists());
}

#[test]
fn validator_rejection_keeps_a_preexisting_empty_config_directory() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    fs::create_dir_all(sb.env.config_dir()).unwrap();
    let runner = FakeRunner::new(Installer::Complete, Validator::Reject("no"));
    assert!(ensure_initial_config(&sb.env, &runner).is_err());
    assert!(sb.env.config_dir().is_dir());
    assert_eq!(fs::read_dir(sb.env.config_dir()).unwrap().count(), 0);
}

#[test]
fn validator_that_cannot_run_leaves_nothing_behind() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let runner = FakeRunner::new(Installer::Complete, Validator::CannotRun);
    let err = ensure_initial_config(&sb.env, &runner).unwrap_err();
    assert!(matches!(err, ConfigInitError::Runner(_)));
    assert!(!sb.conf().exists());
}

#[test]
fn without_mako_cli_nothing_is_written() {
    let sb = Sandbox::new();
    let runner = FakeRunner::ok();
    let err = ensure_initial_config(&sb.env, &runner).unwrap_err();
    assert!(matches!(err, ConfigInitError::ValidatorMissing));
    assert!(!sb.conf().exists());
    assert!(runner.validations.borrow().is_empty());
}

#[test]
fn existing_configuration_is_never_modified() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let existing = "# mine\nversion = 2\ncurrent_profile = \"x\"\n[[profile]]\nname = \"x\"\n";
    put(&sb.conf(), existing.as_bytes());
    let runner = FakeRunner::ok();

    let result = ensure_initial_config(&sb.env, &runner).unwrap();
    assert_eq!(result, ConfigInit::AlreadyExists { path: sb.conf() });
    assert_eq!(fs::read_to_string(sb.conf()).unwrap(), existing);
    assert!(runner.validations.borrow().is_empty());
    assert!(!sb.env.config_dir().join("conf.toml.fgsa.bak").exists());
}

#[test]
fn an_invalid_existing_configuration_is_left_alone_too() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    put(&sb.conf(), b"this is { not toml");
    assert_eq!(
        ensure_initial_config(&sb.env, &FakeRunner::ok()).unwrap(),
        ConfigInit::AlreadyExists { path: sb.conf() }
    );
    assert_eq!(fs::read(sb.conf()).unwrap(), b"this is { not toml");
}

#[test]
fn older_renderers_get_only_the_keys_they_know() {
    let sb = Sandbox::new();
    make_native(&sb, "4.6.2");
    ensure_initial_config(&sb.env, &FakeRunner::ok()).unwrap();
    let doc = parse_doc(&fs::read_to_string(sb.conf()).unwrap());
    let profile = doc["profile"]
        .as_array_of_tables()
        .unwrap()
        .get(0)
        .unwrap()
        .clone();
    assert!(profile.get("frame_generation_model").is_none());
    assert!(profile.get("mako_fg_mode").is_none());
    assert!(profile.get("mailbox_presentation_compatibility").is_none());
    assert!(profile.get("hdr_quality").is_some());
    assert!(profile.get("adaptive_target_refresh_rate").is_some());
    assert_eq!(profile["name"].as_str(), Some("mako"));

    let text = initial_config_text(Generation::V4_0, None);
    let doc = parse_doc(&text);
    let profile = doc["profile"]
        .as_array_of_tables()
        .unwrap()
        .get(0)
        .unwrap()
        .clone();
    assert!(profile.get("gpu_headroom_percent").is_none());
    assert!(profile.get("hdr_quality").is_none());
    assert!(profile.get("multiplier").is_some());
}

#[test]
fn a_detected_lossless_dll_is_recorded_in_the_global_section() {
    let sb = Sandbox::new();
    make_native(&sb, "5.0.0");
    let dll = Path::new("/games/Lossless Scaling/Lossless.dll");
    ensure_initial_config_with_dll(&sb.env, &FakeRunner::ok(), Some(dll)).unwrap();
    let doc = parse_doc(&fs::read_to_string(sb.conf()).unwrap());
    assert_eq!(
        doc["global"]["dll"].as_str(),
        Some("/games/Lossless Scaling/Lossless.dll")
    );
    assert_eq!(doc["global"]["allow_fp16"].as_bool(), Some(true));
}

// ---------------------------------------------------------------------------
// Template profile
// ---------------------------------------------------------------------------

fn config_with(sb: &Sandbox, toml: &str) -> MakoConfig {
    put(&sb.conf(), toml.as_bytes());
    MakoConfig::open(sb.env.config_dir()).unwrap()
}

#[test]
fn the_mako_profile_is_the_default_when_present() {
    let sb = Sandbox::new();
    let config = config_with(
        &sb,
        "version = 2\ncurrent_profile = \"b\"\n[[profile]]\nname = \"b\"\n[[profile]]\nname = \"mako\"\n",
    );
    let found = ensure_default_profile(&config);
    assert_eq!(found, DefaultProfile::Present);
    assert_eq!(found.template(), Some("mako"));
}

#[test]
fn without_mako_the_current_profile_is_the_template() {
    let sb = Sandbox::new();
    let config = config_with(
        &sb,
        "version = 2\ncurrent_profile = \"B\"\n[[profile]]\nname = \"A\"\n[[profile]]\nname = \"B\"\n",
    );
    let found = ensure_default_profile(&config);
    assert_eq!(found, DefaultProfile::Template("B".into()));
    assert_eq!(found.template(), Some("B"));
}

#[test]
fn without_mako_or_a_usable_current_profile_the_first_profile_is_the_template() {
    let sb = Sandbox::new();
    let config = config_with(
        &sb,
        "version = 2\n[[profile]]\nname = \"A\"\n[[profile]]\nname = \"B\"\n",
    );
    assert_eq!(
        ensure_default_profile(&config),
        DefaultProfile::Template("A".into())
    );

    let config = config_with(
        &sb,
        "version = 2\ncurrent_profile = \"gone\"\n[[profile]]\nname = \"A\"\n[[profile]]\nname = \"B\"\n",
    );
    assert_eq!(
        ensure_default_profile(&config),
        DefaultProfile::Template("A".into())
    );
}

#[test]
fn a_configuration_without_profiles_has_no_template() {
    let sb = Sandbox::new();
    let config = config_with(&sb, "version = 2\n");
    let found = ensure_default_profile(&config);
    assert_eq!(found, DefaultProfile::NoProfiles);
    assert_eq!(found.template(), None);
}
