//! Fields in edited `.doc` paragraphs (BIN18): typing beside a field, a field result the twin
//! changed, a paragraph holding a whole field deleted, a header field; the field characters
//! and the field PLC come back equal to the twin, and an edited field code is refused.

use super::super::fib::{pair, Fib};
use super::super::test_writer::{sample, sample_doc, stories_doc, write, Pieces};
use super::tests::{edit_body, edit_part, part};
use super::*;

/// The field PLC `i` of `doc`: its CPs and `FLD` bytes.
fn field_plc(doc: &[u8], i: usize) -> (Vec<u32>, Vec<u8>) {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, lcb) = fib.pair(i);
    if lcb == 0 {
        return (vec![], vec![]);
    }
    let t = &st.table[fc as usize..(fc + lcb) as usize];
    let n = (t.len() - 4) / 6;
    let cps = (0..=n).map(|k| u32_at(t, k * 4).unwrap()).collect();
    (cps, t[(n + 1) * 4..].to_vec())
}

/// Saves `edited` over `doc`, checks the gate and returns the new body XML and bytes.
fn saved(doc: &[u8], edited: &[u8]) -> (String, Vec<u8>) {
    let s = save(doc, edited).unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    let g = gate::verify_save(doc, edited, &s.bytes);
    assert!(g.ok, "{:?}", g.problems);
    let again = crate::doc::convert(&s.bytes).unwrap().docx;
    (part(&again, "word/document.xml"), s.bytes)
}

const BEGIN: &str = "<w:fldChar w:fldCharType=\"begin\"/>";

#[test]
fn typing_beside_a_field_keeps_it() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let (body, out) = saved(
        &doc,
        &edit_body(&base, |x| x.replacen(">Trang<", ">TrXang<", 1)),
    );
    assert!(body.contains(">TrXang<") && body.contains(BEGIN) && body.contains(">PAGE<"));
    let (a, b) = (
        field_plc(&doc, pair::PLCF_FLD_MOM),
        field_plc(&out, pair::PLCF_FLD_MOM),
    );
    assert_eq!(a.1, b.1, "the FLD data stays");
    let moved: Vec<u32> = a.0[..a.0.len() - 1].iter().map(|c| c + 1).collect();
    assert_eq!(&b.0[..b.0.len() - 1], &moved[..], "the field moves by one");
}

#[test]
fn a_field_result_the_twin_changed_is_written() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let end = "</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/>";
    let edited = edit_body(&base, |x| {
        x.replacen(&format!(">1{end}"), &format!(">12{end}"), 1)
    });
    let (body, _) = saved(&doc, &edited);
    assert!(body.contains(&format!(">12{end}")), "{body}");
}

#[test]
fn deleting_the_paragraph_of_a_field_drops_its_entries() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = edit_body(&base, |x| {
        let at = x.find(">Trang<").unwrap();
        let (s, e) = (
            x[..at].rfind("<w:p>").unwrap(),
            at + x[at..].find("</w:p>").unwrap() + 6,
        );
        format!("{}{}", &x[..s], &x[e..])
    });
    let (body, out) = saved(&doc, &edited);
    assert!(!body.contains(BEGIN) && !body.contains("Trang"));
    assert!(field_plc(&out, pair::PLCF_FLD_MOM).0.is_empty());
}

/// A field that opens its paragraph: bolding the paragraph writes its field characters again,
/// and the old entry at the paragraph's first CP is not kept beside the new one (BIN33).
#[test]
fn bolding_a_paragraph_that_opens_with_a_field_keeps_one_entry_per_character() {
    let mut d = sample_doc(Pieces::Unicode);
    let p = d
        .paras
        .iter_mut()
        .find(|p| p.runs.iter().any(|r| r.text.contains("PAGE")))
        .unwrap();
    p.runs.retain(|r| r.text.starts_with('\u{13}'));
    let doc = write(&d);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = edit_body(&base, |x| {
        let at = x.find(">PAGE<").unwrap();
        let s = x[..at].rfind("<w:p>").unwrap();
        let e = at + x[at..].find("</w:p>").unwrap();
        let bold = x[s..e].replace("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>");
        format!("{}{bold}{}", &x[..s], &x[e..])
    });
    let (body, out) = saved(&doc, &edited);
    assert!(body.contains(BEGIN) && body.contains("<w:b/>"), "{body}");
    let (a, b) = (
        field_plc(&doc, pair::PLCF_FLD_MOM),
        field_plc(&out, pair::PLCF_FLD_MOM),
    );
    assert_eq!(a, b, "the same three entries at the same CPs");
}

