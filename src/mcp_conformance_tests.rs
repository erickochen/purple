//! What the MCP specification asks of the server, seen from the client: each
//! rule on the generation that has it and on the one that does not.

use super::*;
use crate::mcp_protocol::{CANCEL_NOTIFICATION, HANDSHAKE_VERSIONS};
use serde_json::json;

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPS_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const LOG_LEVEL_KEY: &str = "io.modelcontextprotocol/logLevel";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
const SUBSCRIPTION_KEY: &str = "io.modelcontextprotocol/subscriptionId";

/// A handshake with id 1 on `version`.
fn open_on(version: &str) -> String {
    let params = json!({"protocolVersion": version, "capabilities": {}});
    request(1, "initialize", params)
}

/// `params` with the `_meta` of a sound stateless request.
fn with_meta(mut params: Value) -> Value {
    params["_meta"] = modern_params()["_meta"].clone();
    params
}

fn modern(id: i64, method: &str, params: Value) -> String {
    request(id, method, with_meta(params))
}

fn sent(lines: &[String]) -> Vec<Value> {
    sent_for(&plain_ctx(), lines.join("\n"))
}

/// The answer to the last of `lines`.
fn last_sent(lines: &[String]) -> Value {
    sent(lines).pop().expect("an answer")
}

fn code(reply: &Value) -> i64 {
    reply["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("an error, got {reply}"))
}

// --- messages that are no request ---

#[test]
fn json_that_is_no_request_is_an_invalid_request_on_every_generation() {
    let openings = [
        None,
        Some(open_on("2025-11-25")),
        Some(modern(1, "tools/list", json!({}))),
    ];
    let cases = [
        (r#"{"id":7,"method":"ping"}"#, json!(7)),
        (r#"{"jsonrpc":"1.0","id":"a","method":"ping"}"#, json!("a")),
        (r#"{"jsonrpc":"2.0","id":7}"#, json!(7)),
    ]
    .map(|(line, id)| (line, Some(id)));
    let without_an_id = [
        r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":[7],"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#,
        "5",
    ]
    .map(|line| (line, None));
    let cases = [&cases[..], &without_an_id].concat();
    for opening in openings {
        for (line, id) in &cases {
            let lines: Vec<String> = opening.iter().cloned().chain([line.to_string()]).collect();
            let reply = last_sent(&lines);
            assert_eq!(code(&reply), -32600, "{line}");
            assert_eq!(reply.get("id"), id.as_ref(), "{line}");
        }
    }
}

#[test]
fn text_that_is_no_json_is_a_parse_error_without_an_id() {
    let reply = last_sent(&["{\"jsonrpc\":\"2.0\",\"id\":7,".to_string()]);
    assert_eq!(code(&reply), -32700);
    assert!(reply.get("id").is_none(), "{reply}");
}

#[test]
fn a_method_with_a_null_id_gets_no_answer_on_any_generation() {
    let note = r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#.to_string();
    for opening in [open_on("2025-11-25"), modern(1, "tools/list", json!({}))] {
        assert_eq!(sent(&[opening, note.clone()]).len(), 1);
    }
    assert!(sent(&[note]).is_empty());
}

#[test]
fn a_cancel_with_a_null_id_stops_the_running_command() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, log) = gated_ctx("");
    ctx.runner = held;
    with_client(&ctx, |client| {
        client.send(&run_request(2, "uptime"));
        wait_until("the command runs", || HOST.calls() == 1);
        let mut cancel: Value = serde_json::from_str(&cancel_of(&json!(2))).unwrap();
        cancel["id"] = Value::Null;
        client.send(&cancel.to_string());
        client.send(&list_tools(3));
        assert_eq!(client.reply()["id"], 3, "the cancel gets no answer");
        assert!(client.end().is_empty());
    });
    assert_stopped_on_the_host(&last_audit_entry(&log));
}

// --- the _meta of a stateless request ---

#[test]
fn a_stateless_request_without_a_required_key_is_refused_and_names_it() {
    for (missing, kept) in [(VERSION_KEY, CAPS_KEY), (CAPS_KEY, VERSION_KEY)] {
        for method in ["tools/list", "server/discover", "subscriptions/listen"] {
            let mut params = with_meta(json!({"notifications": {}}));
            params["_meta"].as_object_mut().unwrap().remove(missing);
            assert!(params["_meta"].get(kept).is_some());
            let reply = last_sent(&[request(2, method, params)]);
            assert_eq!(code(&reply), -32602, "{method}");
            let text = reply["error"]["message"].as_str().unwrap();
            assert!(text.contains(missing), "{text}");
        }
    }
}

#[test]
fn a_request_without_meta_is_stateless_after_a_stateless_one_or_as_discover() {
    let after = [modern(1, "tools/list", json!({})), list_tools(2)];
    assert_eq!(code(&last_sent(&after)), -32602);
    let discover = [request(2, "server/discover", json!({}))];
    assert_eq!(code(&last_sent(&discover)), -32602);
    // A refused request decides nothing about the next one.
    let first = json!({"_meta": {CAPS_KEY: {}}});
    let lines = [request(1, "tools/list", first), list_tools(2)];
    assert!(last_sent(&lines)["result"]["tools"].is_array());
}

#[test]
fn a_client_that_sends_no_meta_is_served_on_the_handshake_generation() {
    for lines in [
        vec![list_tools(2)],
        vec![open_on("2025-11-25"), list_tools(2)],
    ] {
        let reply = last_sent(&lines);
        assert!(reply["result"]["tools"].is_array(), "{reply}");
        assert!(reply["result"].get("resultType").is_none(), "{reply}");
    }
}

#[test]
fn an_unknown_log_level_is_refused_on_a_stateless_request_only() {
    let asking = |level: Value| {
        let mut params = with_meta(json!({}));
        params["_meta"][LOG_LEVEL_KEY] = level;
        request(2, "tools/list", params)
    };
    for wrong in [json!("loud"), json!("INFO"), json!(3)] {
        let reply = last_sent(&[asking(wrong.clone())]);
        assert_eq!(code(&reply), -32602, "{wrong}");
        let text = reply["error"]["message"].as_str().unwrap();
        assert!(text.contains(LOG_LEVEL_KEY), "{text}");
        let reply = last_sent(&[open_on("2025-11-25"), asking(wrong)]);
        assert!(reply["result"]["tools"].is_array(), "{reply}");
    }
    for known in [
        "debug",
        "info",
        "notice",
        "warning",
        "error",
        "critical",
        "alert",
        "emergency",
    ] {
        let replies = sent(&[asking(json!(known))]);
        assert_eq!(replies.len(), 1, "no log message: {replies:?}");
        assert!(replies[0]["result"]["tools"].is_array(), "{known}");
    }
}

#[test]
fn a_canceled_call_that_is_malformed_writes_no_audit_line() {
    let (_dir, ctx, log) = gated_ctx("");
    let mut params = with_meta(restart_params());
    params["_meta"].as_object_mut().unwrap().remove(CAPS_KEY);
    let lines = [request(2, "tools/call", params), cancel_of(&json!(2))];
    assert!(serve_after_reading(&ctx, &lines).is_empty());
    assert!(read_audit_entries(&log).is_empty());
}

// --- batches ---

#[test]
fn a_batch_on_its_revision_gets_one_array_in_order() {
    let batch = format!(
        "[{},{INITIALIZED},{},{},5]",
        list_tools(2),
        request(3, "ping", json!({})),
        request(4, "no/such", json!({}))
    );
    let replies = sent(&[open_on("2025-03-26"), batch, list_tools(5)]);
    assert_eq!(replies.len(), 3, "{replies:?}");
    let entries = replies[1].as_array().expect("an array");
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0]["id"], 2);
    assert!(entries[0]["result"]["tools"].is_array());
    assert_eq!(entries[1], json!({"jsonrpc": "2.0", "id": 3, "result": {}}));
    assert_eq!((code(&entries[2]), &entries[2]["id"]), (-32601, &json!(4)));
    assert_eq!(
        (code(&entries[3]), &entries[3]["id"]),
        (-32600, &json!(null))
    );
    assert_eq!(replies[2]["id"], 5);
}

