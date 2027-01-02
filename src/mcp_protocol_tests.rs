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
    assert_eq!(session.read_meta("tools/list", None), MetaCheck::Legacy);
    assert_eq!(
        session.read_meta("tools/list", Some(&json!({}))),
        MetaCheck::Legacy
    );
    assert_eq!(session.generation, Generation::Unknown);
}

#[test]
fn modern_meta_selects_the_stateless_generation() {
    let mut session = Session::default();
    let params = modern_meta(json!({"elicitation": {"form": {}}}));
    assert_eq!(
        session.read_meta("tools/list", Some(&params)),
        MetaCheck::Modern
    );
    assert_eq!(session.generation, Generation::Stateless);
    assert_eq!(session.client_name.as_deref(), Some("Tester"));
    assert!(session.can_ask);
}

#[test]
fn empty_elicitation_object_means_form_mode() {
    let mut session = Session::default();
    session.read_meta("tools/list", Some(&modern_meta(json!({"elicitation": {}}))));
    assert!(session.can_ask);
}

#[test]
fn url_only_elicitation_cannot_show_a_form() {
    let mut session = Session::default();
    session.read_meta(
        "tools/list",
        Some(&modern_meta(json!({"elicitation": {"url": {}}}))),
    );
    assert!(!session.can_ask);
}

#[test]
fn no_elicitation_capability_cannot_ask() {
    let mut session = Session::default();
    session.read_meta("tools/list", Some(&modern_meta(json!({}))));
    assert!(!session.can_ask);
}

#[test]
fn unknown_modern_version_is_unsupported() {
    let mut session = Session::default();
    let params = json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2099-01-01"
    }});
    assert_eq!(
        session.read_meta("tools/list", Some(&params)),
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
    assert_eq!(
        session.read_meta("tools/list", Some(&params)),
        MetaCheck::Legacy
    );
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

/// Far over what any step takes on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// The messages the peer sent.
fn written(peer: &TestPeer) -> Vec<Value> {
    let sent = String::from_utf8(peer.writer().clone()).unwrap();
    sent.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Gives each line of `input` to `hand_on`, as the reading thread does.
/// Returns the pings that thread answers.
fn read_lines(
    input: impl BufRead,
    hand_on: impl FnMut(Incoming) -> bool,
    requests: &SharedRequests,
) -> Vec<Value> {
    let mut pings = Vec::new();
    let pong = |id: &Value| pings.push(id.clone());
    forward_lines(input, hand_on, pong, requests, MAX_LINE_BYTES);
    pings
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
}

#[test]
fn ask_writes_an_elicitation_request() {
    let mut peer = peer_over(&format!("{}\n", reply("decline")));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Decline);
    let request = written(&peer).remove(0);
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
    assert_eq!(peer.next_line().as_deref(), Some(other));
    assert_eq!(peer.next_line(), None);
}

#[test]
fn ask_reports_end_of_input_as_a_client_that_is_gone() {
    let mut peer = peer_over("");
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
}

#[test]
fn ask_treats_an_error_response_as_cancel() {
    let id = "purple-ask-1";
    let error = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -1}});
    let mut peer = peer_over(&format!("{error}\n"));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Cancel);
}

#[test]
fn ask_treats_an_unknown_action_as_cancel() {
    let id = "purple-ask-1";
    let odd = json!({"jsonrpc": "2.0", "id": id, "result": {"action": "later"}});
    let mut peer = peer_over(&format!("{odd}\n"));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Cancel);
}

