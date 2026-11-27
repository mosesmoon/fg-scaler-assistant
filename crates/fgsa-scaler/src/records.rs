//! The install record this tool keeps in a game: `<exe dir>/ScalerAssistant/scaler-install.json`.
//!
//! The schema, folder and file names are the ones Scaler Assistant (the Python predecessor)
//! writes, so games set up by either tool are recognised, updated and removed by the other.
//! Reading is lenient (a damaged record reads as an empty one, wrong-typed fields as absent)
//! and every field this module does not know is kept when the record is written again.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::layout::{SCALER_FOLDER, SCALER_MARKER};

/// The `tool` value; kept as Scaler Assistant's so that tool still recognises the install.
pub const TOOL: &str = "Scaler Assistant";
/// The `installed_by` value of installs made by this tool.
pub const INSTALLED_BY: &str = concat!("FG-Scaler Assistant ", env!("CARGO_PKG_VERSION"));
/// The folder (inside `ScalerAssistant`) holding the game files that were moved aside.
pub const BACKUP: &str = "backup";
/// Name of OptiScaler's own DLL in a component folder; also its key in the record's `files`.
pub const OPTI_DLL: &str = "OptiScaler.dll";
/// OptiScaler's log next to the `.exe`.
pub const OPTI_LOG: &str = "OptiScaler.log";
/// Files OptiScaler's release brings next to it (created only when the game has none).
pub const OPTI_EXTRA: [&str; 2] = ["fakenvapi.dll", "fakenvapi.ini"];
/// The note written into the `ScalerAssistant` folder.
pub const SCALER_NOTE: &str = "README.txt";

/// The FidelityFX DLLs in the game's `ScalerAssistant` folder, by `OptiScaler.ini` role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FfxRole {
    /// `FfxDx12Path`: the combined loader DLL.
    Loader,
    /// `FfxDx12SRPath`: the upscaler (the one that differs between FSR 4 variants and FSR 3).
    Upscaler,
    /// `FfxDx12FGPath`: frame generation.
    FrameGeneration,
    /// `FfxVkPath`: Vulkan.
    Vulkan,
}

impl FfxRole {
    /// Every role, in the order the files are copied.
    pub const ALL: [FfxRole; 4] = [
        FfxRole::Loader,
        FfxRole::Upscaler,
        FfxRole::FrameGeneration,
        FfxRole::Vulkan,
    ];

    /// The DLL's file name.
    pub fn file_name(self) -> &'static str {
        match self {
            FfxRole::Loader => "amd_fidelityfx_dx12.dll",
            FfxRole::Upscaler => "amd_fidelityfx_upscaler_dx12.dll",
            FfxRole::FrameGeneration => "amd_fidelityfx_framegeneration_dx12.dll",
            FfxRole::Vulkan => "amd_fidelityfx_vk.dll",
        }
    }
}

/// The upscaler OptiScaler is set up for.
///
/// `opti_helix` is this tool's own value (OptiScaler with HelixSR as its FSR 3.X upscaler):
/// Scaler Assistant does not know it and reads such a record as an FSR 3 install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ScalerUpscaler {
    /// FSR 4 (one of [`Fsr4Variant`]).
    #[serde(rename = "fsr4")]
    Fsr4,
    /// FSR 3.1.
    #[serde(rename = "fsr3")]
    Fsr3,
    /// OptiScaler + HelixSR (HelixSR 1.x as the FSR 3.X upscaler).
    #[serde(rename = "opti_helix")]
    OptiHelix,
}

impl ScalerUpscaler {
    /// The record value (`fsr4` / `fsr3` / `opti_helix`).
    pub fn as_str(self) -> &'static str {
        match self {
            ScalerUpscaler::Fsr4 => "fsr4",
            ScalerUpscaler::Fsr3 => "fsr3",
            ScalerUpscaler::OptiHelix => "opti_helix",
        }
    }
}

/// Which FSR 4 DLL is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fsr4Variant {
    /// The modified full network, exact.
    Exact,
    /// The modified full network, lossy (Scaler Assistant's former `lossy2`).
    Lossy,
    /// AMD's FSR 4.1.2 Lite network, exact.
    Lite,
    /// AMD's FSR 4.1.2 Lite network, lossy.
    LiteLossy,
    /// AMD's own DLL from the OptiScaler release (RDNA 4).
    Native,
    /// Valve's FSR 4.1.1 Steam Deck build (`amdxcffx64.dll` + `amdxc64.dll`, pre-release
    /// OptiScaler). This tool's own value (`valve_deck`): Scaler Assistant does not know it.
    ValveDeck,
    /// AMD's FSR 4.1.2 Lite library from AMD's driver installer, with an OptiScaler nightly
    /// and OptiPatcher. This tool's own value (`amd_lite`): Scaler Assistant does not know it.
    AmdLite,
}

