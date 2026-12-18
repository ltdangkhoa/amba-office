//! The binary save gate for `.doc` (`gate_bin`, BIN11): checks a file written by
//! [`super::save`] before it replaces the original. The docx gate has already checked the edit
//! on the twin; this gate checks the binary that carries it:
//!
//! 1. **Container**: [`crate::cfb::validate`] finds no error, the set of streams is the same,
//!    and every stream other than `WordDocument` and the table stream is byte-identical.
//! 2. **Structure**: the FIB is non-complex and every `fc/lcb` pair lies inside the table
//!    stream; the one piece covers every story plus the closing mark inside `WordDocument`;
//!    every main-text and header PLC is monotonic and inside its story (an anchor table may
//!    keep an out-of-order layout the original had), and every floating picture anchor of the
//!    original is still on an anchor character; every CHPX and PAPX page is inside
//!    the stream, its runs increase, its property blocks lie inside the page, and the pages
//!    cover the text without gaps; the style sheet is unchanged.
//! 3. **Ledger**: every table-stream structure the writer does not own is byte-identical,
//!    the main-text and header PLCs keep their size and data (only their CPs move; a field
//!    PLC may lose the fields of deleted paragraphs, the others in order), and the
//!    list tables keep every existing list and override byte for byte (new ones are appended).
//!    A table row the edit kept (same docx row properties as an original row) keeps that row's
//!    row-end PAPX: its merge flags (`fFirstMerged`, `fMerged`, `sprmTMerge`) and TAPX read
//!    again equal the original.
//! 4. **Round trip**: the output converted again shows the edited twin: the same body blocks
//!    (paragraph texts with their run and paragraph formatting; tables row by row and cell by
//!    cell), the same header and footer stories, the same lists (format, text, start and
//!    indent of each level), the notes and comments in reference order (a comment's author,
//!    initials, text and range), and every other part (styles, settings) unchanged.

use std::collections::BTreeSet;

use super::delay;
use super::encode::PAGE;
use super::lists;
use super::remap::{self, Kind};
use super::{streams, twin};
use crate::doc::fib::{pair, Fib};
use crate::doc::model::text_len;
use crate::doc::piece::Clx;
use crate::doc::plc::{u32_at, u8_at, Plc};
use crate::doc::subdoc::sttb;
use crate::gate_bin::BinReport;

/// Checks `out`, the `.doc` saved from `original` with the edit `edited_docx`.
pub fn verify_save(original: &[u8], edited_docx: &[u8], out: &[u8]) -> BinReport {
    let mut r = BinReport::default();
    let limits = crate::cfb::Limits::default();
    let report = crate::cfb::validate(out);
    if !report.ok() {
        r.fail(format!("container: {:?}", report.issues));
    }
    let (Ok(a), Ok(b)) = (
        crate::cfb::Compound::open(original, &limits),
        crate::cfb::Compound::open(out, &limits),
    ) else {
        r.fail("container: cannot open");
        return r.done();
    };
    let (Ok(sa), Ok(sb)) = (streams(&a), streams(&b)) else {
        r.fail("container: the Word streams are missing");
        return r.done();
    };
    let paths = |c: &crate::cfb::Compound<'_>| -> BTreeSet<String> {
        c.entries().map(|e| e.path.clone()).collect()
    };
    if paths(&a) != paths(&b) {
        r.fail("container: the set of streams and storages changed");
    }
    for e in a.entries().filter(|e| e.kind == crate::cfb::Kind::Stream) {
        let name = e.path.trim_start_matches('/');
        let (was, now) = (a.stream(&e.path).ok(), b.stream(&e.path).ok());
        // Stream names are case-insensitive: some writers store `worddocument`, `1table`.
        let owned = |n: &str| name.eq_ignore_ascii_case(n);
        if !owned("WordDocument") && !owned(sa.table_name) && was != now {
            if owned("Data") && picture_sizes_only(&sa.data, &sb.data) {
                continue;
            }
            r.fail(format!("container: stream {} changed", e.path));
        }
    }
    match (Fib::parse(&sa.wd), Fib::parse(&sb.wd)) {
        (Ok(fa), Ok(fb)) => {
            structure(&fb, &sb.wd, &sb.table, (&fa, &sa.table), &mut r);
            anchors((&fa, &sa), (&fb, &sb), &mut r);
            ledger(&fa, &sa.table, &fb, &sb.table, &mut r);
            blips(&fa, &sa, &fb, &sb, &mut r);
            kept_rows(original, edited_docx, (&fa, &sa), (&fb, &sb), &mut r);
        }
        _ => r.fail("fib: cannot read"),
    }
    round_trip(original, out, edited_docx, &mut r);
    r.done()
}