#[test]
fn no_peer_always_cancels() {
    assert_eq!(NoPeer.ask("Run it?", PATIENCE), Answer::Cancel);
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
fn a_sound_stateless_request_is_needed_to_change_the_session() {
    let mut session = Session::default();
    let params = modern_meta(json!({"elicitation": {}}));
    assert_eq!(
        session.read_meta("tools/list", Some(&params)),
        MetaCheck::Modern
    );
    let mut renamed = params.clone();
    renamed["_meta"][META_CLIENT_INFO]["name"] = json!("Other");
    let without = |key: &str| {
        let mut params = renamed.clone();
        params["_meta"].as_object_mut().unwrap().remove(key);
        params
    };
    let with = |key: &str, value: Value| {
        let mut params = renamed.clone();
        params["_meta"][key] = value;
        params
    };
    let cases = [
        (json!({}), META_VERSION),
        (without(META_VERSION), META_VERSION),
        (with(META_VERSION, json!(5)), META_VERSION),
        (without(META_CLIENT_CAPS), META_CLIENT_CAPS),
        (with(META_CLIENT_CAPS, json!([])), META_CLIENT_CAPS),
        (with(META_LOG_LEVEL, json!("loud")), META_LOG_LEVEL),
    ];
    for (params, key) in cases {
        match session.read_meta("tools/list", Some(&params)) {
            MetaCheck::Malformed(detail) => assert!(detail.contains(key), "{detail}"),
            other => panic!("{key}: {other:?}"),
        }
        assert_eq!(session.generation, Generation::Stateless, "{key}");
        assert_eq!(session.client_name.as_deref(), Some("Tester"), "{key}");
        assert!(session.can_ask, "{key}");
    }
    // A session that knows nothing yet stays that way.
    let mut session = Session::default();
    session.read_meta("tools/list", Some(&without(META_CLIENT_CAPS)));
    session.read_meta("tools/list", Some(&with(META_VERSION, json!("2099-01-01"))));
    assert_eq!(session.generation, Generation::Unknown);
    assert_eq!(session.client_name, None);
}

#[test]
fn initialize_opens_a_handshake_after_stateless_requests() {
    let mut session = Session::default();
    session.read_meta("tools/list", Some(&modern_meta(json!({}))));
    assert_eq!(session.read_meta(INITIALIZE, None), MetaCheck::Legacy);
    session.begin_handshake(None);
    assert!(matches!(session.generation, Generation::Handshake(_)));
}

#[test]
fn a_handshake_client_takes_questions_once_it_is_ready() {
    let asking = json!({"capabilities": {"elicitation": {}}});
    let mut session = Session::default();
    session.client_is_ready();
    session.begin_handshake(Some(&asking));
    assert!(!session.takes_questions());
    session.client_is_ready();
    assert!(session.takes_questions());
    // A second handshake starts over.
    session.begin_handshake(Some(&asking));
    assert!(!session.takes_questions());

    let mut stateless = Session::default();
    let params = modern_meta(json!({"elicitation": {}}));
    stateless.read_meta("tools/list", Some(&params));
    assert!(stateless.takes_questions());
}

#[test]
fn a_question_without_an_answer_in_time_is_taken_back() {
    const SHORT: Duration = Duration::from_millis(20);
    let (input, reader) = open_input();
    let mut peer = LinePeer::new(reader, Vec::new(), answering(7));
    let (done, asked) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = peer.ask("Run it?", SHORT);
        let _ = done.send((answer, peer));
    });
    let (answer, mut peer) = asked.recv_timeout(PATIENCE).expect("the wait ends");
    assert_eq!(answer, Answer::Cancel);
    let sent = written(&peer);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1]["method"], CANCEL_NOTIFICATION);
    assert!(sent[1].get("id").is_none());
    assert_eq!(sent[1]["params"]["requestId"], sent[0]["id"]);
    assert_eq!(sent[1]["params"]["reason"], text::QUESTION_TIMED_OUT);
    // An answer that comes late is none for the next question.
    input.send(format!("{}\n", reply("accept"))).unwrap();
    drop(input);
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
}

