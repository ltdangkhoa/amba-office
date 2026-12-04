//! WMF and EMF metafiles: the check and the player.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| amba_office_fuzz::metafile(data));
