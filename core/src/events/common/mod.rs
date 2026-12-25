//! The one event envelope `{ type, at, data }` and the sink the shell implements to deliver events,
//! so the core reports progress without knowing about Tauri.

use crate::models::common::to_db_time;
use chrono::Utc;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope<T: Serialize> {
    #[serde(rename = "type")]
    pub kind: String,
    pub at: String,
    pub data: T,
}

impl<T: Serialize> Envelope<T> {
    pub fn new(kind: impl Into<String>, data: T) -> Self {
        Self {
            kind: kind.into(),
            at: to_db_time(Utc::now()),
            data,
        }
    }
}

/// Delivers an event to the UI. The Tauri shell implements it; tests use a recording sink.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, envelope: Value);
}

/// Wraps `data` in the envelope and sends it; serialization failures are logged, never thrown.
pub fn emit<T: Serialize>(sink: &dyn EventSink, event: &str, kind: &str, data: T) {
    match serde_json::to_value(Envelope::new(kind, data)) {
        Ok(value) => sink.emit(event, value),
        Err(error) => tracing::error!(%error, event, "event could not be serialized"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, Value)>>);

    impl EventSink for Recorder {
        fn emit(&self, event: &str, envelope: Value) {
            self.0.lock().unwrap().push((event.to_string(), envelope));
        }
    }

    #[test]
    fn wraps_data_in_the_envelope() {
        let sink = Recorder::default();
        emit(
            &sink,
            "transfers://progress",
            "progress",
            serde_json::json!({ "percent": 58 }),
        );
        let sent = sink.0.lock().unwrap();
        let (event, envelope) = &sent[0];
        assert_eq!(event, "transfers://progress");
        assert_eq!(envelope["type"], "progress");
        assert_eq!(envelope["data"]["percent"], 58);
        assert!(envelope["at"].as_str().unwrap().ends_with('Z'));
    }
}