/// Looks until `holds`.
fn wait_until(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !holds() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What a question without any time gets when `others` lines and then an
/// answer are there before it.
fn answer_behind(others: usize, action: &str) -> Answer {
    let note = json!({"jsonrpc": "2.0", "method": "notifications/progress"});
    let requests = answering(7);
    let stop = lock(&requests).stop_flag();
    let input = format!("{note}\n").repeat(others) + &reply(action);
    let mut peer = LinePeer::new(std::io::Cursor::new(input), Vec::new(), requests);
    // The end of the input sets the flag, and it is read last.
    wait_until("the input is read", || {
        stop.load(std::sync::atomic::Ordering::SeqCst)
    });
    peer.ask("Run it?", Duration::ZERO)
}

#[test]
fn an_answer_that_is_there_when_the_time_is_up_counts() {
    assert_eq!(answer_behind(0, "decline"), Answer::Decline);
    assert_eq!(answer_behind(0, "accept"), Answer::Accept);
    let last = LAST_LOOK_LINES - 1;
    assert_eq!(answer_behind(last, "decline"), Answer::Decline);
}

#[test]
fn other_lines_do_not_stretch_the_time_of_a_question() {
    let answer = answer_behind(LAST_LOOK_LINES, "decline");
    assert_eq!(answer, Answer::Cancel);
}

/// Output that takes nothing until the test lets it go.
struct BlockedOutput {
    /// Gets a message when a write starts to wait.
    waits: std::sync::mpsc::Sender<()>,
    /// Disconnects when the writes can go on.
    let_go: std::sync::mpsc::Receiver<()>,
}

impl Write for BlockedOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = self.waits.send(());
        let _ = self.let_go.recv();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_client_that_reads_no_pongs_can_still_cancel_and_end_the_input() {
    let requests = answering(7);
    lock(&requests).set_generation(&Generation::Handshake("2025-06-18".into()));
    let stop = lock(&requests).stop_flag();
    let stopped = || stop.load(std::sync::atomic::Ordering::SeqCst);
    let (waits, waiting) = std::sync::mpsc::channel();
    let (release, let_go) = std::sync::mpsc::channel();
    let (input, reader) = open_input();
    let output = BlockedOutput { waits, let_go };
    let peer = LinePeer::new(reader, output, requests.clone());
    let pings = format!("{}\n", request_line(8, PING));
    input.send(pings.clone()).unwrap();
    waiting.recv_timeout(PATIENCE).expect("a pong is written");
    // More than wait for the writer, so some are dropped.
    input.send(pings.repeat(PONG_QUEUE * 2)).unwrap();
    let listed = request_line(9, "tools/list");
    input.send(format!("{listed}\n{}\n", cancel_of(9))).unwrap();
    wait_until("the cancel is recorded", || {
        lock(&requests).canceled(&json!(9))
    });
    assert!(!stopped());
    drop(input);
    wait_until("the end of the input is recorded", stopped);
    // The end of the server does not wait for the client either.
    peer.wait_for_pongs(Duration::from_millis(20));
    drop(release);
}

/// A peer whose output takes nothing, with the ends a test holds.
struct BlockedPeer {
    peer: LinePeer<BlockedOutput>,
    input: std::sync::mpsc::Sender<String>,
    /// Gets a message when a write starts to wait.
    waiting: std::sync::mpsc::Receiver<()>,
    /// The writes go on once this is dropped.
    release: std::sync::mpsc::Sender<()>,
}

fn blocked_peer(requests: SharedRequests) -> BlockedPeer {
    let (waits, waiting) = std::sync::mpsc::channel();
    let (release, let_go) = std::sync::mpsc::channel();
    let (input, reader) = open_input();
    let peer = LinePeer::new(reader, BlockedOutput { waits, let_go }, requests);
    BlockedPeer {
        peer,
        input,
        waiting,
        release,
    }
}

/// Runs `step` on a thread of its own, so one that never ends fails the test
/// that waits for what it gives back.
fn on_thread<T: Send + 'static>(
    step: impl FnOnce() -> T + Send + 'static,
) -> std::sync::mpsc::Receiver<T> {
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(step());
    });
    ended
}

#[test]
fn a_slow_client_gets_its_answer_while_the_input_is_open() {
    /// Well over the grace, which only counts once the input ended.
    const PAUSE: Duration = WRITE_GRACE.saturating_add(Duration::from_secs(1));
    let mut blocked = blocked_peer(answering(7));
    let sent = on_thread(move || blocked.peer.send("{}"));
    blocked.waiting.recv_timeout(PATIENCE).expect("a write");
    assert!(sent.recv_timeout(PAUSE).is_err(), "the line is not out yet");
    drop(blocked.release);
    let result = sent.recv_timeout(PATIENCE).expect("the wait ends");
    assert!(result.is_ok(), "{result:?}");
    drop(blocked.input);
}

