//! The edited blocks of one story: which top-level blocks of the original changed (a
//! paragraph or a whole table), what their runs, paragraphs and table rows had, and the new
//! text written in their place with property blocks reused or encoded.

use std::ops::Range;

use super::encode::{self, Names};
use super::pictures::{self, Pic};
use super::twin::{self, Block, Item};
use super::{table, Layout, Old, SaveError};
use crate::doc::model::{self, End};

/// Model paragraphs grouped as the converter writes a story: a paragraph, or a table (the
/// consecutive in-table paragraphs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Top {
    Para(usize),
    Table(Range<usize>),
}

pub(super) fn top_blocks(paras: &[model::Para]) -> Vec<Top> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < paras.len() {
        if paras[i].pap.in_table && paras[i].end != End::Section {
            let start = i;
            while i < paras.len() && paras[i].pap.in_table && paras[i].end != End::Section {
                i += 1;
            }
            out.push(Top::Table(start..i));
        } else {
            out.push(Top::Para(i));
            i += 1;
        }
    }
    out
}

fn refusal(code: &'static str, what: &str) -> SaveError {
    SaveError::new(
        code,
        format!("the edited paragraph has {what}, which cannot be saved into a .doc yet"),
    )
}

/// Whether a paragraph of the original is one the writer may replace; `cell` for a paragraph
/// of a table being rewritten.
fn plain(p: &model::Para, cell: bool) -> Result<(), SaveError> {
    use model::Item;
    if cell && p.end == End::Section {
        return Err(refusal("doc_section_unsupported", "a section break"));
    }
    if cell {
        if p.pap.itap > 1 || p.pap.inner_cell || p.pap.inner_ttp {
            return Err(refusal(
                "doc_table_nested_unsupported",
                "a table inside a table",
            ));
        }
    } else if !matches!(p.end, End::Para | End::Section) || p.pap.in_table {
        return Err(refusal("doc_table_unsupported", "a table"));
    }
    if p.mark_ins.is_some() || p.mark_del.is_some() {
        return Err(refusal(
            "doc_revision_unsupported",
            "a tracked paragraph mark",
        ));
    }
    for r in &p.runs {
        for it in &r.items {
            match it {
                Item::Text(_)
                | Item::Tab
                | Item::Break
                | Item::Page
                | Item::NbHyphen
                | Item::SoftHyphen
                | Item::NoteMark
                | Item::NoteRef(_)
                | Item::CommentStart(_)
                | Item::CommentEnd(_)
                | Item::FieldBegin
                | Item::FieldSep
                | Item::FieldEnd
                | Item::Instr(_)
                | Item::BookmarkStart(_)
                | Item::BookmarkEnd(_) => {}
                // Matched to the twin's drawings, or kept in place (`pictures`).
                Item::Object { .. } => {}
                Item::LinkStart(_) | Item::LinkEnd => {
                    return Err(refusal("doc_field_unsupported", "a link"))
                }
                Item::Column => return Err(refusal("doc_edit_unsupported", "a column break")),
            }
        }
    }
    Ok(())
}

/// A block of the original that the edit replaces.
pub(super) enum Base {
    Para(usize, Box<twin::Para>),
    /// The model paragraphs of the table and its docx form.
    Table(Range<usize>, twin::Table),
}

/// The changed blocks of one story.
pub(super) struct Edit {
    /// The story's model paragraphs.
    pub paras: Vec<model::Para>,
    pub base: Vec<Base>,
    pub edited: Vec<Item>,
    /// The replaced CPs.
    pub cps: Range<u32>,
}

