//! Keywright: a native, offline typing trainer.
//!
//! `core`, `analytics` and `training` know nothing about the interface or the database and can
//! be tested alone. See `docs/ARCHITECTURE.md`.
pub mod achievements;
pub mod analytics;
pub mod audio;
pub mod config;
pub mod content;
pub mod core;
pub mod db;
pub mod keyboard;
pub mod progress;
pub mod session;
pub mod snapshot;
pub mod training;
pub mod ui;