impl Fsr4Variant {
    /// The record value.
    pub fn as_str(self) -> &'static str {
        match self {
            Fsr4Variant::Exact => "exact",
            Fsr4Variant::Lossy => "lossy",
            Fsr4Variant::Lite => "lite",
            Fsr4Variant::LiteLossy => "lite_lossy",
            Fsr4Variant::Native => "native",
            Fsr4Variant::ValveDeck => "valve_deck",
            Fsr4Variant::AmdLite => "amd_lite",
        }
    }

    /// A record value; the flag is `true` for a legacy name (`lossy2` reads as `lossy`).
    pub fn parse(text: &str) -> Option<(Fsr4Variant, bool)> {
        let variant = match text {
            "exact" => Fsr4Variant::Exact,
            "lossy" => Fsr4Variant::Lossy,
            "lite" => Fsr4Variant::Lite,
            "lite_lossy" => Fsr4Variant::LiteLossy,
            "native" => Fsr4Variant::Native,
            "valve_deck" => Fsr4Variant::ValveDeck,
            "amd_lite" => Fsr4Variant::AmdLite,
            "lossy2" => return Some((Fsr4Variant::Lossy, true)),
            _ => return None,
        };
        Some((variant, false))
    }

    /// The folder inside an FSR 4 pack holding this variant's DLL; `None` for the variants
    /// that need no pack ([`Fsr4Variant::Native`], [`Fsr4Variant::ValveDeck`],
    /// [`Fsr4Variant::AmdLite`]): their upscaler DLL comes from the OptiScaler release.
    pub fn pack_folder(self) -> Option<&'static str> {
        match self {
            Fsr4Variant::Exact => Some("exact"),
            Fsr4Variant::Lossy => Some("lossy"),
            Fsr4Variant::Lite => Some("4.1.2l-exact"),
            Fsr4Variant::LiteLossy => Some("4.1.2l-lossy"),
            Fsr4Variant::Native | Fsr4Variant::ValveDeck | Fsr4Variant::AmdLite => None,
        }
    }
}

/// An FSR choice for a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ScalerChoice {
    /// FSR 4 with the given DLL.
    Fsr4(Fsr4Variant),
    /// FSR 3.1.
    Fsr3,
    /// OptiScaler with HelixSR as its FSR 3.X upscaler (see [`crate::opti_helix`]).
    OptiHelix,
}

impl ScalerChoice {
    /// The choices Scaler Assistant knows, legacy names excluded.
    pub const ALL: [ScalerChoice; 6] = [
        ScalerChoice::Fsr4(Fsr4Variant::Exact),
        ScalerChoice::Fsr4(Fsr4Variant::Lossy),
        ScalerChoice::Fsr4(Fsr4Variant::Lite),
        ScalerChoice::Fsr4(Fsr4Variant::LiteLossy),
        ScalerChoice::Fsr4(Fsr4Variant::Native),
        ScalerChoice::Fsr3,
    ];

    /// Every choice of this tool: [`ALL`](Self::ALL) plus the three it adds (Valve Deck,
    /// AMD Lite, OptiScaler + HelixSR).
    pub const EVERY: [ScalerChoice; 9] = [
        ScalerChoice::Fsr4(Fsr4Variant::Exact),
        ScalerChoice::Fsr4(Fsr4Variant::Lossy),
        ScalerChoice::Fsr4(Fsr4Variant::Lite),
        ScalerChoice::Fsr4(Fsr4Variant::LiteLossy),
        ScalerChoice::Fsr4(Fsr4Variant::Native),
        ScalerChoice::Fsr4(Fsr4Variant::ValveDeck),
        ScalerChoice::Fsr4(Fsr4Variant::AmdLite),
        ScalerChoice::Fsr3,
        ScalerChoice::OptiHelix,
    ];

    /// The upscaler of the choice.
    pub fn upscaler(self) -> ScalerUpscaler {
        match self {
            ScalerChoice::Fsr4(_) => ScalerUpscaler::Fsr4,
            ScalerChoice::Fsr3 => ScalerUpscaler::Fsr3,
            ScalerChoice::OptiHelix => ScalerUpscaler::OptiHelix,
        }
    }

    /// The FSR 4 variant (`None` for FSR 3 and OptiScaler + HelixSR).
    pub fn variant(self) -> Option<Fsr4Variant> {
        match self {
            ScalerChoice::Fsr4(v) => Some(v),
            ScalerChoice::Fsr3 | ScalerChoice::OptiHelix => None,
        }
    }

