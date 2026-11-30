//! The overlay window: created on demand, shown without taking focus, closed after its countdown.
//!
//! The window is transparent, undecorated, always on top, kept out of the taskbar, not
//! focusable and click-through. It loads `overlay.html` of the same frontend bundle. The page
//! asks for its payload with `overlay_payload`, measures its card and reports the height with
//! `overlay_ready`; only then is the window sized, placed in the bottom right corner of the
//! primary monitor and shown, so it never flashes at the wrong size. A countdown in the page
//! ends with `overlay_close`; a timer here closes the window anyway shortly after the card's
//! time is up.
//!
//! Nothing is created when [`OverlaySupport`] says the platform cannot do it (see
//! [`crate::platform`]): a window that steals the focus of a game is worse than no card.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::overlay::{self, MonitorRect, OverlayPayload};
use crate::platform::OverlaySupport;

/// Label of the overlay window (see `capabilities/overlay.json`).
pub const LABEL: &str = "overlay";
/// The event that hands a replacement payload to an open overlay page.
pub const PAYLOAD_EVENT: &str = "fgsa://overlay";
/// How long past the card's own countdown the window may stay before it is closed from here.
const CLOSE_SLACK: Duration = Duration::from_secs(5);
/// Height used until the page has measured its card.
const INITIAL_HEIGHT: f64 = 160.0;

/// Owns the payload on display and creates, places and closes the window.
pub struct OverlayHost {
    support: OverlaySupport,
    payload: Mutex<Option<OverlayPayload>>,
    generation: AtomicU64,
}

impl OverlayHost {
    /// A host for a platform.
    pub fn new(support: OverlaySupport) -> Self {
        Self {
            support,
            payload: Mutex::new(None),
            generation: AtomicU64::new(0),
        }
    }

    /// What the platform allows.
    pub fn support(&self) -> OverlaySupport {
        self.support
    }

    /// The payload on display (what the overlay page asks for when it starts).
    pub fn payload(&self) -> Option<OverlayPayload> {
        self.payload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set_payload(&self, payload: Option<OverlayPayload>) {
        *self
            .payload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = payload;
    }

    /// Shows a card, replacing one that is still open. Fails with a reason when the platform
    /// cannot show the overlay or the window cannot be created.
    pub fn show(&self, app: &AppHandle, payload: OverlayPayload) -> Result<(), String> {
        if let OverlaySupport::Unsupported { reason } = self.support {
            return Err(format!("overlay not supported: {reason:?}"));
        }
        let seconds = u64::from(payload.seconds);
        self.set_payload(Some(payload.clone()));
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(window) = app.get_webview_window(LABEL) {
            // The page re-renders with the new card and reports its height again.
            window
                .emit(PAYLOAD_EVENT, &payload)
                .map_err(|error| error.to_string())?;
        } else {
            create(app).map_err(|error| error.to_string())?;
        }
        let handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(seconds) + CLOSE_SLACK);
            let state = handle.state::<crate::state::AppState>();
            if state.overlay.generation.load(Ordering::SeqCst) == generation {
                state.overlay.close(&handle);
            }
        });
        Ok(())
    }

    /// Sizes, places and shows the window once the page has measured its card (`content`
    /// logical pixels high).
    pub fn ready(&self, app: &AppHandle, content: f64) {
        let Some(window) = app.get_webview_window(LABEL) else {
            return;
        };
        let height = overlay::window_height(content);
        if let Err(error) = window.set_size(LogicalSize::new(overlay::WINDOW_WIDTH, height)) {
            log::warn!("overlay: cannot size the window: {error}");
        }
        if let Some(monitor) = monitor_rect(app, &window) {
            let (x, y) = overlay::bottom_right(monitor, overlay::WINDOW_WIDTH, height);
            if let Err(error) = window.set_position(PhysicalPosition::new(x, y)) {
                log::warn!("overlay: cannot place the window: {error}");
            }
        }
        if let Err(error) = window.show() {
            log::warn!("overlay: cannot show the window: {error}");
        }
    }

    /// Closes the window and forgets the payload.
    pub fn close(&self, app: &AppHandle) {
        self.set_payload(None);
        if let Some(window) = app.get_webview_window(LABEL)
            && let Err(error) = window.close()
        {
            log::debug!("overlay: cannot close the window: {error}");
        }
    }
}

/// The monitor to put the card on: the primary one (the game's own monitor cannot be told
/// reliably), else the one the window is on, else the first.
fn monitor_rect(app: &AppHandle, window: &WebviewWindow) -> Option<MonitorRect> {
    let monitor = app
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| {
            app.available_monitors()
                .ok()
                .and_then(|monitors| monitors.into_iter().next())
        })?;
    let position = monitor.position();
    let size = monitor.size();
    Some(MonitorRect {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        scale: monitor.scale_factor(),
    })
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("FG-Scaler Assistant")
        .inner_size(overlay::WINDOW_WIDTH, INITIAL_HEIGHT)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    // Mouse events fall through to the game underneath.
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}
