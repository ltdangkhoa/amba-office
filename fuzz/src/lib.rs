//! Fuzz harnesses for `amba-office`, shared by the `cargo fuzz` targets in `fuzz_targets/` and
//! by the crate's `tests/fuzz_seeds.rs`, which runs every harness over the seed corpus on
//! stable Rust so the harnesses keep compiling and the seeds keep passing without nightly.
//!
//! Each harness takes arbitrary bytes and must never panic, abort or allocate without bound:
//! errors are the expected outcome for malformed or hostile files.
//!
//! - [`package`]: bytes as a whole package (zip reader, OPC part store, the xlsx, docx and
//!   pptx openers and inspectors, and the streaming xlsx view reader).
//! - [`xml_part`]: the first byte picks one XML part of a small valid package, the rest
//!   replaces that part, and the package is opened as in [`package`]. This reaches the XML
//!   parsers without the fuzzer first having to discover the zip format.
//! - [`numfmt`]: a number-format code and a value, formatted in every locale.
//! - [`delimited`]: two bytes that choose how, then a CSV or TSV file: it is shown, one cell is
//!   written, and rows and columns come and go. The other cells must stay.
//! - [`cfb_read`]: bytes as a compound file: open, read every stream, validate, read the
//!   summary information.
//! - [`cfb_roundtrip`]: a file that opens is written again and must read back equal.
//! - [`odraw_read`]: bytes as OfficeArt records: every drawing's shapes as DrawingML, every
//!   BLIP store's pictures.
//! - [`ppt_read`]: bytes as a PowerPoint 97-2003 file; a deck that converts must open.
//! - [`xlsb_convert`]: bytes as an Excel binary workbook (and as one BIFF12 part); a
//!   workbook that converts must open as xlsx.
//! - [`preview_thumbnail`] and [`preview_pdf`]: bytes through `preview::Document::open`, then
//!   `info`, a 256 px thumbnail and page 1 through `render_page`, or the PDF of the first two
//!   pages, with a short deadline. The crate's
//!   `preview::tests_broken` runs the same calls over mutated seeds on stable.

use std::io::{Cursor, Write};

use amba_office::cfb;
use amba_office::delimited::{
    DelimitedDoc, DelimitedView, EditError, TextEncoding, ViewOptions, MAX_FIELD_BYTES,
};
use amba_office::docx::Document;
use amba_office::numfmt::{self, FormatOptions, Locale, NumFormat, Value};
use amba_office::opc::{Parts, CONTENT_TYPES};
use amba_office::pptx::Deck;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use amba_office::xlsx::Workbook;

/// Caps on the work one input may cause, so a single input stays fast enough for a fuzzer.
const MAX_SHEETS: usize = 4;
const MAX_ROWS: u32 = 256;
const MAX_COLS: u32 = 64;
const MAX_CELLS: usize = 4096;

/// Opens `data` as a package with every reader the crate has. Errors are ignored.
pub fn package(data: &[u8]) {
    if let Ok(mut parts) = Parts::open(data.to_vec()) {
        let _ = parts.doc(CONTENT_TYPES);
        let _ = parts.doc("_rels/.rels");
    }
    if let Ok(mut wb) = Workbook::open(data.to_vec()) {
        let _ = wb.inspect(None);
    }
    if let Ok(mut doc) = Document::open(data.to_vec()) {
        let _ = doc.inspect(0, 64);
    }
    if let Ok(mut deck) = Deck::open(data.to_vec()) {
        let _ = deck.inspect(None);
    }
    view(data);
}

/// The streaming xlsx view reader: workbook, styles and a bounded window of every sheet,
/// each cell formatted through the style table.
fn view(data: &[u8]) {
    let Ok(wb) = ViewWorkbook::from_bytes(data.to_vec()) else {
        return;
    };
    let styles = wb.style_table(Locale::EnUs).ok();
    for i in 0..wb.sheets().len().min(MAX_SHEETS) {
        let Ok(sheet) = wb.sheet_at(i) else {
            continue;
        };
        let _ = (sheet.used_range(), sheet.merges().len(), sheet.frozen());
        for cell in sheet.cells_in(0..MAX_ROWS, 0..MAX_COLS).take(MAX_CELLS) {
            let value = match cell.value {
                CellValue::Empty => Value::Empty,
                CellValue::Number(n) => Value::Number(n),
                CellValue::Text(t) => Value::Text(t),
                CellValue::Bool(b) => Value::Bool(b),
                CellValue::Error(e) => Value::Error(e),
            };
            if let Some(styles) = &styles {
                let _ = styles.format_cell(cell.style, value);
            }
        }
    }
}

