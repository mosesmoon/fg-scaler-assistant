//! MAKO Renderer versions, release generations and what each one supports.
//!
//! Renderer releases are tagged `render-v<X.Y.Z>`; MAKO Decky uses
//! `plugin-v<X.Y.Z>` and must never be mistaken for a renderer
//! (`docs/upstream/mako.md` section 1).

use std::fmt;

use serde::Serialize;

use crate::install::{Detection, MakoInstall};
use crate::layers::LayerOwner;
use crate::settings::Generation;

/// Tag prefix of renderer releases on GitHub.
pub const RENDER_TAG_PREFIX: &str = "render-v";

/// A renderer version `major.minor.patch`, ordered numerically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct MakoVersion {
    /// Major number.
    pub major: u32,
    /// Minor number.
    pub minor: u32,
    /// Patch number (0 when the text has none).
    pub patch: u32,
}

impl MakoVersion {
    /// A version from its three numbers.
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Parses `render-v5.0.0`, `v5.0.0`, `5.0.0` or `5.0` (missing parts are 0).
    ///
    /// A suffix starting with `-` or `+` (a package release such as `5.0.0-1`)
    /// is ignored. Anything else after the numbers, and any other tag prefix
    /// (`plugin-v5.0.0`), gives `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix(RENDER_TAG_PREFIX).unwrap_or(text);
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(text.len());
        let (numbers, rest) = text.split_at(end);
        if !(rest.is_empty() || rest.starts_with(['-', '+'])) {
            return None;
        }
        let mut parts = numbers.split('.');
        let major = parts.next()?.parse().ok()?;
        let mut next = || match parts.next() {
            None => Some(0),
            Some(part) => part.parse().ok(),
        };
        let minor = next()?;
        let patch = next()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self::new(major, minor, patch))
    }

    /// Parses a GitHub tag, accepting only renderer tags (`render-v*`).
    pub fn from_render_tag(tag: &str) -> Option<Self> {
        tag.strip_prefix(RENDER_TAG_PREFIX)?;
        Self::parse(tag)
    }

    /// The generation this version belongs to.
    pub fn generation(&self) -> Generation {
        let key = (self.major, self.minor);
        if key >= (5, 5) {
            Generation::V5_5
        } else if key >= (5, 0) {
            Generation::V5_0
        } else if key >= (4, 6) {
            Generation::V4_6
        } else if key >= (4, 5) {
            Generation::V4_5
        } else {
            Generation::V4_0
        }
    }

    /// What this version supports.
    pub fn capabilities(&self) -> Capabilities {
        Capabilities::for_generation(self.generation())
    }
}

impl fmt::Display for MakoVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Features the UI shows or hides depending on the installed renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    /// The MAKO FG model and its mode picker (5.0+).
    pub mako_fg: bool,
    /// Separate `handheld`/`docked` settings tables (4.5+).
    pub power_sets: bool,
    /// The GPU headroom setting (4.5+).
    pub gpu_headroom: bool,
    /// Adaptive mode can follow the display refresh rate (4.6+).
    pub adaptive_target_refresh_rate: bool,
    /// The HDR quality setting (4.6+).
    pub hdr_quality: bool,
    /// The mailbox presentation compatibility switch (5.0+).
    pub mailbox_presentation_compatibility: bool,
}

impl Capabilities {
    /// The capabilities of a generation.
    pub fn for_generation(generation: Generation) -> Self {
        Self {
            mako_fg: generation >= Generation::V5_0,
            power_sets: generation >= Generation::V4_5,
            gpu_headroom: generation >= Generation::V4_5,
            adaptive_target_refresh_rate: generation >= Generation::V4_6,
            hdr_quality: generation >= Generation::V4_6,
            mailbox_presentation_compatibility: generation >= Generation::V5_0,
        }
    }

    /// What to assume when the installed version is unknown: the 4.0 baseline.
    pub fn baseline() -> Self {
        Self::for_generation(Generation::V4_0)
    }
}

/// The version of the Renderer in use, from detection.
///
/// The Decky-managed install is preferred when it owns the active layer
/// manifest; otherwise the standalone install, the system package and the
/// Decky payload are tried in that order. `None` when nothing is installed or
/// no version could be read.
pub fn installed_version(detection: &Detection) -> Option<MakoVersion> {
    let decky_active = detection.ownership == Some(LayerOwner::Decky);
    let rank = |install: &MakoInstall| match (install, decky_active) {
        (MakoInstall::DeckyManaged { .. }, true) => 0,
        (MakoInstall::Native { .. }, _) => 1,
        (MakoInstall::SystemPackage { .. }, _) => 2,
        (MakoInstall::DeckyManaged { .. }, false) => 3,
    };
    let mut installs: Vec<&MakoInstall> = detection.installs.iter().collect();
    installs.sort_by_key(|install| rank(install));
    installs.into_iter().find_map(|install| {
        let text = match install {
            MakoInstall::Native { version, .. }
            | MakoInstall::SystemPackage { version }
            | MakoInstall::DeckyManaged { version, .. } => version.as_deref()?,
        };
        MakoVersion::parse(text)
    })
}
