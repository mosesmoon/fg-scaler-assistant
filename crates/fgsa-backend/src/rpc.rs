//! The JSON-RPC 2.0 line transport: one JSON object per line in, one per line out.
//!
//! * A request `{"jsonrpc":"2.0","id":..,"method":..,"params":..}` is answered with
//!   `{"jsonrpc":"2.0","id":..,"result":..}` or `{"jsonrpc":"2.0","id":..,"error":{"code":..,
//!   "message":"<rpc code>","data":<RpcError>}}`. A request without `id` is a notification: it
//!   is executed and not answered. Batches (arrays) are not supported.
//! * Backend events are sent as notifications
//!   `{"jsonrpc":"2.0","method":"event","params":<Event>}` while the transport runs.
//! * Every request runs on its own thread, so a long call does not hold up the reading of the
//!   next line; the busy gate and the service lock of the [`Backend`] decide what may run
//!   together. Output lines are written whole under one lock.
//! * A line that is not JSON gets a `-32700` error with `id: null`; a JSON value that is not a
//!   request gets `-32600`. Neither stops the transport. EOF on the reader ends it cleanly after
//!   the requests in flight have answered.
//!
//! Nothing here touches stdin or stdout: `main` passes them in, tests pass in-memory buffers.

use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value, json};

use crate::Backend;
use crate::errors::RpcError;
use crate::events::{Event, EventSink};

/// JSON-RPC: the line is not JSON.
pub const PARSE_ERROR: i64 = -32700;
/// JSON-RPC: the JSON is not a request.
pub const INVALID_REQUEST: i64 = -32600;

type SharedWriter<W> = Arc<Mutex<W>>;

/// Writes one line (the JSON text plus `\n`) and flushes, all under the writer's lock.
fn write_line<W: Write>(out: &Mutex<W>, value: &Value) -> io::Result<()> {
    let mut text = serde_json::to_string(value).map_err(io::Error::other)?;
    text.push('\n');
    let mut writer = out.lock().unwrap_or_else(PoisonError::into_inner);
    writer.write_all(text.as_bytes())?;
    writer.flush()
}

/// Sends events as `event` notifications.
struct NotificationSink<W: Write + Send> {
    out: SharedWriter<W>,
    broken: Arc<AtomicBool>,
}

impl<W: Write + Send> EventSink for NotificationSink<W> {
    fn emit(&self, event: Event) {
        let Ok(params) = serde_json::to_value(&event) else {
            return;
        };
        let note = json!({ "jsonrpc": "2.0", "method": "event", "params": params });
        if let Err(error) = write_line(&self.out, &note) {
            log::warn!("cannot write an event: {error}");
            self.broken.store(true, Ordering::Relaxed);
        }
    }
}

fn error_object(code: i64, message: &str, data: Value) -> Value {
    json!({ "code": code, "message": message, "data": data })
}

fn response(id: Value, body: Result<Value, Value>) -> Value {
    match body {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    }
}

fn valid_id(id: &Value) -> bool {
    matches!(id, Value::String(_) | Value::Number(_) | Value::Null)
}

/// Handles one input line; the answer to write, if there is one.
pub fn handle_line(backend: &Backend, line: &str) -> Option<Value> {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return Some(response(
                Value::Null,
                Err(error_object(
                    PARSE_ERROR,
                    "parse_error",
                    json!(error.to_string()),
                )),
            ));
        }
    };
    let invalid = |id: Value, why: &str| {
        Some(response(
            id,
            Err(error_object(INVALID_REQUEST, "invalid_request", json!(why))),
        ))
    };
    let Some(object) = value.as_object() else {
        return invalid(Value::Null, "a request is a JSON object");
    };
    let id = object.get("id").cloned();
    if let Some(id) = &id
        && !valid_id(id)
    {
        return invalid(Value::Null, "id must be a string, a number or null");
    }
    let reply_id = id.clone().unwrap_or(Value::Null);
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return invalid(reply_id, "jsonrpc must be \"2.0\"");
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return invalid(reply_id, "method must be a string");
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    let result = backend.call(method, params);
    let id = id?; // a notification is not answered
    Some(response(
        id,
        result.map_err(|error: RpcError| {
            let data = serde_json::to_value(&error).unwrap_or(Value::Null);
            error_object(error.jsonrpc_code(), &error.code, data)
        }),
    ))
}

/// Serves requests from `reader` until EOF and writes the answers and the backend's events to
/// `writer`; returns the writer once every request has answered.
///
/// Returns an error when reading fails; a writer that fails (the peer went away) stops the
/// transport the same way EOF does.
pub fn serve<R, W>(backend: &Backend, reader: R, writer: W) -> io::Result<W>
where
    R: BufRead,
    W: Write + Send + 'static,
{
    let out: SharedWriter<W> = Arc::new(Mutex::new(writer));
    let broken = Arc::new(AtomicBool::new(false));
    let subscription = backend.subscribe(Arc::new(NotificationSink {
        out: out.clone(),
        broken: broken.clone(),
    }));
    let mut read_error = None;
    std::thread::scope(|scope| {
        for line in reader.lines() {
            if broken.load(Ordering::Relaxed) {
                break;
            }
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    read_error = Some(error);
                    break;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            let out = &out;
            let broken = &broken;
            scope.spawn(move || {
                if let Some(reply) = handle_line(backend, &line)
                    && let Err(error) = write_line(out, &reply)
                {
                    log::warn!("cannot write an answer: {error}");
                    broken.store(true, Ordering::Relaxed);
                }
            });
        }
    });
    drop(subscription);
    if let Some(error) = read_error {
        return Err(error);
    }
    let mutex = Arc::try_unwrap(out).map_err(|_| io::Error::other("the output is still shared"))?;
    Ok(mutex.into_inner().unwrap_or_else(PoisonError::into_inner))
}

/// A request line for a method (tests and small clients).
pub fn request_line(id: u64, method: &str, params: &Value) -> String {
    let mut object = Map::new();
    object.insert("jsonrpc".to_owned(), json!("2.0"));
    object.insert("id".to_owned(), json!(id));
    object.insert("method".to_owned(), json!(method));
    object.insert("params".to_owned(), params.clone());
    Value::Object(object).to_string()
}
