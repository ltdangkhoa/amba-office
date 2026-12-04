//! Password-protected .xls/.doc/.ppt: unlock, lock again, unlock with the key.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::offcrypto(data));