/// Which package an XML part belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Xlsx,
    Docx,
    Pptx,
}

/// The parts [`xml_part`] can replace, indexed by the input's first byte (modulo the length).
pub const XML_PARTS: &[(Kind, &str)] = &[
    (Kind::Xlsx, "[Content_Types].xml"),
    (Kind::Xlsx, "_rels/.rels"),
    (Kind::Xlsx, "xl/workbook.xml"),
    (Kind::Xlsx, "xl/_rels/workbook.xml.rels"),
    (Kind::Xlsx, "xl/worksheets/sheet1.xml"),
    (Kind::Xlsx, "xl/sharedStrings.xml"),
    (Kind::Xlsx, "xl/styles.xml"),
    (Kind::Docx, "word/document.xml"),
    (Kind::Docx, "word/styles.xml"),
    (Kind::Docx, "word/_rels/document.xml.rels"),
    (Kind::Pptx, "ppt/presentation.xml"),
    (Kind::Pptx, "ppt/_rels/presentation.xml.rels"),
    (Kind::Pptx, "ppt/slides/slide1.xml"),
    (Kind::Pptx, "ppt/slideLayouts/slideLayout1.xml"),
    (Kind::Pptx, "ppt/slideMasters/slideMaster1.xml"),
];

/// Replaces one XML part of a small valid package with `data[1..]` and opens the package.
pub fn xml_part(data: &[u8]) {
    let Some((&pick, body)) = data.split_first() else {
        return;
    };
    let (kind, name) = XML_PARTS[usize::from(pick) % XML_PARTS.len()];
    let parts: Vec<(&str, &[u8])> = skeleton(kind)
        .iter()
        .map(|&(n, xml)| (n, if n == name { body } else { xml.as_bytes() }))
        .collect();
    package(&zip(&parts));
}

/// Formats a value with a number-format code. Layout: 8 bytes little-endian `f64`, one flag
/// byte (bit 0: 1904 date system, bit 1: format as text, bit 2: as a boolean), then the code as
/// UTF-8 (lossy). Shorter inputs are padded with zeros.
pub fn numfmt(data: &[u8]) {
    let mut head = [0u8; 9];
    let n = data.len().min(head.len());
    head[..n].copy_from_slice(&data[..n]);
    let number = f64::from_le_bytes(head[..8].try_into().expect("8 bytes"));
    let flags = head[8];
    let code = String::from_utf8_lossy(data.get(9..).unwrap_or_default());

    let format = NumFormat::parse(&code);
    let _ = format.is_date_time();
    let value = if flags & 2 != 0 {
        Value::Text(&code)
    } else if flags & 4 != 0 {
        Value::Bool(number.is_sign_negative())
    } else {
        Value::Number(number)
    };
    for locale in [Locale::EnUs, Locale::ViVn] {
        let opts = FormatOptions {
            date1904: flags & 1 != 0,
            locale,
        };
        let _ = format.format(value, &opts);
        let _ = numfmt::format(Value::Number(number), &code, &opts);
        let _ = numfmt::builtin_code(u32::from(flags), locale);
    }
}

/// Opens `data` as a compound file, reads every stream and validates it. Errors are ignored.
pub fn cfb_read(data: &[u8]) {
    let _ = cfb::validate(data);
    let Ok(file) = cfb::Compound::open(data, &cfb::Limits::default()) else {
        return;
    };
    for e in file.entries() {
        if e.kind == cfb::Kind::Stream {
            if let Ok(bytes) = file.stream(&e.path) {
                let _ = cfb::propset::read_summary(&bytes);
            }
        }
    }
}

/// A compound file that opens is copied through the writer; the copy must be valid and hold
/// the same streams.
pub fn cfb_roundtrip(data: &[u8]) {
    let Ok(file) = cfb::Compound::open(data, &cfb::Limits::default()) else {
        return;
    };
    let Ok(writer) = cfb::Writer::copy_of(&file) else {
        return;
    };
    let Ok(copy) = writer.finish() else { return };
    let again = cfb::Compound::open(&copy, &cfb::Limits::default()).expect("our output opens");
    assert!(cfb::validate(&copy).ok(), "our output validates");
    for e in file.entries() {
        if e.kind == cfb::Kind::Stream {
            assert_eq!(file.stream(&e.path).ok(), again.stream(&e.path).ok());
        }
    }
}

