//! Table of contents of the Word page view: the entries a `TOC` field shows,
//! recomputed from the headings and the page numbers of the current layout.
//!
//! Two uses of one computation:
//!
//! * [`layout_fresh`] (view only, nothing is written): the document is laid out with every
//!   body `TOC` field's result replaced in memory by fresh entries (the layout runs again
//!   until the page numbers settle, since the entries themselves take room). It applies only
//!   when the fresh entries take as many paragraphs as the file's, so the paragraph indexes
//!   the viewer's edits use stay those of the file; otherwise the stale layout is shown and
//!   the owner updates the field ([`TocView::applied`] is false).
//! * [`update_toc`] (the owner's "update table of contents"): the same entries are written
//!   into the field result as one edit. The field code (`w:fldChar` begin, `w:instrText`,
//!   separate, end) is kept as it is; the result paragraphs are rebuilt as `TOC 1`..`TOC 9`
//!   paragraphs (the document's styles of that name, when it has them) with a right tab with
//!   dot leader at the text width, one `w:hyperlink` per entry to a `_Toc` bookmark of the
//!   heading (an existing `_Toc` bookmark is reused, otherwise one is added), the heading's
//!   list label and text, a tab and the page label of its page (a `PAGE` field shows it).
//!
//! [`insert_toc`] writes a new field at the caret first (see its module).
//!
//! Entries: the headings of [`crate::docx_layout::PagedDocument::headings`] whose level is in
//! the field's `\o "a-b"` range (1-9 without it). `\n` leaves the page numbers out, `\h`
//! makes the entries links; `\u`, `\z`, `\p`, `\w`, `\x` need nothing of their own.
//!
//! Limits (typed refusals, nothing changed): a `TOC` field with `\t`, `\c`, `\a`, `\f`, `\b`,
//! `\l`, `\s` or `\d` (custom styles, tables of figures, bookmark ranges) is
//! [`ParaRefusal::Unsupported`]; a field whose result holds tracked changes is
//! [`ParaRefusal::Tracked`]; a field inside a block-level content control is
//! [`ParaRefusal::Control`]; a field whose begin, separate or end sits inside a wrapper
//! element rather than directly in its paragraph, or never ends, is
//! [`ParaRefusal::Unsupported`]. A table of contents in a table cell is left alone. A field
//! whose `end` shared a paragraph with its last entry gets a separate end paragraph.

use crate::verifier::xml::{El, Node};

use super::para_edit::{locate_paragraph, ParaError, ParaRefusal};
use super::para_split::done;
use super::{attr, Document};
use crate::docx_layout::{
    layout_document, layout_document_once, layout_docx, LayoutError, LayoutOptions, PagedDocument,
};
use crate::edit_docx::DocEdited;
use crate::text::FontLibrary;

/// Layout passes at most (the entries move the page numbers they show).
const MAX_PASSES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ev {
    Begin,
    Sep,
    End,
}

/// Where one body `TOC` field sits.
#[derive(Debug, Clone)]
pub struct Toc {
    /// Body element indexes of the paragraphs with the field's begin and end.
    pub first: usize,
    pub last: usize,
    /// Child index of the begin run and of the separate run in the first paragraph, and of
    /// the end run in the last.
    begin_ci: usize,
    sep_ci: usize,
    end_ci: usize,
    pub instr: String,
}

/// One entry of a table of contents.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    level: u32,
    text: String,
    page: String,
    /// Layout paragraph index of the heading.
    paragraph: u32,
}

/// What [`layout_fresh`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TocView {
    /// Body `TOC` fields the file has.
    pub count: usize,
    /// Fresh entries are what the layout shows (see the module docs).
    pub applied: bool,
}

fn is_tracked(p: &El) -> bool {
    let mut hit = false;
    p.walk(&mut |x| {
        hit |= matches!(
            x.local(),
            "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange" | "pPrChange"
        )
    });
    hit
}

fn has_toc_instr(e: &El) -> bool {
    let mut hit = false;
    e.walk(&mut |x| {
        if x.local() == "instrText" {
            hit |= x
                .text()
                .split_whitespace()
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case("TOC"));
        }
    });
    hit
}

fn check_switches(instr: &str) -> Result<(), ParaRefusal> {
    let bad = ["\\t", "\\c", "\\a", "\\f", "\\b", "\\l", "\\s", "\\d"];
    if instr.split_whitespace().any(|t| bad.contains(&t)) {
        return Err(ParaRefusal::Unsupported("toc-switch"));
    }
    Ok(())
}

