//! The record of the requests a client has open at the MCP server.
//!
//! The thread that reads the input and the loop that answers share it. Each
//! step happens under one lock, so a cancel never lands on another request.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::mcp_protocol::Generation;

/// The record as the reader and the loop hold it.
pub(crate) type SharedRequests = Arc<Mutex<Requests>>;

/// Locks the record. It stays usable after a thread panicked with it.
pub(crate) fn lock(requests: &Mutex<Requests>) -> MutexGuard<'_, Requests> {
    requests.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A request that was read and is not finished.
#[derive(Debug)]
struct Open {
    id: Value,
    canceled: bool,
    /// False for a request the client cannot cancel.
    can_cancel: bool,
}

/// Requests come and go in the order they were read, so the first entry with
/// an id is the one being answered or the next one with that id.
#[derive(Debug, Default)]
pub(crate) struct Requests {
    pending: Vec<Open>,
    /// The id of the request being answered.
    current: Option<Value>,
    /// True once the current request went to a host.
    at_host: bool,
    /// The ids of the subscriptions that are open. They hold up nothing.
    subscriptions: Vec<Value>,
    /// The generation of the session after the last finished request.
    generation: Generation,
    input_ended: bool,
    /// True while the current request is canceled or the input has ended.
    /// Only the methods here change it.
    stop: Arc<AtomicBool>,
}

impl Requests {
    /// The flag a running command watches.
    pub(crate) fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// Notes a request the client can cancel.
    pub(crate) fn read(&mut self, id: &Value) {
        self.note(id, true);
    }

    /// Notes an `initialize`, which the specification does not let a client
    /// cancel.
    pub(crate) fn read_initialize(&mut self, id: &Value) {
        self.note(id, false);
    }

    /// Reads a ping. True when the reader has to answer it at once: on a
    /// handshake session with another request in front of it. Otherwise the
    /// ping is noted like any request and the loop answers it.
    pub(crate) fn read_ping(&mut self, id: &Value) -> bool {
        let handshake = matches!(self.generation, Generation::Handshake(_));
        let at_once = handshake && !self.pending.is_empty();
        if !at_once {
            self.read(id);
        }
        at_once
    }

    pub(crate) fn generation(&self) -> &Generation {
        &self.generation
    }

    pub(crate) fn set_generation(&mut self, generation: &Generation) {
        self.generation = generation.clone();
    }

    /// Finishes the request that was handled. One that `subscribes` stays open
    /// as a subscription, unless a cancel came in while it was handled. True
    /// when the client canceled it.
    pub(crate) fn conclude(&mut self, id: &Value, subscribes: bool) -> bool {
        let canceled = self.canceled(id);
        self.finish(id);
        if subscribes && !canceled {
            self.subscriptions.push(id.clone());
        }
        canceled
    }

