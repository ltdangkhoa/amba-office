//! Page flow: places body blocks on pages and in text columns section by section (page and
//! column breaks, page-break-before, keep with next, keep lines together, widow and orphan
//! control, rows that break across pages with repeated header rows, columns balanced at the
//! end of a section followed by a continuous section), with footnotes at the bottom of each
//! page, then draws headers and footers once the page count is known.
//!
//! Blocks are measured when they are placed, at the width of the column they go into (and
//! kept per width). Column balancing tries column heights without drawing ("dry runs" that
//! only move the cursor) and then places the content once at the shortest height that fits.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use super::floats::{Behind, Excl};
use super::footnotes::{MNote, NoteSlice};
use super::measure::{measure_para, MPara};
use super::numbering::format_number;
use super::pages::{inherited, HfPart, HfRefs};
use super::paint::{Pieces, Placed, StoryPlaced};
use super::read::{Block, DocModel, FieldKind, Para, Section, SectionStart};
use super::table::{measure_table, MTable};
use super::{LayoutError, LayoutOptions};
use crate::display::repeats::Repeats;
use crate::display::DisplayListBuilder;
use crate::text::{FontLibrary, TextError};

/// Tolerance for "fits" comparisons, points.
pub(crate) const EPS: f32 = 0.01;
/// Longest keep-with-next chain that is honoured.
const MAX_CHAIN: usize = 32;
/// Steps of the column-height search when balancing columns.
const BALANCE_STEPS: usize = 14;

/// A measured body block.
pub(crate) enum MBlock {
    Para(Vec<MPara>),
    Table(MTable),
}

/// A page being built.
pub(crate) struct PageBuild {
    pub b: DisplayListBuilder,
    pub section: usize,
    /// Displayed page number (before formatting).
    pub number: i64,
    pub header: Option<String>,
    pub footer: Option<String>,
    /// Header/footer set used: 0 default, 1 first, 2 even.
    pub slot: u8,
    /// Items drawn behind the text.
    pub behind: Behind,
    /// Where the body's text ends: above the footer and the page's footnotes.
    pub body_bottom: f32,
}

/// Page counts of a finished layout, for `NUMPAGES` and `SECTIONPAGES` in the body.
#[derive(Clone, Debug, Default)]
pub(crate) struct Totals {
    pub pages: usize,
    pub per_section: BTreeMap<usize, usize>,
}

/// Why placement stopped.
#[derive(Debug)]
pub(crate) enum Stop {
    /// The page limit was reached.
    Truncated,
    /// A dry run needed another page.
    Overflow,
    Fail(LayoutError),
}

impl From<TextError> for Stop {
    fn from(e: TextError) -> Stop {
        Stop::Fail(LayoutError::Text(e))
    }
}

/// Where placement is: everything a dry run may change, so it can be restored.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cursor {
    pub y: f32,
    pub body_top: f32,
    pub body_bottom: f32,
    /// Text columns of the current region: left edge from the left margin, width.
    pub cols: Vec<(f32, f32)>,
    pub col: usize,
    /// Where the current column region starts (the body top, or a continuous section start).
    pub region_top: f32,
    /// The section of the current column region.
    pub region_sect: usize,
    /// Lowest content in each column of the region.
    pub col_bottoms: Vec<f32>,
    /// The column has content.
    pub has_content: bool,
    pub suppress_before: bool,
    /// (space after, style, contextual spacing) of the previous paragraph in the column.
    pub prev: Option<(f32, Option<String>, bool)>,
    pub need_page: bool,
    pub hard: bool,
    /// Footnotes on this page, and whether the first continues from the previous page.
    pub fn_slices: Vec<NoteSlice>,
    pub fn_cont: bool,
    /// Footnote lines that continue on the next page.
    pub carry: Vec<NoteSlice>,
    /// Notes already started on a page.
    pub notes_done: BTreeSet<usize>,
    /// Floating objects on this page that text keeps clear of.
    pub excl: Vec<Excl>,
    /// Column bottom while balancing.
    pub limit: Option<f32>,
    pub balance_tried: bool,
    /// Where vertically merged table cells continue.
    pub cursors: BTreeMap<(usize, usize), usize>,
}

