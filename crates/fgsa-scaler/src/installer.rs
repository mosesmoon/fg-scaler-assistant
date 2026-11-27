//! Install, switch, repair, update and remove FSR 4 / FSR 3 through OptiScaler in one game.
//!
//! OptiScaler goes next to the game's `.exe` under the name [`naming::choose_name`] picks; the
//! FidelityFX DLLs it uses, a README and `backup/` go into `<exe dir>/ScalerAssistant/`, and
//! `OptiScaler.ini` points at them. The layout and the install record are Scaler Assistant's
//! (see [`records`]), so either tool can update or remove what the other installed.
//!
//! Every change is a step of a transaction: a file that would be replaced is first moved
//! aside (game files into `backup/`, superseded files of the install into a staging folder
//! inside `ScalerAssistant` that is deleted once everything succeeded). When a step fails, the
//! steps already done are undone in reverse order, so the game folder is as it was before.
//! The record is written last. Install followed by remove leaves the game tree byte-identical.
//!
//! The caller guarantees the game is not running and applies the launch-option changes
//! ([`InstallOutcome::override_add`] / `override_remove`) itself.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use fgsa_core::fsx::{self, FsError};
use fgsa_updater::store::Store;
use regex::Regex;
use serde_json::Value;
use thiserror::Error;

use crate::dlloverride::needs_override;
use crate::ini::{self, FfxPaths, IniError};
use crate::issues::{self, HelixSrKind, is_dropin, is_optiscaler, original, present};
use crate::layout::{Api, GameLayout, OPTI_INI, Platform};
use crate::naming::{self, NameInputs, NameReason};
use crate::records::{
    self, BACKUP, FfxRole, Fsr4Variant, INSTALLED_BY, IniOrigin, OPTI_DLL, OPTI_EXTRA, OPTI_LOG,
    SCALER_NOTE, ScalerChoice, ScalerRecord, ScalerUpscaler, TOOL,
};

/// The README written into the game's `ScalerAssistant` folder.
pub const SCALER_NOTE_TEXT: &str = "FG-Scaler Assistant (or Scaler Assistant) made this folder: \
the FidelityFX DLLs OptiScaler uses in this game\r\n(OptiScaler.ini points at them) and, in \
backup, the files OptiScaler replaced.\r\nRemove the upscaler in FG-Scaler Assistant to put \
everything back.\r\n";

/// HelixSR's install record, as HelixSR's own setup may leave it in the `ScalerAssistant`
/// folder after taking our FSR DLL for a game's FSR 3.1 DLL.
const HX_RECORD: &str = "helixsr-install.json";
const HX_LOG: &str = "helixsr.log";
const HX_SETTINGS: &str = "helixsr.ini";
const HX_SETTINGS_HEADER: &str =
    "; HelixSR settings (edited with Scaler Assistant). HelixSR reads this file next to its DLL.";
const HX_NETWORK_FILES: [&str; 2] = ["helixsr_weights.bin", "helixsr_kernels.pak"];
const STAGING_PREFIX: &str = ".fgsa-txn-";

/// Why nothing (or nothing lasting) was done.
#[derive(Debug, Error)]
pub enum InstallError {
    /// A native Linux game: OptiScaler cannot be used.
    #[error("native Linux game")]
    NativeLinux,
    /// The game has no usable folder of its `.exe`.
    #[error("the game has no usable executable folder")]
    NoExeFolder,
    /// The game ships no upscaler OptiScaler can take over.
    #[error("the game has no upscaler OptiScaler can use")]
    NoUpscaler,
    /// A HelixSR install occupies the game.
    #[error("a HelixSR install ({0:?}) occupies the game")]
    HelixSrPresent(HelixSrKind),
    /// A modified FSR 4 variant was chosen but no FSR 4 pack was given.
    #[error("no FSR 4 pack given for {0:?}")]
    NoFsr4Pack(Fsr4Variant),
    /// A component the choice needs is not (completely) downloaded.
    #[error("component {key}-{version} is not ready")]
    ComponentNotReady {
        /// Component key.
        key: String,
        /// Component version.
        version: String,
    },
    /// A file the install copies is missing from its component folder.
    #[error("component file missing: {0}")]
    MissingComponentFile(PathBuf),
    /// The game has no install record of this tool.
    #[error("no FSR install of this tool in the game")]
    NotInstalled,
    /// `OptiScaler.ini` could not be edited.
    #[error("OptiScaler.ini: {0}")]
    Ini(#[from] IniError),
    /// `OptiScaler.ini` is not UTF-8 text.
    #[error("{0} is not UTF-8 text")]
    NotText(PathBuf),
    /// Something other than a file is where a file is replaced (left alone).
    #[error("{0} is not a file")]
    NotAFile(PathBuf),
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// An I/O operation failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// Path the operation worked on.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// A step failed and undoing the steps already done failed for these paths.
    #[error("{cause}; could not undo the changes to {paths:?}")]
    RollbackIncomplete {
        /// The error that stopped the transaction.
        cause: Box<InstallError>,
        /// Paths whose change could not be undone.
        paths: Vec<PathBuf>,
    },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> InstallError + '_ {
    move |source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// A component folder in the store (`<root>/<key>-<version>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComponentId {
    /// Component key (`optiscaler`, `fsr4-rx7000`, ...).
    pub key: String,
    /// Component version.
    pub version: String,
}

impl ComponentId {
    /// A component id.
    pub fn new(key: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            version: version.into(),
        }
    }

