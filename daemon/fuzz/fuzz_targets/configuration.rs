//! Fuzz target: see `bascule::fuzzing::configuration`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| bascule::fuzzing::configuration(data));
