//! One XML part of a valid xlsx, docx or pptx package replaced by arbitrary bytes (the first
//! byte picks the part), then the package is opened by every reader.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::xml_part(data));
