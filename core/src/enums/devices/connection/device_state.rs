use serde::Serialize;

/// Runtime only, never saved. Allowed changes: copyhare-docs core/models/devices/device/states.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceState {
    Connected,
    NeedsSetup,
    Unauthorized,
    Offline,
    /// A transfer runs on it; browsing still works, new transfers queue.
    Busy,
}

impl DeviceState {
    pub fn is_ready(self) -> bool {
        matches!(self, Self::Connected | Self::Busy)
    }
}