/// Seeds for the compound file harnesses: a stream in the mini stream and one in the FAT,
/// nested storages, and an empty file.
pub fn cfb_seeds() -> Vec<Vec<u8>> {
    let mut nested = cfb::Writer::new();
    nested.storage("Dir/Sub");
    nested.stream("Dir/Sub/leaf", vec![7; 100]);
    nested.stream("\u{5}SummaryInformation", b"x".to_vec());
    vec![
        cfb::Writer::new().finish().unwrap_or_default(),
        cfb::Writer::new()
            .stream("Workbook", (0..5000u32).map(|i| i as u8).collect())
            .stream("Tiny", vec![1, 2, 3])
            .finish()
            .unwrap_or_default(),
        nested.finish().unwrap_or_default(),
    ]
    .into_iter()
    .chain(damaged_cfb_seeds())
    .collect()
}

/// Damaged compound files the lenient reader repairs (BIN24): a stream whose size and last
/// chain link point past the end of the file, and a truncated file whose FAT is gone.
fn damaged_cfb_seeds() -> Vec<Vec<u8>> {
    let Ok(sound) = cfb::Writer::new()
        .stream("Workbook", (0..4096u32).map(|i| (i * 7) as u8).collect())
        .finish()
    else {
        return Vec::new();
    };
    let word = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let put = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    // Entry 1 ("Workbook") in the first directory sector; the FAT is one sector.
    let entry = 512 * (word(&sound, 0x30) as usize + 1) + 128;
    let fat = 512 * (word(&sound, 0x4C) as usize + 1);
    let last = word(&sound, entry + 116) as usize + 4096 / 512 - 1;
    let mut overrun = sound.clone();
    put(&mut overrun, entry + 120, 0x0010_0000);
    put(&mut overrun, fat + 4 * last, 0x0FFF);
    // Header and directory only (the seed corpus is capped at 64 KB).
    let truncated = sound[..512 * 2].to_vec();
    vec![overrun, truncated]
}

/// Converts `data` as a Word 97-2003 document; a document that converts must give a docx
/// that opens.
pub fn doc_read(data: &[u8]) {
    if let Ok(c) = amba_office::doc::convert(data) {
        Document::open(c.docx).expect("our docx opens");
    }
}

/// Seed for the `.doc` harness: the synthetic fast-saved sample (styles, a table with a merged
/// cell, two lists, a field and two sections). Test builds only (the writer is test-support).
#[cfg(debug_assertions)]
pub fn doc_seeds() -> Vec<Vec<u8>> {
    use amba_office::doc::test_writer::{sample, Pieces};
    vec![sample(Pieces::Complex)]
}

/// A stored (uncompressed) zip with a fixed timestamp, so the same parts give the same bytes.
pub fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
        .system(zip::System::Unix);
    for (name, bytes) in parts {
        w.start_file(*name, opts).expect("zip entry");
        w.write_all(bytes).expect("zip write");
    }
    w.finish().expect("zip finish").into_inner()
}

/// The skeleton package of `kind`, part by part.
pub fn skeleton(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Xlsx => XLSX,
        Kind::Docx => DOCX,
        Kind::Pptx => PPTX,
    }
}

/// The skeleton package of `kind` as zip bytes.
pub fn skeleton_zip(kind: Kind) -> Vec<u8> {
    let parts: Vec<(&str, &[u8])> = skeleton(kind)
        .iter()
        .map(|&(n, x)| (n, x.as_bytes()))
        .collect();
    zip(&parts)
}

