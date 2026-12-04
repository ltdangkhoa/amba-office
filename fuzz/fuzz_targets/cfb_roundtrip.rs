//! Compound files: read, write again, read back.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::cfb_roundtrip(data));
