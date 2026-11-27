//! The files a native (`~/.local`) MAKO Renderer install consists of.
//!
//! The list follows the release tarball layout and the installer's fixed path
//! list (`docs/upstream/mako.md` sections 2.1, 2.2 and 3.3). Paths are relative
//! to the install prefix. [`scan`] reports which of them exist, so callers can
//! verify an install or an uninstall by what is actually on disk.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole {
    /// `bin/mako-launch`, the static launcher used in launch options.
    Launcher,
    /// `bin/mako-cli`, the validation CLI.
    Cli,
    /// `bin/mako-installer`, the installer and uninstaller.
    Installer,
    /// `bin/mako-ui`, the configuration UI.
    Ui,
    /// Other helper programs and the Remote Play helper package.
    Helper,
    /// A Vulkan layer, vkBasalt, or MAKO FG library or model file.
    Library,
    /// A Vulkan layer manifest (public or private).
    LayerManifest,
    /// Shaders and other shared data.
    ShareData,
    /// A desktop entry.
    Desktop,
    /// Installer state: the ownership ledger and the active-renderer record.
    State,
}

/// Whether a file is expected in every install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Always part of an install.
    Core,
    /// 32-bit counterparts: all-or-nothing. Absent in 64-bit-only builds, but
    /// when any of them exists the rest must as well.
    Multilib,
    /// May be absent (for example `bin/mako-shader-tool`).
    Optional,
}

/// One path of the inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryEntry {
    /// Path relative to the install prefix.
    pub path: &'static str,
    /// What the file is for.
    pub role: FileRole,
    /// Whether the file is required.
    pub group: Group,
}

impl InventoryEntry {
    /// Absolute path below `prefix`.
    pub fn under(&self, prefix: &Path) -> PathBuf {
        prefix.join(self.path)
    }
}

/// Result of [`scan`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstalledFiles {
    /// Inventory entries that exist.
    pub present: Vec<InventoryEntry>,
    /// Required inventory entries that do not exist.
    pub missing: Vec<InventoryEntry>,
}

impl InstalledFiles {
    /// True when nothing required is missing.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty()
    }
}

/// Ownership ledger written by the standalone installer.
pub const LEDGER: &str = "share/mako-render/installer/installed-files.sha256";
/// Active-renderer record (standalone and Decky).
pub const ACTIVE_RENDERER: &str = "share/mako-render/active-renderer.json";
/// Decky-only payload record.
pub const INSTALLED_ENGINE: &str = "share/mako-render/installed-engine.json";
/// The 64-bit renderer layer library of a standalone install.
pub const LIBRARY: &str = "lib/libmako-render.so";
/// The launcher of a standalone install.
pub const LAUNCHER: &str = "bin/mako-launch";
/// The installer and uninstaller of a standalone install.
pub const INSTALLER: &str = "bin/mako-installer";

const fn core(path: &'static str, role: FileRole) -> InventoryEntry {
    InventoryEntry {
        path,
        role,
        group: Group::Core,
    }
}

const fn multilib(path: &'static str, role: FileRole) -> InventoryEntry {
    InventoryEntry {
        path,
        role,
        group: Group::Multilib,
    }
}

const fn optional(path: &'static str, role: FileRole) -> InventoryEntry {
    InventoryEntry {
        path,
        role,
        group: Group::Optional,
    }
}

use FileRole::{Cli, Desktop, Helper, Installer, Launcher, LayerManifest, Library, ShareData};
use FileRole::{State, Ui};

