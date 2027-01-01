use super::*;
use serde_json::json;

fn modern_meta(caps: Value) -> Value {
    json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "Tester", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": caps
    }})
}

#[test]
fn request_without_meta_is_legacy() {
    let mut session = Session::default();
    assert_eq!(session.read_meta(None), MetaCheck::Legacy);
    assert_eq!(session.read_meta(Some(&json!({}))), MetaCheck::Legacy);
    assert_eq!(session.generation, Generation::Unknown);
}

#[test]
fn modern_meta_selects_the_stateless_generation() {
    let mut session = Session::default();
    let params = modern_meta(json!({"elicitation": {"form": {}}}));
    assert_eq!(session.read_meta(Some(&params)), MetaCheck::Modern);
    assert_eq!(session.generation, Generation::Stateless);
    assert_eq!(session.client_name.as_deref(), Some("Tester"));
    assert!(session.can_ask);
}

#[test]
fn empty_elicitation_object_means_form_mode() {
    let mut session = Session::default();
    session.read_meta(Some(&modern_meta(json!({"elicitation": {}}))));
    assert!(session.can_ask);
}

#[test]
fn url_only_elicitation_cannot_show_a_form() {
    let mut session = Session::default();
    session.read_meta(Some(&modern_meta(json!({"elicitation": {"url": {}}}))));
    assert!(!session.can_ask);
}

#[test]
fn no_elicitation_capability_cannot_ask() {
    let mut session = Session::default();
    session.read_meta(Some(&modern_meta(json!({}))));
    assert!(!session.can_ask);
}

#[test]
fn unknown_modern_version_is_unsupported() {
    let mut session = Session::default();
    let params = json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2099-01-01"
    }});
    assert_eq!(
        session.read_meta(Some(&params)),
        MetaCheck::Unsupported("2099-01-01".to_string())
    );
}

#[test]
fn handshake_echoes_a_version_it_supports() {
    for version in ["2025-11-25", "2025-06-18", "2024-11-05"] {
        let mut session = Session::default();
        let params = json!({"protocolVersion": version, "capabilities": {}});
        assert_eq!(session.begin_handshake(Some(&params)), version);
        assert_eq!(
            session.generation,
            Generation::Handshake(version.to_string())
        );
    }
}

#[test]
fn handshake_answers_an_unknown_version_with_its_latest() {
    let mut session = Session::default();
    let params = json!({"protocolVersion": "1999-01-01"});
    assert_eq!(session.begin_handshake(Some(&params)), "2025-11-25");
    assert_eq!(session.begin_handshake(None), "2025-11-25");
}

#[test]
fn handshake_reads_name_and_elicitation() {
    let mut session = Session::default();
    let params = json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {"elicitation": {}},
        "clientInfo": {"name": "Tester", "version": "1"}
    });
    session.begin_handshake(Some(&params));
    assert_eq!(session.client_name.as_deref(), Some("Tester"));
    assert!(session.can_ask);
}

#[test]
fn a_client_is_shown_by_its_label_then_its_title_then_its_name() {
    let shown = |info: Value| client_name(Some(&info));
    assert_eq!(
        shown(json!({"name": "claude-code"})).as_deref(),
        Some(crate::messages::ai::CLIENT_LABEL_CLAUDE_CLI)
    );
    assert_eq!(
        shown(json!({"name": "codex-mcp-client", "title": "Other"})).as_deref(),
        Some(crate::messages::ai::CLIENT_LABEL_CODEX)
    );
    // Claude Desktop: one name in a chat, another per server in agent mode.
    for name in ["claude-ai", "local-agent-mode-purple", "local-agent-mode-x"] {
        assert_eq!(
            shown(json!({"name": name})).as_deref(),
            Some(crate::messages::ai::CLIENT_LABEL_CLAUDE_DESKTOP),
            "{name}"
        );
    }
    assert_eq!(
        shown(json!({"name": "claude-ai-like"})).as_deref(),
        Some("claude-ai-like")
    );
    assert_eq!(
        shown(json!({"name": "acme-ide", "title": "Acme IDE"})).as_deref(),
        Some("Acme IDE")
    );
    assert_eq!(
        shown(json!({"name": "acme-ide", "title": "  "})).as_deref(),
        Some("acme-ide")
    );
    assert_eq!(shown(json!({"name": "Tester"})).as_deref(), Some("Tester"));
    assert_eq!(shown(json!({"title": 5})), None);
    assert_eq!(client_name(None), None);
}

