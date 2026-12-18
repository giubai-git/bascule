//! Fuzz target: see `bascule::fuzzing::bootctl`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| bascule::fuzzing::bootctl(data));