/// The blocks of a story that changed between `bb` (the converted original) and `eb`, with
/// `paras` the story's model paragraphs. `None` when nothing changed.
pub(super) fn diff(
    bb: &[Block],
    eb: &[Block],
    paras: Vec<model::Para>,
) -> Result<Option<Edit>, SaveError> {
    let mut p = 0;
    while p < bb.len() && p < eb.len() && bb[p].key == eb[p].key {
        p += 1;
    }
    let mut s = 0;
    while s < bb.len() - p
        && s < eb.len() - p
        && bb[bb.len() - 1 - s].key == eb[eb.len() - 1 - s].key
    {
        s += 1;
    }
    if p == bb.len() && p == eb.len() {
        return Ok(None);
    }
    // Blocks only inserted: rewrite a neighbour too, so the replaced CPs are never empty.
    if bb.len() - p - s == 0 {
        if p > 0 {
            p -= 1;
        } else if s > 0 {
            s -= 1;
        } else {
            return Err(super::structure("the story has no paragraphs"));
        }
    }
    build(bb, eb, paras, p, s).map(Some)
}

/// Every block of a story replaced: `bb` (the converted original, `paras` its model
/// paragraphs) by `eb`.
pub(super) fn whole(
    bb: &[Block],
    eb: &[Block],
    paras: Vec<model::Para>,
) -> Result<Edit, SaveError> {
    build(bb, eb, paras, 0, 0)
}

/// The edit that replaces the blocks of `bb` between the first `p` and the last `s` with the
/// blocks of `eb` between the same.
fn build(
    bb: &[Block],
    eb: &[Block],
    paras: Vec<model::Para>,
    p: usize,
    s: usize,
) -> Result<Edit, SaveError> {
    if bb.len() <= p + s {
        return Err(super::structure("the story has no paragraphs"));
    }
    let tops = top_blocks(&paras);
    if tops.len() != bb.len() {
        return Err(super::structure(
            "the paragraphs of this file could not be matched to the edit",
        ));
    }
    let mut base = Vec::new();
    for k in p..bb.len() - s {
        match &tops[k] {
            Top::Para(i) => {
                plain(&paras[*i], false)?;
                base.push(Base::Para(*i, Box::new(twin::para(&bb[k].el)?)));
            }
            Top::Table(r) => {
                for q in &paras[r.clone()] {
                    plain(q, true)?;
                }
                base.push(Base::Table(r.clone(), twin::table(&bb[k].el)?));
            }
        }
    }
    let edited = eb[p..eb.len() - s]
        .iter()
        .map(|b| twin::item(&b.el))
        .collect::<Result<Vec<_>, _>>()?;
    // Section breaks stay where they are, with their page setup.
    let base_sects: Vec<&String> = base
        .iter()
        .filter_map(|b| match b {
            Base::Para(_, tp) => tp.sect.as_ref(),
            Base::Table(..) => None,
        })
        .collect();
    let edited_sects: Vec<&String> = edited
        .iter()
        .filter_map(|b| match b {
            Item::Para(e) => e.sect.as_ref(),
            Item::Table(_) => None,
        })
        .collect();
    if base_sects != edited_sects {
        return Err(SaveError::new(
            "doc_section_unsupported",
            "adding, removing or changing a section break cannot be saved into a .doc yet; save a .docx copy",
        ));
    }
    let first = match &base[0] {
        Base::Para(i, _) => *i,
        Base::Table(r, _) => r.start,
    };
    let last = match &base[base.len() - 1] {
        Base::Para(i, _) => *i,
        Base::Table(r, _) => r.end - 1,
    };
    let cps = paras[first].cp.start..paras[last].cp.end;
    Ok(Edit {
        paras,
        base,
        edited,
        cps,
    })
}

/// What a replaced paragraph had: its properties, PAPX, mark and runs.
struct Known {
    props: twin::ParaProps,
    pap: (u16, Vec<u8>),
    mark: (twin::RunProps, Vec<u8>),
    /// The mark's CHPX with the properties it really gives (the converter leaves some of a
    /// mark's properties, a hidden mark's among them, out of the twin): new text in an empty
    /// paragraph starts from it.
    mark_run: (twin::RunProps, Vec<u8>),
    runs: Vec<(twin::RunProps, Vec<u8>)>,
    /// Picture characters the twin does not show, kept in place.
    hidden: Option<pictures::Hidden>,
}

