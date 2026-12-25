//! Keeps the output of a command within a fixed size. The start and the end
//! stay. The middle makes room for one marker line.

use std::collections::VecDeque;
use std::io::Read;

/// Bytes of one stream a tool result carries. Two streams of this size stay
/// well inside what a client accepts as one tool result.
pub(crate) const RESULT_MAX_BYTES: usize = 32 * 1024;

/// Bytes of one stream the server keeps while a command runs. Large enough
/// for a container listing of a busy host.
pub(crate) const CAPTURE_MAX_BYTES: usize = 1024 * 1024;

/// The line that stands where output was left out.
pub(crate) const CUT_MARKER: &str = "\n[purple: output cut here, the middle is left out]\n";

/// Bytes read from a stream per call.
const READ_CHUNK_BYTES: usize = 8 * 1024;

/// Collects bytes and keeps `max` of them: the first half and the last
/// half. An odd `max` gives the spare byte to the first half.
pub(crate) struct Bounded {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    head_max: usize,
    tail_max: usize,
    cut: bool,
}

impl Bounded {
    pub(crate) fn new(max: usize) -> Self {
        let tail_max = max / 2;
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            head_max: max - tail_max,
            tail_max,
            cut: false,
        }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        let room = self.head_max.saturating_sub(self.head.len());
        let (first, rest) = bytes.split_at(room.min(bytes.len()));
        self.head.extend_from_slice(first);
        for byte in rest {
            if self.tail.len() == self.tail_max {
                self.tail.pop_front();
                self.cut = true;
            }
            if self.tail_max > 0 {
                self.tail.push_back(*byte);
            }
        }
    }

    /// The kept text, with a flag that says whether anything was left out.
    pub(crate) fn finish(self) -> (String, bool) {
        let mut bytes = self.head;
        if self.cut {
            bytes.extend_from_slice(CUT_MARKER.as_bytes());
        }
        bytes.extend(self.tail);
        (String::from_utf8_lossy(&bytes).into_owned(), self.cut)
    }
}

/// Holds `text` to `max` bytes. The flag says whether anything was left out.
pub(crate) fn cap(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut kept = Bounded::new(max);
    kept.push(text.as_bytes());
    kept.finish()
}

/// Reads `source` to its end and keeps at most `max` bytes of it.
pub(crate) fn read_capped(mut source: impl Read, max: usize) -> String {
    let mut kept = Bounded::new(max);
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    loop {
        match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => kept.push(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    kept.finish().0
}

#[cfg(test)]
#[path = "mcp_output_tests.rs"]
mod tests;
