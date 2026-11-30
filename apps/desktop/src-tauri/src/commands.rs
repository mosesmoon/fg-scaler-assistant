//! The commands the frontend can call. All of them are listed in `build.rs` and granted per
//! window in `capabilities/`.
//!
//! * [`rpc`] is the backend: one command for every method.
//! * [`app_status`] reports the version, a fatal start-up error and what the platform allows.
//! * The others exist only because the platform is needed: the file manager, the folder picker,
//!   the system colour scheme and the overlay window.

use std::path::Path;

use fgsa_backend::{ErrorCode, RpcError};
use fgsa_core::hostenv::HostEnv;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::overlay::{self, OverlayPayload};
use crate::platform::{GpuInfo, OverlaySupport};
use crate::scope;
use crate::state::AppState;

/// Calls a backend method (`Backend::call`) on a blocking thread and returns its JSON result,
/// or its `RpcError` as the rejection. A long-running method returns its final result here;
/// its progress arrives as `fgsa://event` events.
#[tauri::command]
pub async fn rpc(
    app: AppHandle,
    state: State<'_, AppState>,
    method: String,
    params: Value,
) -> Result<Value, RpcError> {
    let Some(backend) = state.backend.clone() else {
        return Err(state
            .fatal
            .clone()
            .unwrap_or_else(|| RpcError::internal("the backend is not available")));
    };
    let name = method.clone();
    let result = tauri::async_runtime::spawn_blocking(move || backend.call(&method, params))
        .await
        .map_err(|error| RpcError::internal(format!("the call was interrupted: {error}")))??;
    if matches!(name.as_str(), "games.list" | "games.get") {
        allow_covers(&app, &state, &result);
    }
    Ok(result)
}

/// Adds the folders of the covers in a result to the asset protocol's scope.
fn allow_covers(app: &AppHandle, state: &AppState, result: &Value) {
    let mut allowed = state
        .scope
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for dir in scope::scope_dirs(result) {
        if allowed.contains(&dir) {
            continue;
        }
        match app.asset_protocol_scope().allow_directory(&dir, true) {
            Ok(()) => {
                allowed.insert(dir);
            }
            Err(error) => log::warn!("cannot allow covers in {}: {error}", dir.display()),
        }
    }
}

/// What the page needs before it can start.
#[derive(Debug, Serialize)]
pub struct AppStatus {
    /// The app's version.
    pub version: &'static str,
    /// Why the backend could not be opened (the page shows this instead of the app).
    pub fatal: Option<RpcError>,
    /// What the platform allows for the game-start overlay.
    pub overlay: OverlaySupport,
    /// Shorthand for `overlay.state == "supported"`.
    pub overlay_supported: bool,
    /// The main GPU (the backend has no method for it); `null` when none was found.
    pub gpu: Option<GpuInfo>,
    /// The desktop's message language as a BCP 47 tag (see `platform::message_locale`).
    pub locale: Option<String>,
}

/// The version, a fatal start-up error, the overlay support and the GPU.
#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppStatus {
    AppStatus {
        version: env!("CARGO_PKG_VERSION"),
        fatal: state.fatal.clone(),
        overlay: state.support,
        overlay_supported: state.support.is_supported(),
        gpu: state.gpu.clone(),
        locale: crate::platform::message_locale(&crate::platform::system_env),
    }
}

/// Opens a folder, or a file with its default application, in the file manager (`xdg-open`,
/// through the host bridge inside Flatpak). With `reveal` a file is shown by opening its
/// folder instead.
#[tauri::command]
pub fn open_path(path: String, reveal: bool) -> Result<(), RpcError> {
    let target = Path::new(&path);
    if !target.is_absolute() || path.contains("://") {
        return Err(RpcError::invalid_params(
            Some("path"),
            "an absolute path is needed",
        ));
    }
    if !target.exists() {
        return Err(RpcError::not_found("path", &path));
    }
    let target = if reveal && target.is_file() {
        target.parent().unwrap_or(target)
    } else {
        target
    };
    let argument = target.to_string_lossy().into_owned();
    HostEnv::detect()
        .spawn(&["xdg-open", argument.as_str()])
        .map_err(|error| RpcError::new(ErrorCode::HostError).with("reason", error.to_string()))
}

