//! The two protocol generations of the MCP server and its line transport.

use std::collections::VecDeque;
use std::io::{BufRead, Write};

use log::debug;
use serde_json::{Value, json};

/// The stateless revision. Each request carries its version in `_meta`.
pub(crate) const MODERN_VERSION: &str = "2026-07-28";
/// Handshake revisions, latest first.
pub(crate) const HANDSHAKE_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The handshake revisions without elicitation.
const NO_ELICITATION_VERSIONS: [&str; 2] = ["2025-03-26", "2024-11-05"];
/// The method name as the specification spells it.
pub(crate) const CANCEL_NOTIFICATION: &str = concat!("notifications/cancel", "led");
/// `UnsupportedProtocolVersionError` in the 2026-07-28 schema.
pub(crate) const UNSUPPORTED_VERSION_CODE: i64 = -32022;
/// One hour. The tool list only changes when the server restarts.
const DISCOVER_TTL_MS: u64 = 3_600_000;

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
const META_CLIENT_CAPS: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

const DISCOVER_INSTRUCTIONS: &str = "purple runs commands on the SSH hosts in \
your SSH config. Use inspect for commands that only read. Use run_command for \
anything that changes a host.";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Generation {
    #[default]
    Unknown,
    Handshake(String),
    Stateless,
}

/// What the server knows about the client on the other end.
#[derive(Debug, Default)]
pub(crate) struct Session {
    pub(crate) generation: Generation,
    pub(crate) client_name: Option<String>,
    pub(crate) can_ask: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MetaCheck {
    Legacy,
    Modern,
    Unsupported(String),
}

fn client_name(info: Option<&Value>) -> Option<String> {
    info.and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// True when the client can show a form. An empty object means form mode.
fn declares_form(caps: Option<&Value>) -> bool {
    let Some(elicitation) = caps
        .and_then(|c| c.get("elicitation"))
        .and_then(Value::as_object)
    else {
        return false;
    };
    elicitation.is_empty() || elicitation.contains_key("form")
}

impl Session {
    /// Reads the `_meta` of one request. A session that opened with
    /// `initialize` stays on the handshake generation.
    pub(crate) fn read_meta(&mut self, params: Option<&Value>) -> MetaCheck {
        if matches!(self.generation, Generation::Handshake(_)) {
            return MetaCheck::Legacy;
        }
        let version = params
            .and_then(|p| p.get("_meta"))
            .and_then(|meta| Some((meta, meta.get(META_VERSION)?.as_str()?)));
        let Some((meta, version)) = version else {
            // Capabilities travel with each request, so none are assumed.
            self.can_ask = false;
            return MetaCheck::Legacy;
        };
        if version != MODERN_VERSION {
            return MetaCheck::Unsupported(version.to_string());
        }
        self.generation = Generation::Stateless;
        self.client_name = client_name(meta.get(META_CLIENT_INFO));
        self.can_ask = declares_form(meta.get(META_CLIENT_CAPS));
        MetaCheck::Modern
    }

    /// Handles `initialize`. Returns the version the server answers with.
    pub(crate) fn begin_handshake(&mut self, params: Option<&Value>) -> String {
        let requested = params
            .and_then(|p| p.get("protocolVersion"))
            .and_then(Value::as_str);
        let version = match requested {
            Some(v) if HANDSHAKE_VERSIONS.contains(&v) => v,
            _ => HANDSHAKE_VERSIONS[0],
        };
        self.client_name = client_name(params.and_then(|p| p.get("clientInfo")));
        self.can_ask = !NO_ELICITATION_VERSIONS.contains(&version)
            && declares_form(params.and_then(|p| p.get("capabilities")));
        self.generation = Generation::Handshake(version.to_string());
        version.to_string()
    }
}

pub(crate) fn discover_result() -> Value {
    json!({
        "resultType": "complete",
        "supportedVersions": [MODERN_VERSION],
        "capabilities": {"tools": {}},
        "_meta": {
            META_SERVER_INFO: {
                "name": "purple",
                "version": env!("CARGO_PKG_VERSION")
            }
        },
        "instructions": DISCOVER_INSTRUCTIONS,
        "ttlMs": DISCOVER_TTL_MS,
        "cacheScope": "private"
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Accept,
    Decline,
    Cancel,
}

/// The way the server puts a yes or no question to the client.
pub(crate) trait Peer {
    fn ask(&mut self, message: &str) -> Answer;
}

/// A peer that cannot be asked.
#[cfg(test)]
pub(crate) struct NoPeer;

#[cfg(test)]
impl Peer for NoPeer {
    fn ask(&mut self, _message: &str) -> Answer {
        Answer::Cancel
    }
}

/// Newline-delimited JSON over a reader and a writer.
pub(crate) struct LinePeer<R: BufRead, W: Write> {
    reader: R,
    writer: W,
    queued: VecDeque<String>,
    asked: u64,
    /// The id of the request being answered right now.
    in_flight: Option<Value>,
}

impl<R: BufRead, W: Write> LinePeer<R, W> {
    pub(crate) fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            queued: VecDeque::new(),
            asked: 0,
            in_flight: None,
        }
    }

    /// Names the request being answered, so its cancellation is recognized.
    pub(crate) fn set_in_flight(&mut self, id: Option<Value>) {
        self.in_flight = id;
    }

    /// True when `message` cancels the request being answered.
    fn cancels_in_flight(&self, message: &Value) -> bool {
        message.get("method").and_then(Value::as_str) == Some(CANCEL_NOTIFICATION)
            && self.in_flight.is_some()
            && message.pointer("/params/requestId") == self.in_flight.as_ref()
    }

    /// The next message: one queued during a question first, then the
    /// reader. `None` at end of input.
    pub(crate) fn next_line(&mut self) -> Option<String> {
        if let Some(line) = self.queued.pop_front() {
            return Some(line);
        }
        self.read_line()
    }

    fn read_line(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_string()),
        }
    }

