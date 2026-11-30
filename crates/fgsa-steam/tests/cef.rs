#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fgsa_core::hostenv::HostEnv;
use fgsa_steam::cef::{
    CefError, SteamCef, get_shortcut_expression, set_expression, set_shortcut_expression,
};
use fgsa_steam::client::{
    ApplyMode, ClientError, SteamControl, decide_apply_mode, wait_until_closed,
};
use serde_json::{Value, json};
use tungstenite::Message;

type Handler = Arc<dyn Fn(&str) -> Value + Send + Sync>;

/// Mock CEF endpoint: `GET /json` plus WebSocket targets answering `Runtime.evaluate`.
/// The handler maps the evaluated expression to the CDP `result` object.
struct Mock {
    port: u16,
    expressions: Arc<Mutex<Vec<String>>>,
}

/// Held while a test needs a port nobody listens on (see `closed_port_is_unavailable_quickly`).
static BIND_LOCK: Mutex<()> = Mutex::new(());

fn serve(title: &'static str, handler: Handler) -> Mock {
    let listener = {
        let _bind_guard = BIND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        TcpListener::bind("127.0.0.1:0").unwrap()
    };
    let port = listener.local_addr().unwrap().port();
    let expressions = Arc::new(Mutex::new(Vec::new()));
    let seen = expressions.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let handler = handler.clone();
            let seen = seen.clone();
            std::thread::spawn(move || handle(stream, port, title, handler, seen));
        }
    });
    Mock { port, expressions }
}

fn drain_request(stream: &mut TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => break,
        }
    }
}

fn handle(
    mut stream: TcpStream,
    port: u16,
    title: &str,
    handler: Handler,
    seen: Arc<Mutex<Vec<String>>>,
) {
    let mut buf = [0u8; 16];
    let deadline = Instant::now() + Duration::from_secs(5);
    let n = loop {
        let n = stream.peek(&mut buf).unwrap_or(0);
        if n >= 10 || Instant::now() > deadline {
            break n;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    if buf[..n].starts_with(b"GET /json") {
        // Consume the whole request before answering. Closing a socket that
        // still holds unread request bytes makes the kernel send RST instead
        // of FIN, which can discard the response the client has not read yet.
        drain_request(&mut stream);
        let body = json!([
            {"title": "Other", "webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/page/other")},
            {"title": title, "webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/page/1")},
        ])
        .to_string();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body.as_bytes());
        return;
    }
    let Ok(mut ws) = tungstenite::accept(stream) else {
        return;
    };
    let Ok(Message::Text(text)) = ws.read() else {
        return;
    };
    let request: Value = serde_json::from_str(text.as_str()).unwrap();
    assert_eq!(request["method"], "Runtime.evaluate");
    assert_eq!(request["params"]["awaitPromise"], true);
    assert_eq!(request["params"]["returnByValue"], true);
    let expression = request["params"]["expression"]
        .as_str()
        .unwrap()
        .to_string();
    seen.lock().unwrap().push(expression.clone());
    let result = handler(&expression);
    let reply = json!({"id": request["id"], "result": result});
    let _ = ws.send(Message::text(reply.to_string()));
    let _ = ws.close(None);
    let _ = ws.flush();
}

fn value_result(value: Value) -> Value {
    json!({"result": {"type": "x", "value": value}})
}

fn cef(mock: &Mock) -> SteamCef {
    SteamCef::new(&[mock.port]).with_timeout(Duration::from_secs(3))
}

#[test]
fn discovers_shared_js_context_target() {
    let mock = serve("SharedJSContext", Arc::new(|_| value_result(json!(1))));
    let client = cef(&mock);
    assert!(client.available());
    assert_eq!(
        client.debugger_url().unwrap(),
        format!("ws://127.0.0.1:{}/devtools/page/1", mock.port)
    );
}

#[test]
fn target_without_shared_js_context_is_unavailable() {
    let mock = serve("Something Else", Arc::new(|_| value_result(json!(1))));
    assert!(!cef(&mock).available());
}

