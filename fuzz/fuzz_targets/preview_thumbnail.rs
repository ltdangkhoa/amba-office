//! `preview::Document::open` then `thumbnail(256)` on arbitrary bytes, with a short deadline.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::preview_thumbnail(data));
