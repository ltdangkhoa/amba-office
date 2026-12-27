//! What this build leaves out: the features `pdf`, `legacy` and `encryption`.
//!
//! The rest of the crate does not ask for them. It uses the modules `older`, `encrypted` and
//! [`pdf`](crate::pdf), and each of those has a stand-in of the same shape that refuses.

/// The names of the features among `pdf`, `legacy` and `encryption` that this build is without.
///
/// What needs one is refused with the code `pdf_not_in_build`, `legacy_not_in_build` or
/// `encryption_not_in_build`, and no file is changed.
pub fn left_out() -> Vec<&'static str> {
    let features = [
        ("pdf", cfg!(feature = "pdf")),
        ("legacy", cfg!(feature = "legacy")),
        ("encryption", cfg!(feature = "encryption")),
    ];
    let missing = features.into_iter().filter(|(_, there)| !there);
    missing.map(|(name, _)| name).collect()
}

/// The refusal of a stand-in.
#[cfg(not(all(feature = "pdf", feature = "legacy", feature = "encryption")))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub code: &'static str,
    pub why: &'static str,
}

#[cfg(not(all(feature = "pdf", feature = "legacy", feature = "encryption")))]
impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.why)
    }
}
