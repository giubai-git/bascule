// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fuzz target: see `bascule::fuzzing::release_file`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| bascule::fuzzing::release_file(data));
