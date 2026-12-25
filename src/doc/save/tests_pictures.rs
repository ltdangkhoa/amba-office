//! Typing in the body of a `.doc` that has pictures and text boxes: the pictures in the delay
//! stream move with the new `WordDocument`, and every picture comes back unchanged.

use std::io::Read;

use super::super::test_draw::{
    fspa_bits, metafile_doc, pictures_doc, pictures_fields_doc, Img, TestFloat, What,
};
use super::super::test_writer::{cat, para, run, run_of, s8, sample_doc, write, Pieces};
use super::*;

/// Every part of a docx but the body, by name.
fn parts_but_body(docx: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        if name != "word/document.xml" && !name.starts_with("docProps/") {
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            out.push((name, b));
        }
    }
    out
}

/// Types "X" into "Doanh thu", saves as `.doc` and checks the gate, the edit and that every
/// picture, text box and relationship comes back as it was.
fn type_and_check(doc: &[u8]) -> Vec<u8> {
    let base = crate::doc::convert(doc).unwrap().docx;
    let edited = super::tests::edit_body(&base, |x| x.replacen("Doanh thu", "DoaXnh thu", 1));
    let s = save(doc, &edited).unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let gate = gate::verify_save(doc, &edited, &s.bytes);
    assert!(gate.ok, "{:?}", gate.problems);
    let again = crate::doc::convert(&s.bytes).unwrap().docx;
    assert!(super::tests::part(&again, "word/document.xml").contains("DoaXnh thu"));
    assert_eq!(parts_but_body(&base), parts_but_body(&again));
    s.bytes
}

#[test]
fn typing_beside_inline_floating_and_metafile_pictures_saves_as_doc() {
    // Inline PNG (Data stream), floating JPEG and WMF (delay stream), a text box.
    let mut doc = pictures_doc();
    let wmf = crate::metafile::writer::logo_wmf();
    doc.extra.art.floats[2].what = What::Picture(Img::Wmf, wmf.clone());
    let out = type_and_check(&write(&doc));
    let again = crate::doc::convert(&out).unwrap().docx;
    let body = super::tests::part(&again, "word/document.xml");
    assert!(body.contains("Hộp văn bản") && body.contains("<wp:inline"));
    assert_eq!(body.matches("<wp:anchor").count(), 3);
    assert!(parts_but_body(&again).iter().any(|p| p.1 == wmf));
    // A second save moves the pictures again.
    type_and_check(&out);
    // The labelled-box WMF of the BIN8 sample, and an inline WMF in the Data stream.
    type_and_check(&write(&pictures_doc()));
    type_and_check(&write(&metafile_doc(&wmf)));
}

#[test]
fn typing_beside_a_text_box_saves_as_doc() {
    let mut doc = sample_doc(Pieces::Unicode);
    let art = &mut doc.extra.art;
    let note = art.add_box(vec![para(0, vec![], vec![run_of("Hộp văn bản")], 0x0D)]);
    art.floats = vec![TestFloat {
        spid: 2002,
        rect: [3000, 0, 6000, 900],
        bits: fspa_bits(2, 1, 3, 0, true),
        what: What::TextBox(note),
    }];
    let anchor = run("\u{8}", cat(&[s8(0x0855, 1)]));
    doc.paras.insert(
        1,
        para(0, vec![], vec![run_of("Chữ quanh hộp "), anchor], 0x0D),
    );
    let out = type_and_check(&write(&doc));
    let body = super::tests::part(
        &crate::doc::convert(&out).unwrap().docx,
        "word/document.xml",
    );
    assert!(body.contains("Hộp văn bản") && body.contains("Chữ quanh hộp"));
}

/// Saves a raw edit of the body through the gate and returns the saved file and its twin.
fn save_body(doc: &[u8], f: impl Fn(String) -> String) -> (Vec<u8>, String) {
    let base = crate::doc::convert(doc).unwrap().docx;
    let edited = super::tests::edit_body(&base, f);
    let s = save(doc, &edited).unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let gate = gate::verify_save(doc, &edited, &s.bytes);
    assert!(gate.ok, "{:?}", gate.problems);
    let again = crate::doc::convert(&s.bytes).unwrap().docx;
    (s.bytes, super::tests::part(&again, "word/document.xml"))
}

/// The `Data` stream of `doc`.
fn data(doc: &[u8]) -> Vec<u8> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    streams(&file).unwrap().data
}