#[test]
fn oldest_handshake_version_cannot_ask() {
    let mut session = Session::default();
    let params = json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {"elicitation": {}}
    });
    session.begin_handshake(Some(&params));
    assert!(!session.can_ask);
}

#[test]
fn a_handshake_session_ignores_modern_meta() {
    let mut session = Session::default();
    session.begin_handshake(Some(&json!({"protocolVersion": "2025-06-18"})));
    let params = modern_meta(json!({"elicitation": {}}));
    assert_eq!(session.read_meta(Some(&params)), MetaCheck::Legacy);
    assert!(matches!(session.generation, Generation::Handshake(_)));
}

#[test]
fn discover_result_has_the_required_fields() {
    let result = discover_result(false);
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
    assert!(result["capabilities"]["tools"].is_object());
    assert!(result["ttlMs"].is_u64());
    assert_eq!(result["cacheScope"], "private");
    let info = &result["_meta"]["io.modelcontextprotocol/serverInfo"];
    assert_eq!(info["name"], "purple");
}

#[test]
fn the_instructions_point_a_group_of_hosts_at_inspect_hosts() {
    assert!(instructions(false).contains("inspect_hosts"));
    assert!(instructions(false).contains("one run_command call per alias"));
    assert!(instructions(true).contains("inspect_hosts"));
    assert!(!instructions(true).contains("run_command"));
}

type TestPeer = LinePeer<Vec<u8>>;

impl TestPeer {
    /// The text of the next message. `None` at the end of the input.
    fn next_line(&mut self) -> Option<String> {
        self.next_incoming().map(|incoming| match incoming {
            Incoming::Line(line) => line,
            other => panic!("expected a line, got {other:?}"),
        })
    }
}

fn peer_over(input: &str) -> TestPeer {
    let reader = std::io::Cursor::new(input.as_bytes().to_vec());
    LinePeer::new(reader, Vec::new(), SharedRequests::default())
}

/// A record in which the request with this id is being answered.
fn answering(id: i64) -> SharedRequests {
    let requests = SharedRequests::default();
    lock(&requests).read(&json!(id));
    lock(&requests).begin(&json!(id)).unwrap();
    requests
}

/// A peer over `input` while the server answers the request with this id.
fn peer_answering(id: i64, input: &str) -> TestPeer {
    let reader = std::io::Cursor::new(input.as_bytes().to_vec());
    LinePeer::new(reader, Vec::new(), answering(id))
}

/// The response a client sends to the first question.
fn reply(action: &str) -> String {
    let id = "purple-ask-1";
    json!({"jsonrpc": "2.0", "id": id, "result": {"action": action}}).to_string()
}

#[test]
fn line_peer_reads_lines_then_ends() {
    let mut peer = peer_over("one\ntwo\n");
    assert_eq!(peer.next_line().as_deref(), Some("one"));
    assert_eq!(peer.next_line().as_deref(), Some("two"));
    assert_eq!(peer.next_line(), None);
}

#[test]
fn ask_returns_the_action_of_the_matching_response() {
    let mut peer = peer_over(&format!("{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?"), Answer::Accept);
}

#[test]
fn ask_writes_an_elicitation_request() {
    let mut peer = peer_over(&format!("{}\n", reply("decline")));
    assert_eq!(peer.ask("Run it?"), Answer::Decline);
    let written = String::from_utf8(peer.into_writer()).unwrap();
    let request: Value = serde_json::from_str(written.trim()).unwrap();
    assert_eq!(request["method"], "elicitation/create");
    assert_eq!(request["id"], "purple-ask-1");
    assert_eq!(request["params"]["message"], "Run it?");
    assert_eq!(request["params"]["requestedSchema"]["type"], "object");
}

