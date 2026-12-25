use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkSpeed {
    /// USB 2.0, 480 Mbit/s: the cable or port carries USB 2.0 data only.
    Usb2HighSpeed,
    /// USB 3, 5 Gbit/s.
    Usb3SuperSpeed,
    /// USB 3, 10 Gbit/s or more.
    Usb3SuperSpeedPlus,
    /// Windows did not report a speed; the UI shows no badge.
    #[default]
    Unknown,
}

impl LinkSpeed {
    /// The plain hint shown when the link limits the speed.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::Usb2HighSpeed => Some(
                "The cable or port is USB 2.0: about 40 MB/s at most. Use a USB 3 data cable in a USB 3 port.",
            ),
            _ => None,
        }
    }
}
