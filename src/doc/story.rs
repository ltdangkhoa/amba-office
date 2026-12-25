//! Paragraphs and runs of one story (a CP range of the text): character and paragraph
//! properties, fields as begin/instruction/separator/result/end, note and comment
//! references, bookmark and comment-range marks, revisions and object anchors.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;

use super::fkp::Runs;
use super::model::{End, Item, Link, Para, Run};
use super::piece::{Clx, Text};
use super::plc::{u16_at, u32_at};
use super::sprm::{Chp, Pap};
use super::stsh::Stsh;
use super::subdoc::{Ref, Sub};
use super::DocError;

/// Field nesting deeper than this is refused.
pub const MAX_FIELD_DEPTH: usize = 64;

pub(super) struct Ctx<'a> {
    pub text: &'a Text,
    pub clx: &'a Clx,
    pub chpx: &'a Runs,
    pub papx: &'a Runs,
    pub stsh: &'a Stsh,
    pub sub: &'a Sub,
    /// Section ends of the main text (exclusive CPs).
    pub sect_ends: &'a HashSet<u32>,
    /// The `Data` stream, which holds pictures and huge paragraph properties.
    pub data: &'a [u8],
    /// The properties of the last run with a huge block, by its number: the paragraphs of a
    /// run share the block.
    pub huge: RefCell<Option<(usize, Pap)>>,
}

/// The properties a `sprmPHugePapx` points to: a `grpprl` in the `Data` stream after its
/// 2-byte length, used when a paragraph's properties (often a table row) outgrow the FKP.
fn huge_papx<'d>(grpprl: &[u8], data: &'d [u8]) -> Option<&'d [u8]> {
    let s = super::sprm::iter(grpprl).find(|s| s.op == 0x6646)?;
    let at = u32_at(s.arg, 0)? as usize;
    let cb = usize::from(u16_at(data, at)?);
    data.get(at + 2..(at + 2).checked_add(cb)?)
}

/// One character or mark of a paragraph being read.
enum Tok {
    Char { u: u16, cp: u32, instr: bool },
    Mark(Item, u32),
}

