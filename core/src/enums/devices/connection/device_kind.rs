use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    /// A real Android device that ADB lists.
    AndroidDevice,
    /// A virtual device running on the PC; hidden unless "Show emulators" is on.
    Emulator,
    /// Seen by Windows over MTP but not by ADB (USB debugging off, or no ADB driver).
    MtpOnly,
    LocalDrive,
    RemovableDrive,
}

impl DeviceKind {
    pub fn is_android(self) -> bool {
        matches!(self, Self::AndroidDevice | Self::Emulator | Self::MtpOnly)
    }

    pub fn is_drive(self) -> bool {
        matches!(self, Self::LocalDrive | Self::RemovableDrive)
    }
}
