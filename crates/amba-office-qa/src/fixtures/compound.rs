//! Legacy `.doc` and `.ppt` files with a compound-file twist (and `.xls` files that go with them),
//! all synthetic and a few KB each; the bigger `.xls` books are in `binary`. Kinds:
//! - `bin-doc-lenient`, `bin-ppt-lenient`: the directory's red-black tree is out of name order,
//!   as Word and PowerPoint write it; the `cfb` crate refuses such files, `amba_office::cfb`
//!   reads them.
//!   They hold text and nothing to lay out.
//! - `bin-doc-unsorted`, `bin-ppt-unsorted`: `bin-doc-pages` and `bin-ppt-slides` (without its
//!   picture) with such a directory.
//! - `bin-xls-props`, `bin-doc-props`, `bin-ppt-props`: a `\u{5}SummaryInformation` stream with
//!   a Vietnamese title and author.
//! - `bin-doc-pages`: the synthetic Word 97 document of `amba_office::doc::test_writer`.
//! - `bin-doc-unknown-font`: that document with its Times New Roman renamed to a family no
//!   machine has, roman in the font table (`unknown_font_doc`).
//! - `bin-doc-toc`: that document with a TOC entry whose page number sits at a right tab with
//!   dots past the right indent.
//! - `bin-doc-positioned`: a table positioned 5 cm below its paragraph and a framed paragraph
//!   at the page's right edge (`positioned_doc`).
//! - `bin-doc-padded`: a table with 10 pt top and bottom cell padding and a footer story that
//!   ends with Word's hidden paragraph mark (`padded_doc`).
//! - `bin-doc-tables`: its tables fixture (`tables_doc`): table, lists, header and footer.
//! - `bin-doc-notes`: its notes fixture (`notes_doc`): a footnote and an endnote.
//! - `bin-doc-revisions`: its revisions fixture (`revisions_doc`): two paragraphs with a
//!   tracked insertion and deletion each.
//! - `bin-doc-comments`: its comments fixture (`comments_doc`): a ranged comment by Lan and a
//!   comment by Minh.
//! - `bin-doc-stories`: its stories fixture (`stories_doc`): headers, notes, comments, fields,
//!   revisions and a nested table.
//! - `bin-doc-word-layout`: the stories fixture with Word's `PlcfHdd` end marker and smart tag
//!   state (`word_layout_doc`).
//! - `bin-ppt-slides`: the synthetic PowerPoint 97 deck of `amba_office::ppt::test_writer`.
//! - `bin-ppt-nonotes`: that deck without any notes.
//! - `bin-ppt-damaged`: that deck with a record longer than its container.
//! - `bin-doc-crypto`, `bin-ppt-crypto`: `bin-doc-pages` and `bin-ppt-slides` encrypted with
//!   RC4 CryptoAPI under [`QA_PASSWORD`].

use std::path::Path;

use amba_office::cfb::{propset, CfbError, Compound, Limits, Writer};
use amba_office::xls::test_writer::{label_sst, sheet, sst, standard_globals, stream};

/// Test password of the encrypted `.doc`/`.ppt` fixtures (a QA value, never a real secret).
pub const QA_PASSWORD: &str = "amba-qa-1";

pub const DOC_TEXT: [&str; 2] = [
    "Executive Financial Overview 2026",
    "Operating margins expanded by 4.2% YoY.",
];
pub const TITLE: &str = "Báo cáo doanh thu quý 3";
pub const AUTHOR: &str = "Nguyễn Văn An";

pub const PPT_TEXT: [&str; 2] = ["Quarterly Plan 2026", "Revenue grows by twelve percent"];

