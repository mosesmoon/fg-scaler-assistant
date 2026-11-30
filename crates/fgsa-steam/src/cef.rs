//! Talk to the running Steam client through its CEF remote-debugging port.
//!
//! Steam only reads `localconfig.vdf` at start-up and rewrites it on exit, so
//! launch options edited on disk while Steam runs are lost. When the debugging
//! port is open (Decky Loader enables it) the options are set by evaluating
//! `SteamClient.Apps.SetAppLaunchOptions` inside Steam's `SharedJSContext`.

use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};
use thiserror::Error;
use tungstenite::{Message, client::IntoClientRequest};

/// Default remote-debugging ports probed on localhost.
pub const DEFAULT_PORTS: [u16; 1] = [8080];
const TARGET_TITLE: &str = "SharedJSContext";

/// Failures talking to the Steam CEF debugger.
#[derive(Debug, Error)]
pub enum CefError {
    /// No port exposes a `SharedJSContext` target.
    #[error("Steam CEF debugger is not reachable")]
    Unreachable,
    /// The WebSocket connection or exchange failed.
    #[error("websocket error: {0}")]
    WebSocket(String),
    /// The debugger answered with something unexpected.
    #[error("unexpected debugger reply: {0}")]
    Protocol(String),
    /// Steam rejected the expression (protocol error or JS exception text).
    #[error("Steam rejected the request: {0}")]
    Rejected(String),
    /// Read-back after setting launch options returned another value.
    #[error("launch options for app {app_id} were not applied")]
    Mismatch {
        /// App whose read-back differed.
        app_id: u32,
    },
}

/// Client for the Steam CEF remote-debugging endpoint.
#[derive(Debug, Clone)]
pub struct SteamCef {
    ports: Vec<u16>,
    host: String,
    timeout: Duration,
}

impl Default for SteamCef {
    fn default() -> Self {
        Self::new(&DEFAULT_PORTS)
    }
}

impl SteamCef {
    /// Probe `ports` on 127.0.0.1 with a short (1.5 s) connect/read timeout.
    pub fn new(ports: &[u16]) -> Self {
        Self {
            ports: ports.to_vec(),
            host: "127.0.0.1".to_string(),
            timeout: Duration::from_millis(1500),
        }
    }

    /// Override the connect/read timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn connect(&self, port: u16) -> Option<TcpStream> {
        let addr: SocketAddr = format!("{}:{port}", self.host).parse().ok()?;
        let stream = TcpStream::connect_timeout(&addr, self.timeout).ok()?;
        stream.set_read_timeout(Some(self.timeout)).ok()?;
        stream.set_write_timeout(Some(self.timeout)).ok()?;
        Some(stream)
    }

    fn fetch_targets(&self, port: u16) -> Option<Value> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .build()
            .into();
        let mut resp = agent
            .get(format!("http://{}:{port}/json", self.host))
            .call()
            .ok()?;
        let text = resp.body_mut().read_to_string().ok()?;
        serde_json::from_str(&text).ok()
    }

    /// WebSocket URL of the `SharedJSContext` target, if any port serves one.
    pub fn debugger_url(&self) -> Option<String> {
        self.ports.iter().find_map(|&port| {
            let targets = self.fetch_targets(port)?;
            targets.as_array()?.iter().find_map(|t| {
                if t.get("title")?.as_str()? != TARGET_TITLE {
                    return None;
                }
                t.get("webSocketDebuggerUrl")?.as_str().map(str::to_owned)
            })
        })
    }

    /// Whether the debugger and its `SharedJSContext` target are reachable.
    pub fn available(&self) -> bool {
        self.debugger_url().is_some()
    }

    /// Evaluate a JS expression (promises awaited) and return its value.
    pub fn evaluate(&self, expression: &str) -> Result<Value, CefError> {
        let url = self.debugger_url().ok_or(CefError::Unreachable)?;
        let request = url
            .as_str()
            .into_client_request()
            .map_err(|e| CefError::WebSocket(e.to_string()))?;
        let port = request.uri().port_u16().unwrap_or(80);
        let stream = self.connect(port).ok_or(CefError::Unreachable)?;
        let (mut ws, _) =
            tungstenite::client(request, stream).map_err(|e| CefError::WebSocket(e.to_string()))?;
        let call = json!({
            "id": 1,
            "method": "Runtime.evaluate",
            "params": {
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true,
            },
        });
        ws.send(Message::text(call.to_string()))
            .map_err(|e| CefError::WebSocket(e.to_string()))?;
        let reply = loop {
            let msg = ws.read().map_err(|e| CefError::WebSocket(e.to_string()))?;
            match msg {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(text.as_str())
                        .map_err(|e| CefError::Protocol(e.to_string()))?;
                    if value.get("id").and_then(Value::as_i64) == Some(1) {
                        break value;
                    }
                }
                Message::Close(_) => {
                    return Err(CefError::WebSocket("closed by Steam".to_string()));
                }
                _ => {}
            }
        };
        let _ = ws.close(None);
        parse_reply(&reply)
    }

    /// Set a game's launch options and verify them by reading them back.
    ///
    /// Like the Python reference, a read-back that yields no value for the
    /// app (details never arrived) is accepted; a differing value is an error.
    pub fn set_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        self.evaluate(&set_expression(app_id, options))?;
        let live = self.get_launch_options(&[app_id])?;
        match live.get(&app_id) {
            Some(read) if read != options => Err(CefError::Mismatch { app_id }),
            _ => Ok(()),
        }
    }

    /// Current launch options of the given apps as Steam holds them.
    ///
    /// Apps whose details did not arrive within 4 s are absent from the map.
    pub fn get_launch_options(&self, app_ids: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        self.read_options(app_ids, get_expression)
    }

    /// Set a non-Steam shortcut's launch options and verify them by reading them back.
    ///
    /// `app_id` is the 32-bit shortcut `appid` (top bit set) as stored in
    /// `shortcuts.vdf`, not the 64-bit game id. Read-back handling is the same as
    /// [`SteamCef::set_launch_options`]: no value is accepted, a differing one is an error.
    ///
    /// Unverified against a live Steam client: the call name
    /// `SteamClient.Apps.SetShortcutLaunchOptions` and the read-back field
    /// `strShortcutLaunchOptions` follow `DeckyMultiFrameGen/src/launchOptions.ts` and
    /// Heroic's `nonesteamgame/steamClient.ts`; they have not been run here.
    pub fn set_shortcut_launch_options(&self, app_id: u32, opts: &str) -> Result<(), CefError> {
        self.evaluate(&set_shortcut_expression(app_id, opts))?;
        let live = self.get_shortcut_launch_options(&[app_id])?;
        match live.get(&app_id) {
            Some(read) if read != opts => Err(CefError::Mismatch { app_id }),
            _ => Ok(()),
        }
    }

    /// Current launch options of the given shortcuts as Steam holds them
    /// (`strShortcutLaunchOptions`); shortcuts whose details did not arrive within 4 s
    /// are absent from the map.
    ///
    /// Unverified against a live Steam client: the field name follows
    /// `DeckyMultiFrameGen/src/launchOptions.ts` and Heroic's
    /// `nonesteamgame/steamClient.ts`; it has not been run here.
    pub fn get_shortcut_launch_options(
        &self,
        app_ids: &[u32],
    ) -> Result<BTreeMap<u32, String>, CefError> {
        self.read_options(app_ids, get_shortcut_expression)
    }

    fn read_options(
        &self,
        app_ids: &[u32],
        expression: fn(&[u32]) -> String,
    ) -> Result<BTreeMap<u32, String>, CefError> {
        if app_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let value = self.evaluate(&expression(app_ids))?;
        let raw = value
            .as_str()
            .ok_or_else(|| CefError::Protocol("launch options reply is not a string".into()))?;
        let map: BTreeMap<String, Value> =
            serde_json::from_str(raw).map_err(|e| CefError::Protocol(e.to_string()))?;
        let mut out = BTreeMap::new();
        for (key, v) in map {
            if let (Ok(id), Some(s)) = (key.parse::<u32>(), v.as_str()) {
                out.insert(id, s.to_string());
            }
        }
        Ok(out)
    }
}

