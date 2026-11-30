//! The event bridge and the overlay coordinator.
//!
//! [`EventBridge`] is the sink subscribed to the backend. For every event it does two quick
//! things on the thread that produced it (the sink contract: no calls back into the backend):
//! emit the event to the main window as the Tauri event `fgsa://event` with the event's JSON as
//! payload, and pass the few events the overlay cares about to a channel. A dedicated thread
//! ([`spawn_coordinator`]) reads that channel, looks games up with `games.get`, runs the
//! [`OverlayMachine`](crate::overlay::OverlayMachine) and shows the cards.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use fgsa_backend::types::{MakoRuntimeView, ScalerRuntimeView};
use fgsa_backend::{Backend, Event, EventSink};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use crate::overlay::{GameInfo, OverlayMachine, game_info, game_state};
use crate::overlay_window::OverlayHost;

/// The Tauri event every backend event is emitted as.
pub const EVENT_NAME: &str = "fgsa://event";
/// The log key `settings.set` writes on success (the overlay setting may have changed).
const SETTINGS_LOG_KEY: &str = "log.settings.set.ok";

/// What the coordinator thread is told.
#[derive(Debug)]
pub enum Message {
    /// The running games, from a `runtime` event.
    Runtime {
        /// MAKO in running games.
        mako: Vec<MakoRuntimeView>,
        /// Upscalers in running games.
        upscaler: Vec<ScalerRuntimeView>,
    },
    /// A game changed: forget what is cached about it.
    GameChanged(String),
    /// A scan finished: forget everything cached about games.
    Rescanned,
    /// Global settings were written.
    SettingsChanged,
}

/// Forwards backend events to the main window and to the overlay coordinator.
pub struct EventBridge {
    app: AppHandle,
    to_coordinator: Mutex<Sender<Message>>,
}

impl EventBridge {
    /// A bridge emitting to `app`'s main window.
    pub fn new(app: AppHandle, to_coordinator: Sender<Message>) -> Self {
        Self {
            app,
            to_coordinator: Mutex::new(to_coordinator),
        }
    }

    fn forward(&self, message: Message) {
        let sender = self
            .to_coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // The coordinator is gone only while the app shuts down.
        let _ = sender.send(message);
    }
}

impl EventSink for EventBridge {
    fn emit(&self, event: Event) {
        if let Err(error) = self.app.emit_to("main", EVENT_NAME, &event) {
            log::debug!("cannot emit a backend event: {error}");
        }
        match event {
            Event::Runtime { mako, upscaler } => self.forward(Message::Runtime { mako, upscaler }),
            Event::GameChanged { id } => self.forward(Message::GameChanged(id.to_string())),
            Event::GamesRescanned => self.forward(Message::Rescanned),
            Event::Log { key, .. } if key == SETTINGS_LOG_KEY => {
                self.forward(Message::SettingsChanged);
            }
            Event::Log { .. } | Event::Progress { .. } | Event::TaskFinished { .. } => {}
        }
    }
}

/// Reads the overlay setting; `true` (the default) when it cannot be read.
fn read_overlay_setting(backend: &Backend) -> bool {
    backend
        .call("settings.get", json!({}))
        .ok()
        .and_then(|settings| settings.get("overlay").and_then(Value::as_bool))
        .unwrap_or(true)
}

fn summary_of(view: &MakoRuntimeView) -> &Value {
    &view.summary
}

/// Starts the coordinator thread. It ends when every sender of `messages` is gone.
pub fn spawn_coordinator(
    app: AppHandle,
    backend: Arc<Backend>,
    messages: Receiver<Message>,
    overlay: Arc<OverlayHost>,
    enabled: Arc<AtomicBool>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        enabled.store(read_overlay_setting(&backend), Ordering::Relaxed);
        let mut machine = OverlayMachine::new();
        let mut infos: HashMap<String, GameInfo> = HashMap::new();
        while let Ok(message) = messages.recv() {
            match message {
                Message::SettingsChanged => {
                    enabled.store(read_overlay_setting(&backend), Ordering::Relaxed);
                }
                Message::GameChanged(id) => {
                    infos.remove(&id);
                }
                Message::Rescanned => infos.clear(),
                Message::Runtime { mako, upscaler } => {
                    if !overlay.support().is_supported() {
                        continue;
                    }
                    let mut ids: Vec<String> = Vec::new();
                    for id in mako
                        .iter()
                        .map(|view| view.game.to_string())
                        .chain(upscaler.iter().map(|view| view.game.to_string()))
                    {
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                    let mut games = Vec::new();
                    for id in &ids {
                        let info = match infos.get(id) {
                            Some(info) => info.clone(),
                            None => match backend.call("games.get", json!({ "id": id })) {
                                Ok(dto) => {
                                    let info = game_info(&dto, id);
                                    infos.insert(id.clone(), info.clone());
                                    info
                                }
                                Err(error) => {
                                    log::debug!("overlay: games.get {id} failed: {error}");
                                    continue;
                                }
                            },
                        };
                        let mako_summary = mako
                            .iter()
                            .find(|view| view.game.to_string() == *id)
                            .map(summary_of);
                        let scaler_status = upscaler
                            .iter()
                            .find(|view| view.game.to_string() == *id)
                            .map(|view| &view.status);
                        if let Some(state) = game_state(id, &info, mako_summary, scaler_status) {
                            games.push(state);
                        }
                    }
                    let running: HashSet<&String> = ids.iter().collect();
                    infos.retain(|id, _| running.contains(id));
                    let cards =
                        machine.step(Instant::now(), enabled.load(Ordering::Relaxed), &games);
                    for card in cards {
                        if let Err(error) = overlay.show(&app, card) {
                            log::warn!("overlay: {error}");
                        }
                    }
                }
            }
        }
    })
}
