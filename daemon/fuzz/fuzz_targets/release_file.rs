//! Fuzz target: see `reprise::fuzzing::release_file`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| reprise::fuzzing::release_file(data));
