//! BIN23: typing in paragraphs that hold what real files have there: bookmarks, a hidden
//! paragraph mark and a section break.

use super::super::fib::{pair, Fib};
use super::super::test_writer::{cat, para, run, s8, sample_doc, stories_doc, write, Pieces};
use super::tests::{part, saved};
use super::*;

/// The CPs of `PlcfBkf` and `PlcfBkl` of `doc`.
fn bookmark_cps(doc: &[u8]) -> (Vec<u32>, Vec<u32>) {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let cps = |i: usize, cb: u32| {
        let (fc, lcb) = fib.pair(i);
        (0..(lcb - 4) / (4 + cb) + 1)
            .map(|k| u32_at(&st.table, (fc + 4 * k) as usize).unwrap())
            .collect()
    };
    (cps(pair::PLCF_BKF, 4), cps(pair::PLCF_BKL, 0))
}

fn body(doc: &[u8]) -> String {
    part(&crate::doc::convert(doc).unwrap().docx, "word/document.xml")
}

/// After the bookmarked heading's text in the twin.
fn heading_end(x: &str) -> usize {
    x.rfind("Giới thiệu</w:t>").unwrap() + "Giới thiệu".len()
}

#[test]
fn typing_in_a_bookmarked_paragraph_moves_the_bookmark_end() {
    let doc = write(&stories_doc());
    let (starts, ends) = bookmark_cps(&doc);
    let (out, _) = saved(&doc, |mut x| {
        x.insert_str(heading_end(&x), " chung");
        x
    });
    let (new_starts, new_ends) = bookmark_cps(&out);
    assert_eq!(new_starts[0], starts[0]);
    assert_eq!(new_ends[0], ends[0] + " chung".len() as u32);
    let b = body(&out);
    assert!(
        b.contains("w:name=\"_Toc1\"/>")
            && b.contains("Giới thiệu chung</w:t></w:r><w:bookmarkEnd"),
        "{b}"
    );
}

#[test]
fn deleting_a_bookmarked_paragraph_collapses_the_bookmark() {
    let doc = write(&stories_doc());
    let (out, _) = saved(&doc, |mut x| {
        let at = x.find("w:name=\"_Toc1\"").unwrap();
        let start = x[..at].rfind("<w:p>").unwrap();
        let end = at + x[at..].find("</w:p>").unwrap() + "</w:p>".len();
        x.replace_range(start..end, "");
        x
    });
    let (starts, ends) = bookmark_cps(&out);
    assert_eq!(starts[0], ends[0], "the deleted bookmark is empty");
    assert!(!body(&out).contains("Giới thiệu</w:t></w:r><w:bookmarkEnd"));
}

#[test]
fn the_gate_rejects_a_bookmark_that_ends_before_it_starts() {
    let doc = write(&stories_doc());
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = super::tests::edit_body(&base, |mut x| {
        x.insert_str(heading_end(&x), " chung");
        x
    });
    let mut out = save(&doc, &edited).unwrap().bytes;
    assert!(gate::verify_save(&doc, &edited, &out).ok);
    // Tamper: the bookmark's end CP before its start.
    let file = Compound::open(&out, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let mut table = st.table.clone();
    let start = u32_at(&table, fib.pair(pair::PLCF_BKF).0 as usize).unwrap();
    let at = fib.pair(pair::PLCF_BKL).0 as usize;
    table[at..at + 4].copy_from_slice(&(start - 1).to_le_bytes());
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace(st.table_name, table);
    out = w.finish().unwrap();
    let g = gate::verify_save(&doc, &edited, &out);
    assert!(!g.ok);
    assert!(
        g.problems
            .iter()
            .any(|p| p.contains("ends before it starts")),
        "{:?}",
        g.problems
    );
}

#[test]
fn typing_into_an_empty_paragraph_with_a_hidden_mark_shows_the_text() {
    // The mark is hidden and bold; the twin shows an empty paragraph. New text starts from
    // the mark's CHPX without its hidden flag and bold.
    let mut d = sample_doc(Pieces::Unicode);
    let hidden_bold = cat(&[s8(0x083C, 1), s8(0x0835, 1)]);
    d.paras
        .insert(1, para(0, vec![], vec![run("\u{E4FF}", hidden_bold)], 0x0D));
    let doc = write(&d);
    let (out, _) = saved(&doc, |x| {
        // The twin keeps the mark's properties in the paragraph's pPr.
        let mark = "<w:vanish/></w:rPr></w:pPr>";
        let at = x.find(mark).expect("the empty paragraph") + mark.len();
        assert!(x[at..].starts_with("</w:p>"));
        let mut x = x;
        x.insert_str(at, "<w:r><w:t>AMBA</w:t></w:r>");
        x
    });
    let b = body(&out);
    let at = b.find(">AMBA<").expect("the typed text");
    let run_start = b[..at].rfind("<w:r>").unwrap();
    let run = &b[run_start..at];
    assert!(
        !run.contains("w:vanish") && !run.contains("<w:b/>"),
        "{run}"
    );
}

/// The CPs of `PlcfSed` of `doc`.
fn section_cps(doc: &[u8]) -> Vec<u32> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, lcb) = fib.pair(remap::PLCF_SED);
    (0..(lcb - 4) / 16 + 1)
        .map(|k| u32_at(&st.table, (fc + 4 * k) as usize).unwrap())
        .collect()
}

const END_OF_PART: &str = "Hết phần một";

#[test]
fn typing_in_a_paragraph_that_ends_a_section_keeps_the_break() {
    let doc = write(&sample_doc(Pieces::Unicode));
    let before = section_cps(&doc);
    let (out, _) = saved(&doc, |mut x| {
        let at = x.find(END_OF_PART).unwrap() + END_OF_PART.len();
        x.insert_str(at, " (A4)");
        x
    });
    let after = section_cps(&out);
    assert_eq!(after[0], before[0]);
    assert_eq!(
        after[1],
        before[1] + 5,
        "the first section grows by the typed text"
    );
    let b = body(&out);
    let at = b.find("Hết phần một (A4)").unwrap();
    let para_end = at + b[at..].find("</w:p>").unwrap();
    let para_start = b[..at].rfind("<w:p>").unwrap();
    assert!(
        b[para_start..para_end].contains("<w:sectPr"),
        "the break stays"
    );
    assert!(b.contains("Phần hai ngang"));
}

#[test]
fn removing_a_section_break_is_refused_with_its_code() {
    let doc = write(&sample_doc(Pieces::Unicode));
    let base = crate::doc::convert(&doc).unwrap().docx;
    let edited = super::tests::edit_body(&base, |mut x| {
        let at = x.find(END_OF_PART).unwrap();
        let start = x[..at].rfind("<w:sectPr").unwrap();
        let end = start + x[start..].find("</w:sectPr>").unwrap() + "</w:sectPr>".len();
        x.replace_range(start..end, "");
        x.insert(x.find(END_OF_PART).unwrap() + END_OF_PART.len(), '!');
        x
    });
    let err = save(&doc, &edited).unwrap_err();
    assert_eq!(err.code, "doc_section_unsupported", "{err}");
}