#[test]
fn a_batch_is_an_invalid_request_anywhere_else() {
    let batch = format!("[{}]", list_tools(2));
    let mut openings: Vec<Option<String>> = HANDSHAKE_VERSIONS
        .iter()
        .filter(|version| **version != "2025-03-26")
        .map(|version| Some(open_on(version)))
        .collect();
    openings.push(None);
    openings.push(Some(modern(1, "tools/list", json!({}))));
    for opening in openings {
        let lines: Vec<String> = opening.iter().cloned().chain([batch.clone()]).collect();
        let ctx = plain_ctx();
        let reply = sent_for(&ctx, lines.join("\n")).pop().unwrap();
        assert_eq!(code(&reply), -32600, "{opening:?}");
        assert!(reply.get("id").is_none(), "{reply}");
        assert!(lock(&ctx.requests).pending_ids().is_empty());
    }
}

#[test]
fn a_batch_without_an_answer_to_give_stays_silent_and_an_empty_one_does_not() {
    let open = open_on("2025-03-26");
    let notes = format!("[{INITIALIZED},{INITIALIZED}]");
    assert_eq!(sent(&[open.clone(), notes]).len(), 1);
    let empty = last_sent(&[open, "[]".to_string()]);
    assert_eq!(code(&empty), -32600);
    assert!(empty.is_object());
}

#[test]
fn initialize_and_a_batch_inside_a_batch_are_refused_alone() {
    let batch = format!("[{},[],{}]", open_on("2025-11-25"), list_tools(2));
    let ctx = plain_ctx();
    let lines = [open_on("2025-03-26"), batch, format!("[{}]", list_tools(3))];
    let replies = sent_for(&ctx, lines.join("\n"));
    assert_eq!(code(&replies[1][0]), -32600);
    assert_eq!(replies[1][0]["id"], 1);
    assert_eq!(code(&replies[1][1]), -32600);
    assert_eq!(replies[1][2]["id"], 2);
    // The session is still on the revision with batches.
    assert_eq!(replies[2][0]["id"], 3);
    assert!(lock(&ctx.requests).pending_ids().is_empty());
}