    /// Scaler Assistant's choice string (`fsr4:exact`, ..., `fsr3`), and this tool's
    /// `fsr4:valve_deck`, `fsr4:amd_lite`, `opti_helix`.
    pub fn as_str(self) -> &'static str {
        match self {
            ScalerChoice::Fsr4(Fsr4Variant::Exact) => "fsr4:exact",
            ScalerChoice::Fsr4(Fsr4Variant::Lossy) => "fsr4:lossy",
            ScalerChoice::Fsr4(Fsr4Variant::Lite) => "fsr4:lite",
            ScalerChoice::Fsr4(Fsr4Variant::LiteLossy) => "fsr4:lite_lossy",
            ScalerChoice::Fsr4(Fsr4Variant::Native) => "fsr4:native",
            ScalerChoice::Fsr4(Fsr4Variant::ValveDeck) => "fsr4:valve_deck",
            ScalerChoice::Fsr4(Fsr4Variant::AmdLite) => "fsr4:amd_lite",
            ScalerChoice::Fsr3 => "fsr3",
            ScalerChoice::OptiHelix => "opti_helix",
        }
    }

    /// A choice string; the flag is `true` for a legacy name (`fsr4:lossy2`).
    pub fn parse(text: &str) -> Option<(ScalerChoice, bool)> {
        match text {
            "fsr3" => return Some((ScalerChoice::Fsr3, false)),
            "opti_helix" => return Some((ScalerChoice::OptiHelix, false)),
            _ => {}
        }
        let variant = text.strip_prefix("fsr4:")?;
        Fsr4Variant::parse(variant).map(|(v, legacy)| (ScalerChoice::Fsr4(v), legacy))
    }
}

/// How `OptiScaler.ini` came to be in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IniOrigin {
    /// The game had one: it was kept in `backup/` and edited.
    Edited,
    /// The game had none: it was created from the OptiScaler release.
    Created,
}

impl IniOrigin {
    /// The record value.
    pub fn as_str(self) -> &'static str {
        match self {
            IniOrigin::Edited => "edited",
            IniOrigin::Created => "created",
        }
    }
}

/// The install record. Known fields are typed; `extra` keeps every other field as it was.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScalerRecord {
    /// Names (next to the `.exe`) moved into `backup/`.
    pub moved: Vec<String>,
    /// Names (next to the `.exe`) created because the game had none.
    pub created: Vec<String>,
    /// How `OptiScaler.ini` came to be; `None` before the first install finished.
    pub ini: Option<IniOrigin>,
    /// OptiScaler's file name next to the `.exe`.
    pub optiscaler: Option<String>,
    /// The tool that wrote the record.
    pub tool: Option<String>,
    /// Name and version of the program that installed.
    pub installed_by: Option<String>,
    /// `fsr4` / `fsr3` as written.
    pub upscaler: Option<String>,
    /// The FSR 4 variant as written (may be a legacy name).
    pub variant: Option<String>,
    /// OptiScaler's version.
    pub optiscaler_version: Option<String>,
    /// `<component key>-<version>` the upscaler DLL came from.
    pub source: Option<String>,
    /// SHA-256 of the copies made (`OptiScaler.dll`, the FidelityFX DLL names and, for the
    /// variants of this tool, the other files placed, by path relative to the `.exe`).
    pub files: BTreeMap<String, String>,
    /// Folders (relative to the `.exe`) this tool created for such files, parents first;
    /// written only when there are some. Not part of Scaler Assistant's schema.
    pub created_dirs: Vec<String>,
    /// Fields this module does not know, kept on rewrite.
    pub extra: Map<String, Value>,
}

const KNOWN: [&str; 12] = [
    "moved",
    "created",
    "ini",
    "optiscaler",
    "tool",
    "installed_by",
    "upscaler",
    "variant",
    "optiscaler_version",
    "source",
    "files",
    "created_dirs",
];

fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