pub(crate) struct Flow<'a> {
    pub(super) fonts: &'a FontLibrary,
    pub(super) model: &'a DocModel,
    pub(super) opts: &'a LayoutOptions,
    pub(super) hf: Vec<HfRefs>,
    pub(super) totals: Option<Totals>,
    pub pages: Vec<PageBuild>,
    pub placed: Pieces<Placed>,
    /// Pieces of header, footer and text-box paragraphs drawn.
    pub story_placed: RefCell<Pieces<StoryPlaced>>,
    pub truncated: bool,
    pub(super) sect: usize,
    pub(super) page_in_section: usize,
    pub(super) next_number: i64,
    pub(super) c: Cursor,
    /// Placement moves the cursor only (column balancing trials).
    pub(super) dry: bool,
    pub(super) hf_parts: HashMap<String, Rc<HfPart>>,
    /// What later pages drew again so far.
    pub(super) repeats: Repeats,
    cache: RefCell<HashMap<(usize, u32), Rc<MBlock>>>,
    note_cache: RefCell<HashMap<(usize, u32), Rc<MNote>>>,
    /// Height of the footnote separator.
    pub(super) sep_h: f32,
    /// Section of each body block.
    sec_of: Vec<usize>,
}

pub(super) fn placeholder(k: FieldKind, _: &str) -> String {
    match k {
        FieldKind::Page => "1".into(),
        _ => "9".into(),
    }
}

