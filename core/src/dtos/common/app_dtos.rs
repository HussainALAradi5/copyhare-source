use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoDto {
    pub name: String,
    pub version: String,
    pub data_dir: String,
    pub log_dir: String,
}

/// A folder of CopyHare the user can open; the UI never sends a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppFolder {
    Data,
    Logs,
}

/// One health check: ok, or the error code that explains why not.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckDto {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
}

impl CheckDto {
    pub fn ok() -> Self {
        Self {
            ok: true,
            code: None,
        }
    }

    pub fn failed(code: &'static str) -> Self {
        Self {
            ok: false,
            code: Some(code),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AdbCheckDto {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    /// `adb version`'s "Version" line, such as `36.0.0-13206524`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthDto {
    pub database: CheckDto,
    pub adb: AdbCheckDto,
    pub data_dir: CheckDto,
}
