/// What an Android device offers the PC over USB besides ADB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbMode {
    /// MTP: Explorer shows the storage.
    FileTransfer,
    /// PTP: only the pictures.
    Photo,
    /// Charging only.
    NoData,
    /// Tethering, MIDI, and whatever else; CopyHare leaves these alone.
    Other,
}

impl UsbMode {
    /// The word `svc usb` uses. `Other` has none and is never set.
    pub fn word(self) -> &'static str {
        match self {
            Self::FileTransfer => "mtp",
            Self::Photo => "ptp",
            Self::NoData | Self::Other => "",
        }
    }

    /// Reads the answer of `svc usb getFunctions`; `None` when it is no answer to that question, as on an
    /// Android version that does not know the command.
    pub fn parse(answer: &str) -> Option<Self> {
        let answer = answer.trim();
        if answer.contains(char::is_whitespace) {
            return None;
        }
        Some(match answer {
            "" => Self::NoData,
            "mtp" => Self::FileTransfer,
            "ptp" => Self::Photo,
            _ => Self::Other,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_answer() {
        for (answer, mode) in [
            ("mtp\n", Some(UsbMode::FileTransfer)),
            ("ptp\r\n", Some(UsbMode::Photo)),
            ("\n", Some(UsbMode::NoData)),
            ("rndis", Some(UsbMode::Other)),
            ("mtp,midi", Some(UsbMode::Other)),
            (
                "usage: svc usb setFunctions [function]\n  Set the current",
                None,
            ),
        ] {
            assert_eq!(UsbMode::parse(answer), mode, "{answer:?}");
        }
        for mode in [UsbMode::FileTransfer, UsbMode::Photo, UsbMode::NoData] {
            assert_eq!(UsbMode::parse(mode.word()), Some(mode));
        }
    }
}