fn structure(fib: &Fib, wd: &[u8], table: &[u8], was: (&Fib, &[u8]), r: &mut BinReport) {
    if fib.complex {
        r.fail("fib: the saved file is still fast-saved");
    }
    for (i, (fc, lcb)) in fib.pairs().iter().enumerate() {
        if i != remap::FT_MODIFIED
            && *lcb > 0
            && (*fc as usize).saturating_add(*lcb as usize) > table.len()
        {
            r.fail(format!("fib: pair {i} lies outside the table stream"));
        }
    }
    let total = text_len(fib);
    let (fc, lcb) = fib.pair(pair::CLX);
    match Clx::parse(table, fc, lcb) {
        Ok(clx) => {
            let mut at = 0;
            for p in &clx.pieces {
                let end = p.fc as usize + ((p.cp_end - p.cp) * p.char_size()) as usize;
                if p.cp != at || end > wd.len() {
                    r.fail("piece table: the pieces leave a gap or leave the stream");
                }
                at = p.cp_end;
            }
            if at != total {
                r.fail(format!(
                    "piece table: covers {at} characters, the FIB gives {total}"
                ));
            }
        }
        Err(e) => r.fail(format!("piece table: {e}")),
    }
    // The anchor tables may keep an out-of-order layout the original already had.
    let original = |i: usize, cb: usize, name: &str| -> Option<Vec<u32>> {
        let (fc, lcb) = was.0.pair(i);
        let anchors = i == pair::PLC_SPA_MOM || i == pair::PLC_SPA_HDR;
        anchors
            .then(|| Plc::read(was.1, fc, lcb, cb, name).ok())
            .flatten()
            .map(|p| p.cps)
    };
    for (i, (fc, lcb)) in fib.pairs().iter().enumerate() {
        let (cb, limit, name) = match remap::kind(i) {
            (Kind::Main(cb), name) => (cb, total, name),
            (Kind::Header(cb), name) => (cb, fib.ccp.headers, name),
            _ => continue,
        };
        if *lcb == 0 {
            continue;
        }
        let was_cps = original(i, cb, name);
        // `PlcSpaHdr` may end one past the header story counted from the main text when the
        // original did (`pictures::remap_anchors`).
        let abs_end = |f: &Fib| f.ccp.text + f.ccp.footnotes + f.ccp.headers + 1;
        let end_ok = |c: u32| {
            c <= limit + remap::TAIL_SLACK
                || (i == pair::PLC_SPA_HDR
                    && c == abs_end(fib)
                    && was_cps.as_ref().and_then(|w| w.last()) == Some(&abs_end(was.0)))
        };
        match Plc::read(table, *fc, *lcb, cb, name) {
            Ok(plc)
                if in_order(&plc.cps, was_cps.as_deref())
                    && plc.cps.iter().rev().nth(1).is_none_or(|c| *c <= limit)
                    && plc.cps.last().is_some_and(|c| end_ok(*c)) => {}
            _ => r.fail(format!("plc: {name} is not monotonic inside its story")),
        }
    }
    // Every bookmark ends where it starts or later (`BKF.ibkl` names its PlcfBkl entry).
    let (bkf, bkl) = (fib.pair(pair::PLCF_BKF), fib.pair(pair::PLCF_BKL));
    if let (Ok(f), Ok(l)) = (
        Plc::read(table, bkf.0, bkf.1, 4, "PlcfBkf"),
        Plc::read(table, bkl.0, bkl.1, 0, "PlcfBkl"),
    ) {
        let inverted = (0..f.len()).find(|k| {
            let j = i16::from_le_bytes([f.data(*k)[0], f.data(*k)[1]]);
            let end = usize::try_from(j).ok().filter(|j| *j < l.len());
            end.is_some_and(|j| l.cps[j] < f.cps[*k])
        });
        if let Some(k) = inverted {
            r.fail(format!("plc: bookmark {k} ends before it starts"));
        }
    }
    // The writer stores the text as one piece: the pages cover exactly its bytes.
    let first_fc = Clx::parse(table, fc, lcb).ok().and_then(|c| {
        c.pieces
            .first()
            .map(|p| (p.fc, p.fc + total * p.char_size()))
    });
    for (idx, entry, what) in [
        (pair::PLCF_BTE_CHPX, 1usize, "CHPX"),
        (pair::PLCF_BTE_PAPX, 13usize, "PAPX"),
    ] {
        fkp(fib.pair(idx), entry, what, wd, table, first_fc, r);
    }
}

/// Whether the CPs `cps` increase, or compare pairwise as the original `was` did.
fn in_order(cps: &[u32], was: Option<&[u32]>) -> bool {
    let order = |v: &[u32]| -> Vec<bool> { v.windows(2).map(|w| w[0] <= w[1]).collect() };
    let sorted = order(cps).iter().all(|o| *o);
    sorted || was.is_some_and(|w| w.len() == cps.len() && order(w) == order(cps))
}

/// Every floating picture anchor of the original (a `PlcSpaMom` or `PlcSpaHdr` CP on an
/// 0x08 character) is still an anchor: the CPs moved with the text.
fn anchors(a: (&Fib, &super::Streams), b: (&Fib, &super::Streams), r: &mut BinReport) {
    let count = |(fib, s): (&Fib, &super::Streams)| -> Option<[usize; 2]> {
        let parts = crate::doc::model::Parts::read(fib, &s.wd, &s.table).ok()?;
        let headers = fib.ccp.text + fib.ccp.footnotes;
        let mut out = [0; 2];
        for (k, (i, start)) in [(pair::PLC_SPA_MOM, 0), (pair::PLC_SPA_HDR, headers)]
            .into_iter()
            .enumerate()
        {
            let (fc, lcb) = fib.pair(i);
            if lcb == 0 {
                continue;
            }
            let plc = Plc::read(&s.table, fc, lcb, 26, "PlcSpa").ok()?;
            out[k] = plc.cps[..plc.len()]
                .iter()
                .filter(|cp| parts.text.units.get((start + **cp) as usize) == Some(&0x08))
                .count();
        }
        Some(out)
    };
    if let (Some(was), Some(now)) = (count(a), count(b)) {
        if now != was {
            r.fail(format!(
                "anchors: {was:?} floating picture anchors before, {now:?} after"
            ));
        }
    }
}