/// Seeds for [`numfmt`]: (value, flags, code).
pub const NUMFMT_SEEDS: &[(f64, u8, &str)] = &[
    (1234.5678, 0, "General"),
    (-1234.5, 0, "#,##0.00;[Red](#,##0.00)"),
    (0.256, 0, "0.0%"),
    (12345678.9, 0, "0.00E+00"),
    (3.375, 0, "# ??/??"),
    (45678.75, 0, "yyyy-mm-dd hh:mm:ss"),
    (45678.75, 1, "dddd, d mmmm yyyy"),
    (1.5, 0, "[h]:mm:ss.00"),
    (45678.25, 0, "m/d/yy h:mm AM/PM"),
    (-5.0, 0, "_(* #,##0_);_(* (#,##0);_(* \"-\"??_);_(@_)"),
    (1500000.0, 0, "#,##0 \"₫\";-#,##0 \"₫\""),
    (150.0, 0, "[>=100][Blue]0;[<0][Red]-0;0.0"),
    (42.0, 0, "[$-42A]dddd dd/mm/yyyy"),
    (0.0, 2, "@\" (text)\""),
    (1.0, 4, "\"yes\";\"yes\";\"no\""),
    (12.0, 0, "0*-"),
    (7.0, 0, "[DBNum1][$-804]General"),
    (f64::NAN, 0, "0.00"),
    (-1.0, 0, "yyyy-mm-dd"),
];

/// Shows and edits a delimited file. Layout: a byte of choices (bits 0 and 1: the name and the
/// delimiter, bit 2: spaces are kept, bit 3: a tab in the new text, bits 4 to 7: the encoding),
/// a byte for the edited cell (4 bits each), then the file.
///
/// What a viewer shows is what the editor holds; a file without a change is written as it was; a
/// written cell reads back as typed, and the cells around it as before.
pub fn delimited(data: &[u8]) {
    let (Some(&how), Some(&at)) = (data.first(), data.get(1)) else {
        return;
    };
    let file = &data[2..];
    let mut opts = ViewOptions::named(if how & 1 == 0 { "a.csv" } else { "a.tsv" })
        .with_keep_spaces(how & 4 != 0);
    if how & 2 != 0 {
        opts = opts.with_delimiter(';');
    }
    if let Some(encoding) = TextEncoding::ALL.get(usize::from(how >> 4)) {
        opts = opts.with_encoding(*encoding);
    }
    let view = DelimitedView::open(file.to_vec(), &opts);
    let _ = view.layout();
    let _ = view.tile(0..MAX_ROWS, 0..MAX_COLS);
    let mut doc = DelimitedDoc::open(file.to_vec(), &opts);
    let (rows, cols) = (view.row_count().min(24), view.col_count().min(24));
    assert_eq!(view.delimiter(), doc.delimiter(), "the delimiter");
    let cells = |doc: &DelimitedDoc| -> Vec<Vec<String>> {
        (0..rows)
            .map(|r| {
                (0..cols)
                    .map(|c| doc.cell(r, c).unwrap_or_default())
                    .collect()
            })
            .collect()
    };
    let before = cells(&doc);
    for (r, row) in before.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            let shown = view.cell(r as u32, c as u32).unwrap_or_default();
            assert!(
                shown == *text || text.len() > MAX_FIELD_BYTES,
                "row {r}, column {c}: {shown:?} is shown, {text:?} is held"
            );
        }
    }
    let wide = matches!(
        doc.encoding(),
        TextEncoding::Utf16Le | TextEncoding::Utf16Be
    );
    // UTF-16 with half a character in it cannot be written as it was.
    if !wide {
        assert_eq!(doc.save().expect("no change"), file, "unchanged");
    }

    let typed = if how & 8 == 0 { "x;\"1\",\n2" } else { "a\tb" };
    let (row, col) = (u32::from(at >> 4), u32::from(at & 15));
    match doc.set_cell(row, col, typed) {
        Ok(()) => {}
        Err(EditError::TooLong) => return,
        Err(e) => panic!("cell {row}, {col}: {e}"),
    }
    let saved = match doc.save() {
        Ok(saved) => saved,
        // Half a character, which the delimiter behind it would complete.
        Err(EditError::Unencodable { ch: '\u{FFFD}', .. }) => return,
        Err(e) => panic!("plain letters: {e}"),
    };
    let again = ViewOptions::named("a.csv")
        .with_keep_spaces(how & 4 != 0)
        .with_encoding(doc.encoding())
        .with_delimiter(doc.delimiter());
    let read = DelimitedDoc::open(saved, &again);
    assert_eq!(
        read.cell(row, col).as_deref(),
        Some(typed),
        "the typed cell"
    );
    for (r, (was, is)) in before.iter().zip(cells(&read)).enumerate() {
        for (c, (was, is)) in was.iter().zip(is).enumerate() {
            assert!(
                *was == is || (r, c) == (row as usize, col as usize),
                "row {r}, column {c}: {was:?} became {is:?}"
            );
        }
    }

    // Rows and columns that come and go leave the text.
    let held = cells(&doc);
    let there = row.min(doc.row_count());
    doc.insert_rows(there, 2).expect("rows");
    doc.delete_rows(there, 2).expect("rows");
    doc.insert_cols(col, 1).expect("a column");
    doc.delete_cols(col, 1).expect("a column");
    assert_eq!(cells(&doc), held, "inserted and deleted");
    let _ = doc.save();
}