#[test]
fn resizing_an_inline_picture_keeps_its_data() {
    let doc = write(&pictures_doc());
    // 1440 × 720 twips, shown at twice the size and at 1000 × 500 twips.
    for (cx, cy) in [(1_828_800, 914_400), (635_000, 317_500)] {
        let (out, body) = save_body(&doc, |x| {
            x.replacen(
                "<wp:extent cx=\"914400\" cy=\"457200\"/>",
                &format!("<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>"),
                1,
            )
        });
        assert!(
            body.contains(&format!("<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>")),
            "{body}"
        );
        // Only the goal size and scale of the PICF header change.
        let (a, b) = (data(&doc), data(&out));
        assert_eq!(a.len(), b.len());
        let diff: Vec<usize> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
        assert!(!diff.is_empty());
        assert!(diff.last().unwrap() - diff.first().unwrap() < 8, "{diff:?}");
    }
}

#[test]
fn deleting_an_inline_picture_saves_as_doc() {
    let doc = write(&pictures_doc());
    let (_, body) = save_body(&doc, |x| {
        let at = x.find("<wp:inline").unwrap();
        let start = x[..at].rfind("<w:r>").unwrap();
        let end = at + x[at..].find("</w:r>").unwrap() + "</w:r>".len();
        format!("{}{}", &x[..start], &x[end..])
    });
    assert!(!body.contains("<wp:inline"), "{body}");
    assert_eq!(body.matches("<wp:anchor").count(), 3);
}

#[test]
fn the_pictures_and_fields_qa_edits_save_as_doc_one_after_another() {
    let doc = write(&pictures_fields_doc());
    let (doc, body) = save_body(&doc, |x| {
        let at = x.find("<wp:inline").unwrap();
        let start = x[..at].rfind("<w:r>").unwrap();
        let end = at + x[at..].find("</w:r>").unwrap() + "</w:r>".len();
        format!("{}{}", &x[..start], &x[end..])
    });
    assert_eq!(body.matches("<wp:inline").count(), 1, "{body}");
    let (doc, body) = save_body(&doc, |x| {
        x.replacen(
            "<wp:extent cx=\"1371600\" cy=\"685800\"/>",
            "<wp:extent cx=\"685800\" cy=\"342900\"/>",
            1,
        )
    });
    assert!(body.contains("<wp:extent cx=\"685800\" cy=\"342900\"/>"));
    let (doc, body) = save_body(&doc, |x| x.replacen(">Tổng<", ">TổngX<", 1));
    assert!(body.contains(">TổngX<") && body.contains("<w:gridSpan w:val=\"2\"/>"));
    let (_, body) = save_body(&doc, |x| x.replacen("Ngày lập ", "Ngày lậpX ", 1));
    assert!(
        body.contains("Ngày lậpX") && body.contains("DATE"),
        "{body}"
    );
}

/// Bolds block `block` of `doc` with the `format_runs` op, through both gates.
fn bold_block(doc: &[u8], block: usize) -> String {
    use crate::edit_docx::{edit_doc_with, edit_docx_bytes};
    let ops =
        serde_json::json!([{ "op": "format_runs", "target": { "block": block }, "bold": true }]);
    let ops = crate::docx::ops::parse_ops(&ops).unwrap();
    let e = edit_doc_with(
        doc,
        |t| edit_docx_bytes(t, &ops, false, None, false),
        |_| {},
    )
    .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let again = crate::doc::convert(&e.bytes).unwrap().docx;
    super::tests::part(&again, "word/document.xml")
}

/// Bold over a paragraph that holds an inline picture or floating anchors: the picture
/// characters keep their picture sprms and take the bold (BIN33).
#[test]
fn bolding_paragraphs_with_pictures_saves_as_doc() {
    let doc = write(&pictures_doc());
    for block in [1, 2] {
        let body = bold_block(&doc, block);
        assert!(
            body.contains("<wp:inline") && body.contains("<w:b/>"),
            "{body}"
        );
        assert_eq!(body.matches("<wp:anchor").count(), 3);
    }
}

/// A picture over the bound of what is decoded is a box in the view. Its bytes stay in the file.
#[test]
fn a_picture_that_is_only_a_box_keeps_its_bytes() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let doc = write(&metafile_doc(&emf));
    assert_eq!(data(&type_and_check(&doc)), data(&doc));

    let mut doc = pictures_doc();
    doc.extra.art.floats[2].what = What::Picture(Img::Emf, emf.clone());
    let out = type_and_check(&write(&doc));
    let blip = Img::Emf.blip(&emf);
    let file = Compound::open(&out, &Limits::default()).unwrap();
    let main = file.stream("WordDocument").unwrap();
    assert!(main.windows(blip.len()).any(|w| w == blip));
}
