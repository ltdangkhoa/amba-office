//! Typing in a `.doc` paragraph that anchors floating pictures, or that holds a picture
//! character without a drawing (BIN30).

use super::super::test_draw::{pictures_doc, pictures_fields_doc};
use super::super::test_writer::{cat, para, run, run_of, s8, sample_doc, write, Pieces};
use super::*;

/// The `PlcSpaMom` CPs of `doc` (without the end marker) and its text.
fn anchors(doc: &[u8]) -> (Vec<u32>, Vec<u16>) {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, lcb) = fib.pair(super::super::fib::pair::PLC_SPA_MOM);
    let plc = super::super::plc::Plc::read(&st.table, fc, lcb, 26, "PlcSpaMom").unwrap();
    let parts = Parts::read(&fib, &st.wd, &st.table).unwrap();
    (plc.cps[..plc.len()].to_vec(), parts.text.units)
}

fn edit(doc: &[u8], f: impl FnOnce(String) -> String) -> (Vec<u8>, Result<Saved, SaveError>) {
    let base = crate::doc::convert(doc).unwrap().docx;
    let edited = super::tests::edit_body(&base, f);
    let s = save(doc, &edited);
    (edited, s)
}

#[test]
fn typing_before_floating_pictures_keeps_their_anchors() {
    let doc = write(&pictures_doc());
    let (edited, s) = edit(&doc, |x| {
        x.replacen("Chữ quanh ảnh", "Mới: Chữ quanh ảnh", 1)
    });
    let s = s.unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let gate = gate::verify_save(&doc, &edited, &s.bytes);
    assert!(gate.ok, "{:?}", gate.problems);
    // Each anchor moved by the five typed characters and is still on its 0x08.
    let ((was, _), (now, text)) = (anchors(&doc), anchors(&s.bytes));
    assert_eq!(now, was.iter().map(|c| c + 5).collect::<Vec<_>>());
    assert!(now.iter().all(|c| text[*c as usize] == 0x08));
    // The pictures come back in the same paragraph, after its text.
    let body = super::tests::part(
        &crate::doc::convert(&s.bytes).unwrap().docx,
        "word/document.xml",
    );
    let p = body.find("Mới: Chữ quanh ảnh").unwrap();
    assert!(!body[..p].contains("<wp:anchor"), "{body}");
    assert_eq!(body[p..].matches("<wp:anchor").count(), 3, "{body}");
    assert!(body.contains("Hộp văn bản"));

    // The gate catches an anchor moved off its character.
    let file = Compound::open(&s.bytes, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, _) = fib.pair(super::super::fib::pair::PLC_SPA_MOM);
    let mut table = st.table.clone();
    let at = fc as usize;
    let cp = u32::from_le_bytes(table[at..at + 4].try_into().unwrap()) - 1;
    table[at..at + 4].copy_from_slice(&cp.to_le_bytes());
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace(st.table_name, table);
    let r = gate::verify_save(&doc, &edited, &w.finish().unwrap());
    assert!(
        !r.ok && r.problems.iter().any(|p| p.starts_with("anchors")),
        "{:?}",
        r.problems
    );
}

#[test]
fn deleting_or_changing_a_floating_picture_is_refused() {
    let doc = write(&pictures_doc());
    let refused = |f: &dyn Fn(String) -> String| {
        let (_, s) = edit(&doc, |x| f(x.replacen("Chữ quanh ảnh", "Chữ quanh", 1)));
        s.err().map(|e| e.code)
    };
    let drop_first = |x: String| {
        let at = x.find("<wp:anchor").unwrap();
        let start = x[..at].rfind("<w:r>").unwrap();
        let end = at + x[at..].find("</w:r>").unwrap() + "</w:r>".len();
        format!("{}{}", &x[..start], &x[end..])
    };
    assert_eq!(refused(&drop_first), Some("doc_picture_unsupported"));
    let moved = |x: String| x.replacen("<wp:posOffset>", "<wp:posOffset>1", 1);
    assert_eq!(refused(&moved), Some("doc_picture_unsupported"));
}

/// The sample document with a paragraph "Ô chọn" that holds a picture character without a
/// drawing (sprmCFSpec, no picture link) after "Ô ".
fn hidden_picture_doc() -> Vec<u8> {
    let mut doc = sample_doc(Pieces::Unicode);
    let pic = run("\u{1}", cat(&[s8(0x0855, 1)]));
    doc.paras.insert(
        1,
        para(0, vec![], vec![run_of("Ô "), pic, run_of("chọn")], 0x0D),
    );
    write(&doc)
}

