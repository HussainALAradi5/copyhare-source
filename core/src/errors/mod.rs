//! `AppError`: the one error every core function returns, carrying a stable code the UI maps to words.

pub mod codes;

use serde::Serialize;
use serde_json::Value;
use std::fmt;

/// An error with a stable `code` (see [`codes`]), a message for logs and developers, and optional details.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(codes::VALIDATION_FAILED, message)
    }

    pub fn not_found(what: &str) -> Self {
        Self::new(codes::NOT_FOUND, format!("{what} was not found"))
    }

    pub fn path_unsafe(message: impl Into<String>) -> Self {
        Self::new(codes::PATH_UNSAFE, message)
    }

    /// Unexpected failures: the details go to the log, the UI only shows the code's words.
    pub fn internal(message: impl Into<String>) -> Self {
        let message = message.into();
        tracing::error!(%message, "internal error");
        Self::new(codes::INTERNAL_ERROR, message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        tracing::error!(%error, "database error");
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        if let Some(DatabaseCorrupt | NotADatabase) = error.sqlite_error_code() {
            return Self::new(codes::DATABASE_DAMAGED, "The database file is damaged");
        }
        Self::new(
            codes::DATABASE_ERROR,
            "The database could not be read or written",
        )
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::internal(format!("I/O error: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_code_and_message_and_skips_empty_details() {
        let json = serde_json::to_value(AppError::validation("bad page")).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "code": "VALIDATION_FAILED", "message": "bad page" })
        );
    }

    #[test]
    fn database_errors_hide_their_details() {
        let error: AppError = rusqlite::Error::InvalidQuery.into();
        assert_eq!(error.code, codes::DATABASE_ERROR);
        assert!(!error.message.contains("InvalidQuery"));
    }
}