    /// `<key>-<version>`, the record's `source` value.
    pub fn source(&self) -> String {
        format!("{}-{}", self.key, self.version)
    }
}

/// One file of a component.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComponentFile {
    /// The component.
    pub component: ComponentId,
    /// Path relative to the component folder.
    pub member: String,
}

impl ComponentFile {
    fn new(component: &ComponentId, member: &str) -> Self {
        Self {
            component: component.clone(),
            member: member.to_owned(),
        }
    }

    fn path(&self, store: &Store) -> PathBuf {
        store.path(&self.component.key, &self.component.version, &self.member)
    }
}

/// What [`plan_scaler`] needs besides the game.
#[derive(Debug, Clone)]
pub struct PlanInputs<'a> {
    /// The OptiScaler component.
    pub optiscaler: ComponentId,
    /// The FSR 4 pack for the modified variants (Exact, Lossy, Lite, Lite Lossy).
    pub fsr4_pack: Option<ComponentId>,
    /// FSR 4 on a GPU before RDNA 4 (`Fsr4ForceEnableInt8=true`).
    pub force_int8: bool,
    /// Names the game is known by (for OptiScaler's compatibility list).
    pub game_names: &'a [&'a str],
    /// OptiScaler's file name picked by hand.
    pub chosen_name: Option<&'a str>,
    /// Names the user's `WINEDLLOVERRIDES` keeps from loading natively.
    pub blocked: &'a [&'a str],
    /// Name from the remote compatibility database.
    pub db_name: Option<&'a str>,
}

impl PlanInputs<'_> {
    /// Inputs with only the OptiScaler component set.
    pub fn new(optiscaler: ComponentId) -> Self {
        Self {
            optiscaler,
            fsr4_pack: None,
            force_int8: false,
            game_names: &[],
            chosen_name: None,
            blocked: &[],
            db_name: None,
        }
    }
}

/// What kind of change an install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallKind {
    /// Nothing of this tool was in the game.
    Install,
    /// Another FSR choice was installed: only the upscaler DLL and the ini keys change.
    Switch,
    /// The same choice again: repairs and updates.
    Repair,
}

/// Where the text of `OptiScaler.ini` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IniBase {
    /// The game's current file.
    Game,
    /// The OptiScaler release's file (the game has none).
    Component,
}

/// One step of an install or removal, in the order it is carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Create a folder.
    CreateDir {
        /// The folder.
        path: PathBuf,
    },
    /// Move a game file into `backup/` (a stale backup of the same name is superseded).
    MoveAside {
        /// The game file.
        from: PathBuf,
        /// Its place in `backup/`.
        to: PathBuf,
    },
    /// Put a backed-up file back.
    PutBack {
        /// The file in `backup/`.
        from: PathBuf,
        /// Where it goes.
        to: PathBuf,
    },
    /// Delete a backup the game no longer needs (it has its own file in place again).
    DropBackup {
        /// The file in `backup/`.
        path: PathBuf,
    },
    /// Delete a file of the install (or one HelixSR's setup left in our folder).
    Remove {
        /// The file.
        path: PathBuf,
    },
    /// Move OptiScaler to its new file name.
    MoveOptiScaler {
        /// Old place.
        from: PathBuf,
        /// New place.
        to: PathBuf,
    },
    /// Copy a component file into the game (skipped when the game's copy is identical).
    Copy {
        /// The component file.
        from: ComponentFile,
        /// Destination.
        to: PathBuf,
        /// Key under which the copy's SHA-256 is recorded.
        record_as: Option<String>,
    },
    /// Leave a file the user replaced by hand (its hash differs from the recorded one).
    KeepUserFile {
        /// The file.
        path: PathBuf,
        /// Its key in the record.
        record_as: String,
    },
    /// Write the README into `ScalerAssistant`.
    WriteNote {
        /// The README.
        path: PathBuf,
    },
    /// Write `OptiScaler.ini` with the choice's values.
    WriteIni {
        /// `OptiScaler.ini` next to the `.exe`.
        path: PathBuf,
        /// Which text is edited.
        base: IniBase,
    },
    /// Write the install record.
    WriteRecord {
        /// The record file.
        path: PathBuf,
    },
}

/// An install prepared by [`plan_scaler`]: what will be done, before anything is touched.
#[derive(Debug, Clone, PartialEq)]
pub struct ScalerPlan {
    /// The game.
    pub layout: GameLayout,
    /// The folder of the game's `.exe`.
    pub exe_dir: PathBuf,
    /// The FSR choice.
    pub choice: ScalerChoice,
    /// OptiScaler's file name next to the `.exe`.
    pub optiscaler_name: String,
    /// Why that name.
    pub name_reason: NameReason,
    /// `Fsr4ForceEnableInt8=true` for FSR 4.
    pub force_int8: bool,
    /// The OptiScaler component.
    pub optiscaler: ComponentId,
    /// The upscaler DLL to use.
    pub upscaler_dll: ComponentFile,
    /// Install, switch or repair.
    pub kind: InstallKind,
    /// OptiScaler's previous file name when it changes.
    pub renamed_from: Option<String>,
    /// The steps, in order (recomputed from the disk when the plan is carried out).
    pub actions: Vec<Action>,
    /// The DLL name that needs a `WINEDLLOVERRIDES` entry (`None` for `dxgi.dll` / `d3d12.dll`).
    pub override_add: Option<String>,
    /// The DLL name whose `WINEDLLOVERRIDES` entry is no longer needed (after a rename).
    pub override_remove: Option<String>,
}