#[test]
fn closed_port_is_unavailable_quickly() {
    // No mock may bind while this test runs, or the kernel can hand it the port
    // we just freed and `available()` would find a live server.
    let _bind_guard = BIND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let started = Instant::now();
    let client = SteamCef::new(&[port]);
    assert!(!client.available());
    assert!(matches!(client.evaluate("1"), Err(CefError::Unreachable)));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn evaluate_returns_value() {
    let mock = serve(
        "SharedJSContext",
        Arc::new(|_| value_result(json!({"a": [1, 2]}))),
    );
    let value = cef(&mock).evaluate("1 + 1").unwrap();
    assert_eq!(value, json!({"a": [1, 2]}));
    assert_eq!(mock.expressions.lock().unwrap().as_slice(), ["1 + 1"]);
}

#[test]
fn evaluate_exception_is_error_with_text() {
    let mock = serve(
        "SharedJSContext",
        Arc::new(|_| {
            json!({
                "exceptionDetails": {
                    "text": "Uncaught",
                    "exception": {"description": "ReferenceError: nope is not defined"}
                }
            })
        }),
    );
    match cef(&mock).evaluate("nope") {
        Err(CefError::Rejected(text)) => assert!(text.contains("ReferenceError")),
        other => panic!("unexpected {other:?}"),
    }
}

/// Fake Steam holding launch options; `corrupt` makes read-back differ.
fn steam_state(corrupt: bool) -> (Handler, Arc<Mutex<BTreeMap<u32, String>>>) {
    let store: Arc<Mutex<BTreeMap<u32, String>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let shared = store.clone();
    let handler: Handler = Arc::new(move |expr| {
        if let Some(rest) = expr.strip_prefix("SteamClient.Apps.SetAppLaunchOptions(") {
            let (id, rest) = rest.split_once(", ").unwrap();
            let literal = rest.strip_suffix("); true").unwrap();
            let mut options: String = serde_json::from_str(literal).unwrap();
            if corrupt {
                options.push('!');
            }
            shared.lock().unwrap().insert(id.parse().unwrap(), options);
            value_result(json!(true))
        } else {
            let map: serde_json::Map<String, Value> = shared
                .lock()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.to_string(), json!(v)))
                .collect();
            value_result(json!(Value::Object(map).to_string()))
        }
    });
    (handler, store)
}