#[test]
fn a_canceled_entry_of_a_batch_is_left_out() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, log) = gated_ctx("");
    ctx.runner = held;
    with_client(&ctx, |client| {
        client.send(&open_on("2025-03-26"));
        assert_eq!(client.reply()["id"], 1);
        let calls = [run_request(2, "uptime"), run_request(3, "uptime")];
        client.send(&format!("[{},{},{}]", calls[0], calls[1], list_tools(4)));
        wait_until("the first entry runs", || HOST.calls() == 1);
        // One that runs and one that waits for its turn.
        client.send(&cancel_of(&json!(3)));
        client.send(&cancel_of(&json!(2)));
        let reply = client.reply();
        let entries = reply.as_array().expect("an array");
        assert_eq!(entries.len(), 1, "{reply}");
        assert_eq!(entries[0]["id"], 4);
        assert!(client.end().is_empty());
    });
    assert_eq!(HOST.calls(), 1);
    let entries = read_audit_entries(&log);
    assert_eq!(entries.len(), 2);
    assert_stopped_on_the_host(&entries[0]);
    assert_ended_before_the_host(&entries[1]);
}

#[test]
fn the_end_of_input_stops_a_batch_like_a_single_call() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.runner = held;
    with_client(&ctx, |client| {
        client.send(&open_on("2025-03-26"));
        assert_eq!(client.reply()["id"], 1);
        client.send(&format!("[{},{}]", run_request(2, "uptime"), list_tools(3)));
        wait_until("the command runs", || HOST.calls() == 1);
        let rest = client.end();
        assert_eq!(rest.len(), 1, "{rest:?}");
        let text = text_of(&rest[0][0]["result"]);
        assert_eq!(text, messages::ai::SSH_STOPPED_INPUT_ENDED);
        assert_eq!(rest[0][1]["id"], 3);
    });
}

// --- results ---

#[test]
fn a_stateless_tool_list_can_be_kept_as_long_as_the_discovery() {
    let discover = last_sent(&[modern(2, "server/discover", json!({}))]);
    let list = last_sent(&[modern(2, "tools/list", json!({}))]);
    for field in ["ttlMs", "cacheScope"] {
        assert!(!list["result"][field].is_null(), "{field}");
        assert_eq!(list["result"][field], discover["result"][field], "{field}");
    }
    let old = last_sent(&[open_on("2025-11-25"), list_tools(2)]);
    for field in ["ttlMs", "cacheScope"] {
        assert!(old["result"].get(field).is_none(), "{field}");
    }
}

#[test]
fn every_stateless_result_names_the_server() {
    let (_dir, ctx, _log) = gated_ctx("");
    let mut asking = with_meta(restart_params());
    asking["_meta"][CAPS_KEY] = json!({"elicitation": {}});
    let call = |name: &str, args: Value| with_meta(json!({"name": name, "arguments": args}));
    let requests = [
        ("server/discover", with_meta(json!({})), "complete"),
        ("tools/list", with_meta(json!({})), "complete"),
        ("tools/call", call("list_hosts", json!({})), "complete"),
        ("tools/call", call("get_host", json!({})), "complete"),
        ("tools/call", asking, "input_required"),
    ];
    // The input stays open, since a call is not asked about after its end.
    with_client(&ctx, |client| {
        for (method, params, result_type) in requests {
            client.send(&request(2, method, params));
            let reply = client.reply();
            let result = &reply["result"];
            assert_eq!(result["resultType"], result_type, "{reply}");
            let info = &result["_meta"][SERVER_INFO_KEY];
            assert_eq!(*info, mcp_protocol::server_info("2026-07-28"), "{reply}");
        }
    });
    let error = last_sent(&[modern(2, "no/such", json!({}))]);
    assert!(!error.to_string().contains(SERVER_INFO_KEY), "{error}");
    let old = last_sent(&[open_on("2025-11-25"), list_tools(2)]);
    assert!(old["result"].get("_meta").is_none());
}

#[test]
fn a_cursor_on_the_tool_list_is_refused_on_both_generations() {
    for cursor in [json!("abc"), json!(""), json!(5)] {
        let params = json!({"cursor": cursor});
        let old = [
            open_on("2025-11-25"),
            request(2, "tools/list", params.clone()),
        ];
        assert_eq!(code(&last_sent(&old)), -32602, "{cursor}");
        let new = [modern(2, "tools/list", params)];
        assert_eq!(code(&last_sent(&new)), -32602, "{cursor}");
    }
    let null = last_sent(&[request(2, "tools/list", json!({"cursor": null}))]);
    assert!(null["result"]["tools"].is_array());
}