/// Checks the pages of one `PlcBte`, and that they cover `text` (first FC, end FC).
fn fkp(
    (fc, lcb): (u32, u32),
    entry: usize,
    what: &str,
    wd: &[u8],
    table: &[u8],
    text: Option<(u32, u32)>,
    r: &mut BinReport,
) {
    let Ok(plc) = Plc::read(table, fc, lcb, 4, what) else {
        r.fail(format!("fkp: the {what} page table is damaged"));
        return;
    };
    let mut next = text.map(|t| t.0);
    for i in 0..plc.len() {
        let pn = (u32_at(plc.data(i), 0).unwrap_or(0) & 0x003F_FFFF) as usize;
        let Some(page) = wd.get(pn * PAGE..pn * PAGE + PAGE) else {
            r.fail(format!("fkp: a {what} page is outside the stream"));
            return;
        };
        let n = page[PAGE - 1] as usize;
        let head = 4 * (n + 1) + entry * n;
        if n == 0 || head > PAGE - 1 {
            r.fail(format!("fkp: a {what} page has a bad run count"));
            continue;
        }
        let fcs: Vec<u32> = (0..=n).filter_map(|k| u32_at(page, k * 4)).collect();
        if fcs.windows(2).any(|w| w[0] >= w[1]) || Some(fcs[0]) != next.or(Some(fcs[0])) {
            r.fail(format!("fkp: the runs of a {what} page do not follow on"));
        }
        next = fcs.last().copied();
        for k in 0..n {
            let at = 2 * u8_at(page, 4 * (n + 1) + entry * k).unwrap_or(0) as usize;
            if at != 0 && (at < head || at >= PAGE - 1) {
                r.fail(format!("fkp: a {what} property block is outside its page"));
            }
        }
    }
    if let (Some(t), Some(n)) = (text, next) {
        if n != t.1 {
            r.fail(format!("fkp: the {what} pages do not cover the text"));
        }
    }
}

/// Whether `Data` changed only in the goal sizes and scales (`dxaGoal`, `dyaGoal`, `mx`,
/// `my`) of shape-picture headers, as resizing an inline picture writes them.
fn picture_sizes_only(was: &[u8], now: &[u8]) -> bool {
    if was.len() != now.len() {
        return false;
    }
    let mut i = 0;
    while let Some(d) = (i..was.len()).find(|k| was[*k] != now[*k]) {
        // The header that holds `d`: a PICF whose size fields cover it.
        let Some(loc) = (d.saturating_sub(35)..=d.saturating_sub(28)).find(|l| {
            super::super::plc::u16_at(was, l + 4) == Some(0x44)
                && super::super::plc::u32_at(was, *l).is_some_and(|n| n as usize >= 0x44)
                && was[l + 6..l + 8] == now[l + 6..l + 8]
        }) else {
            return false;
        };
        i = loc + 36;
    }
    true
}

/// A depth-1 table row of the main text: its row properties read again and its row-end PAPX
/// (istd, `grpprl` with the piece's modifiers).
type RowEnd = (crate::doc::sprm::Tap, (u16, Vec<u8>));

fn row_ends(fib: &Fib, s: &super::Streams) -> Option<Vec<RowEnd>> {
    let parts = crate::doc::model::Parts::read(fib, &s.wd, &s.table).ok()?;
    let paras = parts.ctx().story("main", 0..fib.ccp.text).ok()?;
    let old = super::Old {
        parts: &parts,
        cache: Default::default(),
        fields: Default::default(),
    };
    paras
        .iter()
        .filter(|p| p.end == crate::doc::model::End::Row && p.pap.itap <= 1)
        .map(|p| Some((p.pap.tap.clone(), old.para(p.cp.end - 1).ok()?)))
        .collect()
}

/// The (key, cell count) of every row of the body's tables, in order.
fn docx_rows(docx: &[u8]) -> Option<Vec<(String, usize)>> {
    let ps = twin::parts(docx).ok()?;
    let root = crate::ods::dom::parse(super::part(&ps, "word/document.xml")?).ok()?;
    let mut out = Vec::new();
    for t in root
        .child("w:body")?
        .elements()
        .filter(|e| e.name == "w:tbl")
    {
        let t = twin::table(t).ok()?;
        out.extend(t.rows.iter().map(|r| (r.key.clone(), r.cells.len())));
    }
    Some(out)
}

