//! What is inside an Office file on the disk.

use std::io::{Cursor, Read};

use zip::ZipArchive;

/// The part `name` (`xl/styles.xml`) of the package `bytes` as text; `None` when it has none.
///
/// `ext` is the type of the file. An `.xls`, `.xlsb`, `.doc` or `.ppt` is read through the package that
/// `to_package` makes of its type and bytes, as an app shows it. An `.xlsb` is a zip itself: a part of its own
/// comes first, as text with replacements when it is a `.bin`.
pub fn part_text(
    ext: &str,
    mut bytes: Vec<u8>,
    name: &str,
    to_package: impl FnOnce(&str, &[u8]) -> Result<Vec<u8>, String>,
) -> Result<Option<String>, String> {
    let ext = ext.to_ascii_lowercase();
    if ext == "xlsb" && ZipArchive::new(Cursor::new(&bytes)).is_ok() {
        if let Some(own) = part(&bytes, name)? {
            return Ok(Some(String::from_utf8_lossy(&own).into_owned()));
        }
    }
    if matches!(&*ext, "xls" | "xlsb" | "doc" | "ppt") {
        bytes = to_package(&ext, &bytes)?;
    }
    let text = part(&bytes, name)?.map(String::from_utf8).transpose();
    text.map_err(|e| e.to_string())
}

fn part(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let Ok(mut entry) = zip.by_name(name) else {
        return Ok(None);
    };
    let mut data = Vec::new();
    entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
    Ok(Some(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never(_: &str, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("not converted".into())
    }

    #[test]
    fn parts_are_read_from_a_package_or_from_what_a_binary_file_becomes() {
        let mut book = rust_xlsxwriter::Workbook::new();
        book.add_worksheet().write_string(0, 0, "Đỏ").unwrap();
        let book = book.save_to_buffer().unwrap();
        let sheet = |ext: &str, bytes: &[u8], name: &str| {
            part_text(ext, bytes.to_vec(), name, |kind, _| {
                assert_eq!(kind, ext.to_lowercase());
                Ok(book.clone())
            })
        };
        let strings = "xl/sharedStrings.xml";
        let read = part_text("xlsx", book.clone(), strings, never).unwrap();
        assert!(read.unwrap().contains("Đỏ"));
        let none = part_text("xlsx", book.clone(), "xl/none.xml", never);
        assert_eq!(none, Ok(None));
        assert!(part_text("xlsx", b"no package".to_vec(), strings, never).is_err());
        // An .xls is no package. An .xlsb is one, and its own parts need no conversion.
        let xls = sheet("XLS", b"compound file", strings).unwrap();
        assert!(xls.unwrap().contains("Đỏ"));
        let own = part_text("xlsb", book.clone(), strings, never).unwrap();
        assert!(own.unwrap().contains("Đỏ"));
        assert!(part_text("xlsb", book.clone(), "xl/none.xml", never).is_err());
        assert_eq!(sheet("xlsb", &book, "xl/none.xml"), Ok(None));
    }
}
