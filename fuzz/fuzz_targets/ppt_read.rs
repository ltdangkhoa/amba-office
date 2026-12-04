//! PowerPoint 97-2003 presentations: convert to pptx and open the result.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::ppt_read(data));
