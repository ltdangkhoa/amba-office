use std::io::{Read, Write};

use super::super::test_writer::{sample, stories_doc, write, Pieces};
use super::*;

pub(super) fn part(docx: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// The docx with `word/document.xml` rewritten by `f`.
pub(super) fn edit_body(docx: &[u8], f: impl FnOnce(String) -> String) -> Vec<u8> {
    edit_part(docx, "word/document.xml", f)
}

/// The docx with part `part` rewritten by `f`.
pub(super) fn edit_part(docx: &[u8], part: &str, f: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut f = Some(f);
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut bytes = Vec::new();
        e.read_to_end(&mut bytes).unwrap();
        if name == part {
            let f = f.take().unwrap();
            bytes = f(String::from_utf8(bytes).unwrap()).into_bytes();
        }
        out.start_file(name, opts).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Saves the edit and runs the gate; returns the saved bytes.
pub(super) fn saved(original: &[u8], f: impl FnOnce(String) -> String) -> (Vec<u8>, Vec<u8>) {
    let base = crate::doc::convert(original).unwrap().docx;
    let edited = edit_body(&base, f);
    let s = save(original, &edited).unwrap_or_else(|e| panic!("{e}"));
    let gate = gate::verify_save(original, &edited, &s.bytes);
    assert!(gate.ok, "{:?}", gate.problems);
    assert_eq!(
        &s.bytes[..8],
        &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]
    );
    (s.bytes, edited)
}

fn body_text(doc: &[u8]) -> String {
    part(&crate::doc::convert(doc).unwrap().docx, "word/document.xml")
}

pub(super) const T: &str = "<w:t xml:space=\"preserve\">";

fn has(doc: &[u8], s: &str) -> bool {
    body_text(doc).contains(s)
}

fn paragraphs(doc: &[u8]) -> usize {
    crate::doc::convert(doc).unwrap().report.paragraphs
}

#[test]
fn typing_deleting_and_formatting_save_as_doc() {
    for pieces in [Pieces::Unicode, Pieces::Complex] {
        let doc = sample(pieces);
        let (out, _) = saved(&doc, |x| {
            x.replace(&format!("{T}Doanh thu "), &format!("{T}Doanh thu năm nay "))
        });
        assert!(has(&out, "Doanh thu năm nay </w:t>"));
        let (out, _) = saved(&out, |x| x.replace(" trong quý.", " quý."));
        assert!(has(&out, "> quý.</w:t>") && !has(&out, "trong quý"));
        // Bold one word of the heading.
        let (out, _) = saved(&out, |x| {
            x.replace(
                &format!("{T}Báo cáo quý</w:t></w:r>"),
                &format!("{T}Báo cáo </w:t></w:r><w:r><w:rPr><w:b/></w:rPr>{T}quý</w:t></w:r>"),
            )
        });
        assert!(has(&out, &format!("<w:rPr><w:b/></w:rPr>{T}quý</w:t>")));
        // Alignment of the last paragraph.
        let right = "<w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r>";
        let (out, _) = saved(&out, |mut x| {
            let at = x.rfind("<w:p><w:r>").unwrap();
            x.replace_range(at..at + 10, right);
            x
        });
        let body = body_text(&out);
        assert!(body[body.rfind(right).unwrap()..].contains("Kết thúc."));
        // The table, the lists and the second section are still there.
        let body = body_text(&out);
        assert!(body.contains("<w:tbl>") && body.contains("Mục hai") && body.contains("landscape"));
        assert!(!crate::doc::convert(&out).unwrap().report.complex);
        assert_eq!(paragraphs(&out), paragraphs(&doc));
    }
}

#[test]
fn split_and_join_paragraphs() {
    let doc = sample(Pieces::Unicode);
    let size = "<w:rPr><w:sz w:val=\"28\"/><w:szCs w:val=\"28\"/></w:rPr>";
    let (out, _) = saved(&doc, |x| {
        x.replace(
            &format!("{T}Tóm tắt</w:t></w:r></w:p>"),
            &format!(
                "{T}Tóm</w:t></w:r></w:p><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r>{size}{T} tắt</w:t></w:r></w:p>"
            ),
        )
    });
    assert_eq!(paragraphs(&out), paragraphs(&doc) + 1);
    assert!(has(&out, &format!("{size}{T} tắt</w:t>")));
    let (joined, _) = saved(&out, |x| {
        x.replace(
            &format!("{T}Phần hai ngang</w:t></w:r></w:p><w:p><w:r>{T}Kết thúc."),
            &format!("{T}Phần hai ngang Kết thúc."),
        )
    });
    assert_eq!(paragraphs(&joined), paragraphs(&doc));
    assert!(has(&joined, "Phần hai ngang Kết thúc."));
}

#[test]
fn styles_fonts_and_eight_bit_text() {
    let doc = sample(Pieces::EightBit);
    let base = body_text(&doc);
    let first = base
        .split(T)
        .nth(1)
        .unwrap()
        .split("</w:t>")
        .next()
        .unwrap()
        .to_string();
    let (out, _) = saved(&doc, |x| {
        x.replacen(&format!("{T}{first}"), &format!("{T}{first} – mới"), 1)
    });
    assert!(has(&out, " – mới"));
    let doc = sample(Pieces::Unicode);
    let h1 = format!("<w:pStyle w:val=\"Heading1\"/></w:pPr><w:r>{T}Chi tiết");
    let (out, _) = saved(&doc, |x| {
        x.replace(
            &format!("<w:pStyle w:val=\"Heading2\"/></w:pPr><w:r>{T}Chi tiết"),
            &h1,
        )
    });
    assert!(has(&out, &h1));
    let base = crate::doc::convert(&doc).unwrap().docx;
    let font = |name: &str| {
        edit_body(&base, |x| {
            x.replace(
                &format!("<w:r>{T}Kết thúc."),
                &format!("<w:r><w:rPr><w:rFonts w:ascii=\"{name}\" w:hAnsi=\"{name}\"/></w:rPr>{T}Kết thúc."),
            )
        })
    };
    assert_eq!(
        save(&doc, &font("No Such Font")).unwrap_err().code,
        "doc_font_unsupported"
    );
    let fonts = &crate::doc::model::read(
        &Fib::parse(
            &streams(&Compound::open(&doc, &Limits::default()).unwrap())
                .unwrap()
                .wd,
        )
        .unwrap(),
        &streams(&Compound::open(&doc, &Limits::default()).unwrap())
            .unwrap()
            .wd,
        &streams(&Compound::open(&doc, &Limits::default()).unwrap())
            .unwrap()
            .table,
        &[],
    )
    .unwrap()
    .fonts;
    let name = fonts.iter().find(|f| !f.is_empty()).unwrap().clone();
    let edited = font(&name);
    let s = save(&doc, &edited).unwrap();
    assert!(gate::verify_save(&doc, &edited, &s.bytes).ok);
}

#[test]
fn refusals_leave_the_file_alone() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let code = |f: &dyn Fn(String) -> String| save(&doc, &edit_body(&base, f)).unwrap_err().code;
    let last = format!("<w:p><w:r>{T}Kết thúc.");
    let table = format!("<w:tbl><w:tr><w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"pct\"/><w:textDirection w:val=\"btLr\"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>{last}");
    assert_eq!(code(&|x| x.replace(&last, &table)), "doc_table_unsupported");
    assert_eq!(
        code(&|x| x.replace(">PAGE<", ">NUMPAGES<")),
        "doc_field_unsupported"
    );
    // A no-op edit returns the original bytes.
    let same = save(&doc, &base).unwrap();
    assert!(same.report.unchanged && same.bytes == doc);
}

