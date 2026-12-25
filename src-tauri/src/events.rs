//! Delivers core events to the web view.

use crate::tray;
use copyhare_core::events::common::EventSink;
use copyhare_core::services::shell::EVENT_EXPLORER_PASTE;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &str, envelope: Value) {
        if event == EVENT_EXPLORER_PASTE {
            tray::show_switch(&self.0, envelope["data"]["state"] == "on");
        }
        if let Err(error) = self.0.emit(event, envelope) {
            tracing::warn!(%error, event, "event not delivered");
        }
    }
}
