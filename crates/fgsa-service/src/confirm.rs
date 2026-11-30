//! The plan → confirm → apply flow of an upscaling choice.
//!
//! [`Service::plan`] says what choosing a backend for a game will do, as typed steps, and which
//! confirmations are still needed, in the order the UI asks them:
//!
//! 1. [`Confirmation::Download`]: the components to download, with sizes (asked every time a
//!    download is needed; a batch asks once for the whole batch);
//! 2. [`Confirmation::OneTimeWarning`]: FSR 4.1 Lossy / Lite Lossy change the picture (asked
//!    once; the accepted key is kept in `settings.accepted_warnings`);
//! 3. [`Confirmation::AntiCheat`]: the game has an anti-cheat;
//! 4. [`Confirmation::Experimental`]: ANR FG;
//! 5. [`Confirmation::CloseSteam`] / [`Confirmation::CloseLauncher`]: the launch settings can only
//!    be written with Steam (or Heroic / Lutris) closed. Steam is closed by the service when the
//!    user agreed; a launcher is never closed for the user, so `CloseLauncher` is asked again
//!    until it is closed.
//!
//! [`Service::apply`] proceeds only when every required confirmation is supplied; otherwise it
//! returns [`ScalerError::NeedsConfirmation`] with the next one, having changed nothing
//! (Scaler Assistant's `deck.py` asks in the same spirit: download, then the lossy warning, then
//! apply). [`Confirmation::ThirdPartyDownloads`] belongs to HelixSR's build
//! ([`Service::build_helixsr`]).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Service;
use crate::combo::{BackendBlock, BackendId, ComboWarning, ComponentNeed};
use crate::dto::{AntiCheatVendor, LauncherGroup};
use crate::games::GameId;
use crate::scaler_ops::{
    ApplyKind, ApplyResult, DownloadProgress, HxDownloads, LaunchFailure, LaunchNeed, Mode,
    OptiName, Prepared, ScalerError, block_error,
};

/// A question the user answers before a change is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Confirmation {
    /// Download these components.
    Download {
        /// The components.
        components: Vec<ComponentNeed>,
        /// Their size in all.
        #[ts(type = "number")]
        total_bytes: u64,
    },
    /// A one-time warning (the upstream `WARNING.txt` is shown as it is).
    OneTimeWarning {
        /// The warning's key.
        key: String,
        /// The upstream `WARNING.txt` in the component, when it is downloaded.
        text_source: Option<PathBuf>,
    },
    /// The game has an anti-cheat: the user accepts the risk.
    AntiCheat {
        /// The vendors.
        vendors: Vec<AntiCheatVendor>,
    },
    /// An experimental backend.
    Experimental {
        /// The backend.
        backend: BackendId,
    },
    /// HelixSR's build downloads third-party files on this PC (what exactly depends on the
    /// release: NVIDIA's DLSS DLL and the shader compiler for HelixSR 3.4).
    ThirdPartyDownloads {
        /// What the build downloads ([`hxsetup::downloads`](fgsa_scaler::hxsetup::downloads)
        /// of the release); absent in an answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        downloads: Option<HxDownloads>,
    },
    /// Steam has to close for the launch settings (it is started again afterwards).
    CloseSteam,
    /// Heroic or Lutris has to be closed by the user.
    CloseLauncher {
        /// The launcher.
        launcher: LauncherGroup,
    },
    /// An extracted file whose hash no source records: the user accepts it (AMD Lite).
    AcceptUnverified {
        /// Store key.
        key: String,
        /// Its SHA-256.
        sha256: String,
        /// Its size in bytes.
        #[ts(type = "number")]
        size: u64,
    },
}

