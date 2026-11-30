//! The state every command reaches through `tauri::State`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use fgsa_backend::{Backend, RpcError};

use crate::overlay_window::OverlayHost;
use crate::platform::{GpuInfo, OverlaySupport};
use crate::poll::PollSupervisor;

/// The backend (or why there is none), the overlay and what the asset protocol may read.
pub struct AppState {
    /// The opened backend; `None` when opening it failed (see `fatal`).
    pub backend: Option<Arc<Backend>>,
    /// Why the backend could not be opened; the page shows it instead of the app.
    pub fatal: Option<RpcError>,
    /// What the platform allows for the overlay.
    pub support: OverlaySupport,
    /// The main GPU, for the top bar.
    pub gpu: Option<GpuInfo>,
    /// The overlay window.
    pub overlay: Arc<OverlayHost>,
    /// The overlay setting as of the last `settings.get` / `settings.set`.
    pub overlay_enabled: Arc<AtomicBool>,
    /// Folders added to the asset protocol's scope so far.
    pub scope: Mutex<BTreeSet<PathBuf>>,
}

/// Background threads that live as long as the app.
pub struct Services {
    /// Starts and stops the runtime poll.
    pub _poll: Option<PollSupervisor>,
}