/// A row the edit kept (its docx key and cell count match an original row) must carry that
/// row's row-end PAPX unchanged, merge flags and TAPX included. Documents whose rows do not
/// line up with their docx rows (nested tables) are left to the round trip.
fn kept_rows(
    original: &[u8],
    edited_docx: &[u8],
    (fa, sa): (&Fib, &super::Streams),
    (fb, sb): (&Fib, &super::Streams),
    r: &mut BinReport,
) {
    let base = crate::doc::convert(original).ok().map(|c| c.docx);
    let (Some(ra), Some(rb), Some(ka), Some(kb)) = (
        row_ends(fa, sa),
        row_ends(fb, sb),
        base.and_then(|d| docx_rows(&d)),
        docx_rows(edited_docx),
    ) else {
        return;
    };
    if ra.len() != ka.len() || rb.len() != kb.len() {
        return;
    }
    let flags = |t: &crate::doc::sprm::Tap| -> Vec<(bool, bool)> {
        t.cells.iter().map(|c| (c.first_merged, c.merged)).collect()
    };
    for (i, (key, (tap, pap))) in kb.iter().zip(&rb).enumerate() {
        let mut was = ka.iter().zip(&ra).filter(|(k, _)| *k == key).peekable();
        if was.peek().is_none() {
            continue;
        }
        if !was.any(|(_, (t, p))| p == pap && t == tap) {
            let merges = ka
                .iter()
                .zip(&ra)
                .any(|(k, (t, _))| k == key && flags(t) != flags(tap));
            r.fail(format!(
                "table: row {i} was kept from the original but its {} changed",
                if merges {
                    "merge flags"
                } else {
                    "row properties (TAPX)"
                }
            ));
        }
    }
}

fn ledger(fa: &Fib, ta: &[u8], fb: &Fib, tb: &[u8], r: &mut BinReport) {
    let get = |t: &[u8], (fc, lcb): (u32, u32)| -> Vec<u8> {
        t.get(fc as usize..fc as usize + lcb as usize)
            .map(|s| s.to_vec())
            .unwrap_or_default()
    };
    for i in 0..fa.pairs().len() {
        let (pa, pb) = (fa.pair(i), fb.pair(i));
        match remap::kind(i) {
            // The BLIP store's delay offsets move with the pictures: see `blips`.
            (Kind::Copy, _) if i == pair::DGG_INFO => {}
            // Revision and comment authors are append-only.
            (Kind::Copy, name) if i == pair::STTBF_RMARK => {
                let (a, b) = (sttb(ta, pa), sttb(tb, pb));
                if b.len() < a.len() || b[..a.len()] != a[..] {
                    r.fail(format!("ledger: {name} (pair {i}) lost an author"));
                }
            }
            (Kind::Copy, name) if i == pair::GRP_XST_ATN_OWNERS => {
                let (a, b) = (get(ta, pa), get(tb, pb));
                if !b.starts_with(&a) {
                    r.fail(format!("ledger: {name} (pair {i}) lost an author"));
                }
            }
            (Kind::Copy, name) => {
                if get(ta, pa) != get(tb, pb) {
                    r.fail(format!("ledger: {name} (pair {i}) changed"));
                }
            }
            (Kind::Main(cb) | Kind::Header(cb), name) => {
                let n = (pa.1 as usize).saturating_sub(4) / (4 + cb);
                let data =
                    |t: &[u8], p: (u32, u32)| get(t, p).get((n + 1) * 4..).map(|d| d.to_vec());
                // The section table's data points into WordDocument and moves with it.
                let same = if i == remap::PLCF_SED {
                    pa.1 == pb.1
                } else if i == pair::PLCF_FLD_MOM || i == pair::PLCF_FLD_HDR {
                    // Fields of a deleted paragraph go; the others keep their FLD in order.
                    let m = (pb.1 as usize).saturating_sub(4) / 6;
                    let a = data(ta, pa).unwrap_or_default();
                    let b = get(tb, pb)
                        .get((m + 1) * 4..)
                        .map(|d| d.to_vec())
                        .unwrap_or_default();
                    let mut left = a.chunks(2);
                    b.chunks(2).all(|f| left.any(|g| g == f))
                } else {
                    pa.1 == pb.1 && data(ta, pa) == data(tb, pb)
                };
                if !same {
                    r.fail(format!("ledger: {name} (pair {i}) lost entries or data"));
                }
            }
            (Kind::Drop, _) => {
                if pb.1 != 0 && get(ta, pa) != get(tb, pb) {
                    r.fail(format!("ledger: cache pair {i} changed"));
                }
            }
            (Kind::Owned | Kind::Unknown | Kind::Lists, _) => {}
        }
    }
    if !lists::kept(
        ta,
        fa.pair(pair::PLF_LST),
        fa.pair(pair::PLF_LFO),
        tb,
        fb.pair(pair::PLF_LST),
        fb.pair(pair::PLF_LFO),
    ) {
        r.fail("ledger: an existing list or list override changed");
    }
    if get(ta, fa.pair(pair::STSHF)) != get(tb, fb.pair(pair::STSHF)) {
        r.fail("ledger: the style sheet changed");
    }
}

/// The drawing group is unchanged but for the delay offsets, and every picture in the delay
/// stream is the same bytes at its new offset.
fn blips(fa: &Fib, sa: &super::Streams, fb: &Fib, sb: &super::Streams, r: &mut BinReport) {
    let (pa, pb) = (fa.pair(pair::DGG_INFO), fb.pair(pair::DGG_INFO));
    let (ra, rb) = (
        delay::refs(&sa.table, pa, sa.wd.len()),
        delay::refs(&sb.table, pb, sb.wd.len()),
    );
    if delay::without_offsets(&sa.table, pa, &ra) != delay::without_offsets(&sb.table, pb, &rb) {
        r.fail("ledger: the drawing group changed");
    }
    let bytes =
        |wd: &[u8], d: &delay::DelayRef| wd[d.at as usize..(d.at + d.size) as usize].to_vec();
    if ra.len() != rb.len()
        || ra
            .iter()
            .zip(&rb)
            .any(|(a, b)| bytes(&sa.wd, a) != bytes(&sb.wd, b))
    {
        r.fail("ledger: a picture in the delay stream was lost or changed");
    }
}