impl ScalerPlan {
    /// `<key>-<version>` the upscaler DLL comes from.
    pub fn source(&self) -> String {
        self.upscaler_dll.component.source()
    }
}

/// What an install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    /// Install, switch or repair.
    pub kind: InstallKind,
    /// The choice now installed.
    pub choice: ScalerChoice,
    /// OptiScaler's file name.
    pub optiscaler_name: String,
    /// OptiScaler's previous file name when it changed.
    pub renamed_from: Option<String>,
    /// Game files moved into `backup/` by this install.
    pub moved_aside: Vec<String>,
    /// Files the user replaced by hand that were left as they are.
    pub kept: Vec<String>,
    /// The game had put its own file back where OptiScaler was; it was moved aside again.
    pub game_file_repaired: bool,
    /// How `OptiScaler.ini` came to be.
    pub ini: IniOrigin,
    /// `OptiScaler.ini` had been deleted since the last install and was created again.
    pub ini_recreated: bool,
    /// HelixSR's drop-in files in the `ScalerAssistant` folder were taken out.
    pub helixsr_dropin_cleared: bool,
    /// The DLL name that needs a `WINEDLLOVERRIDES` entry (the caller makes sure it is there).
    pub override_add: Option<String>,
    /// The DLL name whose `WINEDLLOVERRIDES` entry the caller should take out.
    pub override_remove: Option<String>,
}

/// What a removal did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveOutcome {
    /// OptiScaler's file name.
    pub optiscaler_name: String,
    /// The file under OptiScaler's name is no longer OptiScaler; it was left in place.
    pub optiscaler_replaced: bool,
    /// Game files put back from `backup/`.
    pub restored: Vec<String>,
    /// HelixSR's drop-in files in the `ScalerAssistant` folder were taken out.
    pub helixsr_dropin_cleared: bool,
    /// The `ScalerAssistant` folder still holds files that are not the install's.
    pub folder_kept: bool,
    /// The DLL name whose `WINEDLLOVERRIDES` entry the caller should take out.
    pub override_remove: Option<String>,
}

// ---- guards --------------------------------------------------------------------------------

fn usable_exe(layout: &GameLayout) -> Result<PathBuf, InstallError> {
    if layout.platform == Platform::NativeLinux {
        return Err(InstallError::NativeLinux);
    }
    layout
        .exe_dir
        .clone()
        .filter(|d| d.is_dir())
        .ok_or(InstallError::NoExeFolder)
}

fn install_guards(layout: &GameLayout) -> Result<PathBuf, InstallError> {
    if layout.platform == Platform::NativeLinux {
        return Err(InstallError::NativeLinux);
    }
    // The layout scan only looks for the `.exe` of games that ship an upscaler.
    if layout.inputs.is_empty() && layout.fsr_targets.is_empty() {
        return Err(InstallError::NoUpscaler);
    }
    let exe = usable_exe(layout)?;
    if let Some(kind) = issues::helixsr_present(layout) {
        return Err(InstallError::HelixSrPresent(kind));
    }
    Ok(exe)
}

fn upscaler_file(
    choice: ScalerChoice,
    optiscaler: &ComponentId,
    fsr4_pack: Option<&ComponentId>,
) -> Result<ComponentFile, InstallError> {
    let file = FfxRole::Upscaler.file_name();
    match choice.variant().map(|v| (v, v.pack_folder())) {
        Some((variant, Some(folder))) => {
            let pack = fsr4_pack.ok_or(InstallError::NoFsr4Pack(variant))?;
            Ok(ComponentFile::new(pack, &format!("{folder}/{file}")))
        }
        _ => Ok(ComponentFile::new(optiscaler, file)),
    }
}

fn check_components(store: &Store, plan: &ScalerPlan) -> Result<(), InstallError> {
    for id in [&plan.optiscaler, &plan.upscaler_dll.component] {
        if !store.ready(&id.key, &id.version, &[]) {
            return Err(InstallError::ComponentNotReady {
                key: id.key.clone(),
                version: id.version.clone(),
            });
        }
    }
    let mut needed: Vec<ComponentFile> = [OPTI_DLL, OPTI_INI]
        .into_iter()
        .chain(OPTI_EXTRA)
        .chain(
            FfxRole::ALL
                .iter()
                .filter(|r| **r != FfxRole::Upscaler)
                .map(|r| r.file_name()),
        )
        .map(|m| ComponentFile::new(&plan.optiscaler, m))
        .collect();
    needed.push(plan.upscaler_dll.clone());
    for file in needed {
        let path = file.path(store);
        if !path.is_file() {
            return Err(InstallError::MissingComponentFile(path));
        }
    }
    Ok(())
}

// ---- planning ------------------------------------------------------------------------------

/// The disk as it will be after the actions planned so far.
#[derive(Default)]
struct Virtual {
    gone: BTreeSet<PathBuf>,
    added: BTreeSet<PathBuf>,
}

impl Virtual {
    fn present(&self, path: &Path) -> bool {
        if self.added.contains(path) {
            return true;
        }
        !self.gone.contains(path) && present(path)
    }

    fn remove(&mut self, path: &Path) {
        self.added.remove(path);
        self.gone.insert(path.to_path_buf());
    }

