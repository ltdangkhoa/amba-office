//! The xlsx package skeleton shared by the converters of legacy formats (`xls`, `ods`): content
//! types, relationships and the zip. Each converter builds `workbook.xml`, `styles.xml`,
//! `sharedStrings.xml` and the worksheet parts itself.

use std::fmt::Write as _;
use std::io::Write as _;

pub(crate) const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(crate) const REL_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Parts beyond the skeleton (drawings, media): their files and the content-type entries that
/// go inside `<Types>`.
#[derive(Default)]
pub(crate) struct Extras {
    pub parts: Vec<(String, Vec<u8>)>,
    pub types: String,
}

/// The zip of a spreadsheet package from its parts: `sheets[i]` is `xl/worksheets/sheet{i+1}.xml`.
pub(crate) fn package(
    workbook_xml: &str,
    styles_xml: &str,
    shared_strings_xml: &str,
    sheets: &[String],
) -> zip::result::ZipResult<Vec<u8>> {
    package_with(
        workbook_xml,
        styles_xml,
        shared_strings_xml,
        sheets,
        &Extras::default(),
    )
}

/// [`package`] with extra parts.
pub(crate) fn package_with(
    workbook_xml: &str,
    styles_xml: &str,
    shared_strings_xml: &str,
    sheets: &[String],
    extras: &Extras,
) -> zip::result::ZipResult<Vec<u8>> {
    package_by(
        workbook_xml,
        styles_xml,
        shared_strings_xml,
        sheets,
        extras,
        zip::CompressionMethod::Deflated,
    )
}

/// [`package_with`] with its entries compressed by `method`: an in-memory twin that is read
/// back at once is stored, which skips the deflate and the inflate.
pub(crate) fn package_by(
    workbook_xml: &str,
    styles_xml: &str,
    shared_strings_xml: &str,
    sheets: &[String],
    extras: &Extras,
    method: zip::CompressionMethod,
) -> zip::result::ZipResult<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = crate::zip_write::options(method);
    let put = |zip: &mut zip::ZipWriter<_>, name: &str, body: &str| -> zip::result::ZipResult<()> {
        zip.start_file(name, opts)?;
        // In chunks, so a preview's deadline or cancel (`crate::preview`) stops a long part;
        // the deflate stream is the same as one write.
        for chunk in body.as_bytes().chunks(256 << 10) {
            if crate::preview::guard::expired() {
                return Err(std::io::Error::other(
                    "stopped: the preview deadline passed or it was cancelled",
                )
                .into());
            }
            zip.write_all(chunk)?;
        }
        Ok(())
    };
    put(
        &mut zip,
        "[Content_Types].xml",
        &content_types(sheets.len(), &extras.types),
    )?;
    put(
        &mut zip,
        "_rels/.rels",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    )?;
    put(&mut zip, "xl/workbook.xml", workbook_xml)?;
    put(
        &mut zip,
        "xl/_rels/workbook.xml.rels",
        &workbook_rels(sheets.len()),
    )?;
    put(&mut zip, "xl/styles.xml", styles_xml)?;
    put(&mut zip, "xl/sharedStrings.xml", shared_strings_xml)?;
    for (i, xml) in sheets.iter().enumerate() {
        put(&mut zip, &format!("xl/worksheets/sheet{}.xml", i + 1), xml)?;
    }
    for (name, data) in &extras.parts {
        zip.start_file(name, opts)?;
        zip.write_all(data)?;
    }
    Ok(zip.finish()?.into_inner())
}

fn content_types(sheets: usize, extra: &str) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
    );
    for i in 1..=sheets {
        let _ = write!(
            s,
            r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        );
    }
    s.push_str(extra);
    s.push_str("</Types>");
    s
}

fn workbook_rels(sheets: usize) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for i in 1..=sheets {
        let _ = write!(
            s,
            r#"<Relationship Id="rId{i}" Type="{REL_NS}/worksheet" Target="worksheets/sheet{i}.xml"/>"#
        );
    }
    let n = sheets + 1;
    let _ = write!(
        s,
        r#"<Relationship Id="rId{n}" Type="{REL_NS}/styles" Target="styles.xml"/>"#
    );
    let _ = write!(
        s,
        r#"<Relationship Id="rId{}" Type="{REL_NS}/sharedStrings" Target="sharedStrings.xml"/>"#,
        n + 1
    );
    s.push_str("</Relationships>");
    s
}

pub(crate) fn t_el(text: &str) -> String {
    let space = text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace);
    format!(
        "<t{}>{}</t>",
        if space {
            r#" xml:space="preserve""#
        } else {
            ""
        },
        esc(text)
    )
}

/// XML text and attribute escape. Control characters XML cannot carry, and a literal
/// `_xHHHH_`, are written as OOXML `_xHHHH_` escapes.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {
                let _ = write!(out, "_x{:04X}_", c as u32);
            }
            '_' if is_escape_at(&chars, i) => out.push_str("_x005F_"),
            c => out.push(c),
        }
    }
    out
}

fn is_escape_at(chars: &[char], i: usize) -> bool {
    chars.len() >= i + 7
        && chars[i + 1] == 'x'
        && chars[i + 2..i + 6].iter().all(|c| c.is_ascii_hexdigit())
        && chars[i + 6] == '_'
}
