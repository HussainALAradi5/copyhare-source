//! CopyHare's engine. Every rule lives here and is tested with `cargo test`; the Tauri shell in
//! `src-tauri` only turns UI calls into these functions and their errors into `{code, message}`.

pub mod config;
pub mod constants;
pub mod dtos;
pub mod engines;
pub mod enums;
pub mod errors;
pub mod events;
pub mod integrations;
pub mod migrations;
pub mod models;
pub mod repositories;
pub mod services;
pub mod transports;
pub mod utilities;
