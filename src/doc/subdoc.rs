//! The table-stream structures that tie stories and ranges to character positions:
//! headers and footers (`PlcfHdd`), footnotes and endnotes (`PlcffndRef/Txt`,
//! `PlcfendRef/Txt`), comments (`PlcfandRef/Txt`, the author table, `PlcfAtnBkf/Bkl`),
//! bookmarks (`SttbfBkmk`, `PlcfBkf/Bkl`), the field PLCs of each story and the revision
//! authors (`SttbfRMark`). Every CP here is absolute (story offsets added).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use super::fib::{pair, Fib};
use super::model::{Item, Story};
use super::plc::{i32_at, slice, u16_at, u8_at, Plc};
use super::DocError;

/// A reference character in the main text and the note or comment it opens (0-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ref {
    Footnote(usize),
    Endnote(usize),
    Comment(usize),
}

/// A comment: its text, author and initials.
#[derive(Debug, Clone, Default)]
pub(super) struct CommentInfo {
    pub text: Range<u32>,
    pub author: String,
    pub initials: String,
}

#[derive(Debug, Default)]
pub(super) struct Sub {
    pub footnotes: Vec<Range<u32>>,
    pub endnotes: Vec<Range<u32>>,
    pub comments: Vec<CommentInfo>,
    /// Header stories in `PlcfHdd` order: six note separators, then six per section (even
    /// header, odd header, even footer, odd footer, first header, first footer).
    pub hdd: Vec<Range<u32>>,
    pub bookmarks: Vec<String>,
    pub rmark_authors: Vec<String>,
    pub refs: HashMap<u32, Ref>,
    /// Zero-width marks before the character at a CP, in output order.
    pub marks: BTreeMap<u32, Vec<Item>>,
    /// CPs of real field characters; `None` for a story without a field PLC (then every
    /// 0x13/0x14/0x15 counts).
    pub fields: HashMap<&'static str, HashSet<u32>>,
    /// `Dop.fFacingPages`: odd and even pages get their own headers.
    pub facing_pages: bool,
    /// The first bytes of the `Dop` (document properties), up to `copts80`.
    pub dop: Vec<u8>,
}

/// Strings of an `STTB` ([MS-DOC] 2.2.4) with the extra data of each.
pub(super) fn sttb(table: &[u8], (fc, lcb): (u32, u32)) -> Vec<(String, Vec<u8>)> {
    let Ok(b) = slice(table, fc as usize, lcb as usize, "an STTB") else {
        return Vec::new();
    };
    let extended = u16_at(b, 0) == Some(0xFFFF);
    let o0 = if extended { 2 } else { 0 };
    let count = u16_at(b, o0).unwrap_or(0) as usize;
    let extra = u16_at(b, o0 + 2).unwrap_or(0) as usize;
    let mut o = o0 + 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let s = if extended {
            let Some(n) = u16_at(b, o) else { break };
            let units: Vec<u16> = (0..n as usize)
                .map_while(|i| u16_at(b, o + 2 + i * 2))
                .collect();
            if units.len() < n as usize {
                break;
            }
            o += 2 + n as usize * 2;
            String::from_utf16_lossy(&units)
        } else {
            let Some(n) = u8_at(b, o) else { break };
            let Some(bytes) = b.get(o + 1..o + 1 + n as usize) else {
                break;
            };
            o += 1 + n as usize;
            bytes.iter().map(|c| char::from(*c)).collect()
        };
        let data = b.get(o..o + extra).unwrap_or(&[]).to_vec();
        o += extra;
        out.push((s, data));
    }
    out
}