#[test]
fn a_blocked_answer_ends_the_server_once_the_input_ended() {
    let mut blocked = blocked_peer(answering(7));
    let sent = on_thread(move || blocked.peer.send("{}"));
    blocked.waiting.recv_timeout(PATIENCE).expect("a write");
    let ended = Instant::now();
    drop(blocked.input);
    let result = sent.recv_timeout(PATIENCE).expect("the wait ends");
    let error = result.expect_err("nobody read the line");
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);
    assert_eq!(error.to_string(), text::CLIENT_STOPPED_READING);
    assert!(ended.elapsed() >= WRITE_GRACE, "the client gets its grace");
    drop(blocked.release);
}

/// Output that takes a little at each step, with a pause before it.
struct SteadyOutput(Vec<u8>);

/// What one step takes. A piece of a line needs two of them.
const STEP_BYTES: usize = WRITE_PIECE / 2;
/// Far under the grace, also on a loaded machine.
const STEP_PAUSE: Duration = Duration::from_millis(100);

impl Write for SteadyOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        std::thread::sleep(STEP_PAUSE);
        let taken = buf.len().min(STEP_BYTES);
        self.0.extend_from_slice(&buf[..taken]);
        Ok(taken)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_steady_slow_reader_gets_all_of_an_answer_after_the_input_ended() {
    /// So many that they take longer together than the grace.
    const STEPS: usize = 70;
    const { assert!(STEP_PAUSE.as_millis() * STEPS as u128 > WRITE_GRACE.as_millis()) };
    let input = std::io::Cursor::new(Vec::new());
    let mut peer = LinePeer::new(input, SteadyOutput(Vec::new()), answering(7));
    let answer = json!({"text": "x".repeat(STEP_BYTES * STEPS)}).to_string();
    let result = peer.send(&answer);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(peer.writer().0, format!("{answer}\n").into_bytes());
}

#[test]
fn a_cancel_during_a_blocked_answer_is_recorded() {
    let requests = answering(7);
    let mut blocked = blocked_peer(requests.clone());
    let taken = Arc::clone(&blocked.peer.taken);
    let sent = on_thread(move || {
        let result = blocked.peer.send("{}");
        (result, blocked.peer)
    });
    blocked.waiting.recv_timeout(PATIENCE).expect("a write");
    let listed = request_line(9, "tools/list");
    blocked
        .input
        .send(format!("{listed}\n{}\n", cancel_of(9)))
        .unwrap();
    wait_until("the cancel is recorded", || {
        lock(&requests).canceled(&json!(9))
    });
    wait_until("both lines are taken", || taken.load(Ordering::SeqCst) == 2);
    drop(blocked.release);
    let (result, mut peer) = sent.recv_timeout(PATIENCE).expect("the wait ends");
    assert!(result.is_ok(), "{result:?}");
    // What arrived in the wait comes next and in its order. The input ends
    // first, so a line that is gone does not hold the test.
    drop(blocked.input);
    assert_eq!(peer.next_incoming(), Some(line(&listed)));
    assert_eq!(peer.next_incoming(), Some(line(&cancel_of(9))));
}

#[test]
fn an_answer_that_arrives_before_its_question_is_reported_out_counts() {
    let mut blocked = blocked_peer(answering(7));
    let taken = Arc::clone(&blocked.peer.taken);
    let asked = on_thread(move || blocked.peer.ask("Run it?", PATIENCE));
    blocked.waiting.recv_timeout(PATIENCE).expect("a write");
    blocked
        .input
        .send(format!("{}\n", reply("accept")))
        .unwrap();
    wait_until("the answer is taken", || taken.load(Ordering::SeqCst) == 1);
    drop(blocked.release);
    let answer = asked.recv_timeout(PATIENCE).expect("the wait ends");
    assert_eq!(answer, Answer::Accept);
    drop(blocked.input);
}

