//! In-process event fan-out for SSE subscribers.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;

use crate::util::now_rfc3339;

#[derive(Debug, Clone, Serialize)]
pub struct EventEnvelope {
    pub id: u64,
    #[serde(rename = "type")]
    pub event_type: String,
    pub timestamp: String,
    pub data: Value,
}

#[derive(Default)]
struct BusInner {
    next_id: u64,
    subscribers: Vec<Sender<EventEnvelope>>,
    closed: bool,
}

/// Thread-safe best-effort event bus. Subscribers that disconnect are dropped
/// on the next publish without blocking publishers.
#[derive(Clone, Default)]
pub struct EventBus {
    inner: Arc<Mutex<BusInner>>,
}

impl EventBus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&self, event_type: impl Into<String>, data: Value) -> Option<EventEnvelope> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if inner.closed {
            return None;
        }
        inner.next_id = inner.next_id.saturating_add(1);
        let event = EventEnvelope {
            id: inner.next_id,
            event_type: event_type.into(),
            timestamp: now_rfc3339(),
            data,
        };
        inner
            .subscribers
            .retain(|sender| sender.send(event.clone()).is_ok());
        Some(event)
    }

    pub fn subscribe(&self) -> Option<Receiver<EventEnvelope>> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if inner.closed {
            return None;
        }
        let (sender, receiver) = mpsc::channel();
        inner.subscribers.push(sender);
        Some(receiver)
    }

    pub fn close(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner.closed = true;
        inner.subscribers.clear();
    }

    pub fn subscriber_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .subscribers
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subscribers_receive_increasing_ids_in_order() {
        let bus = EventBus::new();
        let receiver = bus.subscribe().unwrap();
        bus.publish("first", json!({"n": 1}));
        bus.publish("second", json!({"n": 2}));
        let first = receiver.recv().unwrap();
        let second = receiver.recv().unwrap();
        assert_eq!(first.id, 1);
        assert_eq!(first.event_type, "first");
        assert_eq!(second.id, 2);
        assert_eq!(second.data["n"], 2);

        bus.close();
        assert!(bus.publish("third", json!({})).is_none());
        assert!(bus.subscribe().is_none());
        assert!(receiver.recv().is_err());
    }
}