impl Ctx<'_> {
    pub(super) fn prm(&self, cp: u32) -> std::borrow::Cow<'_, [u8]> {
        let pi = self.text.piece[cp as usize] as usize;
        self.clx.prm_grpprl(self.clx.pieces[pi].prm)
    }

    /// The paragraph whose mark is at `cp`: style and properties.
    pub(super) fn pap(&self, cp: u32) -> (u16, Pap) {
        let mut pap = Pap::default();
        let istd = match self.papx.find(self.text.fcs[cp as usize]) {
            Some(i) => {
                let r = self.papx.get(i);
                let mut kept = self.huge.borrow_mut();
                match &*kept {
                    Some((run, known)) if *run == i => pap = known.clone(),
                    _ => {
                        pap.apply(&r.grpprl);
                        if let Some(huge) = huge_papx(&r.grpprl, self.data) {
                            pap.apply(huge);
                            *kept = Some((i, pap.clone()));
                        }
                    }
                }
                r.istd
            }
            None => 0,
        };
        pap.apply(&self.prm(cp));
        let istd = if self.stsh.get(istd).is_some() {
            istd
        } else {
            0
        };
        (istd, pap)
    }

    /// Character properties at `cp`, toggles resolved against the styles.
    pub(super) fn chp(&self, cp: u32, style: &Chp) -> Chp {
        let grpprl = self
            .chpx
            .find(self.text.fcs[cp as usize])
            .map(|i| self.chpx.get(i).grpprl.as_slice())
            .unwrap_or(&[]);
        let prm = self.prm(cp);
        let mut probe = Chp::default();
        probe.apply(grpprl, style);
        probe.apply(&prm, style);
        let base = match probe.istd {
            Some(c) if c != 10 => style.merged(&self.stsh.chp(c)),
            _ => style.clone(),
        };
        let mut chp = Chp::default();
        chp.apply(grpprl, &base);
        chp.apply(&prm, &base);
        chp
    }

    /// Key of the formatting at `cp`: CHPX run and piece.
    fn key(&self, cp: u32) -> (Option<usize>, u32) {
        (
            self.chpx.find(self.text.fcs[cp as usize]),
            self.text.piece[cp as usize],
        )
    }

    fn is_field_char(&self, kind: &str, cp: u32) -> bool {
        self.sub
            .fields
            .get(kind)
            .is_none_or(|set| set.contains(&cp))
    }

    /// The paragraphs of story `kind` over `range`.
    pub fn story(&self, kind: &'static str, range: Range<u32>) -> Result<Vec<Para>, DocError> {
        let mut paras = Vec::new();
        let mut buf: Vec<Tok> = Vec::new();
        let mut start = range.start;
        // Field stack: true while in the instruction part.
        let mut fields: Vec<bool> = Vec::new();
        for cp in range.clone() {
            // A preview's deadline or cancel (`crate::preview`); the preview discards the
            // result.
            if crate::preview::guard::expired_every(cp as usize, 4096) {
                return Err(DocError::Corrupt(
                    "stopped: the preview deadline passed or it was cancelled".into(),
                ));
            }
            if let Some(marks) = self.sub.marks.get(&cp) {
                buf.extend(marks.iter().map(|m| Tok::Mark(m.clone(), cp)));
            }
            let u = self.text.units[cp as usize];
            let field = matches!(u, 0x13..=0x15) && self.is_field_char(kind, cp);
            let end = match u {
                0x13 if field => {
                    if fields.len() >= MAX_FIELD_DEPTH {
                        return Err(DocError::Limit("fields nested deeper than 64".into()));
                    }
                    fields.push(true);
                    buf.push(Tok::Mark(Item::FieldBegin, cp));
                    None
                }
                0x14 if field => {
                    if let Some(top) = fields.last_mut().filter(|t| **t) {
                        *top = false;
                        buf.push(Tok::Mark(Item::FieldSep, cp));
                    }
                    None
                }
                0x15 if field => {
                    if fields.pop().is_some() {
                        buf.push(Tok::Mark(Item::FieldEnd, cp));
                    }
                    None
                }
                0x0D => Some(End::Para),
                0x07 => {
                    let (_, pap) = self.pap(cp);
                    if pap.in_table {
                        Some(if pap.ttp { End::Row } else { End::Cell })
                    } else {
                        None
                    }
                }
                0x0C if kind == "main"
                    && self.sect_ends.contains(&(cp + 1))
                    && cp + 1 < range.end =>
                {
                    Some(End::Section)
                }
                _ => {
                    let instr = fields.last().copied().unwrap_or(false);
                    buf.push(Tok::Char { u, cp, instr });
                    None
                }
            };
            if let Some(end) = end {
                paras.push(self.paragraph(kind, &buf, start..cp + 1, end));
                buf.clear();
                start = cp + 1;
            }
        }
        if let Some(marks) = self.sub.marks.get(&range.end) {
            buf.extend(marks.iter().map(|m| Tok::Mark(m.clone(), range.end)));
        }
        // Fields left open at the end of the story are closed there.
        let last = range.end.saturating_sub(1).max(range.start);
        buf.extend(fields.iter().map(|_| Tok::Mark(Item::FieldEnd, last)));
        if !buf.is_empty() {
            match paras.last_mut() {
                Some(p)
                    if buf.iter().all(|t| matches!(t, Tok::Mark(..)))
                        && range.end > range.start =>
                {
                    let marks = self.paragraph(kind, &buf, p.cp.clone(), p.end);
                    for r in marks.runs {
                        p.runs.push(r);
                    }
                }
                _ if range.end > range.start => {
                    paras.push(self.paragraph(kind, &buf, start..range.end, End::Para))
                }
                _ => {}
            }
        }
        for p in &mut paras {
            links(p);
        }
        Ok(paras)
    }

    /// The item a special character stands for in story `kind`.
    fn special(&self, kind: &str, u: u16, cp: u32, chp: &Chp) -> Option<Item> {
        let note_story = matches!(kind, "footnotes" | "endnotes");
        match u {
            0x02 => match self.sub.refs.get(&cp) {
                Some(r @ (Ref::Footnote(_) | Ref::Endnote(_))) if kind == "main" => {
                    Some(Item::NoteRef(*r))
                }
                _ if note_story => Some(Item::NoteMark),
                _ => None,
            },
            0x05 => match self.sub.refs.get(&cp) {
                Some(r @ Ref::Comment(_)) if kind == "main" => Some(Item::NoteRef(*r)),
                _ if kind == "comments" => Some(Item::NoteMark),
                _ => None,
            },
            0x01 => Some(Item::Object {
                cp,
                inline: true,
                pic: chp.pic,
            }),
            0x08 => Some(Item::Object {
                cp,
                inline: false,
                pic: None,
            }),
            _ => None,
        }
    }

    fn paragraph(&self, kind: &str, buf: &[Tok], cp: Range<u32>, end: End) -> Para {
        let (istd, pap) = self.pap(cp.end - 1);
        let style = self.stsh.chp(istd);
        let mut runs: Vec<Run> = Vec::new();
        let mut key = None;
        let mut units: Vec<u16> = Vec::new();
        let mut unit_instr = false;
        let flush = |runs: &mut Vec<Run>, units: &mut Vec<u16>, instr: bool| {
            if !units.is_empty() {
                if let Some(r) = runs.last_mut() {
                    let s = String::from_utf16_lossy(units);
                    r.items
                        .push(if instr { Item::Instr(s) } else { Item::Text(s) });
                }
                units.clear();
            }
        };
        for tok in buf {
            let (at, instr) = match tok {
                Tok::Char { cp, instr, .. } => (*cp, *instr),
                Tok::Mark(_, cp) => (*cp, unit_instr),
            };
            // Marks join the run before them; characters, and field characters (which have
            // their own CHPX), start a run when the formatting or the field part changes.
            let k = (self.key(at.min(cp.end - 1)), instr);
            let starts = match tok {
                Tok::Char { .. } => key != Some(k),
                Tok::Mark(Item::FieldBegin | Item::FieldSep | Item::FieldEnd, _) => {
                    runs.is_empty() || key.is_some_and(|(f, _)| f != k.0)
                }
                Tok::Mark(..) => runs.is_empty(),
            };
            if starts {
                flush(&mut runs, &mut units, unit_instr);
                runs.push(Run {
                    chp: self.chp(at.min(cp.end - 1), &style),
                    items: Vec::new(),
                });
                key = Some(k);
            }
            let item = match tok {
                Tok::Mark(item, _) => Some(item.clone()),
                Tok::Char { u, cp, .. } => match u {
                    0x09 => Some(Item::Tab),
                    0x0B => Some(Item::Break),
                    0x0C => Some(Item::Page),
                    0x0E => Some(Item::Column),
                    0x1E => Some(Item::NbHyphen),
                    0x1F => Some(Item::SoftHyphen),
                    u if *u < 0x20 => {
                        let chp = &runs.last().map(|r| r.chp.clone()).unwrap_or_default();
                        match self.special(kind, *u, *cp, chp) {
                            Some(i) => Some(i),
                            None => continue,
                        }
                    }
                    _ => None,
                },
            };
            match item {
                Some(i) => {
                    flush(&mut runs, &mut units, unit_instr);
                    if let Some(r) = runs.last_mut() {
                        r.items.push(i);
                    }
                }
                None => {
                    if let Tok::Char { u, .. } = tok {
                        unit_instr = instr;
                        units.push(*u);
                    }
                }
            }
        }
        flush(&mut runs, &mut units, unit_instr);
        runs.retain(|r| !r.items.is_empty());
        let mark = self.chp(cp.end - 1, &style);
        let rev = |on: bool, by: Option<(u16, u32)>| on.then(|| by.unwrap_or((0, 0)));
        Para {
            istd,
            pap,
            runs,
            end,
            mark_ins: rev(mark.ins, mark.ins_by),
            mark_del: rev(mark.del, mark.del_by),
            mark,
            cp,
        }
    }
}