fn parse_reply(message: &Value) -> Result<Value, CefError> {
    if let Some(err) = message.get("error") {
        return Err(CefError::Rejected(err.to_string()));
    }
    let result = message.get("result").unwrap_or(&Value::Null);
    if let Some(details) = result.get("exceptionDetails") {
        let text = details
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .or_else(|| details.get("text").and_then(Value::as_str))
            .unwrap_or("unknown error");
        return Err(CefError::Rejected(text.to_string()));
    }
    Ok(result
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

/// JS expression that sets one app's launch options (string JSON-escaped).
pub fn set_expression(app_id: u32, options: &str) -> String {
    let literal = Value::String(options.to_string()).to_string();
    format!("SteamClient.Apps.SetAppLaunchOptions({app_id}, {literal}); true")
}

/// JS expression that sets one shortcut's launch options (string JSON-escaped).
pub fn set_shortcut_expression(app_id: u32, options: &str) -> String {
    let literal = Value::String(options.to_string()).to_string();
    format!("SteamClient.Apps.SetShortcutLaunchOptions({app_id}, {literal}); true")
}

/// JS expression resolving to a JSON string `{ "<id>": "<launch options>" }`.
pub fn get_expression(app_ids: &[u32]) -> String {
    details_expression(app_ids, "strLaunchOptions")
}

/// Like [`get_expression`] but reading `strShortcutLaunchOptions` of non-Steam shortcuts.
pub fn get_shortcut_expression(app_ids: &[u32]) -> String {
    details_expression(app_ids, "strShortcutLaunchOptions")
}

fn details_expression(app_ids: &[u32], field: &str) -> String {
    let ids = json!(app_ids);
    format!(
        r#"(async () => {{
  const ids = {ids}; const out = {{}};
  await Promise.all(ids.map(id => new Promise(resolve => {{
    const d = appDetailsStore.GetAppDetails(id);
    if (d && d.{field} !== undefined) {{ out[id] = d.{field}; return resolve(); }}
    let done = false, handle;
    const finish = v => {{ if (done) return; done = true;
      try {{ handle && handle.unregister(); }} catch (e) {{}}
      if (v !== undefined) out[id] = v; resolve(); }};
    handle = SteamClient.Apps.RegisterForAppDetails(id, dd => finish(dd && dd.{field}));
    setTimeout(() => finish(undefined), 4000);
  }})));
  return JSON.stringify(out);
}})()"#
    )
}