#[test]
fn a_picture_without_a_drawing_stays_in_place() {
    let doc = hidden_picture_doc();
    let (edited, s) = edit(&doc, |x| x.replacen("chọn", "chọn thêm", 1));
    let s = s.unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    assert!(gate::verify_save(&doc, &edited, &s.bytes).ok);
    let text = String::from_utf16_lossy(&text_of(&s.bytes));
    assert!(text.contains("Ô \u{1}chọn thêm"), "{text:?}");
    // Typing before it keeps it at the same distance from the end.
    let (_, s) = edit(&doc, |x| x.replacen(">Ô <", ">Ôi Ô <", 1));
    let text = String::from_utf16_lossy(&text_of(&s.unwrap().bytes));
    assert!(text.contains("Ôi Ô \u{1}chọn"), "{text:?}");
    // Text changed on both sides of it cannot place it.
    let (_, s) = edit(&doc, |x| {
        x.replacen(">Ô <", ">A <", 1).replacen("chọn", "chọ", 1)
    });
    assert_eq!(s.err().map(|e| e.code), Some("doc_picture_unsupported"));
}

fn text_of(doc: &[u8]) -> Vec<u16> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    Parts::read(&fib, &st.wd, &st.table).unwrap().text.units
}

/// The `PlcSpaHdr` CPs of `doc` and the end of its header story counted from the main text.
fn header_anchors(doc: &[u8]) -> (Vec<u32>, u32) {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, lcb) = fib.pair(super::super::fib::pair::PLC_SPA_HDR);
    let n = if lcb < 4 { 0 } else { (lcb - 4) / 30 + 1 };
    let cps = (0..n)
        .map(|i| u32_at(&st.table, (fc + 4 * i) as usize).unwrap())
        .collect();
    (cps, fib.ccp.text + fib.ccp.footnotes + fib.ccp.headers)
}

#[test]
fn a_header_anchor_table_ending_past_its_story_moves_its_end() {
    // Word may end PlcSpaHdr one past the header story counted from the main text.
    let with_end = |end: u32| {
        let mut doc = pictures_fields_doc();
        let fspa = [vec![0u8; 26]].concat();
        doc.extra.raw = vec![(
            41,
            cat(&[
                0u32.to_le_bytes().to_vec(),
                end.to_le_bytes().to_vec(),
                fspa,
            ]),
        )];
        write(&doc)
    };
    let (_, end) = header_anchors(&write(&pictures_fields_doc()));
    let doc = with_end(end + 1);
    let (edited, s) = edit(&doc, |x| {
        x.replacen("Chữ quanh ảnh", "Mới: Chữ quanh ảnh", 1)
    });
    let s = s.unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let gate = gate::verify_save(&doc, &edited, &s.bytes);
    assert!(gate.ok, "{:?}", gate.problems);
    let (cps, new_end) = header_anchors(&s.bytes);
    assert_eq!((cps, new_end), (vec![0, end + 6], end + 5));

    // Tamper: an end the original's layout does not explain fails the gate.
    let file = Compound::open(&s.bytes, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, _) = fib.pair(super::super::fib::pair::PLC_SPA_HDR);
    let mut table = st.table.clone();
    let at = fc as usize + 4;
    table[at..at + 4].copy_from_slice(&(end + 7).to_le_bytes());
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace(st.table_name, table);
    let r = gate::verify_save(&doc, &edited, &w.finish().unwrap());
    assert!(
        !r.ok && r.problems.iter().any(|p| p.contains("PlcSpaHdr")),
        "{:?}",
        r.problems
    );

    // Any other CP past the story is still refused.
    let (_, s) = edit(&with_end(end + 3), |x| {
        x.replacen("Chữ quanh ảnh", "Mới: Chữ quanh ảnh", 1)
    });
    assert_eq!(s.err().map(|e| e.code), Some("doc_structure_unsupported"));
}

/// A form field's data character (an inline picture character in the field's code) goes
/// with its field when the edit replaced the paragraph's text; text changed on both sides of
/// any other hidden picture is still refused (BIN33).
#[test]
fn a_form_field_picture_goes_with_its_replaced_field() {
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    // "Tên: {FORMTEXT|Lan}." with the data character after "FORMTEXT" (offset 14).
    let text = units("Tên: \u{13}FORMTEXT\u{14}Lan\u{15}.");
    let hidden = |k: usize| pictures::Hidden {
        text: text.clone(),
        chars: vec![(k, 0x01, 100, vec![1, 2])],
    };
    assert!(pictures::place(&hidden(14), &units("AMBA"))
        .unwrap()
        .is_empty());
    // The field kept: still refused, as is a data character outside a field's code.
    let kept = units("X \u{13}FORMTEXT\u{14}Lan\u{15}!");
    let code = |e: SaveError| e.code;
    assert_eq!(
        pictures::place(&hidden(14), &kept).err().map(code),
        Some("doc_picture_unsupported")
    );
    assert_eq!(
        pictures::place(&hidden(3), &units("AMBA")).err().map(code),
        Some("doc_picture_unsupported")
    );
}
