//! Delimited text (CSV, TSV): two bytes that choose how, then the file.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::delimited(data));