#[test]
fn a_request_of_a_question_comes_before_one_of_a_blocked_answer() {
    let mut blocked = blocked_peer(answering(7));
    let taken = Arc::clone(&blocked.peer.taken);
    let (first, second) = (request_line(8, "tools/list"), request_line(9, "tools/list"));
    let served = on_thread(move || {
        let answer = blocked.peer.ask("Run it?", PATIENCE);
        let result = blocked.peer.send("{}");
        (answer, result, blocked.peer)
    });
    blocked.waiting.recv_timeout(PATIENCE).expect("a question");
    // Lets the question out and nothing after it.
    blocked.release.send(()).unwrap();
    let input = format!("{first}\n{}\n", reply("accept"));
    blocked.input.send(input).unwrap();
    blocked.waiting.recv_timeout(PATIENCE).expect("an answer");
    let before = taken.load(Ordering::SeqCst);
    blocked.input.send(format!("{second}\n")).unwrap();
    wait_until("the second request is taken", || {
        taken.load(Ordering::SeqCst) > before
    });
    drop(blocked.release);
    let (answer, result, mut peer) = served.recv_timeout(PATIENCE).expect("an end");
    assert_eq!(answer, Answer::Accept);
    assert!(result.is_ok(), "{result:?}");
    drop(blocked.input);
    assert_eq!(peer.next_incoming(), Some(line(&first)));
    assert_eq!(peer.next_incoming(), Some(line(&second)));
}

#[test]
fn a_question_nobody_reads_ends_with_the_input() {
    let mut blocked = blocked_peer(answering(7));
    let asked = on_thread(move || blocked.peer.ask("Run it?", PATIENCE));
    blocked.waiting.recv_timeout(PATIENCE).expect("a write");
    drop(blocked.input);
    let answer = asked.recv_timeout(PATIENCE).expect("the wait ends");
    assert_eq!(answer, Answer::Gone);
    drop(blocked.release);
}

#[test]
fn lines_of_two_writers_never_mix() {
    /// Enough for threads that could mix to do so, and under `PONG_QUEUE`.
    const PONGS: usize = 200;
    const ANSWERS: usize = 20;
    let requests = answering(7);
    lock(&requests).set_generation(&Generation::Handshake("2025-06-18".into()));
    let (input, reader) = open_input();
    let mut peer = LinePeer::new(reader, SlowOutput(Vec::new()), requests);
    input
        .send(format!("{}\n", request_line(8, PING)).repeat(PONGS))
        .unwrap();
    // Each answer goes out in several pieces.
    let text = "x".repeat(WRITE_PIECE * 2);
    let answer = json!({"jsonrpc": "2.0", "id": 7, "result": {"text": text}});
    for _ in 0..ANSWERS {
        peer.send(&answer.to_string()).unwrap();
    }
    // Only an open input gives a slow writer all the time it takes.
    drop(input);
    peer.wait_for_pongs(PATIENCE);
    let written = String::from_utf8(peer.writer().0.clone()).unwrap();
    let messages: Vec<Value> = written
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let with_id = |id: i64| messages.iter().filter(|m| m["id"] == id).count();
    assert_eq!((with_id(7), with_id(8)), (ANSWERS, PONGS));
    assert_eq!(messages.len(), ANSWERS + PONGS);
}

#[test]
fn the_last_pongs_are_written_before_the_server_ends() {
    const PINGS: usize = 100;
    let requests = answering(7);
    lock(&requests).set_generation(&Generation::Handshake("2025-06-18".into()));
    let input = format!("{}\n", request_line(8, PING)).repeat(PINGS);
    let peer = LinePeer::new(std::io::Cursor::new(input), Vec::new(), requests);
    peer.wait_for_pongs(PATIENCE);
    let pong = json!({"jsonrpc": "2.0", "id": 8, "result": {}});
    assert_eq!(written(&peer), vec![pong; PINGS]);
}