#[test]
fn ask_queues_requests_that_arrive_while_waiting() {
    let other = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
    let note = r#"{"jsonrpc":"2.0","method":"notifications/progress"}"#;
    let input = format!("{other}\n{note}\n{}\n", reply("accept"));
    let mut peer = peer_over(&input);
    assert_eq!(peer.ask("Run it?"), Answer::Accept);
    assert_eq!(peer.next_line().as_deref(), Some(other));
    assert_eq!(peer.next_line(), None);
}

#[test]
fn ask_reports_end_of_input_as_a_client_that_is_gone() {
    let mut peer = peer_over("");
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
}

#[test]
fn ask_treats_an_error_response_as_cancel() {
    let id = "purple-ask-1";
    let error = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -1}});
    let mut peer = peer_over(&format!("{error}\n"));
    assert_eq!(peer.ask("Run it?"), Answer::Cancel);
}

#[test]
fn ask_treats_an_unknown_action_as_cancel() {
    let id = "purple-ask-1";
    let odd = json!({"jsonrpc": "2.0", "id": id, "result": {"action": "later"}});
    let mut peer = peer_over(&format!("{odd}\n"));
    assert_eq!(peer.ask("Run it?"), Answer::Cancel);
}

#[test]
fn no_peer_always_cancels() {
    assert_eq!(NoPeer.ask("Run it?"), Answer::Cancel);
}

#[test]
fn the_2025_03_26_handshake_is_echoed_and_cannot_ask() {
    let mut session = Session::default();
    let version = session.begin_handshake(Some(&json!({
        "protocolVersion": "2025-03-26",
        "capabilities": {"elicitation": {}}
    })));
    assert_eq!(version, "2025-03-26");
    assert!(!session.can_ask);
}

#[test]
fn a_stateless_request_without_meta_cannot_ask() {
    let mut session = Session::default();
    let params = modern_meta(json!({"elicitation": {}}));
    assert_eq!(session.read_meta(Some(&params)), MetaCheck::Modern);
    assert!(session.can_ask);
    assert_eq!(session.read_meta(Some(&json!({}))), MetaCheck::Legacy);
    assert!(!session.can_ask);
}

fn cancel_of(request_id: i64) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": CANCEL_NOTIFICATION,
        "params": {"requestId": request_id}
    })
    .to_string()
}

#[test]
fn a_cancel_of_the_request_in_flight_ends_the_question() {
    let mut peer = peer_answering(7, &format!("{}\n{}\n", cancel_of(7), reply("accept")));
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
}

#[test]
fn a_cancel_with_a_null_id_ends_the_question_too() {
    // The record takes it as a notification, so the wait has to as well.
    let mut cancel: Value = serde_json::from_str(&cancel_of(7)).unwrap();
    cancel["id"] = Value::Null;
    let (input, reader) = open_input();
    let mut peer = LinePeer::new(reader, Vec::new(), answering(7));
    input
        .send(format!("{cancel}\n{}\n", reply("accept")))
        .unwrap();
    drop(input);
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
    assert!(peer.queued.is_empty(), "it is no request");
}