/// The folder a picker starts in: `start` when it is an existing absolute folder, else its
/// nearest existing parent; `None` when nothing usable is left (the picker's own default).
pub fn picker_start(start: Option<&str>) -> Option<std::path::PathBuf> {
    let start = Path::new(start?.trim());
    if !start.is_absolute() {
        return None;
    }
    start
        .ancestors()
        .find(|dir| dir.is_dir())
        .map(Path::to_path_buf)
}

/// Opens the system's folder picker (xdg-desktop-portal's file chooser, which is the desktop's own
/// dialog and works inside Flatpak; `zenity` when no portal answers) over the main window and
/// returns the chosen folder, or `null` when the user cancelled. Only directories can be picked;
/// nothing is read or written here.
#[tauri::command]
pub async fn pick_folder(
    window: WebviewWindow,
    title: String,
    start_path: Option<String>,
) -> Result<Option<String>, RpcError> {
    let mut dialog = window.dialog().file().set_title(title).set_parent(&window);
    if let Some(dir) = picker_start(start_path.as_deref()) {
        dialog = dialog.set_directory(dir);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder())
        .await
        .map_err(|error| {
            RpcError::internal(format!("the folder picker was interrupted: {error}"))
        })?;
    Ok(picked
        .and_then(|path| path.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned()))
}

/// The system colour scheme as the window toolkit reports it: `"dark"`, `"light"` or `null`.
#[tauri::command]
pub fn system_theme(window: WebviewWindow) -> Option<&'static str> {
    window.theme().ok().map(|theme| match theme {
        tauri::Theme::Dark => "dark",
        _ => "light",
    })
}

/// The result of [`overlay_test`].
#[derive(Debug, Serialize)]
pub struct OverlayTest {
    /// A sample card was shown.
    pub shown: bool,
    /// Why not (`null` when shown).
    pub reason: Option<String>,
}

/// Shows a sample card (the settings page's test button). Ignores the overlay setting.
#[tauri::command]
pub async fn overlay_test(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayTest, RpcError> {
    Ok(match state.overlay.show(&app, overlay::sample_payload()) {
        Ok(()) => OverlayTest {
            shown: true,
            reason: None,
        },
        Err(reason) => OverlayTest {
            shown: false,
            reason: Some(reason),
        },
    })
}

/// The card on display; called by the overlay page when it starts.
#[tauri::command]
pub fn overlay_payload(state: State<'_, AppState>) -> Option<OverlayPayload> {
    state.overlay.payload()
}

/// The overlay page measured its card: size, place and show the window.
#[tauri::command]
pub fn overlay_ready(app: AppHandle, state: State<'_, AppState>, height: f64) {
    state.overlay.ready(&app, height);
}

/// The overlay page's countdown ended: close the window.
#[tauri::command]
pub fn overlay_close(app: AppHandle, state: State<'_, AppState>) {
    state.overlay.close(&app);
}

/// Brings the main window to the front (a second launch of the app).
pub fn focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::picker_start;

    #[test]
    fn picker_starts_in_the_nearest_existing_folder() {
        let tmp = std::env::temp_dir();
        let existing = tmp.to_string_lossy().into_owned();
        assert_eq!(picker_start(Some(&existing)), Some(tmp.clone()));
        let missing = tmp.join("fgsa-no-such-dir/deeper");
        assert_eq!(
            picker_start(Some(&missing.to_string_lossy())),
            Some(tmp.clone())
        );
    }

    #[test]
    fn picker_ignores_relative_and_empty_paths() {
        assert_eq!(picker_start(None), None);
        assert_eq!(picker_start(Some("")), None);
        assert_eq!(picker_start(Some("games/Neon")), None);
    }
}
