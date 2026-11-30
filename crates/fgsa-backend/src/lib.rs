//! The RPC layer of FG-Scaler Assistant: one method dispatcher over [`fgsa_service::Service`]
//! that both user interfaces drive.
//!
//! * [`Backend`] owns the service behind a mutex and the event hub; [`Backend::call`] takes a
//!   method name and JSON parameters and returns JSON or an [`RpcError`]. The Tauri desktop app
//!   calls it in-process; nothing here depends on stdio.
//! * [`methods`] is the single table of methods (name, parameter and result types, whether the
//!   call mutates, whether it is a long-running task). [`tsgen`] renders the same table into
//!   the typed TypeScript client.
//! * [`events`] is the event channel (progress, `game_changed`, runtime, activity log).
//! * [`errors`] is the one serialisable error with its stable codes.
//! * [`rpc`] is the JSON-RPC 2.0 line transport used by the Decky plugin's subprocess; it is
//!   generic over `BufRead` and `Write`.
//!
//! # Concurrency
//!
//! Mutating calls pass a gate first: while one runs, another mutating call fails at once with a
//! `busy` error instead of queueing. All calls then take the service lock; the service API needs
//! `&mut self` for everything that changes anything, so a long-running call holds the lock for
//! its whole run (see [`methods`]). `runtime.poll` never waits for it: it answers from its last
//! result, marked `stale`.

// `RpcError` carries typed parameters and sits on cold paths only; boxing it would make every
// `?` in the handlers noisier for no gain.
#![allow(clippy::result_large_err)]

pub mod errors;
pub mod events;
pub mod keys;
pub mod methods;
pub mod rpc;
pub mod tsgen;
pub mod types;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread::JoinHandle;
use std::time::Duration;

use fgsa_service::games::GameId;
use fgsa_service::{Service, ServiceEnv};
use serde_json::{Map, Value};

pub use errors::{ErrorCode, RpcError};
pub use events::{Event, EventSink, LogLevel, MemorySink, NullSink};
use methods::{CallCtx, Effect, MethodSpec, Reporter};
use types::RuntimePoll;

/// The service, the event hub and the rules of who may call when.
pub struct Backend {
    service: Mutex<Service>,
    hub: Arc<events::EventHub>,
    gate: Mutex<Option<&'static str>>,
    poll_cache: Mutex<Option<Value>>,
}

/// A sink subscription; the sink is removed when this is dropped.
pub struct Subscription {
    hub: Arc<events::EventHub>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.hub.unsubscribe(self.id);
    }
}

/// Holds the write gate; releases it when dropped.
struct GateGuard<'a>(&'a Mutex<Option<&'static str>>);

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Name of the environment variable that turns on the "Steam cannot be closed" mode.
pub const NO_STEAM_CLOSE_VAR: &str = "FGSA_NO_STEAM_CLOSE";

/// `false` when `FGSA_NO_STEAM_CLOSE` is set to `1`.
fn steam_close_allowed_by_env() -> bool {
    std::env::var(NO_STEAM_CLOSE_VAR).ok().as_deref() != Some("1")
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned())
}

impl Backend {
    /// A backend over an opened service. Events go to `sink` (more sinks can be added with
    /// [`Backend::subscribe`]). The service wires its own manifest, compatibility data and MAKO
    /// Renderer component when it is opened.
    pub fn new(service: Service, sink: Arc<dyn EventSink>) -> Self {
        let hub = Arc::new(events::EventHub::default());
        hub.subscribe(sink);
        Self {
            service: Mutex::new(service),
            hub,
            gate: Mutex::new(None),
            poll_cache: Mutex::new(None),
        }
    }