    fn add(&mut self, path: &Path) {
        self.gone.remove(path);
        self.added.insert(path.to_path_buf());
    }
}

/// An install or removal worked out from the disk.
struct Draft {
    actions: Vec<Action>,
    moved: Vec<String>,
    created: Vec<String>,
    ini: IniOrigin,
    kind: InstallKind,
    renamed_from: Option<String>,
    moved_aside: Vec<String>,
    kept: Vec<String>,
    game_file_repaired: bool,
    ini_recreated: bool,
    dropin_cleared: bool,
    restored: Vec<String>,
    optiscaler_replaced: bool,
}

impl Draft {
    fn new(kind: InstallKind) -> Self {
        Self {
            actions: Vec::new(),
            moved: Vec::new(),
            created: Vec::new(),
            ini: IniOrigin::Created,
            kind,
            renamed_from: None,
            moved_aside: Vec::new(),
            kept: Vec::new(),
            game_file_repaired: false,
            ini_recreated: false,
            dropin_cleared: false,
            restored: Vec::new(),
            optiscaler_replaced: false,
        }
    }
}

fn sha(path: &Path) -> Result<String, InstallError> {
    Ok(fsx::sha256_file(path)?)
}

static HX_ENTRY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*[A-Za-z0-9_]+\s*=").ok());

/// A `helixsr.ini` HelixSR's settings editor made that no longer sets anything.
fn hx_settings_empty(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let mut lines = text.lines();
    if lines.next() != Some(HX_SETTINGS_HEADER) {
        return false;
    }
    let Some(entry) = HX_ENTRY.as_ref() else {
        return false;
    };
    !lines.any(|l| {
        let t = l.trim_start();
        !t.starts_with([';', '#']) && entry.is_match(l)
    })
}

/// HelixSR's own setup (FSR way) may have replaced the upscaler DLL in the `ScalerAssistant`
/// folder, taking it for a game's FSR 3.1 DLL: its files are taken out again.
fn draft_clear_dropin(sc: &Path, v: &mut Virtual, draft: &mut Draft) -> Result<(), InstallError> {
    let upscaler = sc.join(FfxRole::Upscaler.file_name());
    let saved = original(&upscaler);
    let record = fs::read(sc.join(HX_RECORD))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null);
    if record.get("route").and_then(Value::as_str) != Some("direct") && !v.present(&saved) {
        return Ok(());
    }
    draft.dropin_cleared = true;
    let settings = sc.join(HX_SETTINGS);
    if settings.is_file() {
        let made = record.get("ini_made").and_then(Value::as_str);
        if made.is_some_and(|m| sha(&settings).is_ok_and(|h| h == m))
            || hx_settings_empty(&settings)
        {
            push_remove(&settings, v, draft);
        }
    }
    let leftovers = [saved, sc.join(HX_RECORD), sc.join(HX_LOG)]
        .into_iter()
        .chain(HX_NETWORK_FILES.iter().map(|n| sc.join(n)));
    for path in leftovers {
        push_remove(&path, v, draft);
    }
    if v.present(&upscaler) && is_dropin(&upscaler) {
        push_remove(&upscaler, v, draft);
    }
    Ok(())
}

fn push_remove(path: &Path, v: &mut Virtual, draft: &mut Draft) {
    if v.present(path) {
        draft.actions.push(Action::Remove {
            path: path.to_path_buf(),
        });
        v.remove(path);
    }
}

/// The hash recorded for `key` differs from the file's: the user replaced it by hand.
fn replaced_by_user(record: &ScalerRecord, key: &str, current: Option<&str>) -> bool {
    match (record.files.get(key), current) {
        (Some(recorded), Some(current)) => recorded != current,
        _ => false,
    }
}

