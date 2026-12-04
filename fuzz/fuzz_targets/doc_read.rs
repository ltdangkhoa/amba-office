//! Word 97-2003 documents: convert to docx and open the result.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::doc_read(data));
