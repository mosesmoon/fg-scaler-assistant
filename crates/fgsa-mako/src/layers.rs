//! Reading Vulkan layer manifests to find MAKO's layers and who owns them.
//!
//! Read-only: this module never writes a manifest. Ownership follows
//! `docs/upstream/mako.md` section 4: `layer.library_path` is resolved (a
//! relative path against the manifest's directory) and compared with the
//! standalone library (`~/.local/lib`), the Decky library
//! (`~/.local/share/mako-render/lib`) and the system library (`/usr/lib`).

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

/// Name prefix shared by MAKO's Vulkan layers (`VK_LAYER_MAKO_render`,
/// `VK_LAYER_MAKO_spatial_scaling`).
pub const MAKO_LAYER_PREFIX: &str = "VK_LAYER_MAKO_";
/// Name of the frame-generation layer.
pub const RENDER_LAYER: &str = "VK_LAYER_MAKO_render";

/// Private manifest the Decky and standalone installers both write; the last
/// writer wins. Relative to the user data directory (`~/.local`).
const PRIVATE_RENDER_MANIFEST: &str =
    "share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json";

/// Who owns a layer manifest, judged by the library it points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerOwner {
    /// MAKO's standalone installer (`~/.local/lib`).
    Standalone,
    /// MAKO Decky or Decky MultiFrameGen (`~/.local/share/mako-render/lib`).
    Decky,
    /// The system package (`/usr/lib`).
    System,
    /// Anything else.
    Unknown,
}

/// Whether a manifest directory is per-user or system-wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerScope {
    /// Below the user's home.
    User,
    /// Below the system root (detection only).
    System,
}

/// A directory that may hold layer manifests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerDir {
    /// The directory.
    pub path: PathBuf,
    /// Per-user or system.
    pub scope: LayerScope,
    /// True for MAKO's private directories (not on the Vulkan loader's path).
    pub private: bool,
}

/// One MAKO layer found in a manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MakoLayer {
    /// The manifest file.
    pub manifest: PathBuf,
    /// Per-user or system.
    pub scope: LayerScope,
    /// True when the manifest is in one of MAKO's private directories.
    pub private: bool,
    /// Layer name (`VK_LAYER_MAKO_*`).
    pub name: String,
    /// `library_path` exactly as written.
    pub library_path: String,
    /// `library_path` resolved to an absolute path.
    pub library: PathBuf,
    /// `library_arch` when present (`"64"` or `"32"`).
    pub library_arch: Option<String>,
    /// Who owns the library the manifest selects.
    pub owner: LayerOwner,
}

/// Errors from reading one manifest.
#[derive(Debug, thiserror::Error)]
pub enum LayerError {
    /// The file could not be read.
    #[error("cannot read layer manifest {path}: {source}")]
    Io {
        /// The manifest.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The file is not a layer manifest.
    #[error("invalid layer manifest {0}")]
    Invalid(PathBuf),
}

/// Directories the loader (and MAKO) read manifests from, user ones first.
pub fn layer_dirs(home: &Path, root: &Path) -> Vec<LayerDir> {
    let data = home.join(".local/share");
    let mut dirs = vec![
        user_dir(data.join("vulkan/implicit_layer.d"), false),
        user_dir(data.join("vulkan/explicit_layer.d"), false),
        user_dir(data.join("mako-render/vulkan/implicit_layer.d"), true),
        user_dir(data.join("mako-render/vulkan/spatial_scaling.d"), true),
    ];
    for base in ["usr/local/share", "usr/share", "etc"] {
        for kind in ["implicit_layer.d", "explicit_layer.d"] {
            dirs.push(LayerDir {
                path: root.join(base).join("vulkan").join(kind),
                scope: LayerScope::System,
                private: false,
            });
        }
    }
    // `/usr/bin/mako-launch` points the loader at this private directory.
    dirs.push(LayerDir {
        path: root.join("usr/share/mako-render/vulkan/implicit_layer.d"),
        scope: LayerScope::System,
        private: true,
    });
    dirs
}

fn user_dir(path: PathBuf, private: bool) -> LayerDir {
    LayerDir {
        path,
        scope: LayerScope::User,
        private,
    }
}

/// A layer entry as written in a manifest file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestLayer {
    /// `layer.name`.
    pub name: String,
    /// `layer.library_path`.
    pub library_path: String,
    /// `layer.library_arch`, when present.
    pub library_arch: Option<String>,
}

