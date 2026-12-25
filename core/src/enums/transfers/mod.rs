//! Transfer enums (copyhare-docs: core/enums/transfers/README.md). Stored as text and sent to the UI in
//! camelCase, the same word in both places.

use serde::{Deserialize, Serialize};

/// Declares a text-stored enum with its database word for each value.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($(#[$vmeta])* $variant),+ }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }

            /// The value for a stored word; unknown words give `None`.
            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

text_enum!(
    /// Which way a job copies.
    TransferDirection { PcToDevice => "pcToDevice", DeviceToPc => "deviceToPc", DriveToDrive => "driveToDrive" }
);

text_enum!(
    /// How bytes travel: a tar stream over ADB, or parallel local copies.
    TransferStrategy { TarStream => "tarStream", LocalParallel => "localParallel" }
);

text_enum!(
    /// Copy keeps the originals; Move removes each one after its copy is checked (decision 0014).
    TransferMode { Copy => "copy", Move => "move" }
);

text_enum!(
    /// Where a job is (copyhare-docs: core/models/transfers/transfer-job/states.md).
    TransferStatus {
        Queued => "queued",
        Preparing => "preparing",
        Running => "running",
        Paused => "paused",
        WaitingForDevice => "waitingForDevice",
        Verifying => "verifying",
        Completed => "completed",
        CompletedWithIssues => "completedWithIssues",
        Failed => "failed",
        Cancelled => "cancelled",
    }
);

// The text_enum macro has no derive list, so Default is written out.
#[allow(clippy::derivable_impls)]
impl Default for Bottleneck {
    fn default() -> Self {
        Self::None
    }
}

impl TransferStatus {
    /// Not finished: shown in the queue and counted for duplicates.
    pub fn is_active(self) -> bool {
        !matches!(
            self,
            Self::Completed | Self::CompletedWithIssues | Self::Failed | Self::Cancelled
        )
    }

    /// Holds the device key while in this status.
    pub fn is_running(self) -> bool {
        matches!(self, Self::Preparing | Self::Running | Self::Verifying)
    }

    /// Whether the states page allows going from `self` to `to`.
    pub fn can_change_to(self, to: Self) -> bool {
        use TransferStatus::*;
        matches!(
            (self, to),
            (Queued, Preparing | Paused | Cancelled)
                | (
                    Preparing,
                    Running
                        | Verifying
                        | Completed
                        | WaitingForDevice
                        | Paused
                        | Failed
                        | Cancelled
                )
                | (
                    Running,
                    Paused | WaitingForDevice | Verifying | Preparing | Failed | Cancelled
                )
                | (Paused, Queued | Preparing | WaitingForDevice | Cancelled)
                | (WaitingForDevice, Preparing | Queued | Paused | Cancelled)
                | (
                    Verifying,
                    Completed
                        | CompletedWithIssues
                        | Preparing
                        | Failed
                        | WaitingForDevice
                        | Paused
                        | Cancelled
                )
                | (Failed, Preparing | Queued | WaitingForDevice)
        )
    }
}

text_enum!(
    /// What limits the speed right now.
    Bottleneck {
        None => "none",
        PcReads => "pcReads",
        Link => "link",
        DeviceStorage => "deviceStorage",
        PcWrites => "pcWrites",
    }
);

text_enum!(
    /// Why a file is listed in a report.
    FileIssueKind {
        Locked => "locked",
        Changed => "changed",
        AccessDenied => "accessDenied",
        TooLarge => "tooLarge",
        SkippedLink => "skippedLink",
        SkippedHidden => "skippedHidden",
        Renamed => "renamed",
        Mismatch => "mismatch",
        OriginalChanged => "originalChanged",
        OriginalNotRemoved => "originalNotRemoved",
    }
);

text_enum!(
    /// What to do with files already at the destination.
    ConflictPolicy {
        Resume => "resume",
        Replace => "replace",
        KeepBoth => "keepBoth",
        Overwrite => "overwrite",
        Skip => "skip",
    }
);

text_enum!(
    /// How the result is checked.
    VerifyMode { Size => "size", Hash => "hash" }
);

text_enum!(
    /// What a library preset receives.
    ContentHint {
        Games => "games",
        Roms => "roms",
        Mods => "mods",
        Photos => "photos",
        Videos => "videos",
        Music => "music",
        Documents => "documents",
        Other => "other",
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_round_trip() {
        for status in [
            TransferStatus::Queued,
            TransferStatus::WaitingForDevice,
            TransferStatus::CompletedWithIssues,
        ] {
            assert_eq!(TransferStatus::parse(status.as_str()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::json!(status.as_str())
            );
        }
        assert_eq!(ConflictPolicy::parse("nope"), None);
    }

    #[test]
    fn status_changes_follow_the_states_page() {
        use TransferStatus::*;
        assert!(Running.can_change_to(WaitingForDevice));
        assert!(WaitingForDevice.can_change_to(Preparing));
        assert!(!Completed.can_change_to(Preparing));
        assert!(!Queued.can_change_to(Running));
        assert!(Failed.can_change_to(Preparing));
        assert!(!Completed.is_active() && Paused.is_active());
    }
}
