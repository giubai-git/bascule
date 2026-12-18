//! Fuzz target: see `bascule::fuzzing::boot_image`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| bascule::fuzzing::boot_image(data));