/// Files for [`delimited`], with its two bytes in front.
pub fn delimited_seeds() -> Vec<Vec<u8>> {
    let files: [(u8, u8, &[u8]); 11] = [
        (0xF0, 0x11, b"a,b\r\n\"1,5\",\"x \"\"y\"\"\"\r\n"),
        (0xF2, 0x21, b"\xEF\xBB\xBFa;b\n007;1,5\n\n;\n"),
        (0xF1, 0x00, b"a\t\"two\nlines\"\tc\rd\re"),
        (0xF4, 0x35, b" a , \"b\" ,5\" pipe,c\"d\n"),
        (0xF0, 0x12, b"sep=|\r\na|b\r\n1|2"),
        (0x3A, 0x01, b"H\xE0 N\xF4\xF2i;1\r\n\xD0\xE3\xDE;2\r\n"),
        (0x50, 0x10, b"\x93\xFA\x96\x7B,\x83\x5C\n"),
        (0xF0, 0x01, b"\xFF\xFEa\0;\0b\0\n\0\xAC\x20\n\0"),
        (0xF0, 0x7F, b"\"never closed,1\n2,3\n"),
        (0x70, 0x02, b"\x81\x30\x81\x30,\xC4\xE3\n"),
        (0xF0, 0x12, b"sep=;"),
    ];
    files
        .iter()
        .map(|(how, at, file)| [&[*how, *at], *file].concat())
        .collect()
}

/// The bytes [`numfmt`] reads for one seed.
pub fn numfmt_input(value: f64, flags: u8, code: &str) -> Vec<u8> {
    let mut v = value.to_le_bytes().to_vec();
    v.push(flags);
    v.extend_from_slice(code.as_bytes());
    v
}

const CT_XLSX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"##;

const RELS_XLSX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"##;

const WORKBOOK: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><workbookPr/><bookViews><workbookView activeTab="0"/></bookViews><sheets><sheet name="Doanh thu" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="Total">'Doanh thu'!$B$4</definedName></definedNames></workbook>"##;

const WORKBOOK_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"##;

const SHEET: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><dimension ref="A1:C4"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" state="frozen"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="24" customWidth="1"/><col min="3" max="3" hidden="1"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="inlineStr"><is><t>Ghi chú</t></is></c></row><row r="2" ht="20" customHeight="1"><c r="A2" t="b"><v>1</v></c><c r="B2" s="1"><v>1234567.891</v></c><c r="C2" t="e"><v>#DIV/0!</v></c></row><row r="3"><c r="A3" s="2"><v>45678.5</v></c><c r="B3" s="1"><v>-42</v></c></row><row r="4"><c r="B4" s="1"><f>SUM(B2:B3)</f><v>1234525.891</v></c><c r="C4" t="str"><f>"x"&amp;A1</f><v>xHàng</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A4:A5"/></mergeCells></worksheet>"##;

const SST: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2"><si><t>Hàng</t></si><si><r><rPr><b/></rPr><t xml:space="preserve">Số </t></r><r><t>tiền</t></r></si></sst>"##;

const STYLES_XLSX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00 &quot;₫&quot;;[Red]-#,##0.00 &quot;₫&quot;"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="12"/><color rgb="FF1F4E79"/><name val="Cambria"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor theme="4" tint="0.4"/></patternFill></fill></fills><borders count="2"><border/><border><left style="thin"><color auto="1"/></left><bottom style="double"><color indexed="10"/></bottom></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="164" fontId="1" fillId="2" borderId="1" xfId="0" applyNumberFormat="1"><alignment horizontal="right" wrapText="1"/></xf><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><dxfs count="1"><dxf><font><color rgb="FFFF0000"/></font></dxf></dxfs></styleSheet>"##;

