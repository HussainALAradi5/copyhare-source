use serde::Serialize;

/// What a drive is made of; it decides how many files are copied at once and how the drive is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveMedia {
    Ssd,
    Hdd,
    UsbStick,
    SdCard,
    /// The drive does not say.
    Unknown,
}
