//! Delimited files of the `x-csv-open` scenario: the same 12,000 made-up invoices with a comma
//! (UTF-8), a semicolon (UTF-8 with a BOM and CRLF, as Excel exports in a Vietnamese locale) and
//! a tab. Row 1 is the header; row 2 has a quoted field with the delimiter and quotes in it, row
//! 3 one with a line break, row 4 a code with leading zeros; only row 9,001 names Đà Nẵng.

use std::path::Path;

/// Data rows after the header.
pub const ROWS: u32 = 12_000;
/// 0-based row of the only cell with [`FAR_TEXT`].
pub const FAR_ROW: u32 = 9_000;
pub const FAR_TEXT: &str = "Chi nhánh Đà Nẵng";

fn text(delim: char, eol: &str) -> String {
    let mut out = ["Mã", "Khách hàng", "Số tiền", "Ghi chú"].join(&delim.to_string());
    out.push_str(eol);
    for i in 1..=ROWS {
        let (code, name, note) = match i {
            1 => ("HD-00001".to_string(), format!("\"Nguyễn Thị Ánh{delim} \"\"Đại Phát\"\"\""), "đã thu".to_string()),
            2 => ("HD-00002".into(), "Trần Văn Đức".into(), "\"dòng một\ndòng hai\"".into()),
            3 => ("007".into(), "Lê Thị Hường".into(), String::new()),
            FAR_ROW => (format!("HD-{i:05}"), FAR_TEXT.into(), "đã thu".into()),
            _ => (format!("HD-{i:05}"), format!("Khách hàng {i}"), "đã thu".into()),
        };
        let amount = i * 1_000;
        out.push_str(&format!("{code}{delim}{name}{delim}{amount}{delim}{note}{eol}"));
    }
    out
}

/// Windows-1258, where most Vietnamese letters are a letter and its tone: for `x-csv-edit`.
const OLD: &[u8] = b"Ma\xDE;Ti\xD2nh;S\xF4\xEC\r\n007;H\xE0 N\xF4\xF2i;1,5\r\n\
    008;\"\xD0\xE0 N\xE3\xDEng; Q1\";2,5\r\n009;Hu\xEA\xEC;3,5\r\n";

/// Writes the fixture of `kind`; `None` when the kind is not a `csv-` one.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let bytes = match kind {
        "csv-comma" => text(',', "\n").into_bytes(),
        "csv-semicolon" => [b"\xEF\xBB\xBF".as_slice(), text(';', "\r\n").as_bytes()].concat(),
        "csv-tab" => text('\t', "\n").into_bytes(),
        "csv-old" => OLD.to_vec(),
        _ => return None,
    };
    Some((|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    })())
}