/// The body `TOC` fields of `doc`, in order; see the module docs for what is refused.
pub fn find(doc: &mut Document) -> Result<Vec<Toc>, ParaRefusal> {
    let body = doc
        .body()
        .map_err(|_| ParaRefusal::Unsupported("toc-no-body"))?;
    let mut out = Vec::new();
    struct Cur {
        first: usize,
        begin_ci: usize,
        sep_ci: Option<usize>,
        instr: String,
        is_toc: bool,
    }
    let mut cur: Option<Cur> = None;
    let mut depth = 0i32;
    for (bi, b) in body.els().enumerate() {
        if b.local() == "sdt" && has_toc_instr(b) {
            return Err(ParaRefusal::Control);
        }
        if b.local() != "p" {
            if cur.as_ref().is_some_and(|c| c.is_toc) {
                // A table or other block inside the result: rebuilt away with the entries.
                if is_tracked(b) {
                    return Err(ParaRefusal::Tracked);
                }
            }
            continue;
        }
        if cur.as_ref().is_some_and(|c| c.is_toc) && is_tracked(b) {
            return Err(ParaRefusal::Tracked);
        }
        for (ci, node) in b.children.iter().enumerate() {
            let Node::El(c) = node else { continue };
            let mut flat: Vec<(Ev, String, bool)> = Vec::new();
            flatten(c, &mut flat);
            let direct = c.local() == "r";
            for (ev, text, is_instr) in flat {
                match (ev, is_instr) {
                    (Ev::Begin, true) => {
                        if let Some(cu) = cur.as_mut() {
                            if depth == 1 && cu.sep_ci.is_none() {
                                cu.instr.push_str(&text);
                            }
                        }
                    }
                    (Ev::Begin, false) => {
                        if cur.is_none() {
                            cur = Some(Cur {
                                first: bi,
                                begin_ci: ci,
                                sep_ci: None,
                                instr: String::new(),
                                is_toc: false,
                            });
                            if !direct {
                                cur.as_mut().expect("set").begin_ci = usize::MAX;
                            }
                        }
                        depth += 1;
                    }
                    (Ev::Sep, _) => {
                        if depth == 1 {
                            if let Some(cu) = cur.as_mut() {
                                cu.sep_ci = Some(if direct { ci } else { usize::MAX });
                                cu.is_toc = cu
                                    .instr
                                    .split_whitespace()
                                    .next()
                                    .is_some_and(|w| w.eq_ignore_ascii_case("TOC"));
                            }
                        }
                    }
                    (Ev::End, _) => {
                        depth -= 1;
                        if depth <= 0 {
                            depth = 0;
                            if let Some(cu) = cur.take() {
                                if cu.is_toc {
                                    check_switches(&cu.instr)?;
                                    let sep = cu.sep_ci.unwrap_or(usize::MAX);
                                    if cu.begin_ci == usize::MAX || sep == usize::MAX || !direct {
                                        return Err(ParaRefusal::Unsupported("toc-nested-field"));
                                    }
                                    out.push(Toc {
                                        first: cu.first,
                                        last: bi,
                                        begin_ci: cu.begin_ci,
                                        sep_ci: sep,
                                        end_ci: ci,
                                        instr: cu.instr.trim().to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if cur.is_some_and(|c| c.is_toc) {
        return Err(ParaRefusal::Unsupported("toc-unclosed"));
    }
    for t in &out {
        for bi in t.first..=t.last {
            if super::nth_el(body, bi).is_some_and(is_tracked) {
                return Err(ParaRefusal::Tracked);
            }
        }
    }
    Ok(out)
}

fn flatten(e: &El, out: &mut Vec<(Ev, String, bool)>) {
    match e.local() {
        "fldChar" => match attr(e, "fldCharType") {
            Some("begin") => out.push((Ev::Begin, String::new(), false)),
            Some("separate") => out.push((Ev::Sep, String::new(), false)),
            Some("end") => out.push((Ev::End, String::new(), false)),
            _ => {}
        },
        "instrText" => out.push((Ev::Begin, e.text(), true)),
        _ => {
            for c in e.els() {
                flatten(c, out);
            }
        }
    }
}

/// `\o "a-b"` of a field, as inclusive levels.
fn level_range(instr: &str) -> (u32, u32) {
    let mut it = instr.split_whitespace();
    while let Some(t) = it.next() {
        if t == "\\o" {
            if let Some(v) = it.next() {
                let v = v.trim_matches('"');
                if let Some((a, b)) = v.split_once('-') {
                    if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                        return (a.max(1), b.min(9).max(a.max(1)));
                    }
                }
            }
        }
    }
    (1, 9)
}

fn has_switch(instr: &str, sw: &str) -> bool {
    instr.split_whitespace().any(|t| t == sw)
}

fn entries_of(toc: &Toc, paged: &PagedDocument) -> Vec<Entry> {
    let (lo, hi) = level_range(&toc.instr);
    paged
        .headings
        .iter()
        .filter(|h| h.level >= lo && h.level <= hi && !h.text.trim().is_empty())
        .map(|h| Entry {
            level: h.level,
            text: match &h.label {
                Some(l) if !l.trim().is_empty() => format!("{} {}", l.trim(), h.text),
                _ => h.text.clone(),
            },
            page: paged
                .pages
                .get(h.page as usize)
                .map(|p| p.number.clone())
                .unwrap_or_default(),
            paragraph: h.paragraph,
        })
        .collect()
}

fn run_text(t: &str) -> El {
    let mut r = El::new("w:r");
    let mut x = El::new("w:t").with_text(t);
    x.set("xml:space", "preserve");
    r.children.push(Node::El(x));
    r
}

fn tab_run() -> El {
    let mut r = El::new("w:r");
    r.children.push(Node::El(El::new("w:tab")));
    r
}

/// Width of the text area of the final section, twips.
fn text_width(doc: &mut Document) -> i64 {
    let Ok(body) = doc.body() else { return 9026 };
    let Some(s) = body.els().filter(|e| e.local() == "sectPr").last() else {
        return 9026;
    };
    let n = |e: Option<&El>, k: &str, d: i64| {
        e.and_then(|e| attr(e, k))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (pg, mar) = (s.child("pgSz"), s.child("pgMar"));
    (n(pg, "w", 11906) - n(mar, "left", 1440) - n(mar, "right", 1440)).max(1000)
}

fn toc_style(doc: &mut Document, level: u32) -> Option<String> {
    let want = format!("toc {level}");
    doc.styles()
        .ok()?
        .list
        .iter()
        .find(|s| s.kind == "paragraph" && s.name.trim().eq_ignore_ascii_case(&want))
        .map(|s| s.id.clone())
}

fn ppr_for(style: Option<&str>, level: u32, tab_pos: i64) -> El {
    let mut ppr = El::new("w:pPr");
    if let Some(s) = style {
        ppr.children
            .push(Node::El(El::new("w:pStyle").with_attr("w:val", s)));
    }
    ppr.children.push(Node::El(
        El::new("w:tabs").with_child(
            El::new("w:tab")
                .with_attr("w:val", "right")
                .with_attr("w:leader", "dot")
                .with_attr("w:pos", &tab_pos.to_string()),
        ),
    ));
    if style.is_none() && level > 1 {
        ppr.children.push(Node::El(
            El::new("w:ind").with_attr("w:left", &(220 * (level - 1)).to_string()),
        ));
    }
    ppr
}

/// The `_Toc` bookmark of body paragraph `index`, added when it has none; `None` for a
/// paragraph that is not a plain top-level one.
fn heading_bookmark(doc: &mut Document, index: u32) -> Option<String> {
    let (path, plain) = locate_paragraph(doc.body().ok()?, index)?;
    if !plain || path.len() != 1 {
        return None;
    }
    let existing = {
        let p = super::nth_el(doc.body().ok()?, path[0])?;
        p.els()
            .filter(|c| c.local() == "bookmarkStart")
            .filter_map(|c| attr(c, "name"))
            .find(|n| n.starts_with("_Toc"))
            .map(String::from)
    };
    if existing.is_some() {
        return existing;
    }
    let mut max_id = 0u64;
    let mut max_toc = 0u64;
    doc.body().ok()?.walk(&mut |x| {
        if x.local() == "bookmarkStart" {
            max_id = max_id.max(attr(x, "id").and_then(|v| v.parse().ok()).unwrap_or(0));
            if let Some(n) = attr(x, "name").and_then(|n| n.strip_prefix("_Toc")) {
                max_toc = max_toc.max(n.parse().unwrap_or(0));
            }
        }
    });
    let name = format!("_Toc{}", max_toc.max(100_000_000) + 1);
    let id = (max_id + 1).to_string();
    let p = doc.block_mut(path[0]).ok()?;
    let at = usize::from(matches!(p.children.first(), Some(Node::El(e)) if e.local() == "pPr"));
    p.children.insert(
        at,
        Node::El(
            El::new("w:bookmarkStart")
                .with_attr("w:id", &id)
                .with_attr("w:name", &name),
        ),
    );
    p.children
        .push(Node::El(El::new("w:bookmarkEnd").with_attr("w:id", &id)));
    Some(name)
}

fn entry_content(e: &Entry, anchor: Option<&str>, with_page: bool) -> Vec<Node> {
    let mut runs = vec![run_text(&e.text)];
    if with_page {
        runs.push(tab_run());
        runs.push(run_text(&e.page));
    }
    match anchor {
        Some(a) => {
            let mut h = El::new("w:hyperlink")
                .with_attr("w:anchor", a)
                .with_attr("w:history", "1");
            h.children = runs.into_iter().map(Node::El).collect();
            vec![Node::El(h)]
        }
        None => runs.into_iter().map(Node::El).collect(),
    }
}

/// Writes `entries` as the result of the field `toc` (see the module docs).
fn write_toc(
    doc: &mut Document,
    toc: &Toc,
    entries: &[Entry],
    tab_pos: i64,
) -> Result<(), ParaError> {
    let with_page = !has_switch(&toc.instr, "\\n");
    let with_link = has_switch(&toc.instr, "\\h");
    let anchors: Vec<Option<String>> = entries
        .iter()
        .map(|e| {
            if with_link {
                heading_bookmark(doc, e.paragraph)
            } else {
                None
            }
        })
        .collect();
    let (first_p, last_p) = {
        let body = doc.body()?;
        (
            super::nth_el(body, toc.first)
                .ok_or("TOC paragraph missing")?
                .clone(),
            super::nth_el(body, toc.last)
                .ok_or("TOC paragraph missing")?
                .clone(),
        )
    };
    let mut new: Vec<El> = Vec::new();
    let styled = |doc: &mut Document, level: u32| toc_style(doc, level);
    // First paragraph: the field code up to the separator, then the first entry.
    let mut head = El::new("w:p");
    head.attrs = first_p.attrs.clone();
    head.children = first_p.children[..=toc.sep_ci].to_vec();
    let single = toc.first == toc.last;
    if single && toc.begin_ci > toc.end_ci {
        return Err("TOC field is malformed".into());
    }
    let mut rest = entries.iter().zip(anchors.iter());
    if let Some((e, a)) = rest.next() {
        let st = styled(doc, e.level);
        head.children
            .retain(|n| !matches!(n, Node::El(c) if c.local() == "pPr"));
        head.children
            .insert(0, Node::El(ppr_for(st.as_deref(), e.level, tab_pos)));
        head.children
            .extend(entry_content(e, a.as_deref(), with_page));
    } else {
        head.children.extend(entry_content(
            &Entry {
                level: 1,
                text: "No table of contents entries found.".into(),
                page: String::new(),
                paragraph: 0,
            },
            None,
            false,
        ));
    }
    new.push(head);
    for (e, a) in rest {
        let st = styled(doc, e.level);
        let mut p = El::new("w:p");
        p.children
            .push(Node::El(ppr_for(st.as_deref(), e.level, tab_pos)));
        p.children.extend(entry_content(e, a.as_deref(), with_page));
        new.push(p);
    }
    // End paragraph: the end run and what follows it.
    let mut tail = El::new("w:p");
    tail.attrs = last_p.attrs.clone();
    if toc.first != toc.last {
        if let Some(Node::El(ppr)) = last_p
            .children
            .iter()
            .find(|n| matches!(n, Node::El(c) if c.local() == "pPr"))
        {
            let only_end = last_p.children[..toc.end_ci]
                .iter()
                .all(|n| matches!(n, Node::El(c) if c.local() == "pPr" || c.local() == "bookmarkStart" || c.local() == "bookmarkEnd" || c.text().trim().is_empty()));
            if only_end {
                tail.children.push(Node::El(ppr.clone()));
            }
        }
    }
    tail.children
        .extend(last_p.children[toc.end_ci..].iter().cloned());
    new.push(tail);
    // Swap the range [first, last] for `new`, keeping the origin map true.
    let old = toc.last - toc.first + 1;
    let common = old.min(new.len());
    let mut it = new.into_iter();
    for k in 0..common {
        let slot = doc.block_mut(toc.first + k)?;
        *slot = it.next().expect("common");
    }
    for (k, p) in it.enumerate() {
        doc.insert_block(toc.first + common + k, p)?;
    }
    for _ in common..old {
        doc.remove_block(toc.first + common)?;
    }
    Ok(())
}

fn refuse<T>(r: ParaRefusal) -> Result<T, ParaError> {
    Err(ParaError::Refused(r))
}

fn lay(e: LayoutError) -> ParaError {
    ParaError::Failed(e.to_string())
}

/// Refreshes every body `TOC` field of `doc` in memory until the page numbers settle; returns
/// the final layout and the number of fields.
fn refresh(
    doc: &mut Document,
    fonts: &FontLibrary,
    opts: &LayoutOptions,
) -> Result<(PagedDocument, usize), ParaError> {
    let n = match find(doc) {
        Ok(t) if t.is_empty() => return refuse(ParaRefusal::NotFound),
        Ok(t) => t.len(),
        Err(r) => return refuse(r),
    };
    let tab_pos = text_width(doc);
    let mut last: Option<Vec<Vec<Entry>>> = None;
    // The first layout is never the one returned: it needs no text lines.
    let first = LayoutOptions {
        lines: false,
        ..opts.clone()
    };
    for _ in 0..MAX_PASSES {
        let opts = if last.is_none() { &first } else { opts };
        let paged = layout_document(doc, fonts, opts).map_err(lay)?;
        let tocs = find(doc).or_else(refuse)?;
        let entries: Vec<Vec<Entry>> = tocs.iter().map(|t| entries_of(t, &paged)).collect();
        if last.as_ref() == Some(&entries) {
            return Ok((paged, n));
        }
        for (t, e) in tocs.iter().zip(&entries).rev() {
            write_toc(doc, t, e, tab_pos)?;
        }
        last = Some(entries);
    }
    Ok((layout_document(doc, fonts, opts).map_err(lay)?, n))
}

/// The owner's "update table of contents": every body `TOC` field's result rebuilt, as one
/// edit ([`DocEdited`] for the gate); see the module docs.
pub fn update_toc(
    input: &[u8],
    fonts: &FontLibrary,
    opts: &LayoutOptions,
) -> Result<(DocEdited, usize), ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let (_, n) = refresh(
        &mut doc,
        fonts,
        &LayoutOptions {
            markup: false,
            ..opts.clone()
        },
    )?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("updated {n} table(s) of contents"),
    )?;
    edited.bytes = doc.save()?;
    Ok((edited, n))
}

/// Lays out `bytes` with fresh `TOC` results (view only); see the module docs. A document
/// without a body `TOC` field, a refused one, and the markup view lay out as the file is.
pub fn layout_fresh(
    bytes: &[u8],
    fonts: &FontLibrary,
    opts: &LayoutOptions,
) -> Result<(PagedDocument, TocView), LayoutError> {
    let plain = |count| {
        layout_docx(bytes, fonts, opts).map(|d| {
            (
                d,
                TocView {
                    count,
                    applied: false,
                },
            )
        })
    };
    let Ok(mut doc) = Document::open(bytes.to_vec()) else {
        return plain(0);
    };
    let count = match find(&mut doc) {
        Ok(t) => t.len(),
        Err(_) => 0,
    };
    if count == 0 || opts.markup {
        // Nothing was changed: the document is not parsed a second time.
        return layout_document_once(doc, fonts, opts).map(|d| {
            (
                d,
                TocView {
                    count,
                    applied: false,
                },
            )
        });
    }
    let before = doc.block_count().unwrap_or(0);
    let entries_before = entry_shape(&mut doc);
    match refresh(&mut doc, fonts, opts) {
        Ok((paged, n))
            if doc.block_count().unwrap_or(usize::MAX) == before
                && entries_before.is_some()
                && entry_shape(&mut doc) == entries_before =>
        {
            Ok((
                paged,
                TocView {
                    count: n,
                    applied: true,
                },
            ))
        }
        _ => {
            drop(doc);
            plain(count)
        }
    }
}

/// Which paragraphs of the body `TOC` fields hold an entry (text) and which hold only the
/// field's end. Fresh entries are shown only where this stays the same: a refresh may change
/// the entries' texts and pages, never move the paragraphs the viewer edits by index
/// (F-w-edit WE4: Enter in a middle entry of a field that ends in its last entry made as many
/// paragraphs as the fresh entries plus their separate end paragraph, and the split was drawn
/// away).
fn entry_shape(doc: &mut Document) -> Option<Vec<bool>> {
    let tocs = find(doc).ok()?;
    let body = doc.body().ok()?;
    let mut out = Vec::new();
    for t in &tocs {
        for i in t.first..=t.last {
            out.push(!super::text::para_text(super::nth_el(body, i)?).is_empty());
        }
    }
    Some(out)
}

#[path = "toc_insert.rs"]
mod insert;
pub use insert::insert_toc;

#[cfg(test)]
#[path = "toc_tests.rs"]
mod tests;