/// Every path of a native MAKO Renderer install (the tarball's managed payload
/// plus the installer's state files). Icons and documentation are incidental
/// and deliberately not listed.
pub const INVENTORY: &[InventoryEntry] = &[
    core("bin/mako-cli", Cli),
    core("bin/mako-diagnostics", Helper),
    core("bin/mako-installer", Installer),
    core("bin/mako-launch", Launcher),
    core("bin/mako-remote-play", Helper),
    core("bin/mako-ui", Ui),
    core("bin/mako-vrr-lease", Helper),
    optional("bin/mako-shader-tool", Helper),
    core("lib/libmako-render.so", Library),
    core("lib/libmako-render-scaling.so", Library),
    core("lib/vkbasalt/libvkbasalt.so", Library),
    core("lib/mako-fg/mako-fg-host", Library),
    core("lib/mako-fg/version.json", Library),
    core("lib/mako-fg/model/weights.bin", Library),
    core("lib/mako-fg/model/ops.spv", Library),
    core("lib/mako-fg/model/transport.spv", Library),
    core("lib/mako-fg/model/mixture.spv", Library),
    multilib("lib32/libmako-render.so", Library),
    multilib("lib32/libmako-render-scaling.so", Library),
    multilib("lib32/vkbasalt/libvkbasalt.so", Library),
    core(
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
        LayerManifest,
    ),
    multilib(
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_render.x86.json",
        LayerManifest,
    ),
    core(
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_spatial_scaling.json",
        LayerManifest,
    ),
    multilib(
        "share/vulkan/implicit_layer.d/VkLayer_MAKO_spatial_scaling.x86.json",
        LayerManifest,
    ),
    core(
        "share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
        LayerManifest,
    ),
    multilib(
        "share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.x86.json",
        LayerManifest,
    ),
    core(
        "share/mako-render/vulkan/spatial_scaling.d/VkLayer_MAKO_spatial_scaling.json",
        LayerManifest,
    ),
    multilib(
        "share/mako-render/vulkan/spatial_scaling.d/VkLayer_MAKO_spatial_scaling.x86.json",
        LayerManifest,
    ),
    core(
        "share/mako-render/vulkan/vkbasalt.d/vkBasalt.json",
        LayerManifest,
    ),
    multilib(
        "share/mako-render/vulkan/vkbasalt.d/vkBasalt.x86.json",
        LayerManifest,
    ),
    core(
        "share/mako-render/vkbasalt-shaders/BleachBypass.fx",
        ShareData,
    ),
    core("share/mako-render/vkbasalt-shaders/Cartoon.fx", ShareData),
    core(
        "share/mako-render/vkbasalt-shaders/ChromaticAberration.fx",
        ShareData,
    ),
    core("share/mako-render/vkbasalt-shaders/Clarity.fx", ShareData),
    core(
        "share/mako-render/vkbasalt-shaders/Colourfulness.fx",
        ShareData,
    ),
    core(
        "share/mako-render/vkbasalt-shaders/CropStretch.fx",
        ShareData,
    ),
    core("share/mako-render/vkbasalt-shaders/Curves.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/DPX.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/FakeHDR.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/FilmGrain.fx", ShareData),
    core(
        "share/mako-render/vkbasalt-shaders/LevelsPlus.fx",
        ShareData,
    ),
    core(
        "share/mako-render/vkbasalt-shaders/Monochrome.fx",
        ShareData,
    ),
    core("share/mako-render/vkbasalt-shaders/Noir.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/Nostalgia.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/Sepia.fx", ShareData),
    core(
        "share/mako-render/vkbasalt-shaders/Technicolor.fx",
        ShareData,
    ),
    core(
        "share/mako-render/vkbasalt-shaders/Technicolor2.fx",
        ShareData,
    ),
    core("share/mako-render/vkbasalt-shaders/Vibrance.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/Vignette.fx", ShareData),
    core("share/mako-render/vkbasalt-shaders/ReShade.fxh", ShareData),
    core("share/mako-render/vkbasalt-shaders/SOURCE.md", ShareData),
    core(
        "share/mako-render/vkbasalt-shaders/LICENSE-SweetFX",
        ShareData,
    ),
    core(
        "share/mako-render/vkbasalt-shaders/LICENSE-Colourfulness",
        ShareData,
    ),
    core("share/mako-render/mako_remote_play/__init__.py", Helper),
    core(
        "share/mako-render/mako_remote_play/remote_play_core.py",
        Helper,
    ),
    core(
        "share/mako-render/mako_remote_play/remote_play_launch.py",
        Helper,
    ),
    core(
        "share/mako-render/mako_remote_play/managed_files.py",
        Helper,
    ),
    core(
        "share/mako-render/mako_remote_play/libmako-remote-play-sdr.so",
        Helper,
    ),
    core(
        "share/applications/io.github.eugeniosegala.mako.desktop",
        Desktop,
    ),
    core(
        "share/applications/io.github.eugeniosegala.mako.uninstaller.desktop",
        Desktop,
    ),
    core(LEDGER, State),
    core(ACTIVE_RENDERER, State),
];