/// A `Xst` list (`GrpXstAtnOwners`): length-prefixed UTF-16 strings until the bytes end.
fn xsts(table: &[u8], (fc, lcb): (u32, u32)) -> Vec<String> {
    let Ok(b) = slice(table, fc as usize, lcb as usize, "the comment authors") else {
        return Vec::new();
    };
    let mut o = 0;
    let mut out = Vec::new();
    while let Some(n) = u16_at(b, o) {
        let units: Vec<u16> = (0..n as usize)
            .map_while(|i| u16_at(b, o + 2 + i * 2))
            .collect();
        if units.len() < n as usize {
            break;
        }
        out.push(String::from_utf16_lossy(&units));
        o += 2 + n as usize * 2;
    }
    out
}

fn story_start(stories: &[Story], kind: &str) -> Option<Range<u32>> {
    stories
        .iter()
        .find(|s| s.kind == kind)
        .map(|s| s.cp.clone())
}

/// Text ranges of a `Plcf*Txt`, absolute, clipped to their story. Each begins where the one
/// before ended at the earliest, so that no text is read twice.
pub(super) fn texts(plc: &Plc<'_>, story: &Range<u32>) -> Vec<Range<u32>> {
    let mut from = story.start;
    plc.cps
        .windows(2)
        .map(|w| {
            let a = story.start.saturating_add(w[0]).min(story.end).max(from);
            let b = story.start.saturating_add(w[1]).min(story.end);
            from = b.max(a);
            a..from
        })
        .collect()
}

/// `(start, end)` CP pairs of a bookmark-style `PlcfBkf` (FBKF data) and `PlcfBkl`.
fn ranges(
    table: &[u8],
    bkf: (u32, u32),
    bkl: (u32, u32),
    what: &str,
) -> Result<Vec<(u32, u32)>, DocError> {
    let f = Plc::read(table, bkf.0, bkf.1, 4, what)?;
    let l = Plc::read(table, bkl.0, bkl.1, 0, what)?;
    Ok((0..f.len())
        .map(|i| {
            let start = f.cps[i];
            let ibkl = u16_at(f.data(i), 0).unwrap_or(u16::MAX) as usize;
            let end = l.cps.get(ibkl).copied().unwrap_or(start).max(start);
            (start, end)
        })
        .collect())
}

impl Sub {
    /// Places a range's start and end marks (ends before starts at the same CP).
    fn mark(&mut self, (start, end): (u32, u32), open: Item, close: Item) {
        if start == end {
            let v = self.marks.entry(start).or_default();
            v.push(open);
            v.push(close);
            return;
        }
        self.marks.entry(start).or_default().push(open);
        let v = self.marks.entry(end).or_default();
        let at = v
            .iter()
            .position(|i| matches!(i, Item::BookmarkStart(_) | Item::CommentStart(_)))
            .unwrap_or(v.len());
        v.insert(at, close);
    }
}

/// The `fc/lcb` pair index of the field PLC for each story kind.
const FIELD_PLCS: [(&str, usize); 5] = [
    ("main", pair::PLCF_FLD_MOM),
    ("headers", pair::PLCF_FLD_HDR),
    ("footnotes", pair::PLCF_FLD_FTN),
    ("comments", pair::PLCF_FLD_ATN),
    ("endnotes", pair::PLCF_FLD_EDN),
];

