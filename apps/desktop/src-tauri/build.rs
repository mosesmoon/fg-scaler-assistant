//! Build script: generates the Tauri context and the permissions of the app's own commands.
//!
//! Every command the frontend may call is listed here; `capabilities/*.json` then grants each
//! window only the ones it uses (`allow-<command>`).

use std::path::Path;

/// The commands of the app (the names of the `#[tauri::command]` functions).
const COMMANDS: &[&str] = &[
    "rpc",
    "app_status",
    "open_path",
    "pick_folder",
    "system_theme",
    "overlay_test",
    "overlay_payload",
    "overlay_ready",
    "overlay_close",
];

/// The macro that embeds the frontend needs the folder to exist; `cargo clippy` and `cargo test`
/// must not fail only because `npm run build` has not run yet.
fn ensure_frontend_dist() {
    let dist = Path::new("../dist");
    if dist.join("index.html").exists() {
        return;
    }
    if std::fs::create_dir_all(dist).is_ok() {
        let _ = std::fs::write(
            dist.join("index.html"),
            "<!doctype html><title>FG-Scaler Assistant</title><p>Run `npm run build -w fgsa-desktop` to build the frontend.</p>\n",
        );
    }
}

fn main() {
    ensure_frontend_dist();
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build failed: {error:#}");
        std::process::exit(1);
    }
}