#[test]
fn notes_headers_and_comments_survive_typing_in_the_body() {
    let doc = write(&stories_doc());
    let before = crate::doc::convert(&doc).unwrap().docx;
    let (out, _) = saved(&doc, |x| {
        x.replace(&format!("{T}Mục lục"), &format!("{T}Mục lục của tài liệu"))
    });
    let after = crate::doc::convert(&out).unwrap().docx;
    for name in [
        "word/footnotes.xml",
        "word/endnotes.xml",
        "word/comments.xml",
        "word/header1.xml",
    ] {
        assert_eq!(part(&before, name), part(&after, name), "{name}");
    }
    let body = part(&after, "word/document.xml");
    assert!(body.contains("Mục lục của tài liệu") && body.contains("footnoteReference"));
    assert!(body.contains("commentRangeStart") && body.contains("w:name=\"_Toc1\""));
    // The paragraph with the note reference itself saves since BIN16, the note kept.
    let edited = edit_body(&before, |x| x.replace("Xem chú thích", "Xem chú thích này"));
    let out = save(&doc, &edited).unwrap();
    assert!(gate::verify_save(&doc, &edited, &out.bytes).ok);
    let again = crate::doc::convert(&out.bytes).unwrap().docx;
    assert_eq!(
        part(&before, "word/footnotes.xml"),
        part(&again, "word/footnotes.xml")
    );
}

#[test]
fn the_gate_catches_a_damaged_save() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = edit_body(&base, |x| x.replace("Kết thúc.", "Kết thúc rồi."));
    let s = save(&doc, &edited).unwrap();
    // A save that lost the edit fails the round trip.
    assert!(!gate::verify_save(&doc, &edited, &doc).ok);
    // A table-stream structure changed behind the writer's back fails the ledger.
    let file = Compound::open(&s.bytes, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, _) = fib.pair(crate::doc::fib::pair::STTBF_FFN);
    let mut table = st.table.clone();
    table[fc as usize + 8] ^= 0xFF;
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace(st.table_name, table);
    let bad = w.finish().unwrap();
    let r = gate::verify_save(&doc, &edited, &bad);
    assert!(
        !r.ok && r.problems.iter().any(|p| p.contains("ledger")),
        "{:?}",
        r.problems
    );
}

/// `doc` rebuilt with lowercase stream names and an extra stream holding `extra`.
fn lowercase_streams(doc: &[u8], extra: &[u8]) -> Vec<u8> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let mut w = Writer::new();
    for e in file
        .entries()
        .filter(|e| e.kind == crate::cfb::Kind::Stream)
    {
        w.stream(&e.path.to_lowercase(), file.stream(&e.path).unwrap());
    }
    w.stream("/extra", extra.to_vec());
    w.finish().unwrap()
}

/// Stream names are case-insensitive (BIN33): a file whose streams are `worddocument` and
/// `1table` saves through the gate, and any other stream that changes still fails it.
#[test]
fn the_gate_reads_lowercase_stream_names() {
    let doc = lowercase_streams(&sample(Pieces::Unicode), b"one");
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = edit_body(&base, |x| x.replace("Kết thúc.", "Kết thúc rồi."));
    let s = save(&doc, &edited).unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let r = gate::verify_save(&doc, &edited, &s.bytes);
    assert!(r.ok, "{:?}", r.problems);
    let file = Compound::open(&s.bytes, &Limits::default()).unwrap();
    assert!(file.entries().any(|e| e.path == "/worddocument"));
    // Tamper: the extra stream changed behind the writer's back.
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace("/extra", b"two".to_vec());
    let r = gate::verify_save(&doc, &edited, &w.finish().unwrap());
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("stream /extra changed")),
        "{:?}",
        r.problems
    );
}