fn exists(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file())
}

/// Checks the inventory against the install prefix (normally `~/.local`).
///
/// Core entries are reported missing when absent. Multilib entries are
/// reported missing only when at least one multilib entry exists. Optional
/// entries are never reported missing.
pub fn scan(prefix: &Path) -> InstalledFiles {
    let found: Vec<bool> = INVENTORY
        .iter()
        .map(|entry| exists(&entry.under(prefix)))
        .collect();
    let any_multilib = INVENTORY
        .iter()
        .zip(&found)
        .any(|(entry, &here)| here && entry.group == Group::Multilib);
    let mut files = InstalledFiles::default();
    for (entry, here) in INVENTORY.iter().zip(found) {
        if here {
            files.present.push(*entry);
        } else if entry.group == Group::Core || (entry.group == Group::Multilib && any_multilib) {
            files.missing.push(*entry);
        }
    }
    files
}

/// Which installer wrote `active-renderer.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateOwner {
    /// MAKO's standalone installer.
    Standalone,
    /// MAKO Decky or Decky MultiFrameGen.
    Decky,
}

/// A valid `active-renderer.json`. It can be stale, so it never establishes
/// who owns the layer manifests (see [`crate::layers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveRenderer {
    /// Which installer wrote the record.
    pub owner: StateOwner,
    /// Version recorded by that installer.
    pub version: String,
    /// SHA-256 of the payload manifest, when recorded.
    pub payload_sha256: Option<String>,
}

fn is_hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Reads `<prefix>/share/mako-render/active-renderer.json` and validates it:
/// `schema_version == 1`, owner `standalone` or `decky`, a non-empty version,
/// 64-hex hashes when present, and a `standalone` record is ignored while the
/// ownership ledger is absent. Returns `None` for anything invalid.
pub fn read_active_renderer(prefix: &Path) -> Option<ActiveRenderer> {
    let json = read_json(&prefix.join(ACTIVE_RENDERER))?;
    let object = json.as_object()?;
    if object.get("schema_version")?.as_i64()? != 1 {
        return None;
    }
    let owner = match object.get("owner")?.as_str()? {
        "standalone" => StateOwner::Standalone,
        "decky" => StateOwner::Decky,
        _ => return None,
    };
    let version = object.get("version")?.as_str()?.to_string();
    if version.is_empty() {
        return None;
    }
    let hash = |key: &str| -> Result<Option<String>, ()> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if is_hex64(s) => Ok(Some(s.to_ascii_lowercase())),
            _ => Err(()),
        }
    };
    hash("sha256hash").ok()?;
    let payload_sha256 = hash("payload_sha256hash").ok()?;
    if owner == StateOwner::Standalone && !exists(&prefix.join(LEDGER)) {
        return None;
    }
    Some(ActiveRenderer {
        owner,
        version,
        payload_sha256,
    })
}

/// Version recorded in the Decky-only `installed-engine.json`, when valid.
pub fn read_installed_engine_version(prefix: &Path) -> Option<String> {
    let json = read_json(&prefix.join(INSTALLED_ENGINE))?;
    let version = json.get("version")?.as_str()?;
    (!version.is_empty()).then(|| version.to_string())
}
