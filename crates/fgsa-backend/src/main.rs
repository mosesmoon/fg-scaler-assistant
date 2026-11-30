//! `fgsa-backend`: the JSON-RPC stdio server the Decky plugin starts as a subprocess.
//!
//! The only thing this file does is wire standard input and output to
//! [`fgsa_backend::rpc::serve`]. Logs go to standard error.
//!
//! ```text
//! fgsa-backend                       serve JSON-RPC on stdin/stdout until EOF
//! fgsa-backend --runtime-interval-ms 3000   also push `runtime` events every 3 seconds
//! fgsa-backend --version             print the version
//! fgsa-backend --self-test           open the service on a temp folder and list the methods
//! ```
//!
//! The log level comes from `FGSA_LOG` (`error`, `warn`, `info`, `debug`; default `warn`).

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use fgsa_backend::events::NullSink;
use fgsa_backend::{Backend, methods, rpc};
use fgsa_service::ServiceEnv;
use serde_json::json;

/// Logs to standard error.
struct StderrLogger(log::LevelFilter);

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.0
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

fn init_logging() {
    let level = match std::env::var("FGSA_LOG").as_deref() {
        Ok("error") => log::LevelFilter::Error,
        Ok("info") => log::LevelFilter::Info,
        Ok("debug") => log::LevelFilter::Debug,
        _ => log::LevelFilter::Warn,
    };
    // A second call cannot happen; ignoring the error only means no logger was installed.
    let logger: &'static StderrLogger = Box::leak(Box::new(StderrLogger(level)));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}

fn self_test() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| format!("temp folder: {error}"))?;
    let env = ServiceEnv::under(dir.path());
    std::fs::create_dir_all(&env.home).map_err(|error| format!("temp home: {error}"))?;
    let backend =
        Backend::open(env, Arc::new(NullSink)).map_err(|error| format!("open: {error}"))?;
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for spec in methods::table() {
        let kind = match (spec.long_running, spec.mutates) {
            (true, _) => "task",
            (false, true) => "write",
            (false, false) => "read",
        };
        writeln!(out, "{:<34} {:<5} {}", spec.name, kind, spec.doc).map_err(|e| e.to_string())?;
    }
    for (method, params) in [
        ("app.info", json!({})),
        ("games.scan", json!({ "task_id": "self-test" })),
        ("games.list", json!({})),
        ("settings.get", json!({})),
        ("runtime.poll", json!({})),
    ] {
        backend
            .call(method, params)
            .map_err(|error| format!("{method} failed: {error}"))?;
    }
    writeln!(out, "self-test ok: {} methods", methods::table().len()).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> ExitCode {
    init_logging();
    let mut interval = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("fgsa-backend {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--self-test" => {
                return match self_test() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("self-test failed: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            "--runtime-interval-ms" => {
                interval = args
                    .next()
                    .and_then(|text| text.parse::<u64>().ok())
                    .filter(|ms| *ms > 0)
                    .map(Duration::from_millis);
                if interval.is_none() {
                    eprintln!("--runtime-interval-ms needs a positive number");
                    return ExitCode::from(2);
                }
            }
            other => {
                eprintln!("unknown argument {other}; see the module documentation of main.rs");
                return ExitCode::from(2);
            }
        }
    }
    let backend = match Backend::open(ServiceEnv::from_system(), Arc::new(NullSink)) {
        Ok(backend) => Arc::new(backend),
        Err(error) => {
            eprintln!("cannot open the service: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _poller = interval.map(|every| backend.spawn_runtime_poller(every));
    match rpc::serve(&backend, io::stdin().lock(), io::stdout()) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("transport error: {error}");
            ExitCode::FAILURE
        }
    }
}
