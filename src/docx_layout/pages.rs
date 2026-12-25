//! Pages: starting a page (header and footer space, column region, footnotes continued
//! from the previous page), finishing it (column lines, the footnote area) and drawing the
//! headers and footers once the page count is known.

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::floats::Behind;
use super::flow::{placeholder, Flow, PageBuild, Stop, EPS};
use super::footnotes::{draw_area, NoteSlice};
use super::numbering::format_number;
use super::paint::draw_border;
use super::read::{FieldKind, Section, HF_DEFAULT, HF_EVEN, HF_FIRST};
use super::section::PageBorders;
use super::stack::{draw_stack, stack, StackCtx};
use super::LayoutError;
use crate::color::Rgba;
use crate::display::{DisplayListBuilder, LineCap, Path, Rect, Stroke};

/// Header and footer parts of a section: default, first, even.
pub(super) type HfRefs = ([Option<String>; 3], [Option<String>; 3]);

/// Header and footer references after inheritance from earlier sections.
pub(super) fn inherited(sections: &[Section]) -> Vec<HfRefs> {
    let mut out = Vec::with_capacity(sections.len());
    let mut h: [Option<String>; 3] = Default::default();
    let mut f: [Option<String>; 3] = Default::default();
    for s in sections {
        for k in [HF_DEFAULT, HF_FIRST, HF_EVEN] {
            if s.headers[k].is_some() {
                h[k] = s.headers[k].clone();
            }
            if s.footers[k].is_some() {
                f[k] = s.footers[k].clone();
            }
        }
        out.push((h.clone(), f.clone()));
    }
    out
}

