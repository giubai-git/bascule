//! Fuzz target: see `reprise::fuzzing::bootctl`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| reprise::fuzzing::bootctl(data));
