//! Table-stream layouts that Word and LibreOffice write and the writer accepts (BIN21): the
//! end marker of `PlcfHdd` and of the bookmark PLCs past their story, empty header stories,
//! smart tag recognizer state (`Plcffactoid`) and the HTML `<div>` table (`PlcfPgp`).

use super::super::fib::{pair, Fib};
use super::super::model::text_len;
use super::super::test_writer::{stories_doc, word_layout_doc, write, Doc};
use super::tests::{edit_body, part, saved, T};
use super::*;

const PLCFFACTOID: usize = 132;
const PLCF_PGP: usize = 109;

/// The table stream of `doc`, its FIB and the CPs of the PLC at pair `i` with `cb`-byte data.
fn plc(doc: &[u8], i: usize, cb: u32) -> (Vec<u8>, Fib, Vec<u32>) {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let (fc, lcb) = fib.pair(i);
    let n = (lcb - 4) / (4 + cb) + 1;
    let cps = (0..n)
        .map(|k| u32_at(&st.table, (fc + 4 * k) as usize).unwrap())
        .collect();
    (st.table, fib, cps)
}

/// `doc` with its table stream replaced.
fn with_table(doc: &[u8], table: Vec<u8>) -> Vec<u8> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let name = streams(&file).unwrap().table_name;
    let mut w = Writer::copy_of(&file).unwrap();
    w.replace(name, table);
    w.finish().unwrap()
}

/// `doc` with the last CP of the PLC at pair `i` (`cb`-byte data) set to `cp`.
fn with_last_cp(doc: &[u8], (i, cb): (usize, u32), cp: u32) -> Vec<u8> {
    let (mut table, fib, cps) = plc(doc, i, cb);
    let at = (fib.pair(i).0 + 4 * (cps.len() as u32 - 1)) as usize;
    table[at..at + 4].copy_from_slice(&cp.to_le_bytes());
    with_table(doc, table)
}

fn typed(x: String) -> String {
    x.replace(&format!("{T}Mục lục"), &format!("{T}Mục lục mới"))
}

fn stories_with(f: impl FnOnce(&mut Doc)) -> Vec<u8> {
    let mut d = stories_doc();
    f(&mut d);
    write(&d)
}

#[test]
fn word_and_libreoffice_header_tables_save() {
    // Word ends PlcfHdd at the closing mark plus 3, LibreOffice plus 2; the empty header
    // stories share their CPs.
    for tail in [3, 2] {
        let doc = stories_with(|d| d.extra.hdd_tail = Some(tail));
        let (_, fib, before) = plc(&doc, pair::PLCF_HDD, 0);
        assert_eq!(before.last(), Some(&(fib.ccp.headers - 1 + tail)));
        let (out, _) = saved(&doc, typed);
        assert_eq!(
            plc(&out, pair::PLCF_HDD, 0).2,
            before,
            "header CPs are story-relative"
        );
        let a = crate::doc::convert(&doc).unwrap().docx;
        let b = crate::doc::convert(&out).unwrap().docx;
        for name in ["word/header1.xml", "word/footer1.xml", "word/header2.xml"] {
            assert_eq!(part(&a, name), part(&b, name), "{name}");
        }
    }
    // A last CP further out, or CPs out of order, still refuse the save.
    let doc = stories_with(|d| d.extra.hdd_tail = Some(4));
    let edited = edit_body(&crate::doc::convert(&doc).unwrap().docx, typed);
    let err = save(&doc, &edited).unwrap_err();
    assert!(err.to_string().contains("PlcfHdd"), "{err}");
    let doc = stories_with(|d| d.extra.hdd_tail = Some(3));
    let (mut table, fib, cps) = plc(&doc, pair::PLCF_HDD, 0);
    let at = fib.pair(pair::PLCF_HDD).0 as usize + 4 * 8;
    table[at..at + 4].copy_from_slice(&(cps[9] + 1).to_le_bytes());
    let bad = with_table(&doc, table);
    let err = save(&bad, &edited).unwrap_err();
    assert!(err.to_string().contains("PlcfHdd"), "{err}");
}

#[test]
fn the_gate_catches_a_header_table_past_its_story() {
    let doc = stories_with(|d| d.extra.hdd_tail = Some(3));
    let (out, edited) = saved(&doc, typed);
    let (_, fib, cps) = plc(&out, pair::PLCF_HDD, 0);
    let past = fib.ccp.headers + remap::TAIL_SLACK + 1;
    assert!(cps.last() < Some(&past));
    let bad = with_last_cp(&out, (pair::PLCF_HDD, 0), past);
    let r = gate::verify_save(&doc, &edited, &bad);
    assert!(
        r.problems.iter().any(|p| p.contains("PlcfHdd")),
        "{:?}",
        r.problems
    );
}