    /// Takes the open subscriptions out of the record.
    pub(crate) fn take_subscriptions(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.subscriptions)
    }

    fn note(&mut self, id: &Value, can_cancel: bool) {
        self.pending.push(Open {
            id: id.clone(),
            canceled: false,
            can_cancel,
        });
    }

    /// Cancels the request with this id. True when it was open. An open
    /// subscription ends here.
    pub(crate) fn cancel(&mut self, id: &Value) -> bool {
        let subscribed = self.subscriptions.len();
        self.subscriptions.retain(|open| open != id);
        let mut open = self.subscriptions.len() < subscribed;
        for request in &mut self.pending {
            if request.can_cancel && request.id == *id {
                request.canceled = true;
                open = true;
            }
        }
        self.set_flag();
        open
    }

    /// Makes this the request being answered. `None` when it was canceled
    /// while it waited.
    pub(crate) fn begin(&mut self, id: &Value) -> Option<()> {
        if self.canceled(id) {
            return None;
        }
        self.current = Some(id.clone());
        self.at_host = false;
        self.set_flag();
        Some(())
    }

    /// Takes a request that was answered or skipped out of the record.
    pub(crate) fn finish(&mut self, id: &Value) {
        if let Some(at) = self.pending.iter().position(|request| request.id == *id) {
            self.pending.remove(at);
        }
        self.current = None;
        self.set_flag();
    }

    /// Notes that no more input comes.
    pub(crate) fn end_input(&mut self) {
        self.input_ended = true;
        self.set_flag();
    }

    /// True when the client canceled this request and it is not finished.
    pub(crate) fn canceled(&self, id: &Value) -> bool {
        self.pending
            .iter()
            .find(|request| request.id == *id)
            .is_some_and(|request| request.canceled)
    }

    /// True when the client canceled the request being answered.
    pub(crate) fn current_canceled(&self) -> bool {
        self.current.as_ref().is_some_and(|id| self.canceled(id))
    }

    /// True when `id` is that of the request being answered and the client
    /// canceled it.
    pub(crate) fn cancels_current(&self, id: &Value) -> bool {
        self.current.as_ref() == Some(id) && self.current_canceled()
    }

    /// True while no request is being answered.
    pub(crate) fn is_idle(&self) -> bool {
        self.current.is_none()
    }

    /// Notes that the request being answered goes to a host.
    pub(crate) fn go_to_host(&mut self) {
        self.at_host = true;
    }

    /// True while a request is being answered that went to a host.
    pub(crate) fn is_at_host(&self) -> bool {
        self.current.is_some() && self.at_host
    }

    #[cfg(test)]
    pub(crate) fn pending_ids(&self) -> Vec<Value> {
        self.pending
            .iter()
            .map(|request| request.id.clone())
            .collect()
    }

    fn set_flag(&self) {
        let stop = self.input_ended || self.current_canceled();
        self.stop.store(stop, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A record with each id read, in this order.
    fn with_read(ids: &[i64]) -> Requests {
        let mut requests = Requests::default();
        for id in ids {
            requests.read(&json!(id));
        }
        requests
    }

    fn stops(requests: &Requests) -> bool {
        requests.stop_flag().load(Ordering::Relaxed)
    }

    #[test]
    fn a_cancel_of_the_current_request_sets_the_flag() {
        let mut requests = with_read(&[1]);
        assert_eq!(requests.begin(&json!(1)), Some(()));
        assert!(!stops(&requests));
        assert!(requests.cancel(&json!(1)));
        assert!(stops(&requests));
        assert!(requests.canceled(&json!(1)));
        assert!(requests.current_canceled());
        assert!(requests.cancels_current(&json!(1)));
        assert!(!requests.cancels_current(&json!(2)));
    }

    #[test]
    fn a_cancel_of_a_queued_request_leaves_the_running_one_alone() {
        let mut requests = with_read(&[1, 2]);
        requests.begin(&json!(1));
        assert!(requests.cancel(&json!(2)));
        assert!(!stops(&requests));
        assert!(!requests.current_canceled());
        requests.finish(&json!(1));
        assert_eq!(requests.begin(&json!(2)), None);
        assert!(!stops(&requests));
    }

    #[test]
    fn a_cancel_of_a_finished_or_unknown_request_does_nothing() {
        let mut requests = with_read(&[1, 2]);
        requests.begin(&json!(1));
        requests.finish(&json!(1));
        requests.begin(&json!(2));
        for id in [json!(1), json!(9), json!("2")] {
            assert!(!requests.cancel(&id), "{id}");
            assert!(!requests.canceled(&id), "{id}");
        }
        assert!(!stops(&requests));
    }

    #[test]
    fn the_request_after_a_canceled_one_starts_with_a_clear_flag() {
        let mut requests = with_read(&[1, 2]);
        requests.begin(&json!(1));
        requests.cancel(&json!(1));
        requests.finish(&json!(1));
        assert!(!stops(&requests), "nothing is being answered");
        assert_eq!(requests.begin(&json!(2)), Some(()));
        assert!(!stops(&requests));
    }

    #[test]
    fn the_end_of_input_keeps_the_flag_set() {
        let mut requests = with_read(&[1, 2]);
        requests.begin(&json!(1));
        requests.end_input();
        assert!(stops(&requests));
        assert!(!requests.canceled(&json!(1)), "nobody canceled it");
        requests.finish(&json!(1));
        assert_eq!(requests.begin(&json!(2)), Some(()));
        assert!(stops(&requests));
    }

    #[test]
    fn the_record_knows_what_the_current_request_does() {
        let mut requests = with_read(&[1, 2]);
        assert!(requests.is_idle());
        requests.begin(&json!(1));
        assert!(!requests.is_idle());
        assert!(!requests.is_at_host());
        requests.go_to_host();
        assert!(requests.is_at_host());
        requests.finish(&json!(1));
        assert!(requests.is_idle());
        assert!(!requests.is_at_host());
        requests.begin(&json!(2));
        assert!(!requests.is_at_host(), "each request starts anew");
    }

    #[test]
    fn a_request_canceled_before_it_begins_does_not_begin() {
        let mut requests = with_read(&[1]);
        assert!(requests.cancel(&json!(1)));
        assert_eq!(requests.begin(&json!(1)), None);
    }

    #[test]
    fn an_initialize_cannot_be_canceled() {
        let mut requests = Requests::default();
        requests.read_initialize(&json!(1));
        assert!(!requests.cancel(&json!(1)));
        assert_eq!(requests.begin(&json!(1)), Some(()));
        assert!(!requests.cancel(&json!(1)));
        assert!(!stops(&requests));
    }

    #[test]
    fn a_finished_request_is_no_longer_the_current_one() {
        let mut requests = with_read(&[1]);
        requests.begin(&json!(1));
        requests.finish(&json!(1));
        // The same id comes back and is canceled before its turn.
        requests.read(&json!(1));
        assert!(requests.cancel(&json!(1)));
        assert!(!requests.current_canceled());
        assert!(!stops(&requests), "nothing is being answered");
        assert_eq!(requests.begin(&json!(1)), None);
    }

    #[test]
    fn a_ping_is_for_the_reader_only_behind_another_request_on_a_handshake() {
        let handshake = Generation::Handshake("2025-06-18".into());
        for (generation, busy, at_once) in [
            (&handshake, true, true),
            (&handshake, false, false),
            (&Generation::Stateless, true, false),
            (&Generation::Unknown, true, false),
        ] {
            let mut requests = with_read(if busy { &[1] } else { &[] });
            requests.set_generation(generation);
            assert_eq!(requests.read_ping(&json!(9)), at_once, "{generation:?}");
            // A ping the reader answers leaves nothing open.
            assert_eq!(requests.pending_ids().contains(&json!(9)), !at_once);
        }
    }

    #[test]
    fn a_cancel_while_a_subscription_is_handled_keeps_it_closed() {
        let mut requests = with_read(&[1]);
        requests.begin(&json!(1));
        assert!(requests.cancel(&json!(1)));
        assert!(requests.conclude(&json!(1), true));
        assert!(requests.take_subscriptions().is_empty());
        assert!(requests.pending_ids().is_empty());
    }

    #[test]
    fn an_open_subscription_ends_with_its_cancel_and_stops_nothing() {
        let mut requests = Requests::default();
        for id in [json!("a"), json!("b")] {
            requests.read(&id);
            requests.begin(&id);
            assert!(!requests.conclude(&id, true));
        }
        assert!(requests.pending_ids().is_empty());
        requests.read(&json!(1));
        requests.begin(&json!(1));
        assert!(requests.cancel(&json!("a")));
        assert!(
            !requests.cancel(&json!("a")),
            "a second cancel finds nothing"
        );
        assert!(!stops(&requests));
        assert_eq!(requests.take_subscriptions(), [json!("b")]);
        assert!(requests.take_subscriptions().is_empty());
    }

    #[test]
    fn an_id_used_again_after_a_cancel_is_a_new_request() {
        let mut requests = with_read(&[1]);
        requests.cancel(&json!(1));
        requests.read(&json!(1));
        assert_eq!(requests.begin(&json!(1)), None);
        requests.finish(&json!(1));
        assert_eq!(requests.begin(&json!(1)), Some(()));
        assert!(!stops(&requests));
    }
}