impl Flow<'_> {
    pub(super) fn hf_height(&mut self, part: Option<&String>, width: f32) -> f32 {
        let Some(part) = part else { return 0.0 };
        if let Some(h) = self.hf_heights.get(part) {
            return *h;
        }
        let h = self
            .model
            .stories
            .get(part)
            .and_then(|blocks| {
                stack(
                    self.fonts,
                    blocks,
                    width,
                    self.model.default_tab,
                    &placeholder,
                )
                .ok()
            })
            .map(|(_, h)| h)
            .unwrap_or(0.0);
        self.hf_heights.insert(part.clone(), h);
        h
    }

    pub(super) fn new_page(&mut self) -> Result<(), Stop> {
        if self.dry {
            return Err(Stop::Overflow);
        }
        if self.pages.len() >= self.opts.max_pages.max(1) {
            return Err(Stop::Truncated);
        }
        self.finish_page();
        let sec = self.section().clone();
        let (hs, fs) = self.hf[self.sect.min(self.hf.len() - 1)].clone();
        let number = self.next_number;
        let slot = if sec.title_page && self.page_in_section == 0 {
            HF_FIRST
        } else if self.model.even_odd && number % 2 == 0 {
            HF_EVEN
        } else {
            HF_DEFAULT
        };
        let header = hs[slot].clone();
        let footer = fs[slot].clone();
        let width = sec.text_width();
        let hh = self.hf_height(header.as_ref(), width);
        let fh = self.hf_height(footer.as_ref(), width);
        let c = &mut self.c;
        let (fixed_top, fixed_bottom) = sec.fixed_edges;
        // A page without a header (or footer) keeps its margin: the header distance only
        // counts when there is a header to place.
        c.body_top = if fixed_top || header.is_none() {
            sec.top
        } else {
            sec.top.max(sec.header + hh)
        };
        c.body_bottom = if fixed_bottom || footer.is_none() {
            sec.page_h - sec.bottom
        } else {
            (sec.page_h - sec.bottom).min(sec.page_h - sec.footer - fh)
        };
        if c.body_bottom < c.body_top + 18.0 {
            c.body_bottom = (c.body_top + 18.0).min(sec.page_h);
        }
        let mut b = DisplayListBuilder::new(sec.page_w, sec.page_h);
        if let Some(col) = self.opts.page_color {
            b.fill_rect(Rect::new(0.0, 0.0, sec.page_w, sec.page_h), col);
        }
        if let Some(pb) = sec
            .page_borders
            .filter(|pb| pb.on_page(self.page_in_section))
        {
            draw_page_borders(&mut b, &sec, &pb);
        }
        self.pages.push(PageBuild {
            b,
            section: self.sect,
            number,
            header,
            footer,
            slot: slot as u8,
            behind: Behind::new(),
            body_bottom: self.c.body_bottom,
        });
        self.page_in_section += 1;
        self.next_number += 1;
        let c = &mut self.c;
        c.y = c.body_top;
        c.region_top = c.body_top;
        c.region_sect = self.sect;
        c.cols = sec.column_boxes();
        c.col = 0;
        c.col_bottoms = vec![c.body_top; c.cols.len()];
        c.has_content = false;
        c.suppress_before = !c.hard;
        c.hard = false;
        c.need_page = false;
        c.prev = None;
        c.excl.clear();
        c.limit = None;
        c.balance_tried = false;
        self.take_carry();
        Ok(())
    }

    /// Moves footnote lines continued from the previous page onto this one.
    pub(super) fn take_carry(&mut self) {
        self.c.fn_slices.clear();
        self.c.fn_cont = !self.c.carry.is_empty();
        let mut room = (self.c.body_bottom - self.c.body_top - self.sep_h - 36.0).max(12.0);
        let carry = std::mem::take(&mut self.c.carry);
        for (k, s) in carry.iter().enumerate() {
            let Some(n) = self.note(s.note) else { continue };
            let to = n.fit(s.from, room, 1).min(s.to);
            room -= n.span(s.from, to);
            self.c.fn_slices.push(NoteSlice { to, ..*s });
            if to < s.to {
                self.c.carry.push(NoteSlice { from: to, ..*s });
                self.c.carry.extend(carry[k + 1..].iter().copied());
                break;
            }
        }
    }

    /// Draws the lines between the columns of the current region.
    pub(super) fn close_region(&mut self) {
        let secs = &self.model.sections;
        let sec = &secs[self.c.region_sect.min(secs.len() - 1)];
        if self.dry || self.c.cols.len() < 2 || !sec.columns.sep {
            return;
        }
        let left = sec.left;
        let top = self.c.region_top;
        let bottom = self.c.col_bottoms.iter().copied().fold(top, f32::max);
        let Some(pb) = self.pages.last_mut() else {
            return;
        };
        for i in 0..self.c.cols.len() - 1 {
            if self.c.col_bottoms.get(i + 1).copied().unwrap_or(top) <= top + EPS {
                continue;
            }
            let (x0, w0) = self.c.cols[i];
            let x = left + (x0 + w0 + self.c.cols[i + 1].0) / 2.0;
            let stroke = Stroke {
                cap: LineCap::Butt,
                ..Stroke::new(0.5)
            };
            pb.b.stroke_path(
                Path::new().move_to(x, top).line_to(x, bottom),
                stroke,
                Rgba::BLACK,
            );
        }
    }

    /// Finishes the current page: column lines and footnotes.
    pub(super) fn finish_page(&mut self) {
        if self.dry || self.pages.is_empty() {
            return;
        }
        self.close_region();
        if self.c.fn_slices.is_empty() {
            return;
        }
        let secs = &self.model.sections;
        let sec = &secs[self.c.region_sect.min(secs.len() - 1)];
        let top = self.c.body_bottom - self.fn_area();
        let slices = std::mem::take(&mut self.c.fn_slices);
        let (sep_h, cont) = (self.sep_h, self.c.fn_cont);
        let Some(pb) = self.pages.last_mut() else {
            return;
        };
        let mut b = std::mem::take(&mut pb.b);
        let page = self.pages.len() as u32 - 1;
        let mut placed = self.story_placed.borrow().like();
        {
            let note = |i: usize| self.note(i);
            draw_area(
                &mut b,
                &note,
                &slices,
                cont,
                sep_h,
                sec.left,
                sec.text_width(),
                top,
                &self.model.images,
                page,
                &mut placed,
            );
        }
        self.story_placed.borrow_mut().append(&mut placed);
        if let Some(pb) = self.pages.last_mut() {
            pb.b = b;
            pb.body_bottom = pb.body_bottom.min(top);
        }
    }

    pub(super) fn draw_headers_footers(&mut self) -> Result<(), LayoutError> {
        let total = self.pages.len();
        let mut per_section: BTreeMap<usize, usize> = BTreeMap::new();
        for p in &self.pages {
            *per_section.entry(p.section).or_default() += 1;
        }
        let model = self.model;
        for i in 0..total {
            let (section, number, header, footer) = {
                let p = &self.pages[i];
                (p.section, p.number, p.header.clone(), p.footer.clone())
            };
            let sec = &model.sections[section.min(model.sections.len() - 1)];
            let section_pages = per_section.get(&section).copied().unwrap_or(1);
            let fmt = sec.page_fmt.clone();
            let field = move |k: FieldKind, _: &str| match k {
                FieldKind::Page => format_number(number, &fmt),
                FieldKind::NumPages => total.to_string(),
                FieldKind::SectionPages => section_pages.to_string(),
            };
            let width = sec.text_width();
            // No paragraph of a header or a footer is one of the body.
            let body = RefCell::new(self.placed.like());
            let ctx = StackCtx {
                fonts: self.fonts,
                images: &model.images,
                default_tab: model.default_tab,
                field: &field,
                section: sec,
                page: i as u32,
                depth: 0,
                sink: &self.story_placed,
                body: &body,
            };
            let pb = &mut self.pages[i];
            for (part, is_header) in [(header, true), (footer, false)] {
                let Some(part) = part else { continue };
                let Some(blocks) = model.stories.get(&part) else {
                    continue;
                };
                let (items, height) = stack(self.fonts, blocks, width, model.default_tab, &field)?;
                let y = if is_header {
                    sec.header
                } else {
                    sec.page_h - sec.footer - height
                };
                draw_stack(&mut pb.b, &ctx, &items, sec.left, y, &mut pb.behind);
            }
        }
        Ok(())
    }
}

/// Draws a section's page borders: each side at its distance from the page edge, or outside
/// the text area (the margins) at its distance from the text.
fn draw_page_borders(b: &mut DisplayListBuilder, sec: &Section, pb: &PageBorders) {
    let s = &pb.sides;
    let off = |br: Option<super::props::Border>| br.map_or(0.0, |x| x.space + x.width / 2.0);
    let (t, l, bo, r) = (off(s.top), off(s.left), off(s.bottom), off(s.right));
    let (x0, y0, x1, y1) = if pb.from_page {
        (l, t, sec.page_w - r, sec.page_h - bo)
    } else {
        (
            sec.left - l,
            sec.top - t,
            sec.page_w - sec.right + r,
            sec.page_h - sec.bottom + bo,
        )
    };
    let (x0, y0) = (x0.max(0.0), y0.max(0.0));
    let (x1, y1) = (x1.min(sec.page_w), y1.min(sec.page_h));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    if let Some(br) = &s.top {
        draw_border(b, x0, y0, x1, y0, br);
    }
    if let Some(br) = &s.bottom {
        draw_border(b, x0, y1, x1, y1, br);
    }
    if let Some(br) = &s.left {
        draw_border(b, x0, y0, x0, y1, br);
    }
    if let Some(br) = &s.right {
        draw_border(b, x1, y0, x1, y1, br);
    }
}