impl<'a> Flow<'a> {
    pub(crate) fn new(
        fonts: &'a FontLibrary,
        model: &'a DocModel,
        opts: &'a LayoutOptions,
        totals: Option<Totals>,
    ) -> Flow<'a> {
        let mut sec_of = Vec::with_capacity(model.body.len());
        let mut s = 0usize;
        for b in &model.body {
            sec_of.push(s.min(model.sections.len() - 1));
            if let Block::Para(p) = b {
                if p.section_end.is_some() {
                    s += 1;
                }
            }
        }
        Flow {
            fonts,
            model,
            opts,
            hf: inherited(&model.sections),
            totals,
            pages: Vec::new(),
            placed: Pieces::new(opts.lines),
            story_placed: RefCell::new(Pieces::new(opts.lines)),
            truncated: false,
            sect: 0,
            page_in_section: 0,
            // The first section's `w:pgNumType w:start` numbers its first page.
            next_number: model
                .sections
                .first()
                .and_then(|s| s.page_start)
                .unwrap_or(1),
            c: Cursor {
                need_page: true,
                hard: true,
                ..Cursor::default()
            },
            dry: false,
            hf_parts: HashMap::new(),
            repeats: Repeats::default(),
            cache: RefCell::new(HashMap::new()),
            note_cache: RefCell::new(HashMap::new()),
            sep_h: 0.0,
            sec_of,
        }
    }

    pub(super) fn section(&self) -> &Section {
        let s = &self.model.sections;
        &s[self.sect.min(s.len() - 1)]
    }

    /// The page counts of this layout.
    pub(crate) fn totals(&self) -> Totals {
        let mut per_section = BTreeMap::new();
        for p in &self.pages {
            *per_section.entry(p.section).or_default() += 1;
        }
        Totals {
            pages: self.pages.len(),
            per_section,
        }
    }

    /// Places the body and draws headers and footers.
    pub(crate) fn run(mut self) -> Result<Self, LayoutError> {
        self.sep_h = self.separator_height()?;
        match self.place_all() {
            Ok(()) => {}
            Err(Stop::Truncated | Stop::Overflow) => self.truncated = true,
            Err(Stop::Fail(e)) => return Err(e),
        }
        if self.pages.is_empty() {
            self.c.need_page = true;
            let _ = self.new_page();
        }
        // Footnote lines still waiting get pages of their own.
        while !self.c.carry.is_empty() && !self.truncated {
            self.c.need_page = true;
            if self.new_page().is_err() {
                self.truncated = true;
            }
        }
        self.finish_page();
        self.draw_headers_footers()?;
        Ok(self)
    }

    /// Height of the line above the footnotes: one empty line of the default paragraph.
    fn separator_height(&self) -> Result<f32, LayoutError> {
        if self.model.notes.is_empty() {
            return Ok(0.0);
        }
        let p = &self.model.note_sep;
        let m = measure_para(self.fonts, p, 400.0, self.model.default_tab, &placeholder)?;
        Ok(m.first().map(|m| m.height()).unwrap_or(12.0))
    }

    /// The column box: left edge on the page and width.
    pub(super) fn column(&self) -> (f32, f32) {
        let left = self.section().left;
        match self.c.cols.get(self.c.col) {
            Some((x, w)) => (left + x, *w),
            None => (left, self.section().text_width()),
        }
    }

    /// Height of the footnote area of this page.
    pub(super) fn fn_area(&self) -> f32 {
        if self.c.fn_slices.is_empty() {
            return 0.0;
        }
        self.sep_h
            + self
                .c
                .fn_slices
                .iter()
                .map(|s| {
                    self.note(s.note)
                        .map(|n| n.span(s.from, s.to))
                        .unwrap_or(0.0)
                })
                .sum::<f32>()
    }

    /// The bottom of the column without the footnote area.
    pub(super) fn limit_bottom(&self) -> f32 {
        match self.c.limit {
            Some(l) => l.min(self.c.body_bottom),
            None => self.c.body_bottom,
        }
    }

    /// The bottom of the column, footnotes taken into account.
    pub(super) fn bottom(&self) -> f32 {
        let fb = self.c.body_bottom - self.fn_area();
        match self.c.limit {
            Some(l) => l.min(fb),
            None => fb,
        }
    }

    /// Note `i` measured at the text width of its section.
    pub(super) fn note(&self, i: usize) -> Option<Rc<MNote>> {
        let note = self.model.notes.get(i)?;
        let secs = &self.model.sections;
        let w = secs[self.c.region_sect.min(secs.len() - 1)].text_width();
        let key = (i, w.to_bits());
        if let Some(n) = self.note_cache.borrow().get(&key) {
            return Some(n.clone());
        }
        let m = MNote::measure(
            self.fonts,
            &note.blocks,
            w,
            self.model.default_tab,
            &placeholder,
        )
        .ok()?;
        let m = Rc::new(m);
        self.note_cache.borrow_mut().insert(key, m.clone());
        Some(m)
    }

    /// Records that content reaches `self.c.y` in the current column.
    pub(super) fn mark_y(&mut self) {
        let y = self.c.y;
        if let Some(b) = self.c.col_bottoms.get_mut(self.c.col) {
            *b = b.max(y);
        }
    }

    /// The current page number as a `PAGE` field shows it, and the field text function.
    pub(super) fn field_text(&self) -> impl Fn(FieldKind, &str) -> String + 'static {
        let number = if self.c.need_page || self.pages.is_empty() {
            self.next_number
        } else {
            self.pages.last().map(|p| p.number).unwrap_or(1)
        };
        let fmt = self.section().page_fmt.clone();
        let pages = self.totals.as_ref().map(|t| t.pages);
        let section_pages = self
            .totals
            .as_ref()
            .and_then(|t| t.per_section.get(&self.sect).copied());
        move |k: FieldKind, cached: &str| match k {
            FieldKind::Page => format_number(number, &fmt),
            FieldKind::NumPages => match pages {
                Some(t) => t.to_string(),
                None if cached.is_empty() => "1".into(),
                None => cached.to_string(),
            },
            FieldKind::SectionPages => match section_pages {
                Some(n) => n.to_string(),
                None if cached.is_empty() => "1".into(),
                None => cached.to_string(),
            },
        }
    }

    /// Body block `i` measured at the current column width. Paragraphs with page-number
    /// fields are measured for the current page every time.
    pub(super) fn measured(&self, i: usize) -> Result<Rc<MBlock>, Stop> {
        let w = self.column().1;
        let block = &self.model.body[i];
        if let Block::Para(p) = block {
            if p.has_fields() {
                let field = self.field_text();
                let segs = measure_para(self.fonts, p, w, self.model.default_tab, &field)?;
                return Ok(Rc::new(MBlock::Para(segs)));
            }
        }
        let key = (i, w.to_bits());
        if let Some(m) = self.cache.borrow().get(&key) {
            return Ok(m.clone());
        }
        let m = Rc::new(self.measure_block(block, w)?);
        self.cache.borrow_mut().insert(key, m.clone());
        Ok(m)
    }

    pub(super) fn measure_block(&self, block: &Block, w: f32) -> Result<MBlock, Stop> {
        let field = self.field_text();
        Ok(match block {
            Block::Para(p) => MBlock::Para(measure_para(
                self.fonts,
                p,
                w,
                self.model.default_tab,
                &field,
            )?),
            Block::Table(t) => MBlock::Table(measure_table(
                self.fonts,
                t,
                w,
                self.model.default_tab,
                &field,
            )?),
        })
    }

    fn place_all(&mut self) -> Result<(), Stop> {
        let n = self.model.body.len();
        let mut i = 0;
        while i < n {
            // A preview's deadline (`crate::preview`) stops the flow like the page limit.
            if crate::preview::guard::expired() {
                return Err(Stop::Truncated);
            }
            if let Some(next) = self.try_balance(i)? {
                i = next;
                continue;
            }
            self.place_block(i)?;
            i += 1;
        }
        self.place_endnotes(None)
    }

    /// Places body block `i` (and starts the next section after a section's last paragraph).
    fn place_block(&mut self, i: usize) -> Result<(), Stop> {
        let model = self.model;
        if self.c.need_page {
            // The page decides the column width the block is measured at.
            self.new_page()?;
        }
        let mb = self.measured(i)?;
        match (&model.body[i], &*mb) {
            (Block::Para(p), MBlock::Para(segs)) => {
                for (k, m) in segs.iter().enumerate() {
                    self.place_segment(i, p, k, m, segs.len())?;
                }
            }
            (_, MBlock::Table(t)) => {
                if self.c.need_page {
                    self.new_page()?;
                }
                self.place_table(t)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn place_segment(
        &mut self,
        i: usize,
        p: &Para,
        k: usize,
        m: &MPara,
        n: usize,
    ) -> Result<(), Stop> {
        if self.c.need_page {
            self.new_page()?;
        }
        if !self.model.split_break_mark
            && m.break_before == super::measure::Brk::Page
            && k > 0
            && k + 1 == n
            && m.is_bare_mark()
        {
            // Word 2013+: a paragraph mark right after a page break stays beside the break on
            // this page, and the next paragraph starts the new page without its space before
            // (as Word lays out a break on its own line). Older documents put
            // the mark on the new page as an empty line.
            self.c.need_page = true;
            self.c.hard = false;
            if let Some(s) = m.section_end {
                if !self.dry {
                    if self.model.endnote_pos == super::section::EndnotePos::SectEnd {
                        self.place_endnotes(Some(s))?;
                    }
                    self.start_section(s + 1);
                }
            }
            return Ok(());
        }
        match m.break_before {
            super::measure::Brk::Page => self.hard_break()?,
            super::measure::Brk::Column => self.next_column_or_page(true)?,
            super::measure::Brk::None => {
                if m.fmt.page_break_before && self.c.has_content {
                    self.hard_break()?;
                }
            }
        }
        // After a break the column may be wider or narrower, and the page number new.
        let fresh;
        let w = self.column().1;
        let m = if (m.width - w).abs() > 0.5 || p.has_fields() {
            let field = self.field_text();
            fresh = super::measure::measure_wrapped(
                self.fonts,
                p,
                k,
                w,
                self.model.default_tab,
                &field,
                None,
            )?;
            &fresh
        } else {
            m
        };
        if k + 1 == n && m.fmt.keep_next && self.c.has_content {
            let need = self.chain_need(i)?;
            let col_h = self.c.body_bottom - self.c.region_top;
            if need > self.bottom() - self.c.y + EPS && need <= col_h {
                self.natural_break()?;
            }
        }
        // An empty paragraph that only ends a section before a new page stays at the bottom
        // of a full page instead of opening a blank one (the reference renderer agrees).
        let squeeze = n == 1
            && self.c.has_content
            && self.c.limit.is_none()
            && m.is_bare_mark()
            && m.section_end.is_some_and(|s| {
                self.model
                    .sections
                    .get(s + 1)
                    .is_some_and(|next| next.start != SectionStart::Continuous)
            });
        let saved = self.c.body_bottom;
        if squeeze {
            self.c.body_bottom += m.before + m.height();
        }
        let placed = self.place_para(m, Some((p, k)));
        self.c.body_bottom = saved;
        placed?;
        if let Some(s) = m.section_end {
            if !self.dry {
                if self.model.endnote_pos == super::section::EndnotePos::SectEnd {
                    self.place_endnotes(Some(s))?;
                }
                self.start_section(s + 1);
            }
        }
        Ok(())
    }

    /// Height a keep-with-next chain starting at block `i` needs in one column: the chained
    /// paragraphs plus the first lines (or first row) of the block after them.
    fn chain_need(&self, i: usize) -> Result<f32, Stop> {
        let mut need = 0.0;
        let mut prev_after = self.c.prev.as_ref().map(|p| p.0).unwrap_or(0.0);
        for n in (i..self.model.body.len()).take(MAX_CHAIN) {
            let mb = self.measured(n)?;
            match &*mb {
                MBlock::Para(segs) => {
                    let Some(m) = segs.first() else {
                        return Ok(need);
                    };
                    let keeps = segs.len() == 1 && m.fmt.keep_next;
                    need += super::measure::para_gap(prev_after, m.before);
                    if keeps || n == i {
                        need += m.height();
                        prev_after = m.after;
                        if !keeps {
                            return Ok(need);
                        }
                    } else {
                        let first = if m.fmt.widow_control { 2 } else { 1 };
                        let all = m.fmt.keep_lines;
                        return Ok(need + if all { m.height() } else { m.height_of(first) });
                    }
                }
                MBlock::Table(t) => {
                    let first = t.rows.first().map(|r| r.height).unwrap_or(0.0);
                    return Ok(need + prev_after + first.max(t.keep_need(0)));
                }
            }
        }
        Ok(need)
    }

    /// Whether section `s` has its columns balanced at its end: several columns, followed by
    /// a continuous section on a page of the same size.
    fn balances(&self, s: usize) -> bool {
        let secs = &self.model.sections;
        let (Some(a), Some(b)) = (secs.get(s), secs.get(s + 1)) else {
            return false;
        };
        a.column_boxes().len() > 1
            && b.start == SectionStart::Continuous
            && (a.page_w - b.page_w).abs() < 0.5
            && (a.page_h - b.page_h).abs() < 0.5
    }

    /// At the first block of a balanced section on a page: when the rest of the section fits
    /// on this page, finds the shortest column height that holds it and places it so;
    /// returns the block after the section.
    fn try_balance(&mut self, i: usize) -> Result<Option<usize>, Stop> {
        if self.dry || self.c.balance_tried || self.c.need_page || self.c.col != 0 {
            return Ok(None);
        }
        let s = self.sect;
        if self.sec_of.get(i) != Some(&s) || !self.balances(s) {
            return Ok(None);
        }
        self.c.balance_tried = true;
        let end = (i..self.sec_of.len())
            .take_while(|&j| self.sec_of[j] == s)
            .last()
            .unwrap_or(i);
        let snap = self.c.clone();
        let fits = |f: &mut Self| -> Result<bool, Stop> {
            f.dry = true;
            let mut ok = true;
            for j in i..=end {
                match f.place_block(j) {
                    Ok(()) => {}
                    Err(Stop::Overflow | Stop::Truncated) => {
                        ok = false;
                        break;
                    }
                    Err(e) => {
                        f.dry = false;
                        f.c = snap.clone();
                        return Err(e);
                    }
                }
            }
            f.dry = false;
            f.c = snap.clone();
            Ok(ok)
        };
        if !fits(self)? {
            return Ok(None);
        }
        // Footnotes on the page close it before the next section (see `start_section`),
        // so there is nothing to balance against.
        if self.notes_close_page(i, end)? {
            return Ok(None);
        }
        let top = self.c.region_top;
        let (mut lo, mut hi) = (self.c.y - top, self.bottom() - top);
        for _ in 0..BALANCE_STEPS {
            if hi - lo < 0.25 {
                break;
            }
            let mid = (lo + hi) / 2.0;
            self.c.limit = Some(top + mid);
            if fits(self)? {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        self.c.limit = Some(top + hi + EPS);
        for j in i..=end {
            self.place_block(j)?;
        }
        self.c.limit = None;
        Ok(Some(end + 1))
    }

    /// Whether placing blocks `i..=end` from here leaves footnotes on the page (dry run).
    fn notes_close_page(&mut self, i: usize, end: usize) -> Result<bool, Stop> {
        if !self.c.fn_slices.is_empty() {
            return Ok(true);
        }
        if self.model.notes.is_empty() {
            return Ok(false);
        }
        let snap = self.c.clone();
        self.dry = true;
        let mut res = Ok(false);
        for j in i..=end {
            match self.place_block(j) {
                Ok(()) => {}
                Err(Stop::Overflow | Stop::Truncated) => break,
                Err(e) => {
                    res = Err(e);
                    break;
                }
            }
        }
        if res.is_ok() {
            res = Ok(!self.c.fn_slices.is_empty());
        }
        self.dry = false;
        self.c = snap;
        res
    }

    /// Switches to section `s` after a section break.
    pub(super) fn start_section(&mut self, s: usize) {
        if s >= self.model.sections.len() {
            return;
        }
        let old = self.section().clone();
        self.sect = s;
        let new = self.section().clone();
        let same_page =
            (old.page_w - new.page_w).abs() < 0.5 && (old.page_h - new.page_h).abs() < 0.5;
        self.c.limit = None;
        // As the reference renderer lays it out: a page that carries footnotes ends at a section break,
        // so a continuous section after it starts on the next page.
        let same_page = same_page && self.c.fn_slices.is_empty();
        if new.start == SectionStart::Continuous && same_page && !self.c.need_page {
            // A new column region below the previous one, on the same page.
            self.close_region();
            // The space after the last paragraph above the break goes above every column of
            // the new region, so the columns' first lines line up.
            let after = match self.c.prev.take() {
                Some((a, _, _)) if self.c.has_content => a,
                _ => 0.0,
            };
            let top = self.c.col_bottoms.iter().copied().fold(self.c.y, f32::max) + after;
            self.c.cols = new.column_boxes();
            self.c.col = 0;
            self.c.region_sect = s;
            self.c.region_top = top;
            self.c.y = top;
            self.c.col_bottoms = vec![top; self.c.cols.len()];
            self.c.balance_tried = false;
            return;
        }
        if new.start == SectionStart::Continuous && same_page {
            return;
        }
        self.page_in_section = 0;
        if let Some(n) = new.page_start {
            self.next_number = n;
        }
        self.c.need_page = true;
        self.c.hard = true;
        let even_next = self.next_number % 2 == 0;
        let pad = match new.start {
            SectionStart::OddPage => even_next,
            SectionStart::EvenPage => !even_next,
            _ => false,
        };
        if pad && !self.pages.is_empty() {
            // A blank page so the section starts on the requested side.
            if self.new_page().is_ok() {
                self.c.need_page = true;
                self.c.hard = true;
            }
        }
    }

    pub(super) fn hard_break(&mut self) -> Result<(), Stop> {
        self.c.need_page = true;
        self.c.hard = true;
        self.new_page()
    }

    /// The next column, or a new page after the last column. `hard` for a column break.
    pub(super) fn next_column_or_page(&mut self, hard: bool) -> Result<(), Stop> {
        if self.c.col + 1 < self.c.cols.len() {
            self.c.col += 1;
            self.c.y = self.c.region_top;
            self.c.has_content = false;
            self.c.prev = None;
            self.c.suppress_before = !hard;
            return Ok(());
        }
        self.c.need_page = true;
        self.c.hard = hard;
        self.new_page()
    }

    pub(super) fn natural_break(&mut self) -> Result<(), Stop> {
        self.next_column_or_page(false)
    }
}