/// What a replaced table row had: its docx key, cell count, row-end PAPX and mark, and the
/// CPs of the cells an older Word merged into each docx cell (written back unchanged).
struct KnownRow {
    key: String,
    cells: usize,
    pap: (u16, Vec<u8>),
    mark: Vec<u8>,
    merged: Vec<Option<Range<u32>>>,
}

fn old_merge() -> SaveError {
    SaveError::new(
        "doc_table_merge_unsupported",
        "a table with merged cells of an older Word cannot be edited in a .doc yet; save a .docx copy",
    )
}

/// The cells of a row as the converter writes them: each docx cell is a model cell and the
/// cells an older Word merged into it (`fMerged` without `fFirstMerged` in `sprmTDefTable`).
fn cell_groups(cells: &[Vec<usize>], tap: &crate::doc::sprm::Tap) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let mut j = i + 1;
        while j < cells.len()
            && tap
                .cells
                .get(j)
                .is_some_and(|c| c.merged && !c.first_merged)
        {
            j += 1;
        }
        out.push(i..j);
        i = j;
    }
    out
}

/// The rows of a depth-1 table: for each row, its cells' paragraph indexes and its row end.
/// A table row: each cell's paragraph indexes, and the row-end paragraph.
type RowParas = (Vec<Vec<usize>>, usize);

fn rows(paras: &[model::Para], r: Range<usize>) -> Result<Vec<RowParas>, SaveError> {
    let mut out = Vec::new();
    let (mut cells, mut cell) = (Vec::new(), Vec::new());
    for i in r {
        match paras[i].end {
            End::Row => {
                if !cell.is_empty() {
                    return Err(super::structure("a table row ends inside a cell"));
                }
                out.push((std::mem::take(&mut cells), i));
            }
            End::Cell => {
                cell.push(i);
                cells.push(std::mem::take(&mut cell));
            }
            _ => cell.push(i),
        }
    }
    if !cell.is_empty() || !cells.is_empty() {
        return Err(super::structure("a table does not end with a row mark"));
    }
    Ok(out)
}

