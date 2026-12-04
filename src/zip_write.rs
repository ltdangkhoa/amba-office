//! Options for every zip entry the crate writes.
//!
//! The `zip` crate records the host as the creating system unless told otherwise (DOS on
//! Windows, Unix elsewhere), so the same parts would zip to different bytes per OS. Every
//! writer starts from [`options`], which pins Unix.

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, System};

/// Entry options with `method` and Unix as the creating system.
pub(crate) fn options(method: CompressionMethod) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(method)
        .system(System::Unix)
}

#[cfg(test)]
mod tests;
