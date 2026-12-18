//! Fuzz target: see `reprise::fuzzing::boot_image`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| reprise::fuzzing::boot_image(data));
