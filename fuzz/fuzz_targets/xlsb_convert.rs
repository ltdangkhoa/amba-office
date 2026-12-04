//! Excel binary workbooks: convert to xlsx and open the result.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::xlsb_convert(data));