/// A block in comparable form: a paragraph as (paragraph properties, merged runs, comment
/// range marks), a table row by row and cell by cell, anything else as its canonical form.
fn block_key(b: &twin::Block) -> String {
    block_key_in(b, &[], None)
}

/// [`block_key`] with comment range marks named by the place of their comment's reference in
/// `order` (comment ids renumber on reading), ends before starts at one offset, and the
/// bookmark marks in `keep` (all when `None`): a bookmark the edit deleted collapses into a
/// neighbouring paragraph of the saved file.
fn block_key_in(b: &twin::Block, order: &[String], keep: Option<&BTreeSet<String>>) -> String {
    let para = |p: &twin::Para| {
        let mut marks: Vec<(usize, bool, Option<usize>)> = p
            .mark_offsets()
            .into_iter()
            .map(|(at, start, id)| (at, start, order.iter().position(|o| o == id)))
            .collect();
        marks.sort();
        // Pictures by their size in twips (the `.doc` keeps twips); their ids renumber.
        let pics: Vec<(i64, i64)> = p
            .specials
            .iter()
            .filter_map(|s| match s {
                twin::Special::Picture { cx, cy, .. } => Some(((cx + 317) / 635, (cy + 317) / 635)),
                _ => None,
            })
            .collect();
        let bookmarks: Vec<(usize, bool, &str)> = p
            .bookmark_offsets()
            .into_iter()
            .filter(|m| keep.is_none_or(|k| k.contains(m.2)))
            .collect();
        format!(
            "{:?} {:?} {marks:?} {pics:?} {bookmarks:?} {:?}",
            p.props,
            p.merged(),
            p.sect
        )
    };
    if b.el.name == "w:tbl" {
        if let Ok(t) = twin::table(&b.el) {
            let rows: Vec<Vec<Vec<String>>> = t
                .rows
                .iter()
                .map(|r| {
                    r.cells
                        .iter()
                        .map(|c| c.paras.iter().map(para).collect())
                        .collect()
                })
                .collect();
            return format!("tbl {rows:?}");
        }
    }
    match twin::para(&b.el) {
        Ok(p) => para(&p),
        Err(_) => without_rids(&b.el),
    }
}

/// The canonical form of `e` without relationship ids, which the converter numbers by part
/// order (a new numbering part shifts them); the package links are compared on their own.
fn without_rids(e: &crate::ods::dom::Element) -> String {
    fn strip(e: &mut crate::ods::dom::Element) {
        e.attrs.retain(|(k, _)| k != "r:id");
        for c in e.children.iter_mut() {
            if let crate::ods::dom::Node::Element(c) = c {
                strip(c);
            }
        }
    }
    fn strip_rev_ids(e: &mut crate::ods::dom::Element) {
        if matches!(e.name.as_str(), "w:ins" | "w:del") {
            e.attrs.retain(|(k, _)| k != "w:id");
        }
        for c in e.children.iter_mut() {
            if let crate::ods::dom::Node::Element(c) = c {
                strip_rev_ids(c);
            }
        }
    }
    /// Drawing ids, numbered in document order (a deleted picture shifts them).
    fn strip_drawing_ids(e: &mut crate::ods::dom::Element) {
        if matches!(e.name.as_str(), "wp:docPr" | "pic:cNvPr") {
            e.attrs.retain(|(k, _)| k != "id");
        }
        for c in e.children.iter_mut() {
            if let crate::ods::dom::Node::Element(c) = c {
                strip_drawing_ids(c);
            }
        }
    }
    let mut e = e.clone();
    strip(&mut e);
    strip_drawing_ids(&mut e);
    merge_runs(&mut e);
    // Revision ids are numbered in document order; a revision accepted elsewhere shifts them.
    strip_rev_ids(&mut e);
    format!("{e:?}")
}

/// Merges neighbouring runs of `e` (at any depth) that have equal properties and hold only
/// text, tabs and breaks, and joins neighbouring `w:t` (or `w:instrText`) inside a run. The
/// converter splits runs where the original's pieces meet; the saved file has one piece, so
/// the same text comes back in fewer runs.
pub(super) fn merge_runs(e: &mut crate::ods::dom::Element) {
    use crate::ods::dom::{Element, Node};
    /// The properties of a run that holds only text, tabs and breaks.
    fn text_run(r: &Element) -> Option<String> {
        let plain = r.name == "w:r"
            && r.children.iter().all(|c| match c {
                Node::Element(k) => matches!(
                    k.name.as_str(),
                    "w:rPr"
                        | "w:t"
                        | "w:instrText"
                        | "w:tab"
                        | "w:br"
                        | "w:noBreakHyphen"
                        | "w:softHyphen"
                ),
                Node::Text(_) => false,
            });
        plain.then(|| format!("{:?}", r.child("w:rPr")))
    }
    /// Joins neighbouring text elements of the same name; `xml:space` follows the text.
    fn join_text(r: &mut Element) {
        let mut kids: Vec<Node> = Vec::with_capacity(r.children.len());
        for c in std::mem::take(&mut r.children) {
            let Node::Element(mut k) = c else { continue };
            if matches!(k.name.as_str(), "w:t" | "w:instrText") {
                k.attrs.retain(|(a, _)| a != "xml:space");
                if let Some(Node::Element(last)) = kids.last_mut() {
                    if last.name == k.name {
                        last.children = vec![Node::Text(last.text() + &k.text())];
                        continue;
                    }
                }
                k.children = vec![Node::Text(k.text())];
            }
            kids.push(Node::Element(k));
        }
        r.children = kids;
    }
    let mut out: Vec<Node> = Vec::with_capacity(e.children.len());
    for mut c in std::mem::take(&mut e.children) {
        let Node::Element(el) = &mut c else {
            out.push(c);
            continue;
        };
        merge_runs(el);
        if let Some(key) = text_run(el) {
            if let Some(Node::Element(last)) = out.last_mut() {
                if text_run(last).as_ref() == Some(&key) {
                    let more = el
                        .children
                        .drain(..)
                        .filter(|n| !matches!(n, Node::Element(k) if k.name == "w:rPr"));
                    last.children.extend(more);
                    join_text(last);
                    continue;
                }
            }
            join_text(el);
        }
        out.push(c);
    }
    e.children = out;
}