fn draft_install(
    exe: &Path,
    record: Option<&ScalerRecord>,
    choice: ScalerChoice,
    name: &str,
    optiscaler: &ComponentId,
    upscaler_dll: &ComponentFile,
) -> Result<Draft, InstallError> {
    let empty = ScalerRecord::default();
    let record_ref = record.unwrap_or(&empty);
    let (recorded_choice, legacy) = record_ref.choice();
    let kind = match record {
        None => InstallKind::Install,
        Some(_) if recorded_choice == choice => InstallKind::Repair,
        Some(_) => InstallKind::Switch,
    };
    let record = record_ref;
    let mut draft = Draft::new(kind);
    let mut v = Virtual::default();
    let sc = records::scaler_dir(exe);
    let backup = sc.join(BACKUP);
    if !sc.is_dir() {
        draft.actions.push(Action::CreateDir { path: sc.clone() });
    }
    draft.moved = record.moved.clone();
    draft.created = record.created.clone();
    let previous = record.optiscaler.clone();
    let target = exe.join(name);
    let same_name = previous.as_deref() == Some(name);
    let ours_here = same_name && is_optiscaler(&target);

    // Whatever has OptiScaler's name and is not our OptiScaler goes into backup/: the game's
    // own file, another mod's, an OptiScaler set up by hand, or a game update's file.
    if v.present(&target) && !ours_here {
        draft.game_file_repaired = same_name;
        draft.actions.push(Action::MoveAside {
            from: target.clone(),
            to: backup.join(name),
        });
        v.remove(&target);
        if !draft.moved.iter().any(|m| m == name) {
            draft.moved.push(name.to_owned());
        }
        draft.moved_aside.push(name.to_owned());
    }
    let mut target_sha = if ours_here { Some(sha(&target)?) } else { None };

    // Another file name for OptiScaler: it moves, and what it displaced comes back.
    if let Some(prev) = previous.filter(|p| p != name) {
        let old = exe.join(&prev);
        if is_optiscaler(&old) {
            target_sha = Some(sha(&old)?);
            draft.actions.push(Action::MoveOptiScaler {
                from: old.clone(),
                to: target.clone(),
            });
            v.remove(&old);
            v.add(&target);
        }
        if let Some(at) = draft.moved.iter().position(|m| *m == prev) {
            draft.moved.remove(at);
            let saved = backup.join(&prev);
            if v.present(&saved) {
                if v.present(&old) {
                    draft.actions.push(Action::DropBackup {
                        path: saved.clone(),
                    });
                } else {
                    draft.actions.push(Action::PutBack {
                        from: saved.clone(),
                        to: old.clone(),
                    });
                    v.add(&old);
                    draft.restored.push(prev.clone());
                }
                v.remove(&saved);
            }
        }
        draft.renamed_from = Some(prev);
    }

    draft_clear_dropin(&sc, &mut v, &mut draft)?;

    for extra in OPTI_EXTRA {
        let path = exe.join(extra);
        if !v.present(&path) {
            draft.actions.push(Action::Copy {
                from: ComponentFile::new(optiscaler, extra),
                to: path.clone(),
                record_as: None,
            });
            v.add(&path);
            if !draft.created.iter().any(|c| c == extra) {
                draft.created.push(extra.to_owned());
            }
        }
    }

    if replaced_by_user(record, OPTI_DLL, target_sha.as_deref()) {
        draft.actions.push(Action::KeepUserFile {
            path: target.clone(),
            record_as: OPTI_DLL.to_owned(),
        });
        draft.kept.push(name.to_owned());
    } else {
        draft.actions.push(Action::Copy {
            from: ComponentFile::new(optiscaler, OPTI_DLL),
            to: target.clone(),
            record_as: Some(OPTI_DLL.to_owned()),
        });
    }
    v.add(&target);

    // The upscaler DLL is what a switch changes: only for the same choice is the user's own
    // copy kept.
    let same_choice = kind == InstallKind::Repair && !legacy;
    for role in FfxRole::ALL {
        let file = role.file_name();
        let dst = sc.join(file);
        let from = if role == FfxRole::Upscaler {
            upscaler_dll.clone()
        } else {
            ComponentFile::new(optiscaler, file)
        };
        let tracked = role != FfxRole::Upscaler || same_choice;
        let current = if tracked && v.present(&dst) && dst.is_file() {
            Some(sha(&dst)?)
        } else {
            None
        };
        if replaced_by_user(record, file, current.as_deref()) {
            draft.actions.push(Action::KeepUserFile {
                path: dst.clone(),
                record_as: file.to_owned(),
            });
            draft.kept.push(file.to_owned());
        } else {
            draft.actions.push(Action::Copy {
                from,
                to: dst.clone(),
                record_as: Some(file.to_owned()),
            });
        }
        v.add(&dst);
    }
    draft.actions.push(Action::WriteNote {
        path: sc.join(SCALER_NOTE),
    });

    // OptiScaler.ini: the game's is kept in backup/ on the first install and edited.
    let ini_path = exe.join(OPTI_INI);
    let exists = ini_path.is_file();
    draft.ini = record.ini.unwrap_or(if exists {
        IniOrigin::Edited
    } else {
        IniOrigin::Created
    });
    draft.ini_recreated = record.ini.is_some() && !exists;
    if record.ini.is_none() && exists {
        draft.actions.push(Action::MoveAside {
            from: ini_path.clone(),
            to: backup.join(OPTI_INI),
        });
    }
    draft.actions.push(Action::WriteIni {
        path: ini_path,
        base: if exists {
            IniBase::Game
        } else {
            IniBase::Component
        },
    });
    draft.actions.push(Action::WriteRecord {
        path: records::record_path(exe),
    });
    Ok(draft)
}

fn pick_name(
    layout: &GameLayout,
    exe: &Path,
    record: Option<&ScalerRecord>,
    inputs: &PlanInputs<'_>,
) -> (String, NameReason) {
    if let Some(name) = inputs.chosen_name.and_then(naming::canonical_name) {
        return (name.to_owned(), NameReason::User);
    }
    if let Some(record) = record {
        return (record.optiscaler_name().to_owned(), NameReason::Installed);
    }
    let mut optiscaler_beside = Vec::new();
    let mut foreign_beside = Vec::new();
    for name in naming::NAMES {
        let path = exe.join(name);
        if !present(&path) {
            continue;
        }
        if is_optiscaler(&path) {
            optiscaler_beside.push(name);
        } else {
            foreign_beside.push(name);
        }
    }
    let choice = naming::choose_name(&NameInputs {
        is_vulkan: layout.api == Some(Api::Vulkan),
        game_names: inputs.game_names,
        chosen: None,
        blocked: inputs.blocked,
        optiscaler_beside: &optiscaler_beside,
        foreign_beside: &foreign_beside,
        db_name: inputs.db_name,
    });
    (choice.name, choice.reason)
}

fn overrides(name: &str, renamed_from: Option<&str>) -> (Option<String>, Option<String>) {
    let add = needs_override(name).then(|| name.to_owned());
    let remove = renamed_from
        .filter(|p| needs_override(p) && !p.eq_ignore_ascii_case(name))
        .map(str::to_owned);
    (add, remove)
}

