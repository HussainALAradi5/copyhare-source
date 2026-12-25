use crate::enums::devices::connection::{DeviceKind, DeviceState, LinkSpeed};
use crate::models::devices::{Device, StorageRoot};
use crate::transports::adb::AdbSource;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    pub id: Uuid,
    pub serial: String,
    pub kind: DeviceKind,
    pub state: DeviceState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<&'static str>,
    pub model: String,
    pub brand: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    pub display_name: String,
    pub link_speed: LinkSpeed,
    pub storage_roots: Vec<StorageRoot>,
}

impl From<&Device> for DeviceDto {
    fn from(device: &Device) -> Self {
        Self {
            id: device.id,
            serial: device.serial.clone(),
            kind: device.kind,
            state: device.state,
            problem: device.problem,
            model: device.model.clone(),
            brand: device.brand.clone(),
            nickname: device.nickname.clone(),
            display_name: device.display_name(),
            link_speed: device.link_speed,
            storage_roots: device.storage_roots.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDetailsDto {
    #[serde(flatten)]
    pub device: DeviceDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub android_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_speed_note: Option<&'static str>,
    pub last_destinations: Vec<String>,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerState {
    Running,
    Stopped,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdbStatusDto {
    pub ready: bool,
    /// Finding or downloading ADB right now.
    pub installing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub source: AdbSource,
    pub server_state: ServerState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
}

impl Default for AdbStatusDto {
    fn default() -> Self {
        Self {
            ready: false,
            installing: false,
            path: None,
            version: None,
            source: AdbSource::None,
            server_state: ServerState::Stopped,
            error_code: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LocationKind {
    Pc,
    Device,
    Drive,
}

/// A place on the PC, a device, or a drive. Shared by browse and transfers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationDto {
    pub kind: LocationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<Uuid>,
    pub path: String,
}
