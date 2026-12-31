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

fn peer_over(input: &str) -> TestPeer {
    let reader = std::io::Cursor::new(input.as_bytes().to_vec());
    LinePeer::new(reader, Vec::new())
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
    let mut peer = peer_over(&format!("{}\n{}\n", cancel_of(7), reply("accept")));
    peer.set_in_flight(Some(json!(7)));
    assert_eq!(peer.ask("Run it?"), Answer::Gone);
}

#[test]
fn a_cancel_of_another_request_is_dropped() {
    let mut peer = peer_over(&format!("{}\n{}\n", cancel_of(8), reply("accept")));
    peer.set_in_flight(Some(json!(7)));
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
    let mut peer = peer_over(&format!("{}\n{later}\n", cancel_of(7)));
    peer.set_in_flight(Some(json!(7)));
    wait_until_abandoned(&mut peer);
    assert_eq!(peer.next_line().as_deref(), Some(later));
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
    let mut peer = LinePeer::new(reader, Vec::new());
    peer.set_in_flight(Some(json!(7)));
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