/// Writes the edited blocks of `edit` into `out`.
pub(super) fn write(
    edit: &Edit,
    old: &mut Old<'_>,
    m: &model::Model,
    names: &Names<'_>,
    out: &mut Layout,
) -> Result<(), SaveError> {
    let mut known: Vec<Known> = Vec::new();
    let mut known_rows: Vec<KnownRow> = Vec::new();
    let mut pics: Vec<Pic> = Vec::new();
    {
        let ctx = old.parts.ctx();
        let mut learn = |old: &mut Old<'_>, i: usize, tp: &twin::Para| -> Result<(), SaveError> {
            let r = edit.paras[i].cp.clone();
            let (istd, _) = ctx.pap(r.end - 1);
            let style = old.parts.stsh.chp(istd);
            let mut runs: Vec<(twin::RunProps, Vec<u8>)> = Vec::new();
            for cp in r.start..r.end - 1 {
                let g = old.char_grpprl(cp)?;
                if runs.iter().all(|k| k.1 != g) {
                    runs.push((super::rpr_props(m, &ctx.chp(cp, &style)), g));
                }
            }
            let locs: Vec<(u32, Option<u32>)> = edit.paras[i]
                .runs
                .iter()
                .flat_map(|r| &r.items)
                .filter_map(|it| match it {
                    model::Item::Object { cp, pic, .. } => Some((*cp, *pic)),
                    _ => None,
                })
                .collect();
            let hidden = if locs.is_empty() {
                None
            } else {
                pictures::learn(old, r.start..r.end - 1, &locs, tp, &mut pics)?
            };
            let mark = old.char_grpprl(r.end - 1)?;
            known.push(Known {
                props: tp.props.clone(),
                pap: old.para(r.end - 1)?,
                mark_run: (
                    super::rpr_props(m, &ctx.chp(r.end - 1, &style)),
                    mark.clone(),
                ),
                mark: (tp.mark.clone(), mark),
                runs,
                hidden,
            });
            Ok(())
        };
        for b in &edit.base {
            match b {
                Base::Para(i, tp) => learn(old, *i, tp)?,
                Base::Table(r, tt) => {
                    let rows = rows(&edit.paras, r.clone())?;
                    if rows.len() != tt.rows.len() {
                        return Err(old_merge());
                    }
                    for ((cells, end), tr) in rows.iter().zip(&tt.rows) {
                        let groups = cell_groups(cells, &edit.paras[*end].pap.tap);
                        if groups.len() != tr.cells.len() {
                            return Err(old_merge());
                        }
                        let mut merged = Vec::new();
                        for (g, tc) in groups.iter().zip(&tr.cells) {
                            let mc = &cells[g.start];
                            let away = &cells[g.start + 1..g.end];
                            // The converter folds merged-away cells with text into the docx cell.
                            if away
                                .iter()
                                .flatten()
                                .any(|i| !edit.paras[*i].runs.is_empty())
                            {
                                return Err(old_merge());
                            }
                            if mc.len() != tc.paras.len() {
                                return Err(super::structure(
                                    "a table cell could not be matched to the edit",
                                ));
                            }
                            for (i, tp) in mc.iter().zip(&tc.paras) {
                                learn(old, *i, tp)?;
                            }
                            merged.push(away.first().map(|a| {
                                let last = away[away.len() - 1][away[away.len() - 1].len() - 1];
                                edit.paras[a[0]].cp.start..edit.paras[last].cp.end
                            }));
                        }
                        let cp = edit.paras[*end].cp.end - 1;
                        known_rows.push(KnownRow {
                            key: tr.key.clone(),
                            cells: tr.cells.len(),
                            pap: old.para(cp)?,
                            mark: old.char_grpprl(cp)?,
                            merged,
                        });
                    }
                }
            }
        }
    }
    let fields = field_chars(edit, old)?;
    // Hidden picture characters go into the paragraph that replaces theirs, which is the
    // paragraph at the same place when the edit keeps the number of paragraphs.
    let written: usize = edit
        .edited
        .iter()
        .map(|item| match item {
            Item::Para(_) => 1,
            Item::Table(t) => t
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .map(|c| c.paras.len())
                .sum(),
        })
        .sum();
    if written != known.len() && known.iter().any(|k| k.hidden.is_some()) {
        return Err(refusal(
            "doc_picture_unsupported",
            "a picture without a drawing and the edit adds or removes paragraphs",
        ));
    }
    let mut w = Writer {
        known: &known,
        pics: &pics,
        used: vec![false; pics.len()],
        fields: &fields,
        fields_before: out.fields.len(),
        names,
        out,
        n: 0,
    };
    for item in &edit.edited {
        match item {
            Item::Para(e) if e.sect.is_some() => w.para(e, 0x0C, false)?,
            Item::Para(e) => w.para(e, 0x0D, false)?,
            Item::Table(t) => {
                for row in &t.rows {
                    let known_row = known_rows
                        .iter()
                        .find(|k| k.key == row.key && k.cells == row.cells.len());
                    for (c, cell) in row.cells.iter().enumerate() {
                        for (k, e) in cell.paras.iter().enumerate() {
                            let end = if k + 1 == cell.paras.len() {
                                0x07
                            } else {
                                0x0D
                            };
                            w.para(e, end, true)?;
                        }
                        if let Some(Some(r)) = known_row.and_then(|k| k.merged.get(c)) {
                            old.copy(r.clone(), w.out)?;
                        }
                    }
                    let (pap, mark) = match known_row {
                        Some(k) => (k.pap.clone(), k.mark.clone()),
                        None => ((0, table::row_grpprl(t, row)?), Vec::new()),
                    };
                    w.out.push_char(0x07, mark);
                    w.out.end_para(pap.0, &pap.1);
                }
            }
        }
    }
    Ok(())
}

/// A field character to write: its CHPX and `FLD` bytes.
type FieldChar = (Vec<u8>, [u8; 2]);

