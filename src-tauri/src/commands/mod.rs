//! Commands return `Result<T, Failure>`; the UI maps `code` to its own words and never shows `message` alone.

pub mod browse;
pub mod common;
pub mod devices;
pub mod history;
pub mod settings;
pub mod shell;
pub mod transfers;

use copyhare_core::errors::AppError;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl From<AppError> for Failure {
    fn from(error: AppError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            details: error.details,
        }
    }
}