/// Parses one manifest file (`layer` object or `layers` array).
pub fn read_manifest(path: &Path) -> Result<Vec<ManifestLayer>, LayerError> {
    let bytes = fs::read(path).map_err(|source| LayerError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let invalid = || LayerError::Invalid(path.to_path_buf());
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let object = json.as_object().ok_or_else(invalid)?;
    let mut entries: Vec<&Value> = Vec::new();
    if let Some(layer) = object.get("layer") {
        entries.push(layer);
    }
    if let Some(list) = object.get("layers").and_then(Value::as_array) {
        entries.extend(list);
    }
    if entries.is_empty() {
        return Err(invalid());
    }
    let layers = entries
        .into_iter()
        .filter_map(|layer| {
            let layer = layer.as_object()?;
            Some(ManifestLayer {
                name: layer.get("name")?.as_str()?.to_string(),
                library_path: layer.get("library_path")?.as_str()?.to_string(),
                library_arch: layer
                    .get("library_arch")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            })
        })
        .collect();
    Ok(layers)
}

/// Resolves a path the way Python's `Path.resolve()` does: dots are removed,
/// symlinks in the part that exists are followed, the rest is kept as written.
pub fn resolve(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                normal.pop();
            }
            Component::CurDir => {}
            other => normal.push(other.as_os_str()),
        }
    }
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut head = normal.as_path();
    loop {
        if let Ok(real) = head.canonicalize() {
            return tail.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                head = parent;
            }
            _ => return normal,
        }
    }
}

/// Classifies the library a manifest selects.
///
/// Only MAKO's own library file names are recognised, in the 64-bit or 32-bit
/// directory of each install kind; everything else is [`LayerOwner::Unknown`].
pub fn classify(library: &Path, home: &Path, root: &Path) -> LayerOwner {
    let library = resolve(library);
    let known_name = matches!(
        library.file_name().and_then(|n| n.to_str()),
        Some("libmako-render.so" | "libmako-render-scaling.so")
    );
    if !known_name {
        return LayerOwner::Unknown;
    }
    let Some(dir) = library.parent() else {
        return LayerOwner::Unknown;
    };
    let candidates = [
        (home.join(".local/share/mako-render/lib"), LayerOwner::Decky),
        (
            home.join(".local/share/mako-render/lib32"),
            LayerOwner::Decky,
        ),
        (home.join(".local/lib"), LayerOwner::Standalone),
        (home.join(".local/lib32"), LayerOwner::Standalone),
        (root.join("usr/lib"), LayerOwner::System),
        (root.join("usr/lib32"), LayerOwner::System),
        (root.join("usr/lib64"), LayerOwner::System),
    ];
    candidates
        .into_iter()
        .find(|(candidate, _)| resolve(candidate) == dir)
        .map_or(LayerOwner::Unknown, |(_, owner)| owner)
}

/// Finds every MAKO layer in the user and system manifest directories.
/// Unreadable and malformed manifests are skipped.
pub fn scan_mako_layers(home: &Path, root: &Path) -> Vec<MakoLayer> {
    let mut found = Vec::new();
    for dir in layer_dirs(home, root) {
        let Ok(entries) = fs::read_dir(&dir.path) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        for manifest in files {
            let layers = match read_manifest(&manifest) {
                Ok(layers) => layers,
                Err(err) => {
                    log::debug!("skipping layer manifest: {err}");
                    continue;
                }
            };
            for layer in layers
                .into_iter()
                .filter(|l| l.name.starts_with(MAKO_LAYER_PREFIX))
            {
                let base = manifest.parent().unwrap_or(&dir.path);
                let library = resolve(&base.join(&layer.library_path));
                found.push(MakoLayer {
                    owner: classify(&library, home, root),
                    manifest: manifest.clone(),
                    scope: dir.scope,
                    private: dir.private,
                    name: layer.name,
                    library_path: layer.library_path,
                    library,
                    library_arch: layer.library_arch,
                });
            }
        }
    }
    found
}

/// The owner of the active frame-generation layer manifest.
///
/// Per the document the private user manifest decides (both user-local
/// installers write it; the last writer wins); without it, the public user
/// manifest; without that, a system manifest. `None` when MAKO's render layer
/// is not registered anywhere.
pub fn active_owner(layers: &[MakoLayer], home: &Path) -> Option<LayerOwner> {
    let private = resolve(&home.join(".local").join(PRIVATE_RENDER_MANIFEST));
    let is_render_64 =
        |l: &&MakoLayer| l.name == RENDER_LAYER && l.library_arch.as_deref() != Some("32");
    let render: Vec<&MakoLayer> = layers.iter().filter(is_render_64).collect();
    render
        .iter()
        .find(|l| resolve(&l.manifest) == private)
        .or_else(|| render.iter().find(|l| l.scope == LayerScope::User))
        .or_else(|| render.first())
        .map(|l| l.owner)
}