/// The CHPX and `FLD` of each field character of `edit`'s new text, in order: the original
/// field character it is (`fields::assign`).
fn field_chars(edit: &Edit, old: &mut Old<'_>) -> Result<Vec<FieldChar>, SaveError> {
    let mut chars = Vec::new();
    for cp in edit.cps.clone() {
        let unit = old.parts.text.units[cp as usize];
        if let Some(fld) = old
            .fields
            .get(&cp)
            .copied()
            .filter(|_| matches!(unit, 0x13..=0x15))
        {
            let grpprl = old.char_grpprl(cp)?;
            chars.push(super::fields::Char {
                cp,
                unit,
                grpprl,
                fld,
            });
        }
    }
    let mut new: Vec<u16> = Vec::new();
    let mut add = |p: &twin::Para| new.extend(p.runs.iter().flat_map(|r| r.0.iter().copied()));
    for item in &edit.edited {
        match item {
            Item::Para(e) => add(e),
            Item::Table(t) => t
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.paras)
                .for_each(&mut add),
        }
    }
    if chars.is_empty() && !new.iter().any(|u| matches!(u, 0x13..=0x15)) {
        return Ok(Vec::new());
    }
    let units = &old.parts.text.units[edit.cps.start as usize..edit.cps.end as usize];
    let picks = super::fields::assign(&chars, units, edit.cps.start, &new)?;
    Ok(picks
        .into_iter()
        .map(|k| (chars[k].grpprl.clone(), chars[k].fld))
        .collect())
}

struct Writer<'a, 'b> {
    known: &'a [Known],
    pics: &'a [Pic],
    /// The floating pictures already written (each anchor is written once).
    used: Vec<bool>,
    /// The field characters to write, in order (`field_chars`).
    fields: &'a [FieldChar],
    /// Field characters other edits wrote before this one.
    fields_before: usize,
    names: &'a Names<'b>,
    out: &'a mut Layout,
    /// Paragraphs written so far (picks the neighbour whose properties new ones start from).
    n: usize,
}