const XLSX: &[(&str, &str)] = &[
    ("[Content_Types].xml", CT_XLSX),
    ("_rels/.rels", RELS_XLSX),
    ("xl/workbook.xml", WORKBOOK),
    ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS),
    ("xl/worksheets/sheet1.xml", SHEET),
    ("xl/sharedStrings.xml", SST),
    ("xl/styles.xml", STYLES_XLSX),
];

const CT_DOCX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"##;

const RELS_DOCX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"##;

const DOCUMENT: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Báo cáo quý</w:t></w:r></w:p><w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Doanh thu </w:t></w:r><w:r><w:t>tăng 12%.</w:t></w:r><w:ins w:id="1" w:author="A"><w:r><w:t>Thêm.</w:t></w:r></w:ins></w:p><w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:gridSpan w:val="1"/></w:tcPr><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"##;

const STYLES_DOCX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style></w:styles>"##;

const DOCUMENT_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"##;

const DOCX: &[(&str, &str)] = &[
    ("[Content_Types].xml", CT_DOCX),
    ("_rels/.rels", RELS_DOCX),
    ("word/document.xml", DOCUMENT),
    ("word/styles.xml", STYLES_DOCX),
    ("word/_rels/document.xml.rels", DOCUMENT_RELS),
];

const CT_PPTX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/></Types>"##;

const RELS_PPTX: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"##;

const PRESENTATION: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"##;

const PRESENTATION_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"##;

const SLIDE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="838200" y="365125"/><a:ext cx="10515600" cy="1325563"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="vi-VN" b="1"/><a:t>Kế hoạch 2027</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"##;

const SLIDE_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"##;

const LAYOUT: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="title"><p:cSld name="Title Slide"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sldLayout>"##;

const LAYOUT_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"##;

const MASTER: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"##;

const MASTER_RELS: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"##;

const PPTX: &[(&str, &str)] = &[
    ("[Content_Types].xml", CT_PPTX),
    ("_rels/.rels", RELS_PPTX),
    ("ppt/presentation.xml", PRESENTATION),
    ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
    ("ppt/slides/slide1.xml", SLIDE),
    ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
    ("ppt/slideLayouts/slideLayout1.xml", LAYOUT),
    ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", LAYOUT_RELS),
    ("ppt/slideMasters/slideMaster1.xml", MASTER),
    ("ppt/slideMasters/_rels/slideMaster1.xml.rels", MASTER_RELS),
];

/// Parses `data` as OfficeArt records (or, when it is a compound file, its `PowerPoint Document`
/// stream, so the `ppt_read` seed also seeds this target); every drawing is read and written as
/// DrawingML, every BLIP store's pictures are decoded (with the records as the delay stream).
pub fn odraw_read(data: &[u8]) {
    use amba_office::odraw::{records, to_dml, BlipStore, Drawing, Limits, Shape};
    fn shapes(s: &Shape<'_>) {
        let _ = to_dml::sp_pr(s, [0, 0, 100, 100], &|_| None, s.pib().is_some());
        let _ = to_dml::body_pr(&s.props);
        s.children.iter().for_each(shapes);
    }
    let limits = Limits::default();
    let stream = cfb::Compound::open(data, &cfb::Limits::default())
        .ok()
        .and_then(|file| file.stream("PowerPoint Document").ok());
    let data = stream.as_deref().unwrap_or(data);
    let Ok(tree) = records::parse(data, 0, &limits) else {
        return;
    };
    let mut stack: Vec<&records::Record<'_>> = tree.iter().collect();
    while let Some(r) = stack.pop() {
        match r.rec_type {
            records::types::DG_CONTAINER => Drawing::read(r).shapes().for_each(shapes),
            records::types::DGG_CONTAINER | records::types::BSTORE_CONTAINER => {
                let store = BlipStore::read(r);
                for pib in 1..=store.entries.len().min(16) as u32 {
                    let _ = store.picture(pib, Some(data), &limits);
                }
            }
            _ => {}
        }
        stack.extend(r.children.iter());
    }
}

/// Converts `data` as a PowerPoint 97-2003 presentation; a deck that converts must give a
/// pptx that opens.
pub fn ppt_read(data: &[u8]) {
    if let Ok(c) = amba_office::ppt::convert(data) {
        Deck::open(c.pptx).expect("our pptx opens");
    }
}