    pub(crate) fn send(&mut self, json: &str) -> std::io::Result<()> {
        writeln!(self.writer, "{json}")?;
        self.writer.flush()
    }

    #[cfg(test)]
    pub(crate) fn into_writer(self) -> W {
        self.writer
    }
}

impl<R: BufRead, W: Write> Peer for LinePeer<R, W> {
    /// Sends `elicitation/create` and waits for its response. Requests that
    /// arrive in between wait in the queue. A cancellation of the request
    /// being answered counts as cancel. Other notifications are dropped.
    fn ask(&mut self, message: &str) -> Answer {
        self.asked += 1;
        let id = format!("purple-ask-{}", self.asked);
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "elicitation/create",
            "params": {
                "message": message,
                "requestedSchema": {"type": "object", "properties": {}}
            }
        });
        if self.send(&request.to_string()).is_err() {
            return Answer::Cancel;
        }
        debug!("[purple] MCP question sent: id={id}");
        loop {
            let Some(line) = self.read_line() else {
                return Answer::Cancel;
            };
            let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if let Some(method) = value.get("method").and_then(Value::as_str) {
                if value.get("id").is_some() {
                    debug!("[purple] MCP request queued during a question: {method}");
                    self.queued.push_back(line);
                } else if self.cancels_in_flight(&value) {
                    debug!("[purple] MCP question canceled by the client: id={id}");
                    return Answer::Cancel;
                } else {
                    debug!("[purple] MCP notification dropped during a question: {method}");
                }
                continue;
            }
            if value.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                continue;
            }
            let action = value.pointer("/result/action").and_then(Value::as_str);
            return match action {
                Some("accept") => Answer::Accept,
                Some("decline") => Answer::Decline,
                _ => Answer::Cancel,
            };
        }
    }
}

#[cfg(test)]
#[path = "mcp_protocol_tests.rs"]
mod tests;