impl Writer<'_, '_> {
    fn para(&mut self, e: &twin::Para, end: u16, in_cell: bool) -> Result<(), SaveError> {
        if e.sect.is_some() != (end == 0x0C) {
            return Err(refusal("doc_section_unsupported", "a section break here"));
        }
        let known = self.known;
        let nb = &known[self.n.min(known.len() - 1)];
        self.n += 1;
        let (istd, g) = match known.iter().find(|k| k.props == e.props) {
            Some(k) => k.pap.clone(),
            None => encode::papx((nb.pap.0, &nb.pap.1), &nb.props, &e.props, self.names)?,
        };
        let g = table::place(&g, in_cell);
        let all_runs = || known.iter().flat_map(|k| k.runs.iter());
        let hidden = match &nb.hidden {
            Some(h) => {
                let new: Vec<u16> = e.runs.iter().flat_map(|r| r.0.iter().copied()).collect();
                pictures::place(h, &new)?
            }
            None => Vec::new(),
        };
        let mut pos = 0;
        let mut specials = e.specials.iter();
        for (k, (text, props)) in e.runs.iter().enumerate() {
            self.marks(e, k);
            if text.is_empty() {
                continue;
            }
            let g = match all_runs().find(|r| &r.0 == props) {
                Some(r) => r.1.clone(),
                None => {
                    let from = nb.runs.first().or_else(|| all_runs().next());
                    let (fp, fg) = from.unwrap_or(&nb.mark_run).clone();
                    encode::chpx(&fg, &fp, props, self.names)?
                }
            };
            for u in text {
                self.hidden(&hidden, pos);
                pos += 1;
                let at = self.out.units.len() as u32;
                if *u == 0x01 {
                    let Some(twin::Special::Picture { key, cx, cy }) = specials.next() else {
                        return Err(super::structure("a picture character lost its drawing"));
                    };
                    let pic = self
                        .pics
                        .iter()
                        .find(|p| !p.float && &p.key == key)
                        .ok_or_else(|| refusal("doc_picture_unsupported", "a new picture"))?;
                    if (*cx, *cy) != pic.size {
                        self.out.pic_sizes.push((pic.loc, *cx, *cy));
                    }
                    let g = self.restyle(pic.grpprl.clone(), props)?;
                    self.out.push_char(0x01, g);
                } else if *u == 0x08 {
                    let Some(twin::Special::Float { key }) = specials.next() else {
                        return Err(super::structure("an anchor lost its floating picture"));
                    };
                    let k = (0..self.pics.len())
                        .find(|k| {
                            !self.used[*k] && self.pics[*k].float && &self.pics[*k].key == key
                        })
                        .ok_or_else(|| {
                            refusal(
                                "doc_picture_unsupported",
                                "a new or changed floating picture",
                            )
                        })?;
                    self.used[k] = true;
                    self.out.floats.push((at, self.pics[k].cp));
                    let g = self.restyle(self.pics[k].grpprl.clone(), props)?;
                    self.out.push_char(0x08, g);
                } else if matches!(*u, 0x13..=0x15) {
                    let (g, fld) = self
                        .fields
                        .get(self.out.fields.len() - self.fields_before)
                        .cloned()
                        .ok_or_else(|| refusal("doc_field_unsupported", "a new field"))?;
                    self.out.fields.push((at, fld));
                    let g = self.restyle(g, props)?;
                    self.out.push_char(*u, g);
                } else if matches!(*u, 0x02 | 0x05) {
                    match specials.next() {
                        Some(twin::Special::Note { endnote, id }) => {
                            let a = super::notes::Anchor::Twin(*endnote, id.clone());
                            self.out.anchors.push((at, a));
                        }
                        Some(twin::Special::Comment(id)) => {
                            let key = super::comments::Key::Twin(id.clone());
                            self.out.comment_refs.push((at, key));
                        }
                        Some(twin::Special::Mark) => {}
                        Some(twin::Special::Picture { .. } | twin::Special::Float { .. })
                        | None => return Err(super::structure("a reference mark lost its note")),
                    }
                    self.out.push_char(*u, encode::special(&g));
                } else {
                    self.out.push_char(*u, encode::ordinary(&g));
                }
            }
        }
        self.hidden(&hidden, pos);
        self.marks(e, e.runs.len());
        let mark = match known.iter().find(|k| k.mark.0 == e.mark) {
            Some(k) => k.mark.1.clone(),
            None => encode::chpx(&nb.mark.1, &nb.mark.0, &e.mark, self.names)?,
        };
        self.out.push_char(end, mark);
        self.out.end_para(istd, &g);
        if end == 0x0C {
            self.out.section_ends.push(self.out.units.len() as u32);
        }
        Ok(())
    }

    /// The CHPX of a picture or field character of the original, `g`, with the properties
    /// `props` its run has in the twin: unchanged unless the edit formatted it (bold over a
    /// paragraph that holds a picture or a field).
    fn restyle(&self, g: Vec<u8>, props: &twin::RunProps) -> Result<Vec<u8>, SaveError> {
        let was = self.known.iter().flat_map(|k| &k.runs).find(|r| r.1 == g);
        match was {
            Some((from, _)) if from != props => encode::chpx(&g, from, props, self.names),
            _ => Ok(g),
        }
    }

    /// Writes the hidden picture characters that go at offset `pos` of the paragraph.
    fn hidden(&mut self, hidden: &[pictures::HiddenChar], pos: usize) {
        for (_, u, cp, g) in hidden.iter().filter(|h| h.0 == pos) {
            if *u == 0x08 {
                self.out.floats.push((self.out.units.len() as u32, *cp));
            }
            self.out.push_char(*u, g.clone());
        }
    }

    /// Records the comment range and bookmark marks before run `k` of `e` at the current CP.
    fn marks(&mut self, e: &twin::Para, k: usize) {
        let at = self.out.units.len() as u32;
        for (_, start, id) in e.marks.iter().filter(|m| m.0 == k) {
            let key = super::comments::Key::Twin(id.clone());
            self.out.comment_marks.push((at, *start, key));
        }
        for (_, start, id) in e.bookmarks.iter().filter(|m| m.0 == k) {
            self.out.bookmarks.push((at, *start, id.clone()));
        }
    }
}
