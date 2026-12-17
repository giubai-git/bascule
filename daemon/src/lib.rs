//! Reprise: restart-after-update daemon for NixOS (specification: docs/specification.md).

#[macro_use]
pub mod journal;
pub mod checks;
pub mod daemon;
pub mod detect;
pub mod guard;
pub mod iface;
pub mod policy;
pub mod release;
pub mod settings;
pub mod state;
pub mod system;
pub mod time;