#[test]
fn an_unknown_tool_is_a_protocol_error_and_a_withheld_one_is_not() {
    for read_only in [false, true] {
        let (_dir, mut ctx, log) = gated_ctx(NEVER_ASK);
        ctx.runner = never_runs;
        ctx.options.read_only = read_only;
        let params = json!({"name": "no_such", "arguments": {"alias": "web-1"}});
        for lines in [
            vec![
                open_on("2025-11-25"),
                request(2, "tools/call", params.clone()),
            ],
            vec![modern(2, "tools/call", params)],
        ] {
            let reply = sent_for(&ctx, lines.join("\n")).pop().unwrap();
            assert_eq!(code(&reply), -32602);
            assert_eq!(reply["error"]["message"], "Unknown tool: no_such");
            let entry = last_audit_entry(&log);
            assert_eq!(entry["tool"], "no_such");
            assert_eq!(entry["outcome"], "error");
            assert_eq!(entry["decision"], "rejected");
            assert!(entry["reason"].is_null(), "{entry}");
        }
    }
    let (_dir, mut ctx, log) = gated_ctx(NEVER_ASK);
    ctx.options.read_only = true;
    let result = call(&ctx, "run_command", on_web1("uptime"));
    assert_eq!(text_of(&result), messages::MCP_TOOL_DENIED_READ_ONLY);
    assert_eq!(last_audit_entry(&log)["outcome"], "denied");
}

#[test]
fn arguments_that_are_no_object_are_a_protocol_error() {
    for tool in all_tool_names() {
        for wrong in [json!("x"), json!(["x"]), json!(5)] {
            let (_dir, mut ctx, log) = gated_ctx(NEVER_ASK);
            ctx.runner = never_runs;
            let error = call_error(&ctx, &tool, wrong.clone());
            assert_eq!(error.code, -32602, "{tool} {wrong}");
            assert!(error.message.contains("arguments must be an object"));
            let entry = last_audit_entry(&log);
            assert_eq!(entry["reason"], "bad arguments", "{tool} {wrong}");
            assert_eq!(entry["decision"], "rejected", "{tool} {wrong}");
        }
    }
    let (_dir, ctx, _log) = gated_ctx(NEVER_ASK);
    let params = with_meta(json!({"name": "list_hosts", "arguments": []}));
    let reply = sent_for(&ctx, request(2, "tools/call", params)).remove(0);
    assert_eq!(code(&reply), -32602);
}

#[test]
fn null_arguments_are_an_empty_object() {
    let (_dir, ctx, log) = gated_ctx(NEVER_ASK);
    let result = call(&ctx, "list_hosts", Value::Null);
    assert_eq!(hosts_in(text_of(&result)).len(), 2);
    assert_eq!(last_audit_entry(&log)["args"], json!({}));
    let result = call(&ctx, "get_host", Value::Null);
    assert_eq!(text_of(&result), "Missing required parameter: alias");
}

#[test]
fn a_malformed_call_over_the_size_bound_leaves_only_the_size_in_the_log() {
    let bytes = MAX_ARGUMENTS_BYTES + 1;
    let object = padded_to(bytes, json!({}));
    let quotes = "\"\"".len();
    let text = Value::from("z".repeat(bytes - quotes));
    for (tool, args) in [("no_such", object), ("list_hosts", text)] {
        let (_dir, mut ctx, log) = gated_ctx(NEVER_ASK);
        ctx.runner = never_runs;
        let result = call(&ctx, tool, args);
        let refusal = messages::ai::arguments_too_large(bytes, MAX_ARGUMENTS_BYTES);
        assert_eq!(text_of(&result), refusal, "{tool}");
        let entry = last_audit_entry(&log);
        assert_eq!(entry["args"], marker(bytes), "{tool}");
        assert_eq!(entry["reason"], "arguments too large", "{tool}");
    }
}

#[test]
fn a_field_of_another_type_is_a_tool_error_that_names_it_and_asks_nobody() {
    let mut fields = 0;
    for tool in all_tools_descriptor().as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        for (field, schema) in tool["inputSchema"]["properties"].as_object().unwrap() {
            fields += 1;
            // No field takes an object, and a number as text is no number.
            let as_text = (schema["type"] != "string").then(|| json!("5"));
            for wrong in as_text.into_iter().chain([json!({"a": 1})]) {
                let ((_dir, mut ctx, log), approvals) = approving_ctx("");
                ctx.runner = never_runs;
                let mut args = fitting_args(name);
                if name == "run_command" {
                    args["command"] = json!(RESTART);
                }
                args[field] = wrong;
                let params = json!({"name": name, "arguments": args});
                let (result, asked) = asking_call_of(&ctx, params, Answer::Accept);
                assert_eq!(result["isError"], true, "{name} {field}");
                let text = text_of(&result);
                assert!(text.contains(&format!("{field} must be ")), "{text}");
                assert_eq!(asked, 0, "{name} {field}");
                assert!(open_ids(&approvals).is_empty(), "{name} {field}");
                let entry = last_audit_entry(&log);
                assert_eq!(entry["reason"], "bad arguments", "{name} {field}");
                assert_eq!(entry["decision"], "rejected", "{name} {field}");
            }
        }
    }
    assert_eq!(fields, 19, "every field of every tool");
    let params = json!({"name": "list_hosts", "arguments": {"limit": "5"}});
    let reply = last_sent(&[modern(2, "tools/call", params)]);
    assert_eq!(reply["result"]["isError"], true);
}