    /// Opens the service for an environment (the real machine's, or a test's). The service
    /// starts with the bundled manifest and compatibility data (`components.refresh_manifests`
    /// fetches fresh copies).
    ///
    /// `FGSA_NO_STEAM_CLOSE=1` in the process environment starts the service in the "Steam cannot
    /// be closed" mode (Game Mode clients; see
    /// [`Service::set_steam_close_allowed`](fgsa_service::Service::set_steam_close_allowed)).
    pub fn open(env: ServiceEnv, sink: Arc<dyn EventSink>) -> Result<Self, RpcError> {
        let mut service = Service::open(env)?;
        service.set_steam_close_allowed(steam_close_allowed_by_env());
        Ok(Self::new(service, sink))
    }

    fn lock_service(&self) -> MutexGuard<'_, Service> {
        self.service.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f` on the service under the lock (tests inject fakes this way; the desktop app has
    /// no need for it).
    pub fn with_service<R>(&self, f: impl FnOnce(&mut Service) -> R) -> R {
        f(&mut self.lock_service())
    }

    /// Adds an event sink for as long as the returned subscription lives.
    pub fn subscribe(&self, sink: Arc<dyn EventSink>) -> Subscription {
        Subscription {
            hub: self.hub.clone(),
            id: self.hub.subscribe(sink),
        }
    }

    /// Delivers an event to every subscribed sink.
    pub fn emit(&self, event: Event) {
        events::EventSink::emit(&*self.hub, event);
    }

    fn enter_gate(&self, method: &'static str) -> Result<GateGuard<'_>, RpcError> {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(running) = *gate {
            return Err(RpcError::busy(running));
        }
        *gate = Some(method);
        Ok(GateGuard(&self.gate))
    }

    /// Calls a method.
    ///
    /// Unknown methods and parameters that do not fit are errors (`method_not_found`,
    /// `invalid_params`), never panics; a panic inside the service is caught and returned as an
    /// `internal` error. A mutating method fails with `busy` while another one runs. A
    /// long-running method needs a `task_id` parameter, runs on a worker thread, emits
    /// `progress` events and ends with `task_finished` before this returns its result.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let spec = methods::lookup(method).ok_or_else(|| RpcError::method_not_found(method))?;
        if spec.stale_ok {
            return Ok(self.poll(spec, params));
        }
        let _gate = if spec.mutates {
            Some(self.enter_gate(spec.name)?)
        } else {
            None
        };
        let game = Self::game_of(spec, &params);
        let task_id = if spec.long_running {
            (spec.task_id)(&params)
        } else {
            None
        };
        let result = match &task_id {
            Some(task_id) => {
                self.emit(Event::Progress {
                    task_id: task_id.clone(),
                    stage: keys::START_STAGE.to_owned(),
                    done: 0,
                    total: 0,
                    text_key: keys::start_key(spec.name),
                    item: None,
                });
                std::thread::scope(|scope| {
                    scope
                        .spawn(move || self.invoke(spec, params, Some(task_id)))
                        .join()
                        .unwrap_or_else(|payload| {
                            Err(RpcError::internal(format!(
                                "worker thread panicked: {}",
                                panic_text(payload.as_ref())
                            )))
                        })
                })
            }
            None => self.invoke(spec, params, None),
        };
        if result.is_ok() {
            match spec.effect {
                Effect::None => {}
                Effect::Game => {
                    if let Some(id) = &game {
                        self.emit(Event::GameChanged { id: id.clone() });
                    }
                }
                Effect::Rescan => self.emit(Event::GamesRescanned),
            }
        }
        if spec.mutates {
            self.log(spec, game.as_ref(), result.as_ref().err());
        }
        if let Some(task_id) = task_id {
            self.emit(Event::TaskFinished {
                task_id,
                ok: result.is_ok(),
            });
        }
        result
    }

    fn game_of(spec: &MethodSpec, params: &Value) -> Option<GameId> {
        if spec.effect != Effect::Game {
            return None;
        }
        serde_json::from_value(params.get("id")?.clone()).ok()
    }

    fn log(&self, spec: &MethodSpec, game: Option<&GameId>, error: Option<&RpcError>) {
        let mut params = Map::new();
        if let Some(game) = game {
            params.insert("game".to_owned(), Value::String(game.to_string()));
        }
        let (level, key) = match error {
            None => (LogLevel::Info, keys::log_ok_key(spec.name)),
            Some(error) => {
                if error.is(ErrorCode::NeedsConfirmation) {
                    return; // a question, not an event of the log
                }
                params.insert("code".to_owned(), Value::String(error.code.clone()));
                (LogLevel::Error, keys::log_failed_key(spec.name))
            }
        };
        self.emit(Event::Log { level, key, params });
    }

    /// Runs a handler under the service lock, turning a panic into an `internal` error.
    fn invoke(
        &self,
        spec: &MethodSpec,
        params: Value,
        task_id: Option<&str>,
    ) -> Result<Value, RpcError> {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut service = self.lock_service();
            let mut ctx = CallCtx {
                service: &mut service,
                report: Reporter::new(task_id, &self.hub),
            };
            let result = (spec.call)(&mut ctx, params);
            let allowed = ctx.service.steam_close_allowed();
            result.map_err(|mut error| {
                error.set_can_close(allowed);
                error
            })
        }));
        outcome.unwrap_or_else(|payload| {
            Err(RpcError::internal(format!(
                "panic in {}: {}",
                spec.name,
                panic_text(payload.as_ref())
            )))
        })
    }

    /// The poll method: its last answer, marked stale, while a long write holds the service.
    fn poll(&self, spec: &MethodSpec, params: Value) -> Value {
        let cache = || {
            self.poll_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        let mut service = match self.service.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                let mut stale = cache().clone().unwrap_or_else(|| {
                    serde_json::to_value(RuntimePoll {
                        mako: Vec::new(),
                        upscaler: Vec::new(),
                        stale: true,
                    })
                    .unwrap_or(Value::Null)
                });
                if let Some(object) = stale.as_object_mut() {
                    object.insert("stale".to_owned(), Value::Bool(true));
                }
                return stale;
            }
        };
        let mut ctx = CallCtx {
            service: &mut service,
            report: Reporter::new(None, &self.hub),
        };
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (spec.call)(&mut ctx, params)
        }));
        match answer {
            Ok(Ok(value)) => {
                *cache() = Some(value.clone());
                value
            }
            _ => cache().clone().unwrap_or_else(
                || serde_json::json!({ "mako": [], "upscaler": [], "stale": true }),
            ),
        }
    }

    /// Reads `runtime.poll` and emits it as a `runtime` event (what a push-style client
    /// subscribes to instead of polling). Nothing is emitted while a long write holds the
    /// service (the poll's answer would only repeat the last one).
    pub fn emit_runtime(&self) {
        let Ok(value) = self.call("runtime.poll", Value::Null) else {
            return;
        };
        if let Ok(poll) = serde_json::from_value::<RuntimePoll>(value)
            && !poll.stale
        {
            self.emit(Event::Runtime {
                mako: poll.mako,
                upscaler: poll.upscaler,
            });
        }
    }

    /// Starts a thread that calls [`Backend::emit_runtime`] every `interval` until the returned
    /// handle is dropped.
    pub fn spawn_runtime_poller(self: &Arc<Self>, interval: Duration) -> RuntimePoller {
        let backend = Arc::clone(self);
        let (stop, wait) = mpsc::channel::<()>();
        let running = Arc::new(AtomicBool::new(true));
        let flag = running.clone();
        let handle = std::thread::spawn(move || {
            while flag.load(Ordering::Relaxed) {
                match wait.recv_timeout(interval) {
                    Err(RecvTimeoutError::Timeout) => backend.emit_runtime(),
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        RuntimePoller {
            stop,
            running,
            handle: Some(handle),
        }
    }
}

/// Stops the runtime poller thread when dropped.
pub struct RuntimePoller {
    stop: Sender<()>,
    running: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for RuntimePoller {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.stop.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