impl Confirmation {
    /// True when one of the given answers covers this question. A launcher that must be closed
    /// is never covered by an answer.
    pub fn satisfied_by(&self, given: &[Confirmation]) -> bool {
        given.iter().any(|answer| match (self, answer) {
            (
                Confirmation::Download { components, .. },
                Confirmation::Download {
                    components: answered,
                    ..
                },
            ) => components
                .iter()
                .all(|c| answered.iter().any(|a| a.key == c.key)),
            (
                Confirmation::OneTimeWarning { key, .. },
                Confirmation::OneTimeWarning { key: answered, .. },
            ) => key == answered,
            (Confirmation::AntiCheat { .. }, Confirmation::AntiCheat { .. }) => true,
            (
                Confirmation::Experimental { backend },
                Confirmation::Experimental { backend: answered },
            ) => backend == answered,
            (
                Confirmation::ThirdPartyDownloads { .. },
                Confirmation::ThirdPartyDownloads { .. },
            ) => true,
            (Confirmation::CloseSteam, Confirmation::CloseSteam) => true,
            (
                Confirmation::AcceptUnverified { key, sha256, .. },
                Confirmation::AcceptUnverified {
                    key: k, sha256: s, ..
                },
            ) => key == k && sha256 == s,
            _ => false,
        })
    }
}

/// One thing applying a choice will do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum PlanStep {
    /// Close Steam first (it is started again afterwards).
    CloseSteam,
    /// The user closes this launcher first.
    CloseLauncher {
        /// The launcher.
        launcher: LauncherGroup,
    },
    /// Download components.
    Download {
        /// The components.
        components: Vec<ComponentNeed>,
        /// Their size in all.
        #[ts(type = "number")]
        total_bytes: u64,
    },
    /// HelixSR must be downloaded and built first (on the components page).
    BuildHelixSr,
    /// Take the current backend out and put the game's files back.
    RemoveBackend {
        /// The backend.
        backend: BackendId,
    },
    /// Place the new backend's files (only the switching files inside one family).
    PlaceFiles {
        /// The backend.
        backend: BackendId,
        /// The files and folders, when known beforehand.
        files: Vec<PathBuf>,
    },
    /// OptiScaler's file name next to the `.exe`.
    OptiScalerName {
        /// The name and why.
        name: OptiName,
    },
    /// Add `WINEDLLOVERRIDES=<dll>=n,b` to the launch settings.
    AddLaunchOverride {
        /// The DLL.
        dll: String,
    },
    /// Take this tool's `WINEDLLOVERRIDES` entry out.
    RemoveLaunchOverride {
        /// The DLL.
        dll: String,
    },
}

/// What choosing a backend for a game will do and what still has to be confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ChoicePlan {
    /// The game.
    pub game: GameId,
    /// The backend chosen.
    pub backend: BackendId,
    /// The backend installed now.
    pub current: Option<BackendId>,
    /// Install, switch or update.
    pub kind: ApplyKind,
    /// Why the choice cannot be applied (`None`: it can).
    pub block: Option<BackendBlock>,
    /// The steps, in order.
    pub steps: Vec<PlanStep>,
    /// The confirmations still needed, in the order to ask.
    pub confirmations: Vec<Confirmation>,
    /// A warning about the combination with MAKO.
    pub combo_warning: Option<ComboWarning>,
    /// The launch settings cannot be written (e.g. no write target).
    pub launch_failure: Option<LaunchFailure>,
    /// The game is running (nothing can be changed now).
    pub running: bool,
}

/// The confirmations a prepared apply needs, in the order to ask.
pub(crate) fn required(prepared: &Prepared) -> Vec<Confirmation> {
    let mut list = Vec::new();
    if !prepared.downloads.is_empty() {
        list.push(Confirmation::download(prepared.downloads.clone()));
    }
    if let Some((key, text_source)) = &prepared.warning {
        list.push(Confirmation::OneTimeWarning {
            key: key.clone(),
            text_source: text_source.clone(),
        });
    }
    if !prepared.anti_cheat.is_empty() {
        list.push(Confirmation::AntiCheat {
            vendors: prepared.anti_cheat.clone(),
        });
    }
    if prepared.experimental {
        list.push(Confirmation::Experimental {
            backend: prepared.backend,
        });
    }
    match &prepared.launch {
        LaunchNeed::SteamMustClose => list.push(Confirmation::CloseSteam),
        LaunchNeed::LauncherMustClose(launcher) => list.push(Confirmation::CloseLauncher {
            launcher: *launcher,
        }),
        _ => {}
    }
    list
}