#[test]
fn a_ping_exists_on_the_handshake_generation_only() {
    let reply = last_sent(&[modern(2, "ping", json!({}))]);
    assert_eq!(code(&reply), -32601);
    for lines in [
        vec![request(2, "ping", json!({}))],
        vec![open_on("2025-11-25"), request(2, "ping", json!({}))],
    ] {
        assert_eq!(last_sent(&lines)["result"], json!({}));
    }
}

#[test]
fn a_stateless_tool_list_keeps_its_annotations() {
    let list = last_sent(&[modern(2, "tools/list", json!({}))]);
    for tool in list["result"]["tools"].as_array().unwrap() {
        assert!(tool["annotations"].is_object(), "{tool}");
    }
}

// --- a ping during a command ---

#[test]
fn a_ping_during_a_command_is_answered_first_on_a_handshake_session() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.runner = held;
    with_client(&ctx, |client| {
        client.send(&open_on("2025-11-25"));
        assert_eq!(client.reply()["id"], 1);
        client.send(&run_request(2, "uptime"));
        wait_until("the command runs", || HOST.calls() == 1);
        client.send(&list_tools(3));
        client.send(&request(4, "ping", json!({})));
        let pong = client.reply();
        assert_eq!(pong, json!({"jsonrpc": "2.0", "id": 4, "result": {}}));
        HOST.let_go.store(true, Ordering::SeqCst);
        assert_eq!(client.reply()["id"], 2);
        assert_eq!(client.reply()["id"], 3);
        // With nothing in front of it the main loop answers.
        client.send(&request(5, "ping", json!({})));
        assert_eq!(client.reply()["id"], 5);
        assert!(client.end().is_empty(), "one answer per ping");
    });
    assert!(lock(&ctx.requests).pending_ids().is_empty());
}

#[test]
fn a_ping_during_a_stateless_command_waits_for_its_error() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.runner = held;
    let params = json!({"name": "run_command", "arguments": on_web1("uptime")});
    with_client(&ctx, |client| {
        client.send(&modern(2, "tools/call", params));
        wait_until("the command runs", || HOST.calls() == 1);
        client.send(&modern(3, "ping", json!({})));
        let ping = json!(3);
        wait_until("the ping was read", || {
            lock(&ctx.requests).pending_ids().contains(&ping)
        });
        HOST.let_go.store(true, Ordering::SeqCst);
        assert_eq!(client.reply()["id"], 2);
        assert_eq!(code(&client.reply()), -32601);
        assert!(client.end().is_empty());
    });
}

// --- subscriptions ---

fn listen(id: i64) -> String {
    let filter = json!({"toolsListChanged": true});
    modern(id, "subscriptions/listen", json!({"notifications": filter}))
}

fn assert_acknowledged(message: &Value, id: i64) {
    let expected = json!({
        "jsonrpc": "2.0",
        "method": "notifications/subscriptions/acknowledged",
        "params": {"_meta": {SUBSCRIPTION_KEY: id}, "notifications": {}}
    });
    assert_eq!(*message, expected);
}

#[test]
fn a_subscription_stays_open_until_its_cancel_or_the_end_of_input() {
    static HOST: HeldHost = HeldHost::new();
    fn held(_alias: &str, _config: &Path, _c: &str, limits: &RunLimits) -> RunOutput {
        HOST.run(limits)
    }
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.runner = held;
    let params = json!({"name": "run_command", "arguments": on_web1("uptime")});
    with_client(&ctx, |client| {
        for id in [2, 3, 4] {
            client.send(&listen(id));
            assert_acknowledged(&client.reply(), id);
        }
        // Open subscriptions hold up nothing, and a cancel of one leaves the
        // running command alone.
        client.send(&modern(5, "tools/call", params));
        wait_until("the command runs", || HOST.calls() == 1);
        client.send(&cancel_of(&json!(3)));
        client.send(&modern(6, "tools/list", json!({})));
        let list = json!(6);
        wait_until("the cancel was read", || {
            lock(&ctx.requests).pending_ids().contains(&list)
        });
        assert!(!ctx.stop.load(Ordering::SeqCst));
        HOST.let_go.store(true, Ordering::SeqCst);
        let ran = client.reply();
        assert_eq!(ran["id"], 5);
        assert!(text_of(&ran["result"]).contains("done"), "{ran}");
        assert_eq!(client.reply()["id"], 6);
        let rest = client.end();
        assert_eq!(rest.len(), 4, "{rest:?}");
        for (messages, id) in rest.chunks(2).zip([2, 4]) {
            let (cancel, end) = (&messages[0], &messages[1]);
            assert_eq!(cancel["method"], CANCEL_NOTIFICATION);
            assert!(cancel.get("id").is_none(), "{cancel}");
            assert_eq!(cancel["params"]["requestId"], id);
            assert_eq!(cancel["params"]["_meta"][SUBSCRIPTION_KEY], id);
            assert_eq!(end["id"], id);
            assert_eq!(end["result"]["resultType"], "complete");
            let meta = &end["result"]["_meta"];
            assert_eq!(meta[SUBSCRIPTION_KEY], id);
            assert_eq!(meta[SERVER_INFO_KEY]["name"], "purple");
        }
    });
}

