//! A device or drive connected right now. Built by the device watch; never saved.

use super::StorageRoot;
use crate::enums::devices::connection::{DeviceKind, DeviceState, LinkSpeed};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    /// The matching KnownDevice id, so it stays the same across reconnects.
    pub id: Uuid,
    /// ADB serial (also the USB serial) for Android devices; `volume:XXXXXXXX` for drives.
    pub serial: String,
    pub kind: DeviceKind,
    pub state: DeviceState,
    /// The error code that explains a state that is not ready.
    pub problem: Option<&'static str>,
    pub model: String,
    pub brand: String,
    pub nickname: Option<String>,
    pub link_speed: LinkSpeed,
    pub storage_roots: Vec<StorageRoot>,
    pub android_version: Option<String>,
}

impl Device {
    /// The nickname, else brand and model (without repeating the brand), else the serial.
    pub fn display_name(&self) -> String {
        if let Some(nickname) = &self.nickname {
            return nickname.clone();
        }
        let model = self.model.trim();
        let brand = self.brand.trim();
        let name = if brand.is_empty() || starts_with_ignore_case(model, brand) {
            model.to_string()
        } else if model.is_empty() {
            brand.to_string()
        } else {
            format!("{brand} {model}")
        };
        if name.is_empty() {
            self.serial.clone()
        } else {
            name
        }
    }
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.to_lowercase().starts_with(&prefix.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(model: &str, brand: &str, nickname: Option<&str>) -> Device {
        Device {
            id: Uuid::now_v7(),
            serial: "SERIAL01".into(),
            kind: DeviceKind::AndroidDevice,
            state: DeviceState::Connected,
            problem: None,
            model: model.into(),
            brand: brand.into(),
            nickname: nickname.map(Into::into),
            link_speed: LinkSpeed::Unknown,
            storage_roots: vec![],
            android_version: None,
        }
    }

    #[test]
    fn display_name_prefers_the_nickname_then_brand_and_model() {
        assert_eq!(
            device("AYN Thor", "AYN", Some("Handheld")).display_name(),
            "Handheld"
        );
        assert_eq!(device("AYN Thor", "AYN", None).display_name(), "AYN Thor");
        assert_eq!(
            device("Pixel 9", "google", None).display_name(),
            "google Pixel 9"
        );
        assert_eq!(device("", "", None).display_name(), "SERIAL01");
    }
}