/// Seeds for the `.ppt` harness: the synthetic three-slide deck (the incremental
/// variant stays out to keep the corpus small). Test builds only (the writer is test-support).
#[cfg(debug_assertions)]
pub fn ppt_seeds() -> Vec<Vec<u8>> {
    use amba_office::ppt::test_writer::sample;
    vec![sample(false)]
}

/// Plays `data` as a WMF or EMF (no fonts, so text records are skipped); the check and the
/// player must agree, never panic, and give a list that validates.
pub fn metafile(data: &[u8]) {
    use amba_office::metafile::{check, render, Limits};
    let limits = Limits::default();
    let fonts = amba_office::text::FontLibrary::new();
    let checked = check(data, &limits);
    if let Ok(r) = render(data, &fonts, &limits) {
        r.list.validate().expect("a drawn metafile is a valid list");
        assert!(checked.is_ok(), "drawn but refused by the check");
    }
}

/// Seeds for the `metafile` harness: a chart preview EMF and a logo WMF. Test builds only.
#[cfg(debug_assertions)]
pub fn metafile_seeds() -> Vec<Vec<u8>> {
    use amba_office::metafile::writer::{chart_emf, logo_wmf};
    vec![chart_emf(), logo_wmf()]
}

/// Password of the files in `src/encrypted/vectors`.
const ENCRYPTED_PASSWORD: &str = "Mật khẩu 12";
const ENCRYPTED_AGILE: &[u8] = include_bytes!("../../src/encrypted/vectors/agile_sha1.bin");
const ENCRYPTED_STANDARD: &[u8] = include_bytes!("../../src/encrypted/vectors/standard_128.bin");

/// The two streams of such a file.
fn encrypted_streams(vector: &[u8]) -> (&[u8], &[u8]) {
    let (n, rest) = vector.split_first_chunk::<4>().expect("a length");
    rest.split_at(u32::from_le_bytes(*n) as usize)
}

fn encrypted_file(info: &[u8], package: &[u8]) -> Vec<u8> {
    let mut w = amba_office::cfb::Writer::new();
    w.stream("EncryptionInfo", info.to_vec());
    w.stream("EncryptedPackage", package.to_vec());
    w.finish().expect("a compound file")
}

/// Opens `data` as a password-protected package, as the header of one, as the content of one
/// without a checksum, and written over a part of a good header and of a good content. What opens,
/// opens again with the key and is no larger than the file.
pub fn encrypted(data: &[u8]) {
    use amba_office::encrypted::{header_id, relock, unlock, unlock_with, Limits};
    // Few rounds, so that an input takes no time.
    let limits = Limits::default().with_max_spin_count(2_000);
    let open = |file: &[u8]| {
        let Ok(open) = unlock(file, ENCRYPTED_PASSWORD, &limits) else {
            return;
        };
        assert!(open.package.len() < file.len(), "no larger than the file");
        assert_eq!(header_id(file, &limits), Ok(open.key.header_id()));
        let again = unlock_with(file, &open.key, &limits);
        assert_eq!(again.as_ref(), Ok(&open.package), "the key opens it");
        // A save opens again, or is refused.
        if let Ok(saved) = relock(&open.package, file, &open.key, &limits) {
            let saved = unlock_with(&saved, &open.key, &limits);
            assert_eq!(saved.as_ref(), Ok(&open.package), "a save opens");
        }
    };
    let (agile, standard) = (
        encrypted_streams(ENCRYPTED_AGILE),
        encrypted_streams(ENCRYPTED_STANDARD),
    );
    open(data);
    open(&encrypted_file(data, agile.1));
    open(&encrypted_file(standard.0, data));
    // The first two bytes say where the others go. The headers are too long to be found by chance
    // and too large for the seeds.
    if let Some((at, new)) = data.split_first_chunk::<2>() {
        let over = |good: &[u8]| {
            let mut bytes = good.to_vec();
            let at = usize::from(u16::from_le_bytes(*at)) % bytes.len();
            for (b, n) in bytes[at..].iter_mut().zip(new) {
                *b = *n;
            }
            bytes
        };
        open(&encrypted_file(&over(agile.0), agile.1));
        open(&encrypted_file(&over(standard.0), standard.1));
        open(&encrypted_file(agile.0, &over(agile.1)));
        open(&encrypted_file(standard.0, &over(standard.1)));
    }
}