/// The lists of a `numbering.xml` as compared: per `w:num`, each level's start, format, text
/// and indents, and its start-at overrides.
fn lists_key(xml: &[u8]) -> String {
    let Ok(root) = crate::ods::dom::parse(xml) else {
        return String::from_utf8_lossy(xml).into_owned();
    };
    let abs: Vec<&crate::ods::dom::Element> = root
        .elements()
        .filter(|e| e.name == "w:abstractNum")
        .collect();
    let mut out = Vec::new();
    for n in root.elements().filter(|e| e.name == "w:num") {
        let a = n.child("w:abstractNumId").and_then(|a| a.attr("w:val"));
        let levels: Vec<String> = abs
            .iter()
            .find(|e| e.attr("w:abstractNumId") == a)
            .into_iter()
            .flat_map(|e| e.elements().filter(|l| l.name == "w:lvl"))
            .map(|l| {
                let v = |c: &str| l.child(c).and_then(|e| e.attr("w:val")).unwrap_or("");
                let (pp, _) = twin::para_props(l.child("w:pPr"));
                format!(
                    "{}|{}|{}|{}|{:?}|{:?}",
                    v("w:start"),
                    v("w:numFmt"),
                    v("w:lvlText"),
                    l.attr("w:ilvl").unwrap_or(""),
                    pp.left,
                    pp.first
                )
            })
            .collect();
        let starts: Vec<(Option<&str>, Option<&str>)> = n
            .elements()
            .filter(|o| o.name == "w:lvlOverride")
            .map(|o| {
                let s = o.child("w:startOverride").and_then(|s| s.attr("w:val"));
                (o.attr("w:ilvl"), s)
            })
            .collect();
        out.push(format!(
            "{} {levels:?} {starts:?}",
            n.attr("w:numId").unwrap_or("")
        ));
    }
    out.join("\n")
}

/// The notes of a notes part in the order the body references them, each as its blocks
/// (the converter numbers notes by that order; an edit may not).
fn notes_key(root: &crate::ods::dom::Element, endnote: bool, xml: &[u8]) -> String {
    let tag = if endnote {
        "w:endnoteReference"
    } else {
        "w:footnoteReference"
    };
    let mut ids = Vec::new();
    twin::ref_ids(root, tag, &mut ids);
    let Ok(notes) = twin::notes(xml) else {
        return String::from_utf8_lossy(xml).into_owned();
    };
    ids.iter()
        .map(|id| match notes.iter().find(|n| &n.0 == id) {
            Some(n) => n.1.iter().map(block_key).collect::<Vec<_>>().join("\n"),
            None => format!("missing note {id}"),
        })
        .collect::<Vec<_>>()
        .join("\n--\n")
}

/// The comments of a `comments.xml` in the order of their references (`order`): author,
/// initials and blocks; the date and paragraph ids are not kept by a `.doc`.
fn comments_key(order: &[String], xml: &[u8]) -> String {
    let Ok(all) = twin::comments(xml) else {
        return String::from_utf8_lossy(xml).into_owned();
    };
    let mut out: Vec<String> = order
        .iter()
        .map(|id| match all.iter().find(|c| &c.id == id) {
            Some(c) => {
                let b: Vec<String> = c.blocks.iter().map(block_key).collect();
                format!("{} | {} | {}", c.author, c.initials, b.join("\n"))
            }
            None => format!("missing comment {id}"),
        })
        .collect();
    out.extend(
        all.iter()
            .filter(|c| !order.contains(&c.id))
            .map(|c| format!("comment {} without a reference", c.id)),
    );
    out.join("\n--\n")
}

/// A docx in comparable form: the body blocks with the body's `w:sectPr` last, and each other
/// part (headers and footers as blocks, numbering as lists, the rest as bytes).
pub(super) type Comparable = (Vec<String>, Vec<(String, String)>);