#[test]
fn a_client_that_gets_ready_during_a_wait_is_noted_afterwards() {
    let ready = json!({"jsonrpc": "2.0", "method": INITIALIZED_NOTIFICATION}).to_string();
    let mut peer = peer_over(&format!("{ready}\n{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
    assert_eq!(peer.next_line(), Some(ready));
}

#[test]
fn the_reader_keeps_the_ping_it_answers_to_itself() {
    let requests = answering(7);
    lock(&requests).set_generation(&Generation::Handshake("2025-06-18".into()));
    let lines = [request_line(8, PING), request_line(9, "tools/list")].join("\n");
    let mut given = Vec::new();
    let hand_on = |incoming| {
        given.push(incoming);
        true
    };
    let pings = read_lines(std::io::Cursor::new(lines), hand_on, &requests);
    assert_eq!(pings, [json!(8)]);
    assert_eq!(given, [line(&request_line(9, "tools/list"))]);
    assert_eq!(lock(&requests).pending_ids(), [json!(7), json!(9)]);
}

#[test]
fn a_cancel_in_a_batch_counts_only_where_batches_do() {
    let batch = format!("[{},{}]", request_line(8, "tools/list"), cancel_of(7));
    for (version, counts) in [("2025-03-26", true), ("2025-06-18", false)] {
        let requests = answering(7);
        lock(&requests).set_generation(&Generation::Handshake(version.into()));
        read_lines(std::io::Cursor::new(&batch), |_| true, &requests);
        assert_eq!(lock(&requests).canceled(&json!(7)), counts, "{version}");
        // The main loop takes each request out again, also of a batch it
        // refuses.
        assert_eq!(lock(&requests).pending_ids(), [json!(7), json!(8)]);
    }
}

/// Output that takes one byte at a time and lets other threads run between.
struct SlowOutput(Vec<u8>);

impl Write for SlowOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend(buf.first());
        std::thread::yield_now();
        Ok(buf.len().min(1))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn threads_that_write_never_mix_their_lines() {
    /// Enough for threads that could mix to do so.
    const LINES: usize = 1000;
    let words = ["first", "second", "third", "fourth"];
    let output = Output::new(SlowOutput(Vec::new()));
    std::thread::scope(|scope| {
        for word in words {
            let output = &output;
            scope.spawn(move || {
                for _ in 0..LINES {
                    write_line(output, word).unwrap();
                }
            });
        }
    });
    let written = String::from_utf8(output.writer.into_inner().unwrap().0).unwrap();
    assert_eq!(written.lines().count(), words.len() * LINES);
    for word in words {
        assert_eq!(written.lines().filter(|l| *l == word).count(), LINES);
    }
}

#[test]
fn lines_of_several_pieces_never_mix() {
    /// Enough for threads that could mix between two pieces to do so.
    const LINES: usize = 200;
    let words = ["a", "b", "c", "d"].map(|letter| letter.repeat(WRITE_PIECE * 3));
    let output = Output::new(Vec::new());
    std::thread::scope(|scope| {
        for word in &words {
            let output = &output;
            scope.spawn(move || {
                for _ in 0..LINES {
                    write_line(output, word).unwrap();
                }
            });
        }
    });
    let written = String::from_utf8(output.writer.into_inner().unwrap()).unwrap();
    for word in &words {
        let whole = written.lines().filter(|line| line == word).count();
        assert_eq!(whole, LINES, "lines of {}", &word[..1]);
    }
    assert_eq!(written.lines().count(), words.len() * LINES);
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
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
        assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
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
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Gone);
    assert!(written(&peer).is_empty());
}

#[test]
fn a_cancel_of_another_request_is_dropped() {
    let mut peer = peer_answering(7, &format!("{}\n{}\n", cancel_of(8), reply("accept")));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
}

#[test]
fn ask_skips_noise_and_responses_with_another_id() {
    let other = json!({"jsonrpc": "2.0", "id": "purple-ask-9", "result": {"action": "accept"}});
    let input = format!("not json\n{other}\n{}\n", reply("decline"));
    let mut peer = peer_over(&input);
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Decline);
}

#[test]
fn a_line_that_is_not_json_waits_for_the_main_loop() {
    let mut peer = peer_over(&format!("not json\n\n{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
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
        read_lines(input, |_| true, &requests);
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
    read_lines(std::io::Cursor::new(input), look, &requests);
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
    read_lines(input, listen_once, &SharedRequests::default());
    assert_eq!(given, 1);
}

#[test]
fn an_array_leaves_no_open_request_and_waits_for_the_main_loop() {
    // serde would read this as a request with its fields in order.
    let array = json!(["2.0", 7, "tools/list", {}]).to_string();
    let (requests, _records) = recorded(std::slice::from_ref(&array));
    assert!(lock(&requests).pending_ids().is_empty());
    let mut peer = peer_over(&format!("{array}\n{}\n", reply("accept")));
    assert_eq!(peer.ask("Run it?", PATIENCE), Answer::Accept);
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
            session.read_meta("tools/list", Some(&params));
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
        read_lines(input, |_| true, &requests);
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
