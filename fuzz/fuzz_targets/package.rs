//! Zip reader, OPC part store and the xlsx, docx, pptx and xlsx-view openers on arbitrary bytes.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::package(data));
