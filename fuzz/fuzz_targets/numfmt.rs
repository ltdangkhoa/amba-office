//! Number-format parser and renderer: an 8-byte `f64`, a flag byte, then the format code.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::numfmt(data));