#[test]
fn a_cancel_with_a_field_that_is_no_text_ends_the_question() {
    // The escape is half a character. The field is not one the record reads,
    // so the record takes the line as a cancel.
    let cancel = cancel_of(7).replacen('{', r#"{"extra":"\ud800","#, 1);
    assert!(serde_json::from_str::<Value>(&cancel).is_err());
    let (input, reader) = open_input();
    let requests = answering(7);
    let mut peer = LinePeer::new(reader, Vec::new(), requests.clone());
    input.send(format!("{cancel}\n")).unwrap();
    drop(input);
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
    assert!(lock(&requests).canceled(&json!(7)));
    // The wait ended at the line and not at the end of the input.
    assert!(peer.queued.is_empty());
}

#[test]
fn lines_that_arrive_during_a_question_are_logged_short() {
    /// Far over such a log line and far under the method that is sent.
    const LINE_MAX: usize = 200;
    let long = "m".repeat(5_000);
    let note = json!({"jsonrpc": "2.0", "method": long});
    let input = format!("{}\n{note}\n{}\n", request_line(9, &long), reply("accept"));
    let mut peer = peer_over(&input);
    let records = crate::logging::capture::capture(|| {
        assert_eq!(peer.ask("Run it?"), Answer::Accept);
    });
    for start in ["request queued", "notification dropped"] {
        let text = format!("[purple] MCP {start} during a wait: 'mmm");
        let logged = crate::logging::capture::has(&records, log::Level::Debug, &text);
        assert!(logged, "{start}");
    }
    assert!(records.iter().all(|(_, text)| text.len() < LINE_MAX));
}

#[test]
fn a_call_canceled_before_its_question_is_not_asked_about() {
    let requests = answering(7);
    lock(&requests).cancel(&json!(7));
    let reader = std::io::Cursor::new(format!("{}\n", reply("accept")));
    let mut peer = LinePeer::new(reader, Vec::new(), requests);
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
    assert!(peer.into_writer().is_empty());
}

#[test]
fn a_cancel_of_another_request_is_dropped() {
    let mut peer = peer_answering(7, &format!("{}\n{}\n", cancel_of(8), reply("accept")));
    assert_eq!(peer.ask("Run it?"), Answer::Accept);
}

#[test]
fn ask_skips_noise_and_responses_with_another_id() {
    let other = json!({"jsonrpc": "2.0", "id": "purple-ask-9", "result": {"action": "accept"}});
    let input = format!("not json\n{other}\n{}\n", reply("decline"));
    let mut peer = peer_over(&input);
    assert_eq!(peer.ask("Run it?"), Answer::Decline);
}

#[test]
fn a_line_that_is_not_json_waits_for_the_main_loop() {
    let mut peer = peer_over(&format!("not json\n\n{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?"), Answer::Accept);
    assert_eq!(peer.next_line().as_deref(), Some("not json"));
    assert_eq!(peer.next_line(), None);
}

/// Looks until the peer reports that the client is gone.
fn wait_until_abandoned(peer: &mut TestPeer) {
    while !peer.abandoned() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn abandoned_keeps_what_arrived_and_reports_the_end_of_input() {
    let request = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
    let note = r#"{"jsonrpc":"2.0","method":"notifications/progress"}"#;
    let mut peer = peer_over(&format!("{request}\nnot json\n{note}\n"));
    wait_until_abandoned(&mut peer);
    assert_eq!(peer.next_line().as_deref(), Some(request));
    assert_eq!(peer.next_line().as_deref(), Some("not json"));
    assert_eq!(peer.next_line(), None);
}

#[test]
fn abandoned_reports_a_cancel_of_the_request_in_flight_before_the_input_ends() {
    let later = r#"{"jsonrpc":"2.0","id":9,"method":"tools/list"}"#;
    let mut peer = peer_answering(7, &format!("{}\n{later}\n", cancel_of(7)));
    wait_until_abandoned(&mut peer);
    // The line of the cancel itself can still be on its way.
    let next = peer.next_line().unwrap();
    let next = if next == cancel_of(7) {
        peer.next_line().unwrap()
    } else {
        next
    };
    assert_eq!(next, later);
}

/// Input that stays open until its sender is dropped.
pub(crate) struct OpenInput {
    chunks: std::sync::mpsc::Receiver<String>,
    rest: Vec<u8>,
}

impl std::io::Read for OpenInput {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.rest.is_empty() {
            match self.chunks.recv() {
                Ok(chunk) => self.rest = chunk.into_bytes(),
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.rest.len());
        buf[..n].copy_from_slice(&self.rest[..n]);
        self.rest.drain(..n);
        Ok(n)
    }
}

/// A sender of input and the reader that gets what is sent.
pub(crate) fn open_input() -> (
    std::sync::mpsc::Sender<String>,
    std::io::BufReader<OpenInput>,
) {
    let (input, chunks) = std::sync::mpsc::channel();
    let reader = std::io::BufReader::new(OpenInput {
        chunks,
        rest: Vec::new(),
    });
    (input, reader)
}

#[test]
fn a_cancel_of_another_request_does_not_abandon_the_one_in_flight() {
    const POLL_PAUSE: std::time::Duration = std::time::Duration::from_millis(5);
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);
    let (input, reader) = open_input();
    let mut peer = LinePeer::new(reader, Vec::new(), answering(7));
    assert!(!peer.abandoned(), "nothing arrived");

    // The request sits behind the cancel, so once it is queued the cancel
    // of the other request was read too.
    let request = r#"{"jsonrpc":"2.0","id":9,"method":"tools/list"}"#;
    input
        .send(format!("{}\n{request}\n", cancel_of(8)))
        .unwrap();
    let deadline = std::time::Instant::now() + PATIENCE;
    while peer.queued.is_empty() {
        assert!(!peer.abandoned(), "another request was canceled");
        assert!(std::time::Instant::now() < deadline, "the request arrives");
        std::thread::sleep(POLL_PAUSE);
    }
    assert!(!peer.abandoned());

    input.send(format!("{}\n", cancel_of(7))).unwrap();
    let deadline = std::time::Instant::now() + PATIENCE;
    while !peer.abandoned() {
        assert!(std::time::Instant::now() < deadline, "the cancel arrives");
        std::thread::sleep(POLL_PAUSE);
    }
    assert_eq!(peer.next_line().as_deref(), Some(request));
}

#[test]
fn a_peer_that_cannot_look_ahead_is_never_abandoned() {
    assert!(!NoPeer.abandoned());
}

/// Every message `read_incoming` gives for `input`.
fn messages_in(input: &[u8], max: usize) -> Vec<Incoming> {
    // A small buffer, so a line comes in several parts.
    let mut reader = std::io::BufReader::with_capacity(4, input);
    std::iter::from_fn(|| read_incoming(&mut reader, max).unwrap()).collect()
}

fn line(text: &str) -> Incoming {
    Incoming::Line(text.to_string())
}

#[test]
fn lines_are_read_whole_and_without_their_line_ending() {
    let read = messages_in(b"first line\r\n\nlast one", MAX_LINE_BYTES);
    assert_eq!(read, [line("first line"), line(""), line("last one")]);
    assert!(messages_in(b"", MAX_LINE_BYTES).is_empty());
}

#[test]
fn a_line_over_the_bound_is_dropped_and_the_next_one_read() {
    let max = 10;
    let long = Incoming::TooLong(max);
    let read = messages_in(b"0123456789\n0123456789a\nnext\n", max);
    assert_eq!(read, [line("0123456789"), long, line("next")]);
    // The input can end inside the long line.
    let read = messages_in(b"0123456789abcdef", max);
    assert_eq!(read, [Incoming::TooLong(max)]);
}

#[test]
fn a_byte_that_is_no_utf8_spoils_its_own_line_only() {
    let read = messages_in(b"one\ntw\xffo\nthr\xc3\xa9e\n", MAX_LINE_BYTES);
    assert_eq!(read, [line("one"), Incoming::NotText, line("thr\u{e9}e")]);
}

/// The record after the reader saw these lines and the log it wrote.
fn recorded(lines: &[String]) -> (SharedRequests, Vec<(log::Level, String)>) {
    let requests = SharedRequests::default();
    let input = std::io::Cursor::new(lines.join("\n"));
    let records = crate::logging::capture::capture(|| {
        forward_lines(input, |_| true, &requests, MAX_LINE_BYTES);
    });
    (requests, records)
}

#[test]
fn the_record_knows_a_line_before_it_is_handed_on() {
    let requests = SharedRequests::default();
    let input = [request_line(7, "tools/list"), cancel_of(7)].join("\n");
    // What the record holds at the moment each line arrives.
    let mut seen = Vec::new();
    let look = |_| {
        let record = lock(&requests);
        seen.push((record.pending_ids(), record.canceled(&json!(7))));
        true
    };
    forward_lines(std::io::Cursor::new(input), look, &requests, MAX_LINE_BYTES);
    assert_eq!(seen, [(vec![json!(7)], false), (vec![json!(7)], true)]);
}

#[test]
fn the_reader_stops_when_nobody_listens() {
    let mut given = 0;
    let listen_once = |_| {
        given += 1;
        false
    };
    let input = std::io::Cursor::new("one\ntwo\n");
    forward_lines(
        input,
        listen_once,
        &SharedRequests::default(),
        MAX_LINE_BYTES,
    );
    assert_eq!(given, 1);
}

#[test]
fn an_array_leaves_no_open_request_and_waits_for_the_main_loop() {
    // serde would read this as a request with its fields in order.
    let array = json!(["2.0", 7, "tools/list", {}]).to_string();
    let (requests, _records) = recorded(std::slice::from_ref(&array));
    assert!(lock(&requests).pending_ids().is_empty());
    let mut peer = peer_over(&format!("{array}\n{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?"), Answer::Accept);
    assert_eq!(peer.next_line().as_deref(), Some(array.as_str()));
}

#[test]
fn a_name_the_client_chose_is_short_and_printable_on_both_generations() {
    let long = "n".repeat(300_000);
    let cut = format!("{}...", "n".repeat(40));
    for (sent, shown) in [
        (long.as_str(), cut.as_str()),
        ("a\u{1b}[2Kb", "a\\u{1b}[2Kb"),
        ("one\ntwo\tthree\r\nfour", "one two three four"),
    ] {
        assert!(shown.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
        // A screen that makes the name printable again changes nothing.
        assert_eq!(mcp_approvals::client_name(shown), shown);
        for key in ["name", "title"] {
            let info = json!({key: sent});
            let mut session = Session::default();
            session.begin_handshake(Some(&json!({"clientInfo": info})));
            assert_eq!(session.client_name.as_deref(), Some(shown), "{key}");

            let mut params = modern_meta(json!({}));
            params["_meta"][META_CLIENT_INFO] = info;
            let mut session = Session::default();
            session.read_meta(Some(&params));
            assert_eq!(session.client_name.as_deref(), Some(shown), "{key}");
        }
    }
}

fn request_line(id: i64, method: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method}).to_string()
}

