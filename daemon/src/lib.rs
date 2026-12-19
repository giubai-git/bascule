// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bascule: restart-after-update daemon for NixOS (specification: docs/specification.md).

#[macro_use]
pub mod journal;
mod checks;
pub mod daemon;
mod detect;
pub mod guard;
pub mod iface;
pub mod policy;
mod release;
pub mod settings;
pub mod state;
pub mod system;
pub mod time;

#[cfg(fuzzing)]
pub mod fuzzing;
#[cfg(test)]
mod robustness;