/// Works out an FSR install (or switch, repair, update, rename) without changing anything.
pub fn plan_scaler(
    layout: &GameLayout,
    choice: ScalerChoice,
    inputs: &PlanInputs<'_>,
) -> Result<ScalerPlan, InstallError> {
    let exe = install_guards(layout)?;
    let upscaler_dll = upscaler_file(choice, &inputs.optiscaler, inputs.fsr4_pack.as_ref())?;
    let record = records::read(&exe);
    let (name, name_reason) = pick_name(layout, &exe, record.as_ref(), inputs);
    let draft = draft_install(
        &exe,
        record.as_ref(),
        choice,
        &name,
        &inputs.optiscaler,
        &upscaler_dll,
    )?;
    let (override_add, override_remove) = overrides(&name, draft.renamed_from.as_deref());
    Ok(ScalerPlan {
        layout: layout.clone(),
        exe_dir: exe,
        choice,
        optiscaler_name: name,
        name_reason,
        force_int8: inputs.force_int8,
        optiscaler: inputs.optiscaler.clone(),
        upscaler_dll,
        kind: draft.kind,
        renamed_from: draft.renamed_from,
        actions: draft.actions,
        override_add,
        override_remove,
    })
}

// ---- the transaction -----------------------------------------------------------------------

enum Undo {
    Dir(PathBuf),
    Moved { from: PathBuf, to: PathBuf },
    Created(PathBuf),
}

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Carries out file operations and remembers how to undo each one.
struct Txn {
    sc: PathBuf,
    staging: Option<PathBuf>,
    stashed: usize,
    journal: Vec<Undo>,
}

impl Txn {
    fn new(sc: PathBuf) -> Self {
        Self {
            sc,
            staging: None,
            stashed: 0,
            journal: Vec::new(),
        }
    }

    fn mkdir(&mut self, path: &Path) -> Result<(), InstallError> {
        if path.is_dir() {
            return Ok(());
        }
        fs::create_dir(path).map_err(io_err(path))?;
        self.journal.push(Undo::Dir(path.to_path_buf()));
        Ok(())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), InstallError> {
        if present(to) {
            return Err(io_err(to)(io::Error::from(io::ErrorKind::AlreadyExists)));
        }
        fs::rename(from, to).map_err(io_err(from))?;
        self.journal.push(Undo::Moved {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        Ok(())
    }

    fn staging(&mut self) -> Result<PathBuf, InstallError> {
        if let Some(dir) = &self.staging {
            return Ok(dir.clone());
        }
        self.mkdir(&self.sc.clone())?;
        loop {
            let n = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = self
                .sc
                .join(format!("{STAGING_PREFIX}{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    self.journal.push(Undo::Dir(dir.clone()));
                    self.staging = Some(dir.clone());
                    return Ok(dir);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_err(&dir)(e)),
            }
        }
    }

    /// Moves a file of the install out of the way until the transaction ends.
    fn stash(&mut self, path: &Path) -> Result<(), InstallError> {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return Ok(());
        };
        if meta.is_dir() {
            return Err(InstallError::NotAFile(path.to_path_buf()));
        }
        let staging = self.staging()?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.stashed += 1;
        let to = staging.join(format!("{}-{name}", self.stashed));
        self.rename(path, &to)
    }

    fn move_aside(&mut self, from: &Path, to: &Path) -> Result<(), InstallError> {
        let Some(dir) = to.parent() else {
            return Err(InstallError::NotAFile(to.to_path_buf()));
        };
        self.mkdir(dir)?;
        self.stash(to)?;
        let landed = fsx::move_aside(from, dir)?;
        self.journal.push(Undo::Moved {
            from: from.to_path_buf(),
            to: landed.clone(),
        });
        if landed != to {
            return Err(io_err(to)(io::Error::from(io::ErrorKind::AlreadyExists)));
        }
        Ok(())
    }

    fn put_back(&mut self, from: &Path, to: &Path) -> Result<(), InstallError> {
        self.stash(to)?;
        self.rename(from, to)
    }

    fn copy(&mut self, src: &Path, dst: &Path) -> Result<(), InstallError> {
        if present(dst) {
            if dst.is_file() && fsx::files_identical(src, dst)? {
                return Ok(());
            }
            self.stash(dst)?;
        }
        fsx::copy_verified(src, dst)?;
        self.journal.push(Undo::Created(dst.to_path_buf()));
        Ok(())
    }

    fn write(&mut self, dst: &Path, bytes: &[u8]) -> Result<(), InstallError> {
        if present(dst) {
            if dst.is_file() && fs::read(dst).is_ok_and(|b| b == bytes) {
                return Ok(());
            }
            self.stash(dst)?;
        }
        fsx::atomic_write(dst, bytes)?;
        self.journal.push(Undo::Created(dst.to_path_buf()));
        Ok(())
    }

    /// Undoes every step in reverse order; returns the paths that could not be restored.
    fn rollback(self) -> Vec<PathBuf> {
        let mut failed = Vec::new();
        for undo in self.journal.into_iter().rev() {
            match undo {
                Undo::Dir(dir) => match fs::remove_dir(&dir) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => failed.push(dir),
                },
                Undo::Moved { from, to } => {
                    if present(&from) || fs::rename(&to, &from).is_err() {
                        failed.push(from);
                    }
                }
                Undo::Created(path) => match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => failed.push(path),
                },
            }
        }
        for path in &failed {
            log::error!("could not undo the change to {}", path.display());
        }
        failed
    }

    fn fail(self, cause: InstallError) -> InstallError {
        let paths = self.rollback();
        if paths.is_empty() {
            cause
        } else {
            InstallError::RollbackIncomplete {
                cause: Box::new(cause),
                paths,
            }
        }
    }

    /// Ends the transaction: the files moved out of the way are deleted.
    fn commit(self) {
        if let Some(staging) = self.staging
            && let Err(e) = fs::remove_dir_all(&staging)
        {
            log::warn!("could not delete {}: {e}", staging.display());
        }
    }
}