#[test]
fn launch_options_are_escaped_and_verified() {
    let (handler, store) = steam_state(false);
    let mock = serve("SharedJSContext", handler);
    let options = r#"FOO="a b" BAR='x\y' C:\path\n "quoted" %command% --flag"#;
    cef(&mock).set_launch_options(730, options).unwrap();

    let sent = mock.expressions.lock().unwrap()[0].clone();
    assert_eq!(sent, set_expression(730, options));
    assert!(sent.contains(r#"\"a b\""#));
    assert!(sent.contains(r"C:\\path\\n"));
    assert!(sent.contains("%command%"));
    assert_eq!(store.lock().unwrap()[&730], options);
    // set + read-back
    assert_eq!(mock.expressions.lock().unwrap().len(), 2);
    assert!(mock.expressions.lock().unwrap()[1].contains("RegisterForAppDetails"));
}

#[test]
fn empty_launch_options_are_set() {
    let (handler, store) = steam_state(false);
    let mock = serve("SharedJSContext", handler);
    cef(&mock).set_launch_options(5, "").unwrap();
    assert_eq!(store.lock().unwrap()[&5], "");
}

#[test]
fn readback_mismatch_is_error() {
    let (handler, _) = steam_state(true);
    let mock = serve("SharedJSContext", handler);
    let err = cef(&mock).set_launch_options(730, "%command%").unwrap_err();
    assert!(matches!(err, CefError::Mismatch { app_id: 730 }));
}

#[test]
fn get_launch_options_parses_map() {
    let (handler, store) = steam_state(false);
    store.lock().unwrap().insert(1, "a".into());
    store.lock().unwrap().insert(2, "b %command%".into());
    let mock = serve("SharedJSContext", handler);
    let got = cef(&mock).get_launch_options(&[1, 2]).unwrap();
    assert_eq!(
        got,
        BTreeMap::from([(1, "a".to_string()), (2, "b %command%".to_string())])
    );
    let expr = mock.expressions.lock().unwrap()[0].clone();
    assert!(expr.contains("const ids = [1,2];"));
    assert!(expr.contains("setTimeout(() => finish(undefined), 4000)"));
    assert!(cef(&mock).get_launch_options(&[]).unwrap().is_empty());
}

#[test]
fn apply_mode_decision_table() {
    assert_eq!(decide_apply_mode(false, false).unwrap(), ApplyMode::File);
    assert_eq!(decide_apply_mode(false, true).unwrap(), ApplyMode::File);
    assert_eq!(decide_apply_mode(true, true).unwrap(), ApplyMode::Live);
    assert!(matches!(
        decide_apply_mode(true, false),
        Err(ClientError::SteamMustClose)
    ));
}

#[test]
fn wait_until_closed_returns_when_process_exits() {
    let calls = AtomicUsize::new(0);
    let running = || calls.fetch_add(1, Ordering::SeqCst) < 3;
    assert!(wait_until_closed(
        &running,
        Duration::from_secs(5),
        Duration::from_millis(1)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4);
}

#[test]
fn wait_until_closed_times_out() {
    let started = Instant::now();
    assert!(!wait_until_closed(
        &|| true,
        Duration::from_millis(30),
        Duration::from_millis(2)
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// Serialises the tests that write an executable script and then spawn it.
///
/// A `fork` in another test thread between our `open(O_WRONLY)` and `close` of the
/// script makes the child inherit the write descriptor, so our `exec` fails with
/// ETXTBSY ("Text file busy"). Holding this lock for the whole test keeps every
/// write and every spawn of such scripts apart.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

fn spawn_guard() -> std::sync::MutexGuard<'static, ()> {
    SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn fake_steam(dir: &Path) -> HostEnv {
    let script = dir.join("steam");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho \"$@\" >> {}/log\n", dir.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let vars = HashMap::from([("PATH".to_string(), dir.to_string_lossy().into_owned())]);
    HostEnv::detect_with(Path::new("/nonexistent/flatpak-info"), vars)
}

fn read_log(dir: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(dir.join("log")) {
            if !text.is_empty() || Instant::now() > deadline {
                return text;
            }
        } else if Instant::now() > deadline {
            return String::new();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn shutdown_runs_steam_and_waits() {
    let _guard = spawn_guard();
    let dir = tempfile::tempdir().unwrap();
    let env = fake_steam(dir.path());
    let calls = Arc::new(AtomicUsize::new(0));
    let probe = calls.clone();
    let control = SteamControl::with_running_check(
        env,
        None,
        Box::new(move || probe.fetch_add(1, Ordering::SeqCst) < 2),
    )
    .with_poll_interval(Duration::from_millis(1));
    assert!(
        control
            .shutdown_steam_within(Duration::from_secs(5))
            .unwrap()
    );
    assert_eq!(read_log(dir.path()).trim(), "-shutdown");
}

#[test]
fn shutdown_reports_timeout() {
    let _guard = spawn_guard();
    let dir = tempfile::tempdir().unwrap();
    let control = SteamControl::with_running_check(fake_steam(dir.path()), None, Box::new(|| true))
        .with_poll_interval(Duration::from_millis(1));
    assert!(
        !control
            .shutdown_steam_within(Duration::from_millis(20))
            .unwrap()
    );
}

#[test]
fn start_and_launch_use_steam_binary() {
    let _guard = spawn_guard();
    let dir = tempfile::tempdir().unwrap();
    let control =
        SteamControl::with_running_check(fake_steam(dir.path()), None, Box::new(|| false));
    control.start_steam().unwrap();
    let first = read_log(dir.path());
    assert_eq!(first.trim(), "");
    control.launch_game(1245620).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut log;
    loop {
        log = read_log(dir.path());
        if log.contains("steam://rungameid/1245620") || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(log.contains("steam://rungameid/1245620"));
}

#[test]
fn falls_back_to_given_binary_when_not_on_path() {
    let _guard = spawn_guard();
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    let _ = fake_steam(bin_dir.path());
    let env = HostEnv::detect_with(
        Path::new("/nonexistent/flatpak-info"),
        HashMap::from([(
            "PATH".to_string(),
            dir.path().to_string_lossy().into_owned(),
        )]),
    );
    let control = SteamControl::with_running_check(
        env,
        Some(bin_dir.path().join("steam")),
        Box::new(|| false),
    );
    control.start_steam().unwrap();
    assert!(!read_log(bin_dir.path()).is_empty());
}

/// Fake Steam holding shortcut launch options; `corrupt` makes read-back differ.
fn shortcut_state(corrupt: bool) -> (Handler, Arc<Mutex<BTreeMap<u32, String>>>) {
    let store: Arc<Mutex<BTreeMap<u32, String>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let shared = store.clone();
    let handler: Handler = Arc::new(move |expr| {
        if let Some(rest) = expr.strip_prefix("SteamClient.Apps.SetShortcutLaunchOptions(") {
            let (id, rest) = rest.split_once(", ").unwrap();
            let literal = rest.strip_suffix("); true").unwrap();
            let mut options: String = serde_json::from_str(literal).unwrap();
            if corrupt {
                options.push('!');
            }
            shared.lock().unwrap().insert(id.parse().unwrap(), options);
            value_result(json!(true))
        } else {
            assert!(expr.contains("strShortcutLaunchOptions"));
            let map: serde_json::Map<String, Value> = shared
                .lock()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.to_string(), json!(v)))
                .collect();
            value_result(json!(Value::Object(map).to_string()))
        }
    });
    (handler, store)
}

#[test]
fn shortcut_expressions_are_pure_and_escaped() {
    let id = 0x8000_1234u32;
    let options = r#"A="x y" C:\p\n %command%"#;
    let set = set_shortcut_expression(id, options);
    assert!(set.starts_with("SteamClient.Apps.SetShortcutLaunchOptions(2147488308, \""));
    assert!(set.ends_with("); true"));
    assert!(set.contains(r#"\"x y\""#) && set.contains(r"C:\\p\\n"));
    let get = get_shortcut_expression(&[id]);
    assert!(get.contains("const ids = [2147488308];"));
    assert!(get.contains("strShortcutLaunchOptions"));
    assert!(!get.contains("strLaunchOptions"));
    assert!(get.contains("setTimeout(() => finish(undefined), 4000)"));
}

#[test]
fn shortcut_launch_options_are_set_and_verified() {
    let (handler, store) = shortcut_state(false);
    let mock = serve("SharedJSContext", handler);
    let options = r#"FOO="a b" C:\path\n %command% --flag"#;
    let id = 0x8000_0001u32;
    cef(&mock).set_shortcut_launch_options(id, options).unwrap();
    let seen = mock.expressions.lock().unwrap().clone();
    assert_eq!(seen[0], set_shortcut_expression(id, options));
    assert_eq!(seen.len(), 2);
    assert_eq!(store.lock().unwrap()[&id], options);
    cef(&mock).set_shortcut_launch_options(id, "").unwrap();
    assert_eq!(store.lock().unwrap()[&id], "");
}

#[test]
fn shortcut_readback_mismatch_is_error() {
    let (handler, _) = shortcut_state(true);
    let mock = serve("SharedJSContext", handler);
    let err = cef(&mock)
        .set_shortcut_launch_options(0x8000_0001, "%command%")
        .unwrap_err();
    assert!(matches!(
        err,
        CefError::Mismatch {
            app_id: 0x8000_0001
        }
    ));
}

#[test]
fn shortcut_readback_without_value_is_accepted() {
    let mock = serve(
        "SharedJSContext",
        Arc::new(|expr| {
            if expr.starts_with("SteamClient.Apps.SetShortcutLaunchOptions(") {
                value_result(json!(true))
            } else {
                value_result(json!("{}"))
            }
        }),
    );
    cef(&mock)
        .set_shortcut_launch_options(0x8000_0001, "a")
        .unwrap();
}

#[test]
fn get_shortcut_launch_options_parses_map() {
    let (handler, store) = shortcut_state(false);
    store.lock().unwrap().insert(0x8000_0001, "a".into());
    let mock = serve("SharedJSContext", handler);
    let got = cef(&mock)
        .get_shortcut_launch_options(&[0x8000_0001])
        .unwrap();
    assert_eq!(got, BTreeMap::from([(0x8000_0001, "a".to_string())]));
    assert!(
        cef(&mock)
            .get_shortcut_launch_options(&[])
            .unwrap()
            .is_empty()
    );
}