#[test]
fn a_subscription_canceled_before_its_turn_gets_no_message() {
    let ctx = plain_ctx();
    let lines = [listen(2), cancel_of(&json!(2))];
    assert!(serve_after_reading(&ctx, &lines).is_empty());
}

#[test]
fn a_subscription_needs_the_stateless_generation_and_a_filter() {
    let params = json!({"notifications": {}});
    for lines in [
        vec![request(2, "subscriptions/listen", params.clone())],
        vec![
            open_on("2025-11-25"),
            request(2, "subscriptions/listen", params),
        ],
    ] {
        assert_eq!(code(&last_sent(&lines)), -32601);
    }
    for wrong in [json!({}), json!({"notifications": []})] {
        let replies = sent(&[modern(2, "subscriptions/listen", wrong)]);
        assert_eq!(replies.len(), 1, "no subscription opens: {replies:?}");
        assert_eq!(code(&replies[0]), -32602);
    }
}

// --- questions ---

#[test]
fn a_question_nobody_answers_in_time_is_left_to_purple() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    ctx.question_wait = Duration::from_millis(50);
    with_client(&ctx, |client| {
        client.ask_about_a_restart();
        let cancel = client.reply();
        assert_eq!(cancel["method"], CANCEL_NOTIFICATION);
        assert_eq!(cancel["params"]["requestId"], "purple-ask-1");
        let reply = client.reply();
        assert_eq!(reply["id"], 2);
        let text = text_of(&reply["result"]);
        assert!(text.contains("It waits for the user's approval"), "{text}");
        // The answer comes after all. It counts for nothing.
        let late = r#"{"jsonrpc":"2.0","id":"purple-ask-1","result":{"action":"accept"}}"#;
        client.send(late);
        assert!(client.end().is_empty());
    });
    assert_eq!(open_ids(&approvals).len(), 1);
    assert_eq!(last_audit_entry(&log)["decision"], "waiting");
}

