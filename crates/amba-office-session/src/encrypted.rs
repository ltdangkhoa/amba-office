//! Encrypted packages: `.xlsx`, `.docx`, `.pptx` and `.xlsb` files with a password.

pub use amba_office::encrypted::{
    header_id, is_encrypted, relock, unlock, unlock_with, Error, Key, Limits,
    DEFAULT_WORKBOOK_PASSWORD,
};