pub(super) fn read(fib: &Fib, table: &[u8], stories: &[Story]) -> Result<Sub, DocError> {
    let mut sub = Sub::default();
    let p = |i| fib.pair(i);
    let (fc, lcb) = p(pair::DOP);
    sub.facing_pages = lcb > 0 && table.get(fc as usize).is_some_and(|b| b & 1 != 0);
    let dop_len = (lcb as usize).min(0x58);
    sub.dop = table
        .get(fc as usize..(fc as usize).saturating_add(dop_len))
        .unwrap_or_default()
        .to_vec();
    let story = |k| story_start(stories, k).unwrap_or(0..0);

    // Notes: the n-th reference opens the n-th text.
    for (refs, txt, kind) in [
        (pair::PLCFFND_REF, pair::PLCFFND_TXT, "footnotes"),
        (pair::PLCFEND_REF, pair::PLCFEND_TXT, "endnotes"),
    ] {
        let r = Plc::read(table, p(refs).0, p(refs).1, 2, "a note reference PLC")?;
        let t = Plc::read(table, p(txt).0, p(txt).1, 0, "a note text PLC")?;
        let mut list = texts(&t, &story(kind));
        list.truncate(r.len());
        for (i, cp) in r.cps.iter().take(list.len()).enumerate() {
            let it = if kind == "footnotes" {
                Ref::Footnote(i)
            } else {
                Ref::Endnote(i)
            };
            sub.refs.insert(*cp, it);
        }
        if kind == "footnotes" {
            sub.footnotes = list;
        } else {
            sub.endnotes = list;
        }
    }

    // Comments: ATRDPre10 gives the initials, the author index and the range tag.
    let authors = xsts(table, p(pair::GRP_XST_ATN_OWNERS));
    let r = Plc::read(
        table,
        p(pair::PLCFAND_REF).0,
        p(pair::PLCFAND_REF).1,
        30,
        "the PlcfandRef",
    )?;
    let t = Plc::read(
        table,
        p(pair::PLCFAND_TXT).0,
        p(pair::PLCFAND_TXT).1,
        0,
        "the PlcfandTxt",
    )?;
    let list = texts(&t, &story("comments"));
    let tags: Vec<i32> = sttb(table, p(pair::STTBF_ATN_BKMK))
        .iter()
        .map(|(_, extra)| i32_at(extra, 2).unwrap_or(-1))
        .collect();
    let atn_ranges = ranges(
        table,
        p(pair::PLCF_ATN_BKF),
        p(pair::PLCF_ATN_BKL),
        "a comment range PLC",
    )?;
    for (i, text) in list.into_iter().enumerate().take(r.len()) {
        let d = r.data(i);
        let n = u16_at(d, 0).unwrap_or(0).min(9) as usize;
        let initials: Vec<u16> = (0..n).filter_map(|k| u16_at(d, 2 + k * 2)).collect();
        let ibst = u16_at(d, 20).unwrap_or(0) as usize;
        sub.comments.push(CommentInfo {
            text,
            author: authors.get(ibst).cloned().unwrap_or_default(),
            initials: String::from_utf16_lossy(&initials),
        });
        sub.refs.insert(r.cps[i], Ref::Comment(i));
        let tag = i32_at(d, 26).unwrap_or(-1);
        if tag != -1 {
            if let Some(range) = tags
                .iter()
                .position(|t| *t == tag)
                .and_then(|k| atn_ranges.get(k))
            {
                sub.mark(*range, Item::CommentStart(i), Item::CommentEnd(i));
            }
        }
    }

    // Bookmarks.
    sub.bookmarks = sttb(table, p(pair::STTBF_BKMK))
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    let bk = ranges(
        table,
        p(pair::PLCF_BKF),
        p(pair::PLCF_BKL),
        "a bookmark PLC",
    )?;
    for (i, range) in bk.into_iter().enumerate().take(sub.bookmarks.len()) {
        sub.mark(range, Item::BookmarkStart(i), Item::BookmarkEnd(i));
    }

    // Header stories.
    let hs = story("headers");
    let (fc, lcb) = p(pair::PLCF_HDD);
    let h = Plc::read(table, fc, lcb, 0, "the PlcfHdd")?;
    sub.hdd = texts(&h, &hs);

    for (kind, idx) in FIELD_PLCS {
        let (fc, lcb) = p(idx);
        if lcb == 0 {
            continue;
        }
        let f = Plc::read(table, fc, lcb, 2, "a field PLC")?;
        let base = story(kind).start;
        let set = f
            .cps
            .iter()
            .take(f.len())
            .map(|c| base.saturating_add(*c))
            .collect();
        sub.fields.insert(kind, set);
    }
    sub.rmark_authors = sttb(table, p(pair::STTBF_RMARK))
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    Ok(sub)
}