#[test]
fn a_client_that_can_ask_is_asked_without_an_approval_wait() {
    let ((_dir, ctx, _log), _approvals) = approving_ctx("");
    assert_eq!(ctx.approval_wait, Duration::ZERO);
    assert_eq!(ctx.question_wait, Duration::from_secs(300));
    with_client(&ctx, |client| {
        client.ask_about_a_restart();
        client.send(r#"{"jsonrpc":"2.0","id":"purple-ask-1","result":{"action":"accept"}}"#);
        let ran = client.reply();
        assert_eq!(ran["id"], 2);
        assert!(text_of(&ran["result"]).contains("ran: "), "{ran}");
    });
}

#[test]
fn a_stateless_question_goes_back_at_once_whatever_the_wait() {
    let ((_dir, mut ctx, _log), _approvals) = approving_ctx("");
    ctx.runner = never_runs;
    for wait in [Duration::ZERO, PATIENCE] {
        ctx.question_wait = wait;
        let result = stateless_call(&ctx, json!({}));
        assert_eq!(result["resultType"], "input_required");
    }
}

#[test]
fn a_handshake_client_is_not_asked_before_it_says_it_is_ready() {
    let ((_dir, mut ctx, _log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    ctx.approval_wait = PATIENCE;
    with_client(&ctx, |client| {
        client.send(ASKING_HANDSHAKE);
        assert_eq!(client.reply()["id"], 1);
        client.send(&request(2, "tools/call", restart_params()));
        wait_until("the call is held", || !open_ids(&approvals).is_empty());
        // The client gets ready while the call is held.
        client.send(INITIALIZED);
        client.send(&cancel_of(&json!(2)));
        client.send(&request(3, "tools/call", restart_params()));
        assert_eq!(client.reply()["method"], "elicitation/create");
        client.send(&cancel_of(&json!(3)));
        assert!(client.end().is_empty());
    });
}

#[test]
fn an_old_request_state_is_asked_about_again() {
    let ttl = mcp_gate::REQUEST_STATE_TTL_SECS;
    for (age, action, counts) in [
        (ttl / 2, "accept", true),
        (ttl * 2, "accept", false),
        (ttl / 2, "decline", true),
        // A no counts at any age.
        (ttl * 2, "decline", true),
    ] {
        let (_dir, ctx, _log) = gated_ctx("");
        let state = opened_at(&ctx, mcp_approvals::unix_now() - age);
        let result = stateless_call(&ctx, retry(action, &state));
        let expected = if counts { "complete" } else { "input_required" };
        assert_eq!(result["resultType"], expected, "{age} {action}");
    }
    // A state without a time.
    let (_dir, ctx, _log) = gated_ctx("");
    stateless_call(&ctx, json!({}));
    let key = ctx.ask_key.unwrap();
    let untimed = mcp_gate::ask_state(&key, "run_command", &on_web1(RESTART));
    let result = stateless_call(&ctx, retry("accept", &Value::from(untimed)));
    assert_eq!(result["resultType"], "input_required");
}

/// The state of a question about the restart made at `made`.
fn restart_state(ctx: &McpContext, made: u64) -> Value {
    let key = ctx.ask_key.unwrap();
    let restart = mcp_gate::ask_state(&key, "run_command", &on_web1(RESTART));
    Value::from(mcp_gate::request_state(&key, &restart, made, 0))
}

/// The same state, as an open question about the restart.
fn opened_at(ctx: &McpContext, made: u64) -> Value {
    let state = restart_state(ctx, made);
    let key = ctx.ask_key.unwrap();
    let restart = mcp_gate::ask_state(&key, "run_command", &on_web1(RESTART));
    ctx.open_question(&restart, state.as_str().unwrap(), made);
    state
}

#[test]
fn a_late_no_wins_over_an_approval_in_purple() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    open_question_and_approval(&ctx, &approvals);
    let made = mcp_approvals::unix_now() - mcp_gate::REQUEST_STATE_TTL_SECS - 1;
    let late = restart_state(&ctx, made);
    let result = stateless_call(&ctx, retry("decline", &late));
    assert_eq!(text_of(&result), messages::ai::declined("web-1"));
    assert_declined_for_good(&ctx, &log, &approvals);
}

#[test]
fn a_late_no_counts_when_the_limit_asks_no_more() {
    let ((dir, mut ctx, log), _approvals) = approving_ctx(PROD_ASK_ALWAYS);
    ctx.runner = never_runs;
    let first = stateless_call(&ctx, json!({}));
    assert_eq!(first["resultType"], "input_required");
    std::fs::write(dir.path().join("mcp-policy.toml"), NEVER_ASK).unwrap();
    let made = mcp_approvals::unix_now() - mcp_gate::REQUEST_STATE_TTL_SECS - 1;
    let result = stateless_call(&ctx, retry("decline", &restart_state(&ctx, made)));
    assert_eq!(text_of(&result), messages::ai::declined("web-1"));
    assert_eq!(last_audit_entry(&log)["decision"], "declined");
}

#[test]
fn a_no_counts_after_the_clock_went_back_and_a_yes_does_not() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    open_question_and_approval(&ctx, &approvals);
    let ahead = mcp_approvals::unix_now() + mcp_gate::REQUEST_STATE_TTL_SECS;
    let state = restart_state(&ctx, ahead);
    let result = stateless_call(&ctx, retry("decline", &state));
    assert_eq!(text_of(&result), messages::ai::declined("web-1"));
    assert_declined_for_good(&ctx, &log, &approvals);
    // A yes from the future does not count, even for the open question.
    let state = opened_at(&ctx, ahead);
    let result = stateless_call(&ctx, retry("accept", &state));
    assert_eq!(result["resultType"], "input_required");
}

#[test]
fn a_no_to_the_second_question_counts_after_the_first_was_answered() {
    for (first_answer, loosened) in [("decline", false), ("decline", true), ("cancel", false)] {
        let ((dir, mut ctx, log), approvals) = approving_ctx(PROD_ASK_ALWAYS);
        ctx.runner = never_runs;
        let first = stateless_call(&ctx, json!({}));
        let second = stateless_call(&ctx, json!({}));
        // Both questions share one entry, and this answer closes it.
        stateless_call(&ctx, retry(first_answer, &first["requestState"]));
        let limit = if loosened {
            std::fs::write(dir.path().join("mcp-policy.toml"), NEVER_ASK).unwrap();
            "never-ask"
        } else {
            approve_the_restart(&ctx, &approvals);
            "ask-always"
        };
        let result = stateless_call(&ctx, retry("decline", &second["requestState"]));
        assert_eq!(text_of(&result), messages::ai::declined("web-1"));
        let mut expected = expected_decline_line(limit);
        if loosened {
            // The new limits name no tag.
            expected.as_object_mut().unwrap().remove("tag");
        }
        assert_eq!(decline_line(&log), expected);
        assert_eq!(answer_left_in_purple(&ctx, &approvals), None);
    }
}

#[test]
fn a_no_from_before_a_restart_stops_its_call_and_leaves_purple_alone() {
    let ((_dir, mut before, log), approvals) = approving_ctx(PROD_ASK_ALWAYS);
    before.runner = never_runs;
    let state = open_question_and_approval(&before, &approvals);
    // Another server on the same directories, with a key of its own.
    let mut after = McpContext::new(
        before.config_path.clone(),
        before.options.clone(),
        Arc::clone(&before.env),
    );
    after.policy_path = before.policy_path.clone();
    after.approvals_dir = Some(approvals.clone());
    after.runner = never_runs;
    assert_ne!(before.ask_key, after.ask_key);
    let result = stateless_call(&after, retry("decline", &state));
    assert_eq!(text_of(&result), messages::ai::declined("web-1"));
    assert_eq!(decline_line(&log), expected_decline_line("ask-always"));
    let left = answer_left_in_purple(&after, &approvals);
    assert_eq!(left, Some(Waited::Approved));
}

#[test]
fn a_made_up_no_stops_only_the_call_that_carries_it() {
    let made_up = retry("decline", &json!("made up"));
    let without_state = json!({"inputResponses": made_up["inputResponses"]});
    for no in [made_up, without_state] {
        // The next call without it uses the approval that is there.
        let ((_dir, mut ctx, log), approvals) = approving_ctx(PROD_ASK_ALWAYS);
        ctx.runner = never_runs;
        approve_the_restart(&ctx, &approvals);
        let result = stateless_call(&ctx, no.clone());
        assert_eq!(text_of(&result), messages::ai::declined("web-1"));
        assert_eq!(decline_line(&log), expected_decline_line("ask-always"));
        ctx.runner = fake_runner;
        let next = stateless_call(&ctx, json!({}));
        assert!(text_of(&next).contains("ran: "), "{next}");
        assert_eq!(last_audit_entry(&log)["reason"], "approved in purple");

        // Or it is asked about, or it runs, as its limit says.
        let (_dir, ctx, _log) = gated_ctx(PROD_ASK_ALWAYS);
        stateless_call(&ctx, no.clone());
        let next = stateless_call(&ctx, json!({}));
        assert_eq!(next["resultType"], "input_required");
        let (_dir, mut ctx, _log) = gated_ctx(NEVER_ASK);
        ctx.runner = never_runs;
        stateless_call(&ctx, no);
        ctx.runner = fake_runner;
        let next = stateless_call(&ctx, json!({}));
        assert!(text_of(&next).contains("ran: "), "{next}");
    }
}

#[test]
fn a_no_stops_a_call_of_every_tool_and_without_a_key() {
    for tool in all_tool_names() {
        let (_dir, mut ctx, log) = gated_ctx(NEVER_ASK);
        ctx.runner = never_runs;
        ctx.ask_key = None;
        let mut params = with_meta(retry("decline", &json!("made up")));
        params["name"] = json!(tool);
        params["arguments"] = fitting_args(&tool);
        let response = dispatch("tools/call", Some(params), &ctx);
        let text = response.result.unwrap();
        let text = text_of(&text);
        assert!(text.ends_with("The user declined it."), "{tool}: {text}");
        assert!(!text.contains("on ."), "{tool}: {text}");
        assert_eq!(last_audit_entry(&log)["decision"], "declined", "{tool}");
    }
}

#[test]
fn a_malformed_call_with_a_no_keeps_its_protocol_error() {
    for (name, args) in [("no_such", json!({})), ("run_command", json!("x"))] {
        let (_dir, ctx, _log) = gated_ctx(NEVER_ASK);
        let mut params = with_meta(retry("decline", &json!("made up")));
        params["name"] = json!(name);
        params["arguments"] = args;
        let reply = sent_for(&ctx, request(2, "tools/call", params)).remove(0);
        assert_eq!(code(&reply), -32602, "{name}");
    }
}

/// A client that says yes after the user said `in_purple` there.
struct AnswersAfterPurple {
    approvals: std::path::PathBuf,
    in_purple: bool,
}

impl Peer for AnswersAfterPurple {
    fn ask(&mut self, _message: &str, _wait: Duration) -> Answer {
        let id = open_ids(&self.approvals).remove(0);
        let now = mcp_approvals::unix_now();
        assert!(mcp_approvals::answer(&self.approvals, &id, self.in_purple, now).unwrap());
        Answer::Accept
    }
}

#[test]
fn a_no_given_in_purple_during_the_question_wins_over_a_yes_in_the_client() {
    for in_purple in [false, true] {
        let ((_dir, mut ctx, log), approvals) = approving_ctx("");
        // A dismissed question leaves the request open in purple.
        asking_call(&ctx, Answer::Cancel);
        if !in_purple {
            ctx.runner = never_runs;
        }
        let mut peer = AnswersAfterPurple {
            approvals: approvals.clone(),
            in_purple,
        };
        let mut session = handshake_session("2025-11-25");
        let params = Some(restart_params());
        let response = dispatch_in("tools/call", params, &ctx, &mut session, &mut peer);
        let result = response.result.unwrap();
        let entry = last_audit_entry(&log);
        if in_purple {
            assert!(text_of(&result).contains("ran: "), "{result}");
            assert_eq!(entry["decision"], "approved");
        } else {
            assert_eq!(text_of(&result), messages::ai::declined("web-1"));
            assert_eq!(entry["decision"], "declined");
            assert_eq!(entry["reason"], "declined");
        }
        // Either way no answer is left for a later call.
        assert_eq!(answer_left_in_purple(&ctx, &approvals), None);
        assert!(open_ids(&approvals).is_empty());
    }
}

#[test]
fn two_questions_about_one_call_take_one_answer() {
    let (_dir, ctx, _log) = gated_ctx("");
    let first = stateless_call(&ctx, json!({}));
    let second = stateless_call(&ctx, json!({}));
    let ran = stateless_call(&ctx, retry("accept", &first["requestState"]));
    assert_eq!(ran["resultType"], "complete");
    let again = stateless_call(&ctx, retry("accept", &second["requestState"]));
    assert_eq!(again["resultType"], "input_required");
}