pub(super) fn comparable(
    docx: &[u8],
    keep: Option<&BTreeSet<String>>,
) -> Result<Comparable, String> {
    let parts = twin::parts(docx)?;
    let xml = parts
        .iter()
        .find(|p| p.0 == "word/document.xml")
        .map(|p| p.1.clone())
        .ok_or("no word/document.xml")?;
    let (blocks, _) = twin::body(&xml)?;
    let root = crate::ods::dom::parse(&xml).map_err(|e| e.to_string())?;
    let mut order = Vec::new();
    twin::ref_ids(&root, "w:commentReference", &mut order);
    let mut out: Vec<String> = blocks
        .iter()
        .map(|b| block_key_in(b, &order, keep))
        .collect();
    let sect = root.child("w:body").and_then(|b| b.child("w:sectPr"));
    out.push(sect.map(without_rids).unwrap_or_default());
    let rest = parts
        .into_iter()
        .filter(|p| p.0 != "word/document.xml" && !p.0.starts_with("docProps/"))
        .map(|(name, bytes)| {
            let key = if super::is_story_part(&name) {
                twin::story(&bytes)
                    .map(|b| b.iter().map(block_key).collect::<Vec<_>>().join("\n"))
                    .unwrap_or_else(|e| e)
            } else if let Some(k) = super::notes::KINDS.iter().find(|k| k.part == name) {
                notes_key(&root, k.endnote, &bytes)
            } else if name == super::COMMENTS {
                comments_key(&order, &bytes)
            } else if name == super::NUMBERING {
                lists_key(&bytes)
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            (name, key)
        })
        .collect();
    Ok((out, rest))
}

/// The package link part `xml` (relationships or content types, as the converter writes
/// them) without the links of the deleted picture `media`; refused while the edited body
/// still points at it.
fn drop_link(
    xml: &str,
    media: &str,
    kept: &[(String, String)],
    edited_body: &str,
) -> Result<String, String> {
    let element = |at: usize, open: &str| -> Option<(usize, usize)> {
        let start = xml[..at].rfind(open)?;
        Some((start, at + xml[at..].find("/>")? + 2))
    };
    let target = format!("Target=\"{}\"", media.trim_start_matches("word/"));
    if let Some((a, b)) = xml
        .find(&target)
        .and_then(|at| element(at, "<Relationship "))
    {
        let id = xml[a..b]
            .split("Id=\"")
            .nth(1)
            .and_then(|v| v.split('"').next())
            .unwrap_or_default();
        if edited_body.contains(&format!("\"{id}\"")) {
            return Err(format!("the picture {media} is shown but was not saved"));
        }
        return Ok(format!("{}{}", &xml[..a], &xml[b..]));
    }
    let ext = media.rsplit('.').next().unwrap_or_default();
    let still = kept
        .iter()
        .any(|p| p.0.starts_with("word/media/") && p.0.ends_with(&format!(".{ext}")));
    let default = format!("<Default Extension=\"{ext}\"");
    match xml
        .find(&default)
        .and_then(|at| element(at + default.len(), "<Default "))
    {
        Some((a, b)) if !still => Ok(format!("{}{}", &xml[..a], &xml[b..])),
        _ => Ok(xml.to_string()),
    }
}

const DOC_RELS: &str = "word/_rels/document.xml.rels";

/// The id of the body link to `media` in the relationships part `rels`.
fn link_id<'a>(rels: &'a str, media: &str) -> Option<&'a str> {
    let target = format!("Target=\"{}\"", media.trim_start_matches("word/"));
    let at = rels.find(&target)?;
    let start = rels[..at].rfind("<Relationship ")?;
    rels[start..at].split("Id=\"").nth(1)?.split('"').next()
}

/// The converter numbers pictures in document order, so a picture after a deleted one comes
/// back under another media name and link id. Gives the media parts of `again` and their body
/// links the names the edit has: the edit's pictures its body still shows, paired in order.
fn rename_media(
    again: &mut [(String, String)],
    edit: &[(String, String)],
    base: &[(String, String)],
    edited_body: &str,
) {
    let number = |n: &str| -> u32 {
        let d: String = n.chars().filter(char::is_ascii_digit).collect();
        d.parse().unwrap_or(0)
    };
    let media = |ps: &[(String, String)]| -> Vec<String> {
        let mut v: Vec<String> = ps
            .iter()
            .map(|p| p.0.clone())
            .filter(|n| n.starts_with("word/media/"))
            .collect();
        v.sort_by_key(|n| number(n));
        v
    };
    let rels = |ps: &[(String, String)]| {
        ps.iter()
            .find(|p| p.0 == DOC_RELS)
            .map(|p| p.1.clone())
            .unwrap_or_default()
    };
    let base_rels = rels(base);
    let shown: Vec<String> = media(edit)
        .into_iter()
        .filter(|m| {
            link_id(&base_rels, m).is_none_or(|id| edited_body.contains(&format!("\"{id}\"")))
        })
        .collect();
    let now = media(again);
    if now.len() != shown.len() || now == shown {
        return;
    }
    let mut links = rels(again);
    for (a, e) in now.iter().zip(&shown) {
        let ids = (link_id(&links, a), link_id(&base_rels, e));
        if let (Some(ia), Some(ie)) = ids {
            let (ia, ie) = (ia.to_string(), ie.to_string());
            links = links.replacen(&format!("Id=\"{ia}\""), &format!("Id=\"\u{0}{ie}\""), 1);
        }
        links = links.replacen(
            &format!("Target=\"{}\"", a.trim_start_matches("word/")),
            &format!("Target=\"\u{0}{}\"", e.trim_start_matches("word/")),
            1,
        );
        if let Some(p) = again.iter_mut().find(|p| p.0 == *a) {
            p.0 = format!("\u{0}{e}");
        }
    }
    for p in again.iter_mut() {
        p.0 = p.0.replace('\u{0}', "");
        if p.0 == DOC_RELS {
            p.1 = links.replace('\u{0}', "");
        }
    }
}