/// `WordDocument` and `1Table` streams of a one-piece Word 97 file holding `text` (8-bit).
fn doc_streams(text: &str) -> (Vec<u8>, Vec<u8>) {
    let bytes = text.as_bytes();
    let offset = 0x0200usize;
    let mut word = vec![0u8; 0x0300];
    word[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    word[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    word[0x0A..0x0C].copy_from_slice(&0x0200u16.to_le_bytes()); // 1Table
    word[0x20] = 14; // csw
    word[0x3E] = 22; // cslw
    word[0x98] = 93; // cbRgFcLcb
    word[offset..offset + bytes.len()].copy_from_slice(bytes);
    // Clx: one Plcfpcd with a single piece at `offset`, compressed (bit 30 of fc).
    let mut table = vec![0x02];
    table.extend_from_slice(&16u32.to_le_bytes());
    table.extend_from_slice(&0u32.to_le_bytes());
    table.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    table.extend_from_slice(&[0, 0]);
    table.extend_from_slice(&(0x4000_0000u32 | (offset as u32 * 2)).to_le_bytes());
    table.extend_from_slice(&[0, 0]);
    let lcb = table.len() as u32;
    word[0x01A6..0x01AA].copy_from_slice(&lcb.to_le_bytes());
    (word, table)
}

fn ppt_streams() -> (Vec<u8>, Vec<u8>) {
    let mut doc = vec![0u8; 64];
    for line in PPT_TEXT {
        doc.extend_from_slice(line.as_bytes());
        doc.extend_from_slice(b"\r\0\0");
    }
    (doc, vec![0x14, 0, 0, 0, 0xF7, 0, 0, 0, 0])
}

fn summary() -> Vec<u8> {
    let s = propset::Summary {
        title: Some(TITLE.into()),
        author: Some(AUTHOR.into()),
        ..propset::Summary::default()
    };
    propset::write_summary(&s).unwrap_or_default()
}

/// Rewrites the directory of a file with exactly two root streams, the first added having the
/// longer name, so that the longer one hangs to the left of the shorter: out of name order.
fn unsort(mut bytes: Vec<u8>) -> Vec<u8> {
    let dir = (u32::from_le_bytes([bytes[0x30], bytes[0x31], bytes[0x32], bytes[0x33]]) as usize
        + 1)
        * 512;
    let set = |b: &mut Vec<u8>, entry: usize, field: usize, v: u32| {
        let at = dir + 128 * entry + field;
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    };
    set(&mut bytes, 0, 76, 2); // root child: the shorter name
    set(&mut bytes, 2, 68, 1); // its left sibling: the longer name
    set(&mut bytes, 2, 72, u32::MAX);
    set(&mut bytes, 1, 68, u32::MAX);
    set(&mut bytes, 1, 72, u32::MAX);
    bytes
}

/// The two streams `names` of the compound file `whole`, the longer name first, in an [`unsort`]ed file.
fn unsorted(whole: &[u8], names: [&str; 2]) -> Result<Vec<u8>, CfbError> {
    let file = Compound::open(whole, &Limits::default())?;
    let mut writer = Writer::new();
    for name in names {
        writer.stream(name, file.stream(name)?);
    }
    writer.finish().map(unsort)
}

fn xls_with_props() -> Result<Vec<u8>, String> {
    let mut g = standard_globals();
    g.push(sst(&["Báo cáo"]));
    let book = stream(&g, &[sheet("Sheet1", vec![label_sst(0, 0, 15, 0)])]);
    let mut w = Writer::new();
    w.stream("Workbook", book);
    w.stream(propset::SUMMARY_STREAM, summary());
    w.finish().map_err(|e| e.to_string())
}

/// `plain` encrypted with RC4 CryptoAPI under [`QA_PASSWORD`].
fn encrypted(plain: &[u8]) -> Result<Vec<u8>, String> {
    let method = amba_office::offcrypto::Method::CryptoApi;
    amba_office::offcrypto::lock_new(plain, method, QA_PASSWORD).map_err(|e| e.to_string())
}

/// Writes the fixture of `kind`; `None` when it is not one of these.
pub(super) fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let bytes = match kind {
        "bin-doc-lenient" => {
            let (word, table) = doc_streams(&format!("{}\r{}\r", DOC_TEXT[0], DOC_TEXT[1]));
            Writer::new()
                .stream("WordDocument", word)
                .stream("1Table", table)
                .finish()
                .map(unsort)
        }
        "bin-doc-unsorted" => unsorted(
            &amba_office::doc::test_writer::sample(amba_office::doc::test_writer::Pieces::Unicode),
            ["WordDocument", "1Table"],
        ),
        "bin-ppt-unsorted" => unsorted(
            &amba_office::ppt::test_writer::sample(false),
            ["PowerPoint Document", "Current User"],
        ),
        "bin-doc-props" => {
            let (word, table) = doc_streams(&format!("{}\r", DOC_TEXT[0]));
            Writer::new()
                .stream("WordDocument", word)
                .stream("1Table", table)
                .stream(propset::SUMMARY_STREAM, summary())
                .finish()
        }
        "bin-xls-props" => xls_with_props().map_err(amba_office::cfb::CfbError::Invalid),
        // The synthetic Word 97 sample (heading, formatted text, a table with a merged
        // cell, a numbered and a bulleted list, a PAGE field, a landscape second section).
        "bin-doc-pages" => Ok(amba_office::doc::test_writer::sample(
            amba_office::doc::test_writer::Pieces::Unicode,
        )),
        // The sample whose body font is a roman family no machine has.
        "bin-doc-unknown-font" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::unknown_font_doc(),
        )),
        // The sample with a TOC entry: hanging indent, long heading, dots to "13".
        "bin-doc-toc" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::toc_doc(),
        )),
        // A positioned table and a framed paragraph.
        "bin-doc-positioned" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_frames::positioned_doc(),
        )),
        // Cell padding and a footer with Word's hidden closing mark.
        "bin-doc-padded" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_render::padded_doc(),
        )),
        // Title-page header and footer, TOC and PAGE fields, a footnote, a comment, a
        // hyperlink, a tracked insertion and deletion, a nested table.
        "bin-doc-stories" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::stories_doc(),
        )),
        // The stories fixture with the table-stream layout Word writes.
        "bin-doc-word-layout" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::word_layout_doc(),
        )),
        // A plain three-row table, two lists, a field, two sections, a header and a footer.
        "bin-doc-tables" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::tables_doc(),
        )),
        // Four paragraphs, a footnote on the second and an endnote on the third.
        "bin-doc-notes" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::notes_doc(),
        )),
        // Two paragraphs with a tracked insertion and deletion each.
        "bin-doc-revisions" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::revisions_doc(),
        )),
        // A ranged comment by Lan and a comment by Minh.
        "bin-doc-comments" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_writer::comments_doc(),
        )),
        // The Word sample with an inline PNG, a floating JPEG wrapped square, a text box
        // and a WMF placeholder.
        "bin-doc-pictures" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_draw::pictures_doc(),
        )),
        // The pictures sample with a second inline picture, a DATE field and a footer.
        "bin-doc-pictures-fields" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_draw::pictures_fields_doc(),
        )),
        // The pictures sample whose text box is a group with a text box and a red box.
        "bin-doc-group" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_draw::group_doc(),
        )),
        // An inline WMF logo in a Word document, the same logo on F2:G4 of a worksheet.
        "bin-metafile-doc" => Ok(amba_office::doc::test_writer::write(
            &amba_office::doc::test_draw::metafile_doc(&amba_office::metafile::writer::logo_wmf()),
        )),
        "bin-metafile-xls" => Ok(amba_office::xls::test_writer::picture_book_with(
            &amba_office::doc::test_draw::png(),
            &amba_office::metafile::writer::logo_wmf(),
        )),
        // The `bin-doc-pages` document encrypted with RC4 CryptoAPI under the test password.
        "bin-doc-crypto" => {
            let plain = amba_office::doc::test_writer::sample(
                amba_office::doc::test_writer::Pieces::Unicode,
            );
            return Some(encrypted(&plain).and_then(|b| put(path, b)));
        }
        "bin-ppt-lenient" => {
            let (doc, user) = ppt_streams();
            Writer::new()
                .stream("PowerPoint Document", doc)
                .stream("Current User", user)
                .finish()
                .map(unsort)
        }
        "bin-ppt-props" => {
            let (doc, user) = ppt_streams();
            Writer::new()
                .stream("PowerPoint Document", doc)
                .stream("Current User", user)
                .stream(propset::SUMMARY_STREAM, summary())
                .finish()
        }
        // The synthetic PowerPoint 97 deck (title and bulleted body, a filled rectangle,
        // a PNG picture, a hyperlink, a 2×2 table, notes on two slides).
        "bin-ppt-slides" => Ok(amba_office::ppt::test_writer::sample(false)),
        // A PowerPoint 95-shaped file (the PowerPoint 95 Current User layout).
        "bin-ppt-pp95" => {
            let mut user = 8u32.to_le_bytes().to_vec();
            user.extend(b"Nguyen A");
            Writer::new()
                .stream("Current User", user)
                .stream("PowerPoint Document", b"\0\0Bao cao nam 1996\0\0".to_vec())
                .finish()
        }
        // The same deck with a record longer than its container (opens, saves clean).
        "bin-ppt-damaged" => Ok(amba_office::ppt::test_writer::sample_damaged()),
        // The same deck without notes pages, notes list or notes master.
        "bin-ppt-nonotes" => Ok(amba_office::ppt::test_writer::sample_without_notes()),
        // An EMF chart preview as the picture of slide 2.
        "bin-metafile-ppt" => Ok(amba_office::ppt::test_writer::sample_with_metafile(
            true,
            &amba_office::metafile::writer::chart_emf(),
        )),
        // The `bin-ppt-slides` deck encrypted with RC4 CryptoAPI under the test password.
        "bin-ppt-crypto" => {
            let plain = amba_office::ppt::test_writer::sample(false);
            return Some(encrypted(&plain).and_then(|b| put(path, b)));
        }
        _ => return None,
    };
    Some(bytes.map_err(|e| e.to_string()).and_then(|b| put(path, b)))
}

fn put(path: &Path, bytes: Vec<u8>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}
