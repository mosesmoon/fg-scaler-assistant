#![allow(clippy::unwrap_used)]
//! The JSON-RPC line transport over in-memory pipes, and the binary over real ones.

mod common;

use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

use common::Fx;
use fgsa_backend::rpc::{self, handle_line, request_line};
use serde_json::{Value, json};

fn serve_lines(fx: &Fx, lines: &[String]) -> Vec<Value> {
    let (backend, _sink) = fx.backend();
    let input = lines.join("\n") + "\n";
    let out = rpc::serve(&backend, Cursor::new(input.into_bytes()), Vec::<u8>::new()).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn answer_of(output: &[Value], id: u64) -> &Value {
    output
        .iter()
        .find(|message| message["id"] == json!(id))
        .unwrap_or_else(|| panic!("no answer for {id}: {output:?}"))
}

#[test]
fn a_request_gets_a_result_and_events_arrive_as_notifications() {
    let fx = Fx::new();
    let output = serve_lines(
        &fx,
        &[
            request_line(1, "app.info", &json!({})),
            request_line(2, "games.scan", &json!({ "task_id": "t-1" })),
        ],
    );

    let info = answer_of(&output, 1);
    assert_eq!(info["jsonrpc"], "2.0");
    assert!(info["result"]["methods"].as_u64().unwrap() > 50);
    assert!(info.get("error").is_none());

    let scan = answer_of(&output, 2);
    assert_eq!(scan["result"]["scanned"], true);

    // The events of the task came out as notifications with no id, before the answer.
    let notes: Vec<&Value> = output.iter().filter(|m| m["method"] == "event").collect();
    assert!(
        notes
            .iter()
            .all(|m| m.get("id").is_none() && m["jsonrpc"] == "2.0")
    );
    let types: Vec<&str> = notes
        .iter()
        .map(|m| m["params"]["type"].as_str().unwrap())
        .collect();
    let n = types.len();
    assert_eq!(types[n - 3..], ["games_rescanned", "log", "task_finished"]);
    assert!(types[..n - 3].iter().all(|kind| *kind == "progress"));
    assert_eq!(notes[0]["params"]["task_id"], "t-1");
    assert_eq!(notes[n - 1]["params"]["ok"], true);
    let scan_at = output.iter().position(|m| m["id"] == json!(2)).unwrap();
    let finished_at = output
        .iter()
        .position(|m| m["params"]["type"] == "task_finished")
        .unwrap();
    assert!(
        finished_at < scan_at,
        "task_finished comes before the answer"
    );
}

#[test]
fn errors_carry_the_rpc_error_in_data() {
    let fx = Fx::new();
    let output = serve_lines(
        &fx,
        &[
            request_line(1, "games.get", &json!({ "id": "steam:999" })),
            request_line(2, "no.such", &json!({})),
            request_line(3, "games.get", &json!({})),
        ],
    );
    let missing = &answer_of(&output, 1)["error"];
    assert_eq!(missing["code"], -32000);
    assert_eq!(missing["message"], "not_found");
    assert_eq!(missing["data"]["code"], "not_found");
    assert_eq!(missing["data"]["params"]["id"], "steam:999");
    assert_eq!(missing["data"]["message_key"], "error.not_found");

    let unknown = &answer_of(&output, 2)["error"];
    assert_eq!(unknown["code"], -32601);
    assert_eq!(unknown["data"]["params"]["method"], "no.such");

    let bad = &answer_of(&output, 3)["error"];
    assert_eq!(bad["code"], -32602);
    assert_eq!(bad["data"]["params"]["field"], "id");
    for id in 1..=3 {
        assert!(answer_of(&output, id).get("result").is_none());
    }
}

#[test]
fn malformed_lines_get_an_error_and_do_not_stop_the_transport() {
    let fx = Fx::new();
    let output = serve_lines(
        &fx,
        &[
            "this is not json".to_owned(),
            String::new(), // blank lines are skipped
            "[1, 2, 3]".to_owned(),
            json!({ "jsonrpc": "1.0", "id": 7, "method": "app.info" }).to_string(),
            json!({ "jsonrpc": "2.0", "id": 8 }).to_string(),
            json!({ "jsonrpc": "2.0", "id": { "x": 1 }, "method": "app.info" }).to_string(),
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"app.info\"".to_owned(), // truncated
            request_line(10, "app.info", &json!({})),
        ],
    );
    let parse_errors: Vec<&Value> = output
        .iter()
        .filter(|m| m["error"]["code"] == -32700)
        .collect();
    assert_eq!(parse_errors.len(), 2, "{output:?}");
    assert!(parse_errors.iter().all(|m| m["id"].is_null()));

    let invalid: Vec<&Value> = output
        .iter()
        .filter(|m| m["error"]["code"] == -32600)
        .collect();
    assert_eq!(invalid.len(), 4, "{output:?}");
    assert_eq!(answer_of(&output, 7)["error"]["code"], -32600);
    assert_eq!(answer_of(&output, 8)["error"]["code"], -32600);

    // The good request after all that was still served.
    assert!(answer_of(&output, 10)["result"]["version"].is_string());
    assert_eq!(output.len(), 7);
}

#[test]
fn a_notification_is_executed_and_not_answered() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    let line =
        json!({ "jsonrpc": "2.0", "method": "settings.set", "params": { "overlay": false } })
            .to_string();
    assert!(handle_line(&backend, &line).is_none());
    assert_eq!(
        backend.call("settings.get", Value::Null).unwrap()["overlay"],
        false
    );
    // A string id is echoed as it came.
    let reply = handle_line(
        &backend,
        &json!({ "jsonrpc": "2.0", "id": "abc", "method": "app.info" }).to_string(),
    )
    .unwrap();
    assert_eq!(reply["id"], "abc");
}

