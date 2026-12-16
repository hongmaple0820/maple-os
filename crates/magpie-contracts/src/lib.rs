//! Frozen v2.1 shared contracts and invariants for Magpie Deck (鹊枢).
//!
//! All Rust crates, the Tauri 2 shell, the Vite/React/TS Cockpit UI, and the
//! `magpie-hud` authenticated reverse-proxy bridge share these exact wire shapes
//! and honesty invariants.

pub mod approvals;
pub mod bridge;
pub mod domain;
pub mod honesty;
pub mod ipc;
pub mod mesh;
pub mod plugin;
pub mod settings;
pub mod usage;

/// Frozen schema version for Wave 0 / Phase 1A contracts.
pub const CONTRACTS_SCHEMA_VERSION: &str = "2.1.0";