/// A `HYPERLINK` field instruction: `"address"`, `\l "bookmark"`.
fn parse_link(instr: &str) -> Option<Link> {
    let rest = instr.trim_start().strip_prefix("HYPERLINK")?;
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in rest.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let mut link = Link::default();
    let mut i = 0;
    while i < words.len() {
        match words[i].as_str() {
            "\\l" => {
                link.anchor = words.get(i + 1).cloned();
                i += 1;
            }
            w if w.starts_with('\\') => {
                // Switches with an argument: \t target frame, \o tooltip.
                if matches!(w, "\\t" | "\\o") {
                    i += 1;
                }
            }
            w if link.address.is_none() => link.address = Some(w.to_string()),
            _ => {}
        }
        i += 1;
    }
    (link.address.is_some() || link.anchor.is_some()).then_some(link)
}

/// Turns each `HYPERLINK` field that begins and ends in this paragraph, holds no other field
/// and no revision, into a link around its result.
fn links(p: &mut Para) {
    let flat: Vec<(usize, Item)> = p
        .runs
        .iter_mut()
        .enumerate()
        .flat_map(|(ri, r)| {
            std::mem::take(&mut r.items)
                .into_iter()
                .map(move |it| (ri, it))
        })
        .collect();
    let revised = |ri: usize| p.runs[ri].chp.ins || p.runs[ri].chp.del;
    let mut out: Vec<(usize, Item)> = Vec::with_capacity(flat.len());
    let mut i = 0;
    while i < flat.len() {
        if flat[i].1 == Item::FieldBegin {
            if let Some((link, sep, end)) = link_span(&flat, i, &revised) {
                out.push((flat[i].0, Item::LinkStart(link)));
                out.extend(flat[sep + 1..end].iter().cloned());
                out.push((flat[end].0, Item::LinkEnd));
                i = end + 1;
                continue;
            }
        }
        out.push(flat[i].clone());
        i += 1;
    }
    for (ri, it) in out {
        p.runs[ri].items.push(it);
    }
    p.runs.retain(|r| !r.items.is_empty());
}

