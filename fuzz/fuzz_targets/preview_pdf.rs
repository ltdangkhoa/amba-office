//! `preview::Document::open` then `to_pdf(Some(0..2))` on arbitrary bytes, with a short deadline.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::preview_pdf(data));
