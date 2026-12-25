//! What shell commands take and return (copyhare-docs: core/services/shell/shell.md#dtos).

use crate::dtos::devices::LocationDto;
use crate::dtos::transfers::{TransferJobDto, TransferPlanDto};
use crate::enums::devices::connection::DriveMedia;
use crate::enums::transfers::TransferMode;
use serde::Serialize;
use uuid::Uuid;

/// The switch "Replace Windows copy".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExplorerPasteState {
    /// The first-run question is still open; Windows copies as before.
    NotAsked,
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerPasteDto {
    pub state: ExplorerPasteState,
    /// Why it is off although the user turned it on: Windows copies until it works again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteState {
    /// Scanning, and checking what is already on the device.
    Planning,
    /// Something with the same name is there, or the files do not fit: nothing is sent yet.
    NeedsChoice,
    Started,
    Failed,
}

/// One paste, from the first moment to its transfer. The copy window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteDto {
    pub id: Uuid,
    pub state: PasteState,
    pub mode: TransferMode,
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    pub device_name: String,
    /// What the target drive is, when no Android device takes part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_media: Option<DriveMedia>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<TransferPlanDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<TransferJobDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

/// Files from Explorer's menu, waiting for the user to choose where they go.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequestDto {
    pub mode: TransferMode,
    pub sources: Vec<LocationDto>,
    /// How many selected items are gone.
    pub missing: usize,
    /// Known when a paste did not fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<LocationDto>,
}
