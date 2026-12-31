//! A delimited file as a new OpenDocument spreadsheet.

use std::fmt::Write as _;
use std::io::Write as _;

use zip::CompressionMethod;

use super::typed::{DateOrder, TypedValue};
use super::view::{DelimitedView, SHEET_NAME};
use crate::ods::date_text;
use crate::xlsx::sheets::{clean_sheet_name, validate_sheet_name};
use crate::xlsx::EResult;

const MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";
const NAMESPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0""#;
/// The parts that every file has alike: no styles of its own, and the list of parts.
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" office:version="1.3"><office:styles><style:style style:name="Default" style:family="table-cell"/></office:styles></office:document-styles>"#;
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;

/// A delimited file as a new `.ods` file with one sheet, for a person who wants formulas, formats or
/// more sheets and works with OpenDocument. The values are those of [`super::to_xlsx`]: every field is
/// text, unless the view has [`super::Typing`]. Dates are shown in the order of days and months of the
/// typing. The automatic column widths of the view are kept. `name` is the sheet's, `None` for
/// [`SHEET_NAME`]; the error of a name that a workbook does not take says why. Honours a preview's
/// deadline and cancel token when called inside one.
///
/// ```
/// use amba_office::delimited::{to_ods, DelimitedView, ViewOptions};
///
/// let view = DelimitedView::open(b"Name,Amount\nAn,1.50\n".to_vec(), &ViewOptions::default());
/// let ods = to_ods(&view, Some("Sales")).unwrap();
/// let book = amba_office::ods::to_xlsx(&ods).unwrap();
/// let book = amba_office::xlsx::view::ViewWorkbook::from_bytes(book).unwrap();
/// assert_eq!(book.sheets()[0].name, "Sales");
/// ```
pub fn to_ods(view: &DelimitedView, name: Option<&str>) -> EResult<Vec<u8>> {
    let name = clean_sheet_name(name.unwrap_or(SHEET_NAME));
    validate_sheet_name(&name)?;
    let content = content(view, &name)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // The type comes first and as it is: that is how a file of this kind is known.
    let parts = [
        ("mimetype", MIME, CompressionMethod::Stored),
        ("content.xml", &content, CompressionMethod::Deflated),
        ("styles.xml", STYLES, CompressionMethod::Deflated),
        (
            "META-INF/manifest.xml",
            MANIFEST,
            CompressionMethod::Deflated,
        ),
    ];
    for (part, text, method) in parts {
        // A sheet of a million rows is over 4 GB sooner than its file.
        let options = crate::zip_write::options(method).large_file(text.len() > 0xFFFF_FFFF);
        zip.start_file(part, options).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    let done = zip.finish().map_err(|e| e.to_string())?;
    Ok(done.into_inner())
}

/// `content.xml`: the styles of columns, percentages and dates, and the sheet.
fn content(view: &DelimitedView, name: &str) -> EResult<String> {
    let layout = view.layout();
    let mut s = String::with_capacity(view.text().len() * 3 + 4096);
    let _ = write!(
        s,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {NAMESPACES} office:version="1.3"><office:automatic-styles>"#
    );
    for (i, run) in layout.cols.iter().enumerate() {
        // Characters of the default font, as the columns of a workbook are measured.
        let pt = (run.size * 7.0 + 5.0) * 0.75;
        let _ = write!(
            s,
            r#"<style:style style:name="co{i}" style:family="table-column"><style:table-column-properties style:column-width="{pt:.2}pt"/></style:style>"#
        );
    }
    let day = r#"<number:day number:style="long"/>"#;
    let month = r#"<number:month number:style="long"/>"#;
    let year = r#"<number:year number:style="long"/>"#;
    let part = |sign: &str| format!("<number:text>{sign}</number:text>");
    let date = match view.typing().map(|t| t.dates) {
        Some(DateOrder::Dmy) => [day, &part("/"), month, &part("/"), year].concat(),
        Some(DateOrder::Mdy) => [month, &part("/"), day, &part("/"), year].concat(),
        _ => [year, &part("-"), month, &part("-"), day].concat(),
    };
    for (style, places) in [("p0", 0), ("p2", 2)] {
        let _ = write!(
            s,
            r#"<number:percentage-style style:name="n{style}"><number:number number:decimal-places="{places}" number:min-decimal-places="{places}" number:min-integer-digits="1"/><number:text>%</number:text></number:percentage-style>"#
        );
    }
    let _ = write!(
        s,
        r#"<number:date-style style:name="nd">{date}</number:date-style>"#
    );
    for style in ["p0", "p2", "d"] {
        let _ = write!(
            s,
            r#"<style:style style:name="{style}" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="n{style}"/>"#
        );
    }
    s.push_str(
        "</office:automatic-styles><office:body><office:spreadsheet><table:table table:name=\"",
    );
    escape(&mut s, name);
    s.push_str("\">");
    let mut next = 0;
    for (i, run) in layout.cols.iter().enumerate() {
        columns(&mut s, run.first - next, None);
        columns(&mut s, run.last - run.first + 1, Some(i));
        next = run.last + 1;
    }
    let all = view.col_count().max(1);
    columns(&mut s, all.saturating_sub(next), None);
    // The first row that is not written yet.
    let mut at = 0;
    for (i, (row, rec)) in view.rows(0..view.row_count()).enumerate() {
        if crate::preview::guard::expired_every(i, 1024) {
            return Err("stopped: the preview deadline passed or it was cancelled".into());
        }
        if rec.iter().all(String::is_empty) {
            continue;
        }
        empty_rows(&mut s, row - at);
        s.push_str("<table:table-row>");
        let mut blank = 0;
        for field in &rec {
            if field.is_empty() {
                blank += 1;
                continue;
            }
            match blank {
                0 => {}
                1 => s.push_str("<table:table-cell/>"),
                n => {
                    let _ = write!(
                        s,
                        r#"<table:table-cell table:number-columns-repeated="{n}"/>"#
                    );
                }
            }
            blank = 0;
            cell(&mut s, view, field);
        }
        s.push_str("</table:table-row>");
        at = row + 1;
    }
    if at == 0 {
        empty_rows(&mut s, 1);
    }
    s.push_str("</table:table></office:spreadsheet></office:body></office:document-content>");
    Ok(s)
}

fn columns(s: &mut String, count: u32, style: Option<usize>) {
    if count == 0 {
        return;
    }
    s.push_str("<table:table-column");
    if let Some(i) = style {
        let _ = write!(s, r#" table:style-name="co{i}""#);
    }
    if count > 1 {
        let _ = write!(s, r#" table:number-columns-repeated="{count}""#);
    }
    s.push_str("/>");
}

fn empty_rows(s: &mut String, count: u32) {
    match count {
        0 => {}
        1 => s.push_str("<table:table-row><table:table-cell/></table:table-row>"),
        n => {
            let _ = write!(
                s,
                r#"<table:table-row table:number-rows-repeated="{n}"><table:table-cell/></table:table-row>"#
            );
        }
    }
}

fn cell(s: &mut String, view: &DelimitedView, field: &str) {
    let typed = match view.value_of(field) {
        TypedValue::Number(n) => format!(r#" office:value-type="float" office:value="{n}""#),
        TypedValue::Percent(n) => {
            let whole = ((n * 100.0).round() - n * 100.0).abs() < 1e-9;
            let style = if whole { "p0" } else { "p2" };
            format!(
                r#" table:style-name="{style}" office:value-type="percentage" office:value="{n}""#
            )
        }
        TypedValue::Date(n) => match date_text(n, false) {
            Some(d) => {
                format!(r#" table:style-name="d" office:value-type="date" office:date-value="{d}""#)
            }
            None => String::new(),
        },
        TypedValue::Bool(b) => {
            format!(r#" office:value-type="boolean" office:boolean-value="{b}""#)
        }
        _ => String::new(),
    };
    s.push_str("<table:table-cell");
    match typed.as_str() {
        "" => s.push_str(r#" office:value-type="string""#),
        typed => s.push_str(typed),
    }
    s.push('>');
    for line in field.split('\n') {
        s.push_str("<text:p>");
        paragraph(s, line.trim_end_matches('\r'));
        s.push_str("</text:p>");
    }
    s.push_str("</table:table-cell>");
}

/// The text of one line. A reader takes several spaces for one, and those at an end for none, so
/// they are written as elements.
fn paragraph(s: &mut String, line: &str) {
    let mut rest = line;
    let mut start = true;
    while let Some(i) = rest.find([' ', '\t']) {
        escape(s, &rest[..i]);
        start &= i == 0;
        let tail = &rest[i..];
        if let Some(after) = tail.strip_prefix('\t') {
            s.push_str("<text:tab/>");
            rest = after;
            start = true;
            continue;
        }
        let run = tail.len() - tail.trim_start_matches(' ').len();
        let after = &tail[run..];
        if run == 1 && !start && !after.is_empty() {
            s.push(' ');
        } else {
            let _ = write!(s, r#"<text:s text:c="{run}"/>"#);
        }
        start = false;
        rest = after;
    }
    escape(s, rest);
}

/// Character data; what XML cannot carry is left out, as in every edit of such a file.
fn escape(s: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            c if (c as u32) < 0x20 || !crate::xml_chars::allowed(c) => {}
            c => s.push(c),
        }
    }
}