impl ScalerRecord {
    /// A record from parsed JSON; anything but an object reads as an empty record.
    pub fn from_value(value: &Value) -> ScalerRecord {
        let Some(map) = value.as_object() else {
            return ScalerRecord::default();
        };
        let files = match map.get("files") {
            Some(Value::Object(files)) => files
                .iter()
                .filter_map(|(k, v)| v.as_str().map(|h| (k.clone(), h.to_owned())))
                .collect(),
            _ => BTreeMap::new(),
        };
        // Scaler Assistant tests `"ini" in record` and compares the value with "created".
        let ini = map.get("ini").map(|v| match v.as_str() {
            Some("created") => IniOrigin::Created,
            _ => IniOrigin::Edited,
        });
        ScalerRecord {
            moved: string_list(map.get("moved")),
            created: string_list(map.get("created")),
            ini,
            optiscaler: string(map.get("optiscaler")).filter(|s| !s.is_empty()),
            tool: string(map.get("tool")),
            installed_by: string(map.get("installed_by")),
            upscaler: string(map.get("upscaler")),
            variant: string(map.get("variant")),
            optiscaler_version: string(map.get("optiscaler_version")),
            source: string(map.get("source")),
            files,
            created_dirs: string_list(map.get("created_dirs")),
            extra: map
                .iter()
                .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    /// The record as JSON (unknown fields included).
    pub fn to_value(&self) -> Value {
        let mut map = self.extra.clone();
        let list =
            |items: &[String]| Value::Array(items.iter().cloned().map(Value::String).collect());
        map.insert("moved".into(), list(&self.moved));
        map.insert("created".into(), list(&self.created));
        if let Some(ini) = self.ini {
            map.insert("ini".into(), Value::String(ini.as_str().into()));
        }
        if let Some(name) = &self.optiscaler {
            map.insert("optiscaler".into(), Value::String(name.clone()));
        }
        let optional = [
            ("tool", &self.tool),
            ("installed_by", &self.installed_by),
            ("upscaler", &self.upscaler),
            ("optiscaler_version", &self.optiscaler_version),
            ("source", &self.source),
        ];
        for (key, value) in optional {
            if let Some(v) = value {
                map.insert(key.into(), Value::String(v.clone()));
            }
        }
        // FSR 3 has `"variant": null`, as Scaler Assistant writes it.
        if self.variant.is_some() || self.upscaler.is_some() {
            let variant = self
                .variant
                .as_ref()
                .map_or(Value::Null, |v| Value::String(v.clone()));
            map.insert("variant".into(), variant);
        }
        let files = self
            .files
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        map.insert("files".into(), Value::Object(files));
        if !self.created_dirs.is_empty() {
            map.insert("created_dirs".into(), list(&self.created_dirs));
        }
        Value::Object(map)
    }

    /// The bytes written to disk: JSON with one-space indent and a final newline, like
    /// Scaler Assistant's `json.dumps(record, indent=1)`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
        // Serialising a `Value` into memory cannot fail; fall back to compact JSON anyway.
        if self.to_value().serialize(&mut serializer).is_err() {
            out = self.to_value().to_string().into_bytes();
        }
        out.push(b'\n');
        out
    }

    /// The files the install placed besides OptiScaler's DLL and the FidelityFX DLLs, relative
    /// to the `.exe` folder: those of the recorded choice and any other key of `files`.
    pub fn placed_names(&self) -> Vec<String> {
        let (choice, _) = self.choice();
        let mut names = crate::variants::placed_names(choice);
        for key in self.files.keys() {
            let base = key == OPTI_DLL || FfxRole::ALL.iter().any(|r| r.file_name() == key);
            if !base && !names.contains(key) {
                names.push(key.clone());
            }
        }
        names
    }

    /// OptiScaler's file name, `dxgi.dll` when the record has none.
    pub fn optiscaler_name(&self) -> &str {
        self.optiscaler.as_deref().unwrap_or("dxgi.dll")
    }

    /// The choice the record describes, and whether it uses a legacy or unknown variant name
    /// (such a record is outdated). An unknown upscaler reads as FSR 3 and an FSR 4 record
    /// without a variant as Exact, as Scaler Assistant reads them.
    pub fn choice(&self) -> (ScalerChoice, bool) {
        if self.upscaler.as_deref() == Some("opti_helix") {
            return (ScalerChoice::OptiHelix, false);
        }
        if self.upscaler.as_deref() != Some("fsr4") {
            return (ScalerChoice::Fsr3, false);
        }
        match self.variant.as_deref() {
            None => (ScalerChoice::Fsr4(Fsr4Variant::Exact), false),
            Some(text) => match Fsr4Variant::parse(text) {
                Some((variant, legacy)) => (ScalerChoice::Fsr4(variant), legacy),
                None => (ScalerChoice::Fsr4(Fsr4Variant::Exact), true),
            },
        }
    }
}

/// `<exe dir>/ScalerAssistant`.
pub fn scaler_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join(SCALER_FOLDER)
}

/// `<exe dir>/ScalerAssistant/scaler-install.json`.
pub fn record_path(exe_dir: &Path) -> PathBuf {
    scaler_dir(exe_dir).join(SCALER_MARKER)
}

/// The record of the game whose `.exe` is in `exe_dir`; `None` when there is no record file.
/// A record file that cannot be read or parsed reads as an empty record.
pub fn read(exe_dir: &Path) -> Option<ScalerRecord> {
    let path = record_path(exe_dir);
    if !path.is_file() {
        return None;
    }
    let value = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .unwrap_or(Value::Null);
    Some(ScalerRecord::from_value(&value))
}