fn steps_of(prepared: &Prepared) -> Vec<PlanStep> {
    let mut steps = Vec::new();
    match &prepared.launch {
        LaunchNeed::SteamMustClose => steps.push(PlanStep::CloseSteam),
        LaunchNeed::LauncherMustClose(launcher) => steps.push(PlanStep::CloseLauncher {
            launcher: *launcher,
        }),
        _ => {}
    }
    if !prepared.downloads.is_empty() {
        steps.push(PlanStep::Download {
            total_bytes: prepared.downloads.iter().map(|c| c.size).sum(),
            components: prepared.downloads.clone(),
        });
    }
    if prepared.block == Some(BackendBlock::NeedsHelixSrBuild) {
        steps.push(PlanStep::BuildHelixSr);
    }
    if let Some(current) = &prepared.current
        && current.backend.family() != prepared.backend.family()
    {
        steps.push(PlanStep::RemoveBackend {
            backend: current.backend,
        });
    }
    steps.push(PlanStep::PlaceFiles {
        backend: prepared.backend,
        files: prepared.placed.clone(),
    });
    if let Some(name) = &prepared.name {
        steps.push(PlanStep::OptiScalerName { name: name.clone() });
    }
    if let Some(dll) = &prepared.override_add {
        steps.push(PlanStep::AddLaunchOverride { dll: dll.clone() });
    }
    if let Some(dll) = &prepared.override_remove {
        steps.push(PlanStep::RemoveLaunchOverride { dll: dll.clone() });
    }
    steps
}

impl Service {
    /// What choosing `backend` for the game will do and which confirmations are still needed.
    /// Nothing is changed.
    pub fn plan(&self, id: &GameId, backend: BackendId) -> Result<ChoicePlan, ScalerError> {
        let prepared = self.prepare(id, backend, Mode::Choose)?;
        let running = matches!(
            self.ensure_not_running(&prepared.game),
            Err(ScalerError::GameRunning { .. })
        );
        Ok(ChoicePlan {
            game: prepared.game.id.clone(),
            backend,
            current: prepared.current.as_ref().map(|c| c.backend),
            kind: prepared.kind,
            block: prepared.block.clone(),
            steps: steps_of(&prepared),
            confirmations: required(&prepared),
            combo_warning: prepared.combo_warning,
            launch_failure: match &prepared.launch {
                LaunchNeed::Failed(failure) => Some(failure.clone()),
                _ => None,
            },
            running,
        })
    }

    /// Installs, switches to, updates or repairs `backend` in the game. Proceeds only when every
    /// confirmation [`Service::plan`] lists is in `confirmations`; otherwise returns
    /// [`ScalerError::NeedsConfirmation`] with the next one, having changed nothing.
    pub fn apply(
        &mut self,
        id: &GameId,
        backend: BackendId,
        confirmations: &[Confirmation],
    ) -> Result<ApplyResult, ScalerError> {
        self.apply_mode(id, backend, confirmations, Mode::Choose, &mut |_| {})
    }

    /// [`Service::apply`] with download progress reports.
    pub fn apply_with_progress(
        &mut self,
        id: &GameId,
        backend: BackendId,
        confirmations: &[Confirmation],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        self.apply_mode(id, backend, confirmations, Mode::Choose, progress)
    }

    pub(crate) fn apply_mode(
        &mut self,
        id: &GameId,
        backend: BackendId,
        confirmations: &[Confirmation],
        mode: Mode,
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        let prepared = self.prepare(id, backend, mode)?;
        self.ensure_not_running(&prepared.game)?;
        if let Some(block) = prepared.block.clone() {
            return Err(block_error(block));
        }
        if let LaunchNeed::Failed(error) = &prepared.launch {
            return Err(ScalerError::Launch {
                error: error.clone(),
            });
        }
        if let Some(next) = required(&prepared)
            .into_iter()
            .find(|c| !c.satisfied_by(confirmations))
        {
            return Err(ScalerError::NeedsConfirmation { next });
        }
        let anticheat_ok = mode != Mode::Choose
            || prepared.anti_cheat.is_empty()
            || confirmations
                .iter()
                .any(|c| matches!(c, Confirmation::AntiCheat { .. }));
        self.execute(prepared, anticheat_ok, progress)
    }
}