#[test]
fn the_reader_logs_a_cancel_with_its_id_and_reason_and_the_end_of_input() {
    use crate::logging::capture::has;
    let cancel = json!({
        "jsonrpc": "2.0",
        "method": CANCEL_NOTIFICATION,
        "params": {"requestId": 7, "reason": "user stopped\n[purple] forged"}
    });
    let (requests, records) = recorded(&[request_line(7, "tools/list"), cancel.to_string()]);
    assert!(lock(&requests).canceled(&json!(7)));
    let canceled = "[purple] MCP request canceled by the client: id='7' reason='user stopped";
    assert!(has(&records, log::Level::Debug, canceled), "{records:?}");
    assert!(!has(&records, log::Level::Debug, "forged"), "{records:?}");
    let ended = "[purple] MCP input ended";
    assert!(has(&records, log::Level::Debug, ended), "{records:?}");
}

#[test]
fn the_reader_sets_the_flag_when_the_input_ends() {
    let (requests, _records) = recorded(&[]);
    let stop = lock(&requests).stop_flag();
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
}

/// Input the system cannot read.
struct BrokenInput;

impl std::io::Read for BrokenInput {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(ErrorKind::PermissionDenied))
    }
}

#[test]
fn input_that_cannot_be_read_counts_as_ended() {
    let requests = SharedRequests::default();
    let input = std::io::BufReader::new(BrokenInput);
    let records = crate::logging::capture::capture(|| {
        forward_lines(input, |_| true, &requests, MAX_LINE_BYTES);
    });
    let stop = lock(&requests).stop_flag();
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    let warning = "[external] MCP input could not be read: ";
    assert!(
        crate::logging::capture::has(&records, log::Level::Warn, warning),
        "{records:?}"
    );
}

#[test]
fn a_line_the_server_refuses_leaves_no_open_request() {
    // Without `jsonrpc` this is no request, so a cancel finds nothing.
    let refused = json!({"id": 7, "method": "tools/list"}).to_string();
    let (requests, _records) = recorded(&[refused, cancel_of(7), request_line(7, "ping")]);
    assert!(!lock(&requests).canceled(&json!(7)));
}

#[test]
fn a_cancel_without_a_request_id_is_ignored() {
    let cancel = json!({"jsonrpc": "2.0", "method": CANCEL_NOTIFICATION}).to_string();
    let (requests, records) = recorded(&[request_line(7, "ping"), cancel]);
    assert!(!lock(&requests).canceled(&json!(7)));
    let ignored = "[purple] MCP cancel without a request id ignored";
    assert!(
        crate::logging::capture::has(&records, log::Level::Debug, ignored),
        "{records:?}"
    );
}
