//! The last step of a layout: what the flow placed becomes a [`PagedDocument`], with its
//! fragments, headings, hit regions, links and, when asked for, the text lines of each page.

use super::lines::{PieceSource, RecordedLines};
use super::text_places::TextPlaces;
use super::{
    floats, flow, numbering, read, revisions, FragmentObject, Heading, LayoutError, LayoutOptions,
    Page, PagedDocument, ParagraphFragment, STORY_BASE,
};
use crate::display::Rect;
use crate::location::Location;
use crate::text::FontLibrary;

/// Lays out a document read into the layout model.
pub(super) fn layout_model(
    model: &read::DocModel,
    fonts: &FontLibrary,
    options: &LayoutOptions,
) -> Result<PagedDocument, LayoutError> {
    // `NUMPAGES` / `SECTIONPAGES` in the body: the first flow only counts the pages.
    let counting = LayoutOptions {
        lines: options.lines && !model.total_fields,
        ..options.clone()
    };
    let mut flow = flow::Flow::new(fonts, model, &counting, None).run()?;
    if model.total_fields {
        // Lay out again with the page counts known.
        let totals = flow.totals();
        flow = flow::Flow::new(fonts, model, options, Some(totals)).run()?;
    }
    let mut pages = Vec::with_capacity(flow.pages.len());
    let mut slots = Vec::with_capacity(flow.pages.len());
    let mut builders = Vec::with_capacity(flow.pages.len());
    for (i, p) in flow.pages.into_iter().enumerate() {
        let sec = &model.sections[p.section.min(model.sections.len() - 1)];
        let number = numbering::format_number(p.number, &sec.page_fmt);
        slots.push((p.slot, sec.title_page, p.body_bottom));
        builders.push((p.b, p.behind));
        pages.push((i as u32, number, p.section as u32));
    }
    let mut fragments = Vec::with_capacity(flow.placed.len());
    let mut headings = Vec::new();
    let mut seen_heading = std::collections::BTreeSet::new();
    let mut lines: Vec<RecordedLines> = Vec::new();
    if options.lines {
        lines.resize_with(pages.len(), RecordedLines::default);
    }
    for pl in flow.placed.iter_mut() {
        let text_range = in_text(&mut pl.objects, pl.lines.as_deref());
        if let (Some(piece), Some(page)) = (pl.lines.take(), lines.get_mut(pl.page as usize)) {
            page.push(pl.id, pl.rect, (pl.cell, None), *piece);
        }
        fragments.push(ParagraphFragment {
            paragraph: pl.id,
            page: pl.page,
            rect: pl.rect,
            start: pl.chars.0,
            end: pl.chars.1,
            text_range,
            align: pl.align,
            cell: pl.cell,
            text_x: pl.text_x,
            tabs: pl.tabs.clone(),
            mark: pl.mark.clone(),
            split_gap: pl.split_gap,
            keep_lines: pl.keep_lines,
            keep_next: pl.keep_next,
            lone_lines: pl.lone_lines,
            objects: pl.objects.clone(),
        });
        if let Some((level, label)) = &pl.heading {
            if seen_heading.insert(pl.id) {
                headings.push(Heading {
                    paragraph: pl.id,
                    level: *level,
                    label: label.clone().filter(|l| !l.trim().is_empty()),
                    text: model
                        .texts
                        .get(pl.id as usize)
                        .map(|t| t.trim().to_string())
                        .unwrap_or_default(),
                    page: pl.page,
                    y: pl.rect.y,
                });
            }
        }
        if !pl.bars.is_empty() {
            let sec = flow_section(&pages, pl.page, model);
            if let Some((b, _)) = builders.get_mut(pl.page as usize) {
                let x = (sec.left - revisions::BAR_GAP).max(revisions::BAR_W);
                for &(t, bt) in &pl.bars {
                    b.fill_rect(
                        Rect::new(x, t, revisions::BAR_W, (bt - t).max(0.5)),
                        revisions::BAR_COLOR,
                    );
                }
            }
        }
        if options.hit_regions {
            if let Some((b, _)) = builders.get_mut(pl.page as usize) {
                b.region(
                    pl.rect,
                    Location::TextSpan {
                        paragraph: pl.id,
                        start: pl.chars.0,
                        end: pl.chars.1,
                    },
                );
            }
        }
    }
    let mut story_fragments = Vec::new();
    // Grouped by page (headers are drawn after the flow): a layout update can then send the
    // fragments of the changed pages only.
    flow.story_placed.borrow_mut().sort_by_key(|sp| sp.page);
    for sp in flow.story_placed.borrow_mut().iter_mut() {
        let paragraph = STORY_BASE + sp.sid;
        let text_range = in_text(&mut sp.objects, sp.lines.as_deref());
        if let (Some(piece), Some(page)) = (sp.lines.take(), lines.get_mut(sp.page as usize)) {
            page.push(paragraph, sp.rect, (sp.cell, sp.clip), *piece);
        }
        story_fragments.push(ParagraphFragment {
            paragraph,
            page: sp.page,
            rect: sp.rect,
            start: sp.chars.0,
            end: sp.chars.1,
            text_range,
            align: sp.align,
            cell: sp.cell,
            text_x: None,
            tabs: None,
            mark: None,
            split_gap: 0.0,
            keep_lines: false,
            keep_next: false,
            lone_lines: false,
            objects: sp.objects.clone(),
        });
        if options.hit_regions {
            if let Some((b, _)) = builders.get_mut(sp.page as usize) {
                b.region(
                    sp.rect,
                    Location::TextSpan {
                        paragraph,
                        start: sp.chars.0,
                        end: sp.chars.1,
                    },
                );
            }
        }
    }
    headings.sort_by_key(|h| h.paragraph);
    // The PDF outline (one entry per heading) and the bookmarks internal links jump to.
    for h in headings.iter().filter(|h| !h.text.trim().is_empty()) {
        if let Some((b, _)) = builders.get_mut(h.page as usize) {
            let title = match &h.label {
                Some(l) => format!("{} {}", l.trim(), h.text),
                None => h.text.clone(),
            };
            b.outline(h.level, title, h.y);
        }
    }
    for (name, id) in &model.bookmarks {
        if let Some(f) = fragments.iter().find(|f| f.paragraph == *id) {
            if let Some((b, _)) = builders.get_mut(f.page as usize) {
                b.anchor(name.clone(), f.rect.y);
            }
        }
    }
    let pages = pages
        .into_iter()
        .zip(builders)
        .zip(slots)
        .map(
            |(((index, number, section), (b, behind)), (hf_slot, title_page, body_bottom))| {
                let mut list = b.finish();
                // Objects behind the text go right above the page fill.
                let at = usize::from(options.page_color.is_some());
                floats::send_back(&mut list.items, &behind, at);
                Page {
                    index,
                    number,
                    section,
                    hf_slot,
                    title_page,
                    body_bottom,
                    list,
                }
            },
        )
        .collect();
    let (mut revisions, mut comments) = (model.revisions.clone(), model.comments.clone());
    let mut text_breaks = Vec::new();
    if options.lines {
        let mut places = TextPlaces::new(model);
        text_breaks = places.breaks();
        for (r, range) in revisions.iter_mut().zip(places.revisions()) {
            r.text_range = Some(range);
        }
        for (c, ends) in comments.iter_mut().zip(places.comments()) {
            [c.text_start, c.text_end] = ends.map_or([None; 2], |e| e.map(Some));
        }
    }
    Ok(PagedDocument {
        pages,
        fragments,
        headings,
        texts: model.texts.clone(),
        breaks: model.breaks.clone(),
        text_breaks,
        section_ends: model.section_ends.clone(),
        tables: model.tables.clone(),
        stories: model.story_paras.clone(),
        story_tables: model
            .story_tables
            .iter()
            .cloned()
            .map(|mut t| {
                for c in &mut t.cells {
                    c.first += STORY_BASE;
                    c.last += STORY_BASE;
                }
                t
            })
            .collect(),
        story_fragments,
        truncated: flow.truncated,
        revisions,
        comments,
        lines,
    })
}

/// The characters of the text on a piece, when its lines are recorded; its pictures get theirs too.
fn in_text(objects: &mut [FragmentObject], piece: Option<&PieceSource>) -> Option<(u32, u32)> {
    let piece = piece?;
    for (o, at) in objects.iter_mut().zip(piece.objects()) {
        o.text_at = Some(at);
    }
    piece.range()
}

/// Section properties of page `page` (its index, number and section as collected).
fn flow_section<'m>(
    pages: &[(u32, String, u32)],
    page: u32,
    model: &'m read::DocModel,
) -> &'m read::Section {
    let s = pages.get(page as usize).map(|p| p.2 as usize).unwrap_or(0);
    &model.sections[s.min(model.sections.len() - 1)]
}
