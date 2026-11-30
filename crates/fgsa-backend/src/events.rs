//! The event channel: progress of long tasks, changes the UI should refetch, the runtime poll and
//! activity-log entries.
//!
//! Everything is typed and key-based (never prose): the UI turns `text_key` and `key` plus their
//! parameters into words. Events are delivered to every subscribed [`EventSink`] on the thread
//! that produced them, so a sink must be quick and must not call back into the
//! [`Backend`](crate::Backend).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fgsa_service::games::GameId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::types::{MakoRuntimeView, ScalerRuntimeView};

/// Severity of a [`Event::Log`] entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LogLevel {
    /// Something worked.
    Info,
    /// Something was refused or only partly done.
    Warn,
    /// Something failed.
    Error,
}

/// A notification from the backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Event {
    /// A long task made progress.
    Progress {
        /// The id the client gave the call.
        task_id: String,
        /// Which part of the task (`start`, `download`, `install`, `build`, ...).
        stage: String,
        /// Work done (bytes, percent, or 0).
        #[ts(type = "number")]
        done: u64,
        /// Work in all (bytes, 100, or 0 when unknown).
        #[ts(type = "number")]
        total: u64,
        /// i18n key of the step's text.
        text_key: String,
        /// What the step is about: a component key, or HelixSR's own status line for its build
        /// (external text, shown as it is).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        item: Option<String>,
    },
    /// A game's record, files or launch settings changed: refetch it.
    GameChanged {
        /// The game.
        id: GameId,
    },
    /// A scan finished: refetch the list.
    GamesRescanned,
    /// The live state of the running games (the answer of `runtime.poll`).
    Runtime {
        /// MAKO in running games.
        mako: Vec<MakoRuntimeView>,
        /// Upscalers in running games.
        upscaler: Vec<ScalerRuntimeView>,
    },
    /// An activity-log entry: a key and its parameters.
    Log {
        /// Severity.
        level: LogLevel,
        /// i18n key of the entry (`log.<method>.ok` / `log.<method>.failed`).
        key: String,
        /// Values for the key's placeholders (game id, error code, ...).
        #[ts(type = "Record<string, unknown>")]
        params: Map<String, Value>,
    },
    /// A long task ended (its call returns right after).
    TaskFinished {
        /// The id the client gave the call.
        task_id: String,
        /// The call succeeded.
        ok: bool,
    },
}

/// Where events go.
pub trait EventSink: Send + Sync {
    /// Delivers one event.
    fn emit(&self, event: Event);
}

/// Discards every event.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: Event) {}
}

/// Keeps events in memory (tests, and clients that poll for them).
#[derive(Debug, Default)]
pub struct MemorySink {
    events: Mutex<Vec<Event>>,
}

impl MemorySink {
    /// An empty sink.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Event>> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of every event received so far.
    pub fn events(&self) -> Vec<Event> {
        self.lock().clone()
    }

    /// Takes every event received so far.
    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.lock())
    }
}

impl EventSink for MemorySink {
    fn emit(&self, event: Event) {
        self.lock().push(event);
    }
}

/// Fans events out to the sinks subscribed to a [`Backend`](crate::Backend).
#[derive(Default)]
pub struct EventHub {
    next: AtomicU64,
    sinks: Mutex<Vec<(u64, Arc<dyn EventSink>)>>,
}

impl EventHub {
    fn lock(&self) -> MutexGuard<'_, Vec<(u64, Arc<dyn EventSink>)>> {
        self.sinks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a sink; the returned id removes it again.
    pub fn subscribe(&self, sink: Arc<dyn EventSink>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.lock().push((id, sink));
        id
    }

    /// Removes a sink.
    pub fn unsubscribe(&self, id: u64) {
        self.lock().retain(|(sink_id, _)| *sink_id != id);
    }
}

impl EventSink for EventHub {
    fn emit(&self, event: Event) {
        let sinks: Vec<Arc<dyn EventSink>> =
            self.lock().iter().map(|(_, sink)| sink.clone()).collect();
        for sink in sinks {
            sink.emit(event.clone());
        }
    }
}