fn injected(step: usize) -> InstallError {
    InstallError::Io {
        path: PathBuf::from(format!("<fault injected at step {step}>")),
        source: io::Error::other("fault injected"),
    }
}

fn prepare_ini(
    plan: &ScalerPlan,
    store: &Store,
    actions: &[Action],
) -> Result<String, InstallError> {
    let base = actions
        .iter()
        .find_map(|a| match a {
            Action::WriteIni { base, .. } => Some(*base),
            _ => None,
        })
        .unwrap_or(IniBase::Component);
    let path = match base {
        IniBase::Game => plan.exe_dir.join(OPTI_INI),
        IniBase::Component => ComponentFile::new(&plan.optiscaler, OPTI_INI).path(store),
    };
    let bytes = fs::read(&path).map_err(io_err(&path))?;
    let text = String::from_utf8(bytes).map_err(|_| InstallError::NotText(path.clone()))?;
    let sc = records::scaler_dir(&plan.exe_dir);
    let at = |role: FfxRole| Some(sc.join(role.file_name()));
    let paths = FfxPaths {
        loader: at(FfxRole::Loader),
        upscaler: at(FfxRole::Upscaler),
        framegeneration: at(FfxRole::FrameGeneration),
        vulkan: at(FfxRole::Vulkan),
    };
    let upscaler = match plan.choice.upscaler() {
        ScalerUpscaler::Fsr4 => ini::Upscaler::Fsr4,
        ScalerUpscaler::Fsr3 => ini::Upscaler::Fsr3,
    };
    Ok(ini::configure(&text, upscaler, plan.force_int8, &paths)?)
}

fn final_record(
    plan: &ScalerPlan,
    old: Option<&ScalerRecord>,
    draft: &Draft,
    files: BTreeMap<String, String>,
) -> ScalerRecord {
    let mut record = old.cloned().unwrap_or_default();
    record.moved = draft.moved.clone();
    record.created = draft.created.clone();
    record.ini = Some(draft.ini);
    record.optiscaler = Some(plan.optiscaler_name.clone());
    record.tool = Some(TOOL.to_owned());
    record.installed_by = Some(INSTALLED_BY.to_owned());
    record.upscaler = Some(plan.choice.upscaler().as_str().to_owned());
    record.variant = plan.choice.variant().map(|v| v.as_str().to_owned());
    record.optiscaler_version = Some(plan.optiscaler.version.clone());
    record.source = Some(plan.source());
    record.files = files;
    record
}

fn run_install(
    plan: &ScalerPlan,
    store: &Store,
    fail_at: Option<usize>,
) -> Result<InstallOutcome, InstallError> {
    let exe = install_guards(&plan.layout)?;
    if exe != plan.exe_dir {
        return Err(InstallError::NoExeFolder);
    }
    check_components(store, plan)?;
    let old = records::read(&exe);
    let draft = draft_install(
        &exe,
        old.as_ref(),
        plan.choice,
        &plan.optiscaler_name,
        &plan.optiscaler,
        &plan.upscaler_dll,
    )?;
    let ini_text = prepare_ini(plan, store, &draft.actions)?;
    let mut txn = Txn::new(records::scaler_dir(&exe));
    let mut files = BTreeMap::new();
    for (step, action) in draft.actions.iter().enumerate() {
        let result = if fail_at == Some(step) {
            Err(injected(step))
        } else {
            match action {
                Action::CreateDir { path } => txn.mkdir(path),
                Action::MoveAside { from, to } => txn.move_aside(from, to),
                Action::PutBack { from, to } => txn.put_back(from, to),
                Action::DropBackup { path } | Action::Remove { path } => txn.stash(path),
                Action::MoveOptiScaler { from, to } => txn.rename(from, to),
                Action::Copy {
                    from,
                    to,
                    record_as,
                } => txn.copy(&from.path(store), to).and_then(|()| {
                    if let Some(key) = record_as {
                        files.insert(key.clone(), sha(to)?);
                    }
                    Ok(())
                }),
                Action::KeepUserFile { record_as, .. } => {
                    let recorded = old.as_ref().and_then(|r| r.files.get(record_as));
                    if let Some(hash) = recorded {
                        files.insert(record_as.clone(), hash.clone());
                    }
                    Ok(())
                }
                Action::WriteNote { path } => txn.write(path, SCALER_NOTE_TEXT.as_bytes()),
                Action::WriteIni { path, .. } => txn.write(path, ini_text.as_bytes()),
                Action::WriteRecord { path } => {
                    let record = final_record(plan, old.as_ref(), &draft, files.clone());
                    txn.write(path, &record.to_bytes())
                }
            }
        };
        if let Err(cause) = result {
            return Err(txn.fail(cause));
        }
    }
    txn.commit();
    let (override_add, override_remove) =
        overrides(&plan.optiscaler_name, draft.renamed_from.as_deref());
    Ok(InstallOutcome {
        kind: draft.kind,
        choice: plan.choice,
        optiscaler_name: plan.optiscaler_name.clone(),
        renamed_from: draft.renamed_from,
        moved_aside: draft.moved_aside,
        kept: draft.kept,
        game_file_repaired: draft.game_file_repaired,
        ini: draft.ini,
        ini_recreated: draft.ini_recreated,
        helixsr_dropin_cleared: draft.dropin_cleared,
        override_add,
        override_remove,
    })
}