#[test]
fn bookmarks_ending_past_the_text_save() {
    // Word ends PlcfBkf and PlcfBkl two past the text.
    let doc = write(&stories_doc());
    let fib = plc(&doc, pair::PLCF_BKF, 4).1;
    let end = text_len(&fib) + 2;
    let doc = with_last_cp(&doc, (pair::PLCF_BKF, 4), end);
    let doc = with_last_cp(&doc, (pair::PLCF_BKL, 0), end);
    let (out, _) = saved(&doc, typed);
    let grown = text_len(&plc(&out, pair::PLCF_BKF, 4).1) + 2;
    assert_eq!(grown, end + " mới".chars().count() as u32);
    for (i, cb) in [(pair::PLCF_BKF, 4), (pair::PLCF_BKL, 0)] {
        assert_eq!(plc(&out, i, cb).2.last(), Some(&grown));
    }
    let body = part(
        &crate::doc::convert(&out).unwrap().docx,
        "word/document.xml",
    );
    assert!(body.contains("w:name=\"_Toc1\"") && body.contains("Mục lục mới"));
}

#[test]
fn smart_tag_state_is_dropped_and_div_tables_are_kept() {
    let doc = write(&stories_doc());
    let end = text_len(&plc(&doc, pair::PLCF_BKF, 4).1) + 2;
    // Plcffactoid: FACTOIDSPLS (2 bytes) over the whole text. PlcfPgp: one PGPInfo, no CPs.
    let factoids = [0u32.to_le_bytes(), end.to_le_bytes()].concat();
    let factoids = [factoids, vec![7, 0]].concat();
    let div: Vec<u8> = (1..=20).collect();
    let doc = stories_with(|d| {
        d.extra.raw = vec![(PLCFFACTOID, factoids), (PLCF_PGP, div.clone())];
    });
    let (out, _) = saved(&doc, typed);
    let file = Compound::open(&out, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    assert_eq!(
        fib.pair(PLCFFACTOID).1,
        0,
        "Word rebuilds the smart tag state"
    );
    let (fc, lcb) = fib.pair(PLCF_PGP);
    assert_eq!(st.table[fc as usize..(fc + lcb) as usize], div[..]);
}

/// Grammar checker cookies go with the proofing state Word rebuilds (BIN33).
#[test]
fn grammar_checker_cookies_are_dropped() {
    const PLCFCOOKIE: usize = 116;
    let end = text_len(&plc(&write(&stories_doc()), pair::PLCF_BKF, 4).1) + 2;
    // One cookie over the whole text; its data is opaque to the writer.
    let cookie = [0u32.to_le_bytes(), end.to_le_bytes()].concat();
    let cookie = [cookie, vec![9; 18]].concat();
    let doc = stories_with(|d| d.extra.raw = vec![(PLCFCOOKIE, cookie)]);
    let (out, _) = saved(&doc, typed);
    let file = Compound::open(&out, &Limits::default()).unwrap();
    let fib = Fib::parse(&streams(&file).unwrap().wd).unwrap();
    assert_eq!(fib.pair(PLCFCOOKIE).1, 0);
}

#[test]
fn the_word_layout_fixture_saves_and_a_link_refusal_names_it() {
    let doc = write(&word_layout_doc());
    let (out, _) = saved(&doc, typed);
    assert_eq!(plc(&out, pair::PLCF_HDD, 0).1.pair(PLCFFACTOID).1, 0);
    // Typing in the TOC link is still refused, saying so.
    let base = crate::doc::convert(&doc).unwrap().docx;
    let at = |x: &str, last: bool| {
        let k = if last {
            x.rfind("Giới thiệu</w:t>")
        } else {
            x.find("Giới thiệu</w:t>")
        };
        k.unwrap() + "Giới thiệu".len()
    };
    // Typing in the bookmarked heading saves (BIN23).
    let edited = edit_body(&base, |mut x| {
        x.insert_str(at(&x, false), " chung");
        x
    });
    let err = save(&doc, &edited).unwrap_err();
    assert!(err.to_string().contains("a link"), "{err}");
    let (out, _) = saved(&doc, |mut x| {
        x.insert_str(at(&x, true), " chung");
        x
    });
    assert!(part(
        &crate::doc::convert(&out).unwrap().docx,
        "word/document.xml"
    )
    .contains("Giới thiệu chung"));
}

/// Text typed before a bookmark that opens its paragraph: the bookmark starts after the new
/// text, where the twin has it, not at the paragraph's old first CP (BIN33).
#[test]
fn text_typed_before_a_bookmark_at_the_paragraph_start_keeps_it_after() {
    let doc = write(&stories_doc());
    let (out, _) = saved(&doc, |x| {
        x.replacen(
            "<w:bookmarkStart",
            "<w:r><w:t>AMBA</w:t></w:r><w:bookmarkStart",
            1,
        )
    });
    let body = part(
        &crate::doc::convert(&out).unwrap().docx,
        "word/document.xml",
    );
    assert!(body.contains("AMBA</w:t></w:r><w:bookmarkStart"), "{body}");
}
