//! Fuzz target: see `bascule::fuzzing::state_files`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| bascule::fuzzing::state_files(data));