/// Bold on a field's result only: the field end keeps its own CHPX, and reading the saved
/// file gives it its own run instead of the bold run before it (BIN33).
#[test]
fn bolding_a_field_result_leaves_the_field_end_as_it_was() {
    let doc = sample(Pieces::Unicode);
    let base = crate::doc::convert(&doc).unwrap().docx;
    let end = "</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/>";
    let edited = edit_body(&base, |x| {
        let at = x.find(&format!(">1{end}")).unwrap();
        let s = x[..at].rfind("<w:r>").unwrap();
        format!("{}<w:r><w:rPr><w:b/></w:rPr>{}", &x[..s], &x[s + 5..])
    });
    let (body, _) = saved(&doc, &edited);
    let bold_one = format!("<w:b/></w:rPr><w:t xml:space=\"preserve\">1{end}");
    assert!(body.contains(&bold_one), "{body}");
}

#[test]
fn typing_beside_a_header_field_keeps_it() {
    let doc = write(&stories_doc());
    let base = crate::doc::convert(&doc).unwrap().docx;
    let name = [
        "footer1", "footer2", "footer3", "header1", "header2", "header3",
    ]
    .map(|n| format!("word/{n}.xml"))
    .into_iter()
    .find(|n| part(&base, n).contains(">PAGE<"))
    .unwrap();
    let name = name.as_str();
    let edited = edit_part(&base, name, |x| x.replacen(">Trang <", ">Trang số <", 1));
    let s = save(&doc, &edited).unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason));
    assert!(gate::verify_save(&doc, &edited, &s.bytes).ok);
    let header = part(&crate::doc::convert(&s.bytes).unwrap().docx, name);
    assert!(
        header.contains(">Trang số <") && header.contains(">PAGE<"),
        "{header}"
    );
    let (a, b) = (
        field_plc(&doc, pair::PLCF_FLD_HDR),
        field_plc(&s.bytes, pair::PLCF_FLD_HDR),
    );
    assert_eq!(a.1, b.1);
}

/// The round-trip key of `xml` as the gate compares a block it cannot read as a paragraph.
fn merged_key(xml: &str) -> String {
    let mut e = crate::ods::dom::parse(xml.as_bytes()).unwrap();
    gate::merge_runs(&mut e);
    format!("{e:?}")
}

#[test]
fn gate_merges_runs_split_where_the_original_pieces_met() {
    let r = |pr: &str, tag: &str, t: &str| {
        format!("<w:r><w:rPr>{pr}</w:rPr><w:{tag} xml:space=\"preserve\">{t}</w:{tag}></w:r>")
    };
    let p = |runs: &[String]| format!("<w:p>{}</w:p>", runs.concat());
    let font = "<w:rFonts w:ascii=\"Arial\"/>";
    let split = p(&[
        r(font, "instrText", " FILLIN \"A"),
        r(font, "instrText", "\""),
    ]);
    let whole = p(&[r(font, "instrText", " FILLIN \"A\"")]);
    assert_eq!(merged_key(&split), merged_key(&whole));
    let split = p(&[r(font, "t", "su"), r(font, "t", "u ja")]);
    assert_eq!(
        merged_key(&split),
        merged_key(&p(&[r(font, "t", "suu ja")]))
    );
    // A run with a tab after the split.
    let tabbed = |a: &str, b: &str| {
        format!("<w:r><w:rPr>{font}</w:rPr><w:t>{a}</w:t><w:tab/><w:t>{b}</w:t></w:r>")
    };
    let split = p(&[r(font, "t", " "), tabbed("1.1 Hết hạn", "1")]);
    assert_eq!(
        merged_key(&split),
        merged_key(&p(&[tabbed(" 1.1 Hết hạn", "1")]))
    );
    // Tamper: other properties, another kind of text or other text still differ.
    let bold = p(&[r(font, "t", "su"), r("<w:b/>", "t", "u ja")]);
    assert_ne!(merged_key(&bold), merged_key(&p(&[r(font, "t", "suu ja")])));
    let kinds = p(&[r(font, "instrText", "su"), r(font, "t", "u ja")]);
    assert_ne!(
        merged_key(&kinds),
        merged_key(&p(&[r(font, "t", "suu ja")]))
    );
    assert_ne!(
        merged_key(&split),
        merged_key(&p(&[r(font, "t", "suu je")]))
    );
}