/// For a field beginning at `begin`: its link, separator and end indexes, when it can be a
/// link.
fn link_span(
    flat: &[(usize, Item)],
    begin: usize,
    revised: &dyn Fn(usize) -> bool,
) -> Option<(Link, usize, usize)> {
    let mut instr = String::new();
    let mut sep = None;
    for (j, (ri, it)) in flat.iter().enumerate().skip(begin + 1) {
        if revised(*ri) {
            return None;
        }
        match it {
            Item::FieldBegin => return None,
            Item::Instr(t) if sep.is_none() => instr.push_str(t),
            Item::FieldSep => sep = Some(j),
            Item::FieldEnd => return Some((parse_link(&instr)?, sep?, j)),
            _ => {}
        }
    }
    None
}

/// Paragraph text without marks or field instructions.
#[cfg(test)]
pub(super) fn text_of(p: &Para) -> String {
    p.runs
        .iter()
        .flat_map(|r| r.items.iter())
        .map(|it| match it {
            Item::Text(t) => t.as_str(),
            Item::Tab => "\t",
            _ => "",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_link;

    #[test]
    fn link_instructions() {
        let l = parse_link(" HYPERLINK \"https://example.com/a b\" \\o \"tip\" ").unwrap();
        assert_eq!(l.address.as_deref(), Some("https://example.com/a b"));
        assert_eq!(l.anchor, None);
        let l = parse_link("HYPERLINK \\l \"_Toc1\"").unwrap();
        assert_eq!((l.address, l.anchor.as_deref()), (None, Some("_Toc1")));
        assert!(parse_link("PAGE").is_none());
    }
}