#[test]
fn empty_input_is_a_clean_exit() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    let out = rpc::serve(&backend, Cursor::new(Vec::new()), Vec::<u8>::new()).unwrap();
    assert!(out.is_empty());
}

#[test]
fn many_requests_in_flight_all_get_their_answer() {
    let fx = Fx::new();
    let lines: Vec<String> = (1..=40)
        .map(|id| {
            let method = if id % 2 == 0 {
                "settings.get"
            } else {
                "games.counts"
            };
            request_line(id, method, &json!({}))
        })
        .collect();
    let output = serve_lines(&fx, &lines);
    for id in 1..=40 {
        assert!(answer_of(&output, id).get("result").is_some());
    }
}

fn binary(fx: &Fx) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fgsa-backend"));
    command
        .env("HOME", &fx.env.home)
        .env("XDG_CONFIG_HOME", fx.env.home.join(".config"))
        .env("XDG_DATA_HOME", fx.env.home.join(".local/share"))
        .env_remove("FLATPAK_ID")
        .stderr(Stdio::piped());
    command
}

#[test]
fn the_binary_prints_its_version_and_passes_its_self_test() {
    let fx = Fx::new();
    let version = binary(&fx).arg("--version").output().unwrap();
    assert!(version.status.success());
    assert!(
        String::from_utf8_lossy(&version.stdout).starts_with("fgsa-backend "),
        "{version:?}"
    );

    let test = binary(&fx).arg("--self-test").output().unwrap();
    assert!(test.status.success(), "{test:?}");
    let text = String::from_utf8_lossy(&test.stdout);
    assert!(text.contains("games.scan"));
    assert!(text.contains("runtime.poll"));
    assert!(text.contains("self-test ok"));

    let bad = binary(&fx).arg("--nonsense").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn the_binary_serves_json_rpc_until_eof() {
    let fx = Fx::new();
    let mut child = binary(&fx)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, "{}", request_line(1, "settings.get", &json!({}))).unwrap();
        writeln!(stdin, "garbage").unwrap();
        writeln!(stdin, "{}", request_line(2, "no.such", &json!({}))).unwrap();
        // Dropping stdin is EOF.
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let messages: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(messages.len(), 3);
    assert_eq!(answer_of(&messages, 1)["result"]["overlay"], true);
    assert_eq!(answer_of(&messages, 2)["error"]["code"], -32601);
    assert!(messages.iter().any(|m| m["error"]["code"] == -32700));
}