/// Carries out a plan: installs, switches, repairs or updates FSR through OptiScaler. The
/// steps are worked out again from the disk; if one fails, the steps done are undone and the
/// error is returned (the game folder is then as before).
pub fn install_scaler(
    plan: &ScalerPlan,
    components: &Store,
) -> Result<InstallOutcome, InstallError> {
    run_install(plan, components, None)
}

/// [`install_scaler`] with a fault injected before step `step` (tests of the rollback).
#[doc(hidden)]
pub fn install_scaler_failing_at(
    plan: &ScalerPlan,
    components: &Store,
    step: usize,
) -> Result<InstallOutcome, InstallError> {
    run_install(plan, components, Some(step))
}

// ---- removal -------------------------------------------------------------------------------

fn draft_remove(exe: &Path, record: &ScalerRecord) -> Result<Draft, InstallError> {
    let mut draft = Draft::new(InstallKind::Repair);
    let mut v = Virtual::default();
    let sc = records::scaler_dir(exe);
    let backup = sc.join(BACKUP);
    let opti = exe.join(record.optiscaler_name());
    if v.present(&opti) {
        if is_optiscaler(&opti) {
            push_remove(&opti, &mut v, &mut draft);
        } else {
            draft.optiscaler_replaced = true;
        }
    }
    let ini_path = exe.join(OPTI_INI);
    let saved_ini = backup.join(OPTI_INI);
    if record.ini == Some(IniOrigin::Created) {
        push_remove(&ini_path, &mut v, &mut draft);
        push_remove(&exe.join(OPTI_LOG), &mut v, &mut draft);
    } else if saved_ini.is_file() {
        draft.actions.push(Action::PutBack {
            from: saved_ini.clone(),
            to: ini_path.clone(),
        });
        v.remove(&saved_ini);
        v.add(&ini_path);
    }
    for extra in &record.created {
        push_remove(&exe.join(extra), &mut v, &mut draft);
    }
    for name in &record.moved {
        let saved = backup.join(name);
        let back = exe.join(name);
        if !v.present(&saved) {
            continue;
        }
        if v.present(&back) {
            draft.actions.push(Action::DropBackup {
                path: saved.clone(),
            });
        } else {
            draft.actions.push(Action::PutBack {
                from: saved.clone(),
                to: back.clone(),
            });
            v.add(&back);
            draft.restored.push(name.clone());
        }
        v.remove(&saved);
    }
    draft_clear_dropin(&sc, &mut v, &mut draft)?;
    let ours = FfxRole::ALL
        .iter()
        .map(|r| r.file_name())
        .chain([SCALER_NOTE, crate::layout::SCALER_MARKER]);
    for file in ours {
        push_remove(&sc.join(file), &mut v, &mut draft);
    }
    Ok(draft)
}

fn run_remove(layout: &GameLayout, fail_at: Option<usize>) -> Result<RemoveOutcome, InstallError> {
    let exe = usable_exe(layout)?;
    let record = records::read(&exe).ok_or(InstallError::NotInstalled)?;
    let draft = draft_remove(&exe, &record)?;
    let sc = records::scaler_dir(&exe);
    let mut txn = Txn::new(sc.clone());
    for (step, action) in draft.actions.iter().enumerate() {
        let result = if fail_at == Some(step) {
            Err(injected(step))
        } else {
            match action {
                Action::PutBack { from, to } => txn.put_back(from, to),
                Action::DropBackup { path } | Action::Remove { path } => txn.stash(path),
                _ => Ok(()),
            }
        };
        if let Err(cause) = result {
            return Err(txn.fail(cause));
        }
    }
    txn.commit();
    for dir in [sc.join(BACKUP), sc.clone()] {
        // Only empty folders go; anything else in them is not the install's.
        let _ = fs::remove_dir(dir);
    }
    let name = record.optiscaler_name().to_owned();
    Ok(RemoveOutcome {
        override_remove: needs_override(&name).then(|| name.clone()),
        optiscaler_name: name,
        optiscaler_replaced: draft.optiscaler_replaced,
        restored: draft.restored,
        helixsr_dropin_cleared: draft.dropin_cleared,
        folder_kept: sc.exists(),
    })
}

/// Removes this tool's FSR install: deletes what the record says was created, puts back
/// everything in `backup/`, restores or deletes `OptiScaler.ini` according to the record and
/// deletes the `ScalerAssistant` folder when nothing else is in it. Missing files are skipped.
pub fn remove_scaler(layout: &GameLayout) -> Result<RemoveOutcome, InstallError> {
    run_remove(layout, None)
}

/// [`remove_scaler`] with a fault injected before step `step` (tests of the rollback).
#[doc(hidden)]
pub fn remove_scaler_failing_at(
    layout: &GameLayout,
    step: usize,
) -> Result<RemoveOutcome, InstallError> {
    run_remove(layout, Some(step))
}