/// The ids of the bookmark marks in the body of `docx`.
pub(super) fn bookmark_ids(docx: &[u8]) -> BTreeSet<String> {
    fn walk(e: &crate::ods::dom::Element, out: &mut BTreeSet<String>) {
        for c in e.elements() {
            if matches!(c.name.as_str(), "w:bookmarkStart" | "w:bookmarkEnd") {
                out.extend(c.attr("w:id").map(str::to_string));
            }
            walk(c, out);
        }
    }
    let mut out = BTreeSet::new();
    let xml = twin::parts(docx)
        .ok()
        .and_then(|ps| ps.into_iter().find(|p| p.0 == "word/document.xml"));
    if let Some(root) = xml.and_then(|p| crate::ods::dom::parse(&p.1).ok()) {
        walk(&root, &mut out);
    }
    out
}

fn round_trip(original: &[u8], out: &[u8], edited_docx: &[u8], r: &mut BinReport) {
    let again = match crate::doc::convert(out) {
        Ok(c) => c.docx,
        Err(e) => {
            r.fail(format!("round trip: the saved file does not convert: {e}"));
            return;
        }
    };
    let base = crate::doc::convert(original)
        .ok()
        .and_then(|c| comparable(&c.docx, None).ok());
    let keep = bookmark_ids(edited_docx);
    let (Ok((ga, mut pa)), Ok((ge, pe)), Some((_, pb))) = (
        comparable(&again, Some(&keep)),
        comparable(edited_docx, None),
        base,
    ) else {
        r.fail("round trip: cannot read the docx bodies");
        return;
    };
    if ga.len() != ge.len() {
        r.fail(format!(
            "round trip: {} blocks, the edit has {}",
            ga.len(),
            ge.len()
        ));
    } else if let Some(k) = (0..ga.len()).find(|k| ga[*k] != ge[*k]) {
        // Both texts from a little before where they first differ.
        let (a, e) = (ga[k].as_bytes(), ge[k].as_bytes());
        let at = (0..a.len().min(e.len()))
            .find(|i| a[*i] != e[*i])
            .unwrap_or(0);
        let from = at.saturating_sub(60);
        let cut = |v: &str| {
            let start = (0..=from)
                .rev()
                .find(|i| v.is_char_boundary(*i))
                .unwrap_or(0);
            v[start..].chars().take(240).collect::<String>()
        };
        r.fail(format!(
            "round trip: block {k} differs from the edit at {at}: {} | edit: {}",
            cut(&ga[k]),
            cut(&ge[k])
        ));
    }
    // Every other part comes back as the edit has it. The package links (relationships and
    // content types) come back as converted from the original, except when the edit added
    // the numbering part, whose link the converter writes in its own way.
    let added_numbering =
        !pb.iter().any(|p| p.0 == super::NUMBERING) && pe.iter().any(|p| p.0 == super::NUMBERING);
    let get = |ps: &[(String, String)], n: &str| ps.iter().find(|p| p.0 == n).map(|p| p.1.clone());
    // Pictures the edit deleted: their media part and package links go with them.
    let edited_body = twin::parts(edited_docx)
        .ok()
        .and_then(|ps| super::part(&ps, "word/document.xml").map(<[u8]>::to_vec))
        .unwrap_or_default();
    let edited_body = String::from_utf8_lossy(&edited_body);
    rename_media(&mut pa, &pe, &pb, &edited_body);
    let gone: Vec<&str> = pe
        .iter()
        .map(|p| p.0.as_str())
        .filter(|n| n.starts_with("word/media/") && get(&pa, n).is_none())
        .collect();
    let mut names: BTreeSet<&str> = pa.iter().map(|p| p.0.as_str()).collect();
    names.extend(
        pe.iter()
            .map(|p| p.0.as_str())
            .filter(|n| !gone.contains(n)),
    );
    for name in names {
        let link = name.ends_with(".rels") || name == "[Content_Types].xml";
        let mut want = if link { get(&pb, name) } else { get(&pe, name) };
        if link {
            for media in &gone {
                match want
                    .as_deref()
                    .map(|w| drop_link(w, media, &pa, &edited_body))
                {
                    Some(Ok(w)) => want = Some(w),
                    Some(Err(why)) => r.fail(format!("round trip: {why}")),
                    None => {}
                }
            }
        }
        if link && added_numbering {
            continue;
        }
        // The `.doc` keeps no extended comment state; the writer checked the added part.
        if name == super::COMMENTS_EX && !pb.iter().any(|p| p.0 == name) {
            continue;
        }
        if get(&pa, name) != want {
            // The first line that differs, for the log.
            let (got, want) = (get(&pa, name).unwrap_or_default(), want.unwrap_or_default());
            let (x, y) = got
                .lines()
                .zip(want.lines())
                .find(|(x, y)| x != y)
                .unwrap_or(("(length)", "(length)"));
            let cut = |v: &str| {
                v.chars()
                    .rev()
                    .take(300)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>()
            };
            r.fail(format!(
                "round trip: part {name} differs from the edit: {} | edit: {}",
                cut(x),
                cut(y)
            ));
        }
    }
}
