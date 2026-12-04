//! OfficeArt records: drawings as DrawingML, BLIP store pictures.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::odraw_read(data));