/// Seeds for the `encrypted` harness: a header, and bytes that change nothing in one.
pub fn encrypted_seeds() -> Vec<Vec<u8>> {
    vec![
        encrypted_streams(ENCRYPTED_STANDARD).0.to_vec(),
        vec![0, 0, 4, 0, 4, 0],
    ]
}

/// Password of the `offcrypto` seeds.
pub const OFFCRYPTO_PASSWORD: &str = "fuzz";

/// Opens `data` as a password-protected `.xls`/`.doc`/`.ppt` with the seed password (and
/// Excel's default one); a file that opens must lock again to bytes that open to the same
/// plain file.
pub fn offcrypto(data: &[u8]) {
    use amba_office::offcrypto::{header_id, lock_of, relock, unlock, unlock_default, unlock_with};
    let _ = (lock_of(data), header_id(data));
    let opened = unlock(data, OFFCRYPTO_PASSWORD)
        .ok()
        .or_else(|| unlock_default(data));
    if let Some(u) = opened {
        if let Ok(locked) = relock(&u.plain, &u.key) {
            assert_eq!(
                unlock_with(&locked, &u.key).ok().as_deref(),
                Some(&u.plain[..]),
                "relock round trip"
            );
        }
    }
}

/// Seeds for the `offcrypto` harness: the synthetic workbook locked with RC4 CryptoAPI.
#[cfg(debug_assertions)]
pub fn offcrypto_seeds() -> Vec<Vec<u8>> {
    use amba_office::offcrypto::{lock_new, Method};
    use amba_office::xls::test_writer::{number, ole, sheet, standard_globals, stream};
    let book = ole(
        &stream(
            &standard_globals(),
            &[sheet("A", vec![number(0, 0, 15, 1.0)])],
        ),
        "Workbook",
        &[],
    );
    vec![lock_new(&book, Method::CryptoApi, OFFCRYPTO_PASSWORD).expect("lock")]
}

/// Converts `data` as an `.xlsb` workbook (a converted one must open as xlsx), then walks it
/// as a single BIFF12 record stream, which reaches the record framing without a zip.
pub fn xlsb_convert(data: &[u8]) {
    if let Ok(c) = amba_office::xlsb::convert(data) {
        amba_office::xlsx::read::Workbook::from_bytes(c.xlsx).expect("our xlsx opens");
    }
    let _ = amba_office::xlsb::convert(&zip(&[("xl/workbook.bin", data)]));
}

/// Seeds for the `.xlsb` harness: the synthetic two-sheet sample. Test builds only.
#[cfg(debug_assertions)]
pub fn xlsb_seeds() -> Vec<Vec<u8>> {
    vec![amba_office::xlsb::test_writer::sample()]
}

/// The preview's deadline for one fuzz input.
const PREVIEW_DEADLINE: std::time::Duration = std::time::Duration::from_millis(500);

/// `preview::Document::open`, `info`, a 256 px thumbnail, the page count and page 1 drawn
/// with `render_page`; an image must fit and match its size.
pub fn preview_thumbnail(data: &[u8]) {
    use amba_office::preview::{Document, Limits, ThumbSource};
    let limits = Limits::default().with_timeout(PREVIEW_DEADLINE);
    if let Ok(mut doc) = Document::open(data, None, &limits) {
        let _ = doc.info();
        if let Ok(t) = doc.thumbnail(256) {
            assert!(t.width.max(t.height) <= 256);
            assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
        }
        let _ = doc.page_count();
        if let Ok(t) = doc.render_page(1, 128) {
            assert!(t.width.max(t.height) <= 128);
            assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
            assert_eq!(t.source, ThumbSource::Rendered);
        }
    }
}

/// `preview::Document::open` and the PDF of pages 0..2; a PDF must start with its header.
pub fn preview_pdf(data: &[u8]) {
    use amba_office::preview::{Document, Limits};
    let limits = Limits::default().with_timeout(PREVIEW_DEADLINE);
    if let Ok(mut doc) = Document::open(data, None, &limits) {
        if let Ok(pdf) = doc.to_pdf(Some(0..2)) {
            assert!(pdf.starts_with(b"%PDF-"));
        }
    }
}
