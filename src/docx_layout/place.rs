//! Placing measured paragraphs and tables in the current column: spacing, lines that fit
//! with the footnotes they reference, widow and orphan control, keep lines together,
//! floating objects anchored in a paragraph (and lines wrapped beside them), table rows and
//! row fragments with repeated header rows, and endnotes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::drawing::VRel;
use super::floats::{band, draw_float, exclusion, float_rect, Beside, Excl};
use super::flow::{Flow, MBlock, PageBuild, Stop, EPS};
use super::footnotes::NoteSlice;
use super::frames::is_frame;
use super::measure::{measure_wrapped, MPara};
use super::notes::NoteKind;
use super::paint::{draw_line, draw_para_decor, place, Pieces, Placed, StoryPlaced};
use super::read::Para;
use super::repeat;
use super::stack::StackCtx;
use super::table::{MTable, RowFrag};
use crate::display::Rect;

/// Footnotes a line brings to the page: whole notes, and the note that continues on the
/// next page.
#[derive(Clone, Debug, Default)]
struct LineNotes {
    slices: Vec<NoteSlice>,
    carry: Option<NoteSlice>,
}

/// Where the content of vertically merged cells goes on ([`MTable::draw`]).
type Cursors = BTreeMap<(usize, usize), usize>;

impl Flow<'_> {
    /// Notes of `notes` not yet on any page.
    fn new_notes(&self, notes: &[usize], extra: &[NoteSlice]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for &n in notes {
            let known = self.c.notes_done.contains(&n)
                || extra.iter().any(|s| s.note == n)
                || out.contains(&n)
                || self
                    .model
                    .notes
                    .get(n)
                    .is_none_or(|x| x.kind != NoteKind::Foot);
            if !known {
                out.push(n);
            }
        }
        out
    }

    /// Fits `notes` (referenced by content ending at `content_bottom`) below the content:
    /// whole notes, then the first lines of the last one with the rest carried over. `None`
    /// when not even the first line of each fits. `area` is the footnote area so far.
    fn fit_notes(
        &self,
        notes: &[usize],
        content_bottom: f32,
        area: f32,
    ) -> Option<(LineNotes, f32)> {
        let mut out = LineNotes::default();
        let mut area = area;
        let lim = self.limit_bottom();
        let content_bottom = self.notes_floor(content_bottom);
        for (k, &n) in notes.iter().enumerate() {
            let note = self.note(n)?;
            let sep = if area <= 0.0 { self.sep_h } else { 0.0 };
            let room = lim - content_bottom - area - sep;
            if note.height <= room + EPS {
                out.slices.push(NoteSlice {
                    note: n,
                    from: 0,
                    to: note.lines.len(),
                });
                area += sep + note.height;
                continue;
            }
            // Only the last note of the line may be split.
            if k + 1 != notes.len() {
                return None;
            }
            let to = note.fit(0, room, 0);
            if to == 0 {
                return None;
            }
            out.slices.push(NoteSlice {
                note: n,
                from: 0,
                to,
            });
            out.carry = Some(NoteSlice {
                note: n,
                from: to,
                to: note.lines.len(),
            });
            area += sep + note.span(0, to);
        }
        Some((out, area))
    }

    /// The lowest content the footnote area must stay below: the footnotes span the text
    /// width, so a note referenced in a later column may not rise over what the earlier
    /// columns of the page already hold (F-w-edit WE4: body lines drawn over the notes).
    fn notes_floor(&self, content_bottom: f32) -> f32 {
        self.c
            .col_bottoms
            .iter()
            .take(self.c.col)
            .fold(content_bottom, |a, &b| a.max(b))
    }

    fn commit_notes(&mut self, ln: LineNotes) {
        for s in ln.slices {
            self.c.notes_done.insert(s.note);
            self.c.fn_slices.push(s);
        }
        if let Some(c) = ln.carry {
            self.c.carry.push(c);
        }
    }

    /// How many lines of `m` from `start` fit with the paragraph's first line at `y0`, and the
    /// footnotes each fitting line brings.
    fn fit_lines(&self, m: &MPara, start: usize, y0: f32, base: f32) -> (usize, Vec<LineNotes>) {
        let mut area = self.fn_area();
        let lim = self.limit_bottom();
        let mut plan = Vec::new();
        let mut pending: Vec<NoteSlice> = Vec::new();
        for lb in &m.lines[start..] {
            let bottom = y0 + lb.bottom - base;
            let notes = self.new_notes(&lb.notes, &pending);
            if notes.is_empty() {
                if bottom <= lim - area + EPS {
                    plan.push(LineNotes::default());
                    continue;
                }
                break;
            }
            match self.fit_notes(&notes, bottom, area) {
                Some((ln, a)) if bottom <= lim - a + EPS => {
                    let split = ln.carry.is_some();
                    pending.extend(ln.slices.iter().copied());
                    area = a;
                    plan.push(ln);
                    if split {
                        break;
                    }
                }
                _ => break,
            }
        }
        (plan.len(), plan)
    }

    /// Places segment `m`; `src` is its paragraph and segment index (for laying lines out
    /// again beside floating objects and for its anchored objects).
    pub(super) fn place_para(
        &mut self,
        m: &MPara,
        src: Option<(&Para, usize)>,
    ) -> Result<(), Stop> {
        let same = self.c.prev.as_ref().is_some_and(|(_, s, _)| *s == m.style);
        let gap = if !self.c.has_content {
            if self.c.suppress_before {
                0.0
            } else {
                m.before
            }
        } else {
            let after = match &self.c.prev {
                Some((a, _, ctx)) if !(*ctx && same) => *a,
                _ => 0.0,
            };
            let before = if m.fmt.contextual && same {
                0.0
            } else {
                m.before
            };
            super::measure::para_gap(after, before)
        };
        let mut y0 = self.c.y + gap;
        let mut start = 0usize;
        let mut wrapped: Option<MPara> = None;
        let mut floats: Vec<Rect> = Vec::new();
        let mut mark = self.c.excl.len();
        loop {
            if start == 0 {
                // Anchored objects go where the paragraph starts; lines next to objects on
                // this page are laid out in the space beside them.
                mark = self.c.excl.len();
                floats.clear();
                let col = self.column();
                let sec = self.section().clone();
                let mut overflows = false;
                let mut framed = Vec::new();
                for f in &m.floats {
                    let rect = float_rect(f, &sec, col, y0);
                    // A frame or positioned table below its paragraph that runs past the
                    // page's body moves to the next page with the paragraph.
                    overflows |= f.fit
                        && f.v_rel == VRel::Paragraph
                        && rect.bottom() > self.c.body_bottom + EPS;
                    floats.push(rect);
                    if let Some(e) = exclusion(f, rect) {
                        if is_frame(f) {
                            framed.push(e.clone());
                        }
                        self.c.excl.push(e);
                    }
                }
                if overflows && self.c.has_content {
                    self.c.excl.truncate(mark);
                    self.natural_break()?;
                    y0 = self.c.y;
                    continue;
                }
                wrapped = None;
                if let Some((p, seg)) = src {
                    if self.wraps(col, y0) {
                        let excl: Vec<Excl> = self.c.excl.clone();
                        let bands = |a: f32, b: f32| band(&excl, col, y0, a, b);
                        let field = self.field_text();
                        let mut lines = measure_wrapped(
                            self.fonts,
                            p,
                            seg,
                            m.width,
                            self.model.default_tab,
                            &field,
                            Some(&bands),
                        )?;
                        let mut around = excl[..mark].to_vec();
                        around.append(&mut framed);
                        lines.beside = Some(Arc::new(Beside { around, col, y: y0 }));
                        wrapped = Some(lines);
                    }
                }
            }
            let mm = wrapped.as_ref().unwrap_or(m);
            let n = mm.lines.len();
            if start >= n {
                break;
            }
            let base = if start == 0 { 0.0 } else { mm.lines[start].top };
            let (mut fit, mut plan) = self.fit_lines(mm, start, y0, base);
            let remaining = n - start;
            if fit < remaining {
                let col_h = self.c.body_bottom - self.c.region_top;
                if start == 0 && mm.fmt.keep_lines && self.c.has_content && mm.height() <= col_h {
                    fit = 0;
                } else if mm.fmt.widow_control && remaining >= 2 {
                    if remaining - fit == 1 {
                        fit = fit.saturating_sub(1);
                    }
                    if start == 0 && fit == 1 {
                        fit = 0;
                    }
                }
                if fit == 0 {
                    if self.c.has_content {
                        if start == 0 {
                            self.c.excl.truncate(mark);
                        }
                        self.natural_break()?;
                        y0 = self.c.y;
                        continue;
                    }
                    fit = 1;
                }
            }
            plan.truncate(fit);
            if plan.len() < fit {
                // A forced line: its notes go on this page as far as they fit.
                let extra = mm.lines[start + plan.len()..start + fit]
                    .iter()
                    .flat_map(|l| l.notes.iter().copied())
                    .collect::<Vec<_>>();
                self.force_notes(&extra, y0 + mm.lines[start + fit - 1].bottom - base);
            }
            for ln in plan {
                self.commit_notes(ln);
            }
            let end = start + fit;
            let x = self.column().0;
            let top = y0;
            let bottom = y0 + mm.lines[end - 1].bottom - base;
            let page = self.pages.len().saturating_sub(1) as u32;
            if !self.dry {
                let model = self.model;
                if let Some(pb) = self.pages.last_mut() {
                    draw_para_decor(&mut pb.b, mm, x, top, bottom, start == 0, end == n);
                    for j in start..end {
                        draw_line(
                            &mut pb.b,
                            mm,
                            j,
                            x,
                            y0 + mm.lines[j].top - base,
                            &model.images,
                        );
                    }
                }
                if start == 0 && !m.floats.is_empty() {
                    self.draw_floats(m, &floats);
                }
                // Body paragraphs only: since F-w-hdr2 `place` also records story paragraphs, and an
                // endnote paragraph is pushed as a story piece below.
                let line_top = y0 + mm.lines[start].top - base;
                if mm.id.is_some() {
                    let out = &mut self.placed;
                    place(out, page, mm, start, end, x, top, bottom, line_top, None);
                }
                // An endnote paragraph: the editor's caret target (F-w-edit WE2).
                if let Some(sid) = mm.sid.filter(|_| mm.id.is_none()) {
                    let sink = self.story_placed.get_mut();
                    let lines = sink.lines_of(mm, start, end, x, line_top);
                    sink.push(StoryPlaced {
                        sid,
                        page,
                        rect: Rect::new(x, top, mm.width, (bottom - top).max(0.0)),
                        chars: (mm.lines[start].chars.0, mm.lines[end - 1].chars.1),
                        align: mm.fmt.align,
                        cell: None,
                        clip: None,
                        objects: super::paint::line_objects(mm, start, end, x, line_top),
                        lines,
                    });
                }
            }
            self.c.has_content = true;
            self.c.y = bottom;
            self.mark_y();
            start = end;
            if start < n {
                self.natural_break()?;
                y0 = self.c.y;
            }
        }
        if wrapped.as_ref().unwrap_or(m).lines.is_empty() {
            self.c.y = y0;
        }
        self.c.prev = Some((m.after, m.style.clone(), m.fmt.contextual));
        Ok(())
    }

    /// Whether an object on this page reaches into the column below `y0`.
    fn wraps(&self, col: (f32, f32), y0: f32) -> bool {
        let bottom = self.bottom();
        self.c.excl.iter().any(|e| {
            e.rect.bottom() > y0
                && e.rect.y < bottom
                && e.rect.x < col.0 + col.1
                && e.rect.right() > col.0
        })
    }

    fn draw_floats(&mut self, m: &MPara, rects: &[Rect]) {
        self.draw_on_page(|pb, ctx, placed, _| {
            for (f, r) in m.floats.iter().zip(rects) {
                draw_float(&mut pb.b, ctx, f, *r, &mut pb.behind);
                // Body paragraphs of a frame or a positioned table stay the editor's caret targets.
                let mut drawn = ctx.body.borrow_mut();
                if f.fit {
                    placed.append(&mut drawn);
                }
                drawn.clear();
            }
        });
    }

    /// Draws on the current page: `draw` gets it, what drawing a story needs, the body's pieces
    /// and the cursors of the table that is being placed.
    fn draw_on_page(
        &mut self,
        draw: impl FnOnce(&mut PageBuild, &StackCtx<'_>, &mut Pieces<Placed>, &mut Cursors),
    ) {
        let model = self.model;
        let field = self.field_text();
        let sec = self.section().clone();
        let page = self.pages.len().saturating_sub(1) as u32;
        let body = RefCell::new(self.placed.like());
        let ctx = StackCtx {
            fonts: self.fonts,
            images: &model.images,
            default_tab: model.default_tab,
            field: &field,
            section: &sec,
            page,
            depth: 0,
            sink: &self.story_placed,
            body: &body,
        };
        if let Some(pb) = self.pages.last_mut() {
            draw(pb, &ctx, &mut self.placed, &mut self.c.cursors);
        }
    }

    /// Puts notes referenced by content that is placed anyway on this page, as far as they
    /// fit (at least one line each); the rest continues on the next page.
    fn force_notes(&mut self, notes: &[usize], content_bottom: f32) {
        let content_bottom = self.notes_floor(content_bottom);
        let notes = self.new_notes(notes, &[]);
        for n in notes {
            let Some(note) = self.note(n) else { continue };
            let area = self.fn_area();
            let sep = if area <= 0.0 { self.sep_h } else { 0.0 };
            let room = self.limit_bottom() - content_bottom - area - sep;
            let to = note.fit(0, room, 1);
            self.c.notes_done.insert(n);
            self.c.fn_slices.push(NoteSlice {
                note: n,
                from: 0,
                to,
            });
            if to < note.lines.len() {
                self.c.carry.push(NoteSlice {
                    note: n,
                    from: to,
                    to: note.lines.len(),
                });
            }
        }
    }

    fn flush_table(&mut self, t: &MTable, frags: &mut Vec<RowFrag>) {
        if frags.is_empty() {
            return;
        }
        if !self.dry {
            let left = self.column().0 + t.x;
            self.draw_on_page(|pb, ctx, placed, cursors| {
                t.draw(&mut pb.b, frags, left, ctx, cursors, placed, &mut pb.behind);
                placed.append(&mut ctx.body.borrow_mut());
            });
        }
        frags.clear();
    }

    pub(super) fn place_table(&mut self, t: &MTable) -> Result<(), Stop> {
        self.c.cursors.clear();
        if self.c.has_content {
            self.c.y += self.c.prev.as_ref().map(|p| p.0).unwrap_or(0.0);
        }
        let mut frags: Vec<RowFrag> = Vec::new();
        let header_h: f32 = t.rows.iter().take(t.header_rows).map(|r| r.height).sum();
        let heading_cost = repeat::rows_cost(&t.rows[..t.header_rows], &self.model.images);
        let mut rows_here = 0usize;
        let mut table_page = !self.c.has_content;
        for r in 0..t.rows.len() {
            let mut starts = vec![0usize; t.rows[r].cells.len()];
            loop {
                let avail = self.bottom() - self.c.y;
                let force = rows_here == 0 && (table_page || !self.c.has_content);
                // Rows marked keep-with-next move to the next page together when they fit
                // there but not here.
                let held = !force && starts.iter().all(|s| *s == 0) && {
                    let need = t.keep_need(r);
                    let room = self.c.body_bottom - self.c.region_top - header_h;
                    t.rows[r].keep_next && need > avail + EPS && need <= room
                };
                let frag = if held {
                    None
                } else {
                    t.fragment(r, &starts, avail, force)
                };
                if let Some((h, ends, done)) = frag {
                    let notes = t.notes_of(r, &starts, &ends);
                    frags.push(RowFrag {
                        row: r,
                        y: self.c.y,
                        height: h,
                        starts: starts.clone(),
                        ends: ends.clone(),
                    });
                    self.c.y += h;
                    self.mark_y();
                    self.c.has_content = true;
                    rows_here += 1;
                    if !notes.is_empty() {
                        let y = self.c.y;
                        self.force_notes(&notes, y);
                    }
                    if done {
                        break;
                    }
                    starts = ends;
                }
                self.flush_table(t, &mut frags);
                self.natural_break()?;
                table_page = true;
                rows_here = 0;
                let col_h = self.c.body_bottom - self.c.region_top;
                if r >= t.header_rows && t.header_rows > 0 && header_h <= col_h / 2.0 {
                    self.repeat(heading_cost)?;
                    for (hr, row) in t.rows.iter().enumerate().take(t.header_rows) {
                        let n = row.cells.len();
                        let ends: Vec<usize> = row.cells.iter().map(|c| c.lines.len()).collect();
                        frags.push(RowFrag {
                            row: hr,
                            y: self.c.y,
                            height: row.height,
                            starts: vec![0; n],
                            ends,
                        });
                        self.c.y += row.height;
                    }
                    self.mark_y();
                    self.c.has_content = true;
                }
            }
        }
        self.flush_table(t, &mut frags);
        self.c.prev = None;
        Ok(())
    }

    /// Places the endnotes of section `section` (`None`: all that are left) after a
    /// separator line.
    pub(super) fn place_endnotes(&mut self, section: Option<usize>) -> Result<(), Stop> {
        let model = self.model;
        let notes: Vec<usize> = model
            .notes
            .iter()
            .enumerate()
            .filter(|(i, n)| {
                n.kind == NoteKind::End
                    && !self.c.notes_done.contains(i)
                    && section.is_none_or(|s| n.section <= s)
            })
            .map(|(i, _)| i)
            .collect();
        if notes.is_empty() {
            return Ok(());
        }
        if self.c.need_page {
            self.new_page()?;
        }
        if self.c.y + self.sep_h > self.bottom() + EPS && self.c.has_content {
            self.natural_break()?;
        }
        let (x, _) = self.column();
        if !self.dry {
            let y = self.c.y + self.sep_h / 2.0;
            if let Some(pb) = self.pages.last_mut() {
                pb.b.stroke_path(
                    crate::display::Path::new()
                        .move_to(x, y)
                        .line_to(x + 144.0, y),
                    crate::display::Stroke::new(0.5),
                    crate::color::Rgba::BLACK,
                );
            }
        }
        self.c.y += self.sep_h;
        self.c.prev = None;
        for i in notes {
            self.c.notes_done.insert(i);
            for b in &model.notes[i].blocks {
                if self.c.need_page {
                    self.new_page()?;
                }
                let w = self.column().1;
                match self.measure_block(b, w)? {
                    MBlock::Para(segs) => {
                        for m in &segs {
                            self.place_para(m, None)?;
                        }
                    }
                    MBlock::Table(t) => self.place_table(&t)?,
                }
            }
        }
        Ok(())
    }
}
