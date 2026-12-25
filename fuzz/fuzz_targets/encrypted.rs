//! Password-protected .docx/.xlsx/.pptx: the header, the size of the package and its content.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::encrypted(data));
