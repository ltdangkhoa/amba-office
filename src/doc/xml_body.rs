//! Story bodies as WordprocessingML: paragraphs with runs, complex fields, note and comment
//! references, bookmarks, hyperlinks and revisions, and tables (nested ones included).

use std::cell::Cell;
use std::fmt::Write as _;

use super::model::{End, Item, Model, Para};
use super::sprm::{Sep, Tap};
use super::subdoc::Ref;
use super::xml::{border, esc, ppr, rpr};

/// Deeper table nesting is written flat at this depth.
const MAX_TABLE_DEPTH: i32 = 64;

/// One part being written: its story kind, external link targets (relationships `rIdL1`...)
/// and the revision id counter shared by the package.
pub(super) struct Part<'a> {
    pub m: &'a Model,
    pub kind: &'static str,
    pub links: Vec<String>,
    pub ids: &'a Cell<u32>,
    /// Picture files (indexes into the media list) this part draws.
    pub pics: Vec<usize>,
    /// How many text boxes the part is inside.
    pub nest: u8,
}

impl Part<'_> {
    pub(super) fn next_id(&self) -> u32 {
        let id = self.ids.get();
        self.ids.set(id + 1);
        id
    }

    /// `w:id`, `w:author` and `w:date` of a revision.
    fn rev_attrs(&self, by: Option<(u16, u32)>) -> String {
        let (author, date) = by.unwrap_or((0, 0));
        let name = self
            .m
            .authors
            .get(author as usize)
            .filter(|a| !a.is_empty())
            .map(|a| esc(a))
            .unwrap_or_else(|| "Unknown".into());
        let mut s = format!(" w:id=\"{}\" w:author=\"{name}\"", self.next_id());
        if let Some(d) = dttm(date) {
            let _ = write!(s, " w:date=\"{d}\"");
        }
        s
    }
}

/// A `DTTM` ([MS-DOC] 2.9.66) as an ISO date, `None` when it is zero or invalid.
pub(super) fn dttm(v: u32) -> Option<String> {
    let (min, hr, dom, mon, yr) = (
        v & 0x3F,
        (v >> 6) & 0x1F,
        (v >> 11) & 0x1F,
        (v >> 16) & 0xF,
        1900 + ((v >> 20) & 0x1FF),
    );
    (v != 0 && (1..=12).contains(&mon) && (1..=31).contains(&dom) && hr < 24 && min < 60)
        .then(|| format!("{yr:04}-{mon:02}-{dom:02}T{hr:02}:{min:02}:00Z"))
}

pub(super) fn sect_pr(s: &Sep, refs: &str) -> String {
    let kind = [
        "continuous",
        "nextColumn",
        "nextPage",
        "evenPage",
        "oddPage",
    ]
    .get(s.break_kind as usize)
    .copied()
    .unwrap_or("nextPage");
    let orient = if s.landscape {
        " w:orient=\"landscape\""
    } else {
        ""
    };
    let mut x = format!(
        "<w:sectPr>{refs}<w:type w:val=\"{kind}\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/>\
         <w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"{}\"/>\
         {}{}<w:cols w:num=\"{}\" w:space=\"{}\"/>",
        s.width, s.height, s.top, s.right, s.bottom, s.left, s.header, s.footer, s.gutter, page_borders(s), page_numbers(s), s.columns.max(1), s.column_space
    );
    if s.title_page {
        x.push_str("<w:titlePg/>");
    }
    x.push_str("</w:sectPr>");
    x
}

/// The content element of an item inside a run, or `None` for a mark written between runs.
fn content(w: &Part<'_>, it: &Item, del: bool) -> Option<String> {
    let m = w.m;
    Some(match it {
        Item::Text(t) if del => format!("<w:delText xml:space=\"preserve\">{}</w:delText>", esc(t)),
        Item::Text(t) => format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(t)),
        Item::Instr(t) if del => {
            format!(
                "<w:delInstrText xml:space=\"preserve\">{}</w:delInstrText>",
                esc(t)
            )
        }
        Item::Instr(t) => format!(
            "<w:instrText xml:space=\"preserve\">{}</w:instrText>",
            esc(t)
        ),
        Item::Tab => "<w:tab/>".into(),
        Item::Break => "<w:br/>".into(),
        Item::Page => "<w:br w:type=\"page\"/>".into(),
        Item::Column => "<w:br w:type=\"column\"/>".into(),
        Item::NbHyphen => "<w:noBreakHyphen/>".into(),
        Item::SoftHyphen => "<w:softHyphen/>".into(),
        Item::FieldBegin => "<w:fldChar w:fldCharType=\"begin\"/>".into(),
        Item::FieldSep => "<w:fldChar w:fldCharType=\"separate\"/>".into(),
        Item::FieldEnd => "<w:fldChar w:fldCharType=\"end\"/>".into(),
        Item::NoteRef(Ref::Footnote(i)) if *i < m.footnotes.len() => {
            format!("<w:footnoteReference w:id=\"{}\"/>", i + 1)
        }
        Item::NoteRef(Ref::Endnote(i)) if *i < m.endnotes.len() => {
            format!("<w:endnoteReference w:id=\"{}\"/>", i + 1)
        }
        Item::NoteRef(Ref::Comment(i)) if *i < m.comments.len() => {
            format!("<w:commentReference w:id=\"{i}\"/>")
        }
        Item::NoteMark => match w.kind {
            "footnotes" => "<w:footnoteRef/>".into(),
            "endnotes" => "<w:endnoteRef/>".into(),
            "comments" => "<w:annotationRef/>".into(),
            _ => return None,
        },
        _ => return None,
    })
}

/// A mark written between runs (bookmarks, comment ranges, hyperlinks).
fn mark(w: &mut Part<'_>, it: &Item, out: &mut String) {
    let m = w.m;
    match it {
        Item::BookmarkStart(i) => {
            let name = m.bookmarks.get(*i).map(|n| esc(n)).unwrap_or_default();
            let _ = write!(out, "<w:bookmarkStart w:id=\"{i}\" w:name=\"{name}\"/>");
        }
        Item::BookmarkEnd(i) => {
            let _ = write!(out, "<w:bookmarkEnd w:id=\"{i}\"/>");
        }
        Item::CommentStart(i) if w.kind == "main" => {
            let _ = write!(out, "<w:commentRangeStart w:id=\"{i}\"/>");
        }
        Item::CommentEnd(i) if w.kind == "main" => {
            let _ = write!(out, "<w:commentRangeEnd w:id=\"{i}\"/>");
        }
        Item::LinkStart(link) => {
            out.push_str("<w:hyperlink");
            if let Some(a) = &link.address {
                w.links.push(a.clone());
                let _ = write!(out, " r:id=\"rIdL{}\"", w.links.len());
            }
            if let Some(a) = &link.anchor {
                let _ = write!(out, " w:anchor=\"{}\"", esc(a));
            }
            out.push_str(" w:history=\"1\">");
        }
        Item::LinkEnd => out.push_str("</w:hyperlink>"),
        _ => {}
    }
}

pub(super) fn paragraph(w: &mut Part<'_>, p: &Para, sect: Option<&str>, out: &mut String) {
    out.push_str("<w:p>");
    let mut pp = ppr(w.m, Some(p.istd), &p.pap);
    let mark_rpr = rpr(w.m, &p.mark);
    if p.mark_ins.is_some() || p.mark_del.is_some() || !mark_rpr.is_empty() {
        pp.push_str("<w:rPr>");
        if let Some(by) = p.mark_ins {
            let _ = write!(pp, "<w:ins{}/>", w.rev_attrs(Some(by)));
        }
        if let Some(by) = p.mark_del {
            let _ = write!(pp, "<w:del{}/>", w.rev_attrs(Some(by)));
        }
        pp.push_str(&mark_rpr);
        pp.push_str("</w:rPr>");
    }
    if let Some(s) = sect {
        pp.push_str(s);
    }
    if !pp.is_empty() {
        let _ = write!(out, "<w:pPr>{pp}</w:pPr>");
    }
    for r in &p.runs {
        let wrap = if r.chp.del {
            Some(("del", r.chp.del_by))
        } else if r.chp.ins {
            Some(("ins", r.chp.ins_by))
        } else {
            None
        };
        if let Some((tag, by)) = wrap {
            let _ = write!(out, "<w:{tag}{}>", w.rev_attrs(by));
        }
        let rp = rpr(w.m, &r.chp);
        let mut open = false;
        for it in &r.items {
            if let Item::Object { cp, inline, pic } = it {
                if open {
                    out.push_str("</w:r>");
                    open = false;
                }
                super::xml_draw::object(w, *cp, *inline, *pic, &rp, out);
                continue;
            }
            // A field character or code is a run of its own, as Word writes it: the text
            // around a field stays in plain runs the editor can type into.
            let alone = matches!(
                it,
                Item::FieldBegin | Item::FieldSep | Item::FieldEnd | Item::Instr(_)
            );
            if alone && open {
                out.push_str("</w:r>");
                open = false;
            }
            match content(w, it, r.chp.del) {
                Some(c) => {
                    if !open {
                        out.push_str("<w:r>");
                        if !rp.is_empty() {
                            let _ = write!(out, "<w:rPr>{rp}</w:rPr>");
                        }
                        open = true;
                    }
                    out.push_str(&c);
                    if alone {
                        out.push_str("</w:r>");
                        open = false;
                    }
                }
                None => {
                    if open {
                        out.push_str("</w:r>");
                        open = false;
                    }
                    mark(w, it, out);
                }
            }
        }
        if open {
            out.push_str("</w:r>");
        }
        if let Some((tag, _)) = wrap {
            let _ = write!(out, "</w:{tag}>");
        }
    }
    out.push_str("</w:p>");
}

enum Block {
    Para(usize),
    Table(Vec<Row>),
}

/// A table row: cells of blocks, and the row properties.
struct Row {
    cells: Vec<Vec<Block>>,
    tap: Tap,
}

fn depth(p: &Para) -> i32 {
    if p.pap.in_table {
        p.pap.itap.clamp(1, MAX_TABLE_DEPTH)
    } else {
        0
    }
}

/// The rows of the table at `level` starting at paragraph `*i`.
fn rows(paras: &[Para], i: &mut usize, level: i32) -> Vec<Row> {
    let mut done = Vec::new();
    let mut cells: Vec<Vec<Block>> = Vec::new();
    let mut cell = Vec::new();
    while *i < paras.len() {
        let q = &paras[*i];
        let d = depth(q);
        if d < level || (level == 1 && q.end == End::Section) {
            break;
        }
        if d > level {
            cell.push(Block::Table(rows(paras, i, level + 1)));
            continue;
        }
        let (cell_end, row_end) = if level == 1 {
            (q.end == End::Cell, q.end == End::Row)
        } else {
            (q.pap.inner_cell && !q.pap.inner_ttp, q.pap.inner_ttp)
        };
        if row_end {
            if !cell.is_empty() {
                cells.push(std::mem::take(&mut cell));
            }
            done.push(Row {
                cells: std::mem::take(&mut cells),
                tap: q.pap.tap.clone(),
            });
        } else {
            cell.push(Block::Para(*i));
            if cell_end {
                cells.push(std::mem::take(&mut cell));
            }
        }
        *i += 1;
    }
    if !cell.is_empty() {
        cells.push(cell);
    }
    if !cells.is_empty() {
        done.push(Row {
            cells,
            tap: Tap::default(),
        });
    }
    done
}

fn blocks(w: &mut Part<'_>, paras: &[Para], blocks: &[&Block], out: &mut String) {
    for b in blocks {
        match b {
            Block::Para(pi) => paragraph(w, &paras[*pi], None, out),
            Block::Table(rows) => table(w, paras, rows, out),
        }
    }
    if !matches!(blocks.last(), Some(Block::Para(_))) {
        out.push_str("<w:p/>");
    }
}

/// `<w:tblCellMar>` or `<w:tcMar>` with the sides that are set (top, left, bottom, right).
fn cell_margins(tag: &str, sides: &[Option<i32>; 4]) -> String {
    if sides.iter().all(Option::is_none) {
        return String::new();
    }
    let mut s = format!("<w:{tag}>");
    for (name, w) in ["top", "left", "bottom", "right"].iter().zip(sides) {
        if let Some(w) = w {
            let _ = write!(s, "<w:{name} w:w=\"{w}\" w:type=\"dxa\"/>");
        }
    }
    let _ = write!(s, "</w:{tag}>");
    s
}

/// Cell boundaries at most this far apart (twips) share one grid line.
const GRID_SNAP: i32 = 3;

fn table(w: &mut Part<'_>, paras: &[Para], rows: &[Row], out: &mut String) {
    // The grid is every cell boundary of every row; boundaries a few twips apart are one
    // line, so a row that ends 1 twip short does not add a sliver column.
    let mut grid: Vec<i32> = rows
        .iter()
        .flat_map(|r| r.tap.centers.iter().map(|c| *c as i32))
        .collect();
    grid.sort_unstable();
    grid.dedup_by(|b, a| *b - *a <= GRID_SNAP);
    let snap = |v: i32| {
        grid.iter()
            .copied()
            .min_by_key(|g| (g - v).abs())
            .unwrap_or(v)
    };
    let tap0 = rows.first().map(|r| r.tap.clone()).unwrap_or_default();
    out.push_str("<w:tbl><w:tblPr>");
    out.push_str(&tap0.pos.xml());
    out.push_str("<w:tblW w:w=\"0\" w:type=\"auto\"/>");
    match tap0.jc {
        Some(1) => out.push_str("<w:jc w:val=\"center\"/>"),
        Some(2) => out.push_str("<w:jc w:val=\"right\"/>"),
        _ => {}
    }
    // Word measures the indent to the text of the first cell, past its left padding.
    let ind =
        tap0.centers.first().map(|c| *c as i32).unwrap_or(0) + tap0.cell_padding(0, 1).unwrap_or(0);
    let _ = write!(out, "<w:tblInd w:w=\"{ind}\" w:type=\"dxa\"/>");
    if tap0.borders.iter().any(|b| b.is_some()) {
        out.push_str("<w:tblBorders>");
        for (name, b) in ["top", "left", "bottom", "right", "insideH", "insideV"]
            .iter()
            .zip(&tap0.borders)
        {
            out.push_str(&border(name, b));
        }
        out.push_str("</w:tblBorders>");
    }
    out.push_str("<w:tblLayout w:type=\"fixed\"/>");
    let gap = Some(tap0.gap_half.max(0) as i32);
    let default = [0, 1, 2, 3].map(|side| {
        tap0.padding[side]
            .map(i32::from)
            .or(gap.filter(|_| side % 2 == 1))
    });
    out.push_str(&cell_margins("tblCellMar", &default));
    out.push_str("</w:tblPr><w:tblGrid>");
    if grid.len() >= 2 {
        for g in grid.windows(2) {
            let _ = write!(out, "<w:gridCol w:w=\"{}\"/>", g[1] - g[0]);
        }
    } else {
        let n = rows.iter().map(|r| r.cells.len()).max().unwrap_or(1);
        for _ in 0..n {
            out.push_str("<w:gridCol w:w=\"2000\"/>");
        }
    }
    out.push_str("</w:tblGrid>");
    for row in rows {
        out.push_str("<w:tr>");
        let mut tr = String::new();
        if row.tap.cant_split {
            tr.push_str("<w:cantSplit/>");
        }
        if let Some(h) = row.tap.height.filter(|h| *h != 0) {
            let rule = if h < 0 { "exact" } else { "atLeast" };
            let _ = write!(
                tr,
                "<w:trHeight w:val=\"{}\" w:hRule=\"{rule}\"/>",
                (h as i32).abs()
            );
        }
        if row.tap.header {
            tr.push_str("<w:tblHeader/>");
        }
        if !tr.is_empty() {
            let _ = write!(out, "<w:trPr>{tr}</w:trPr>");
        }
        let mut i = 0;
        while i < row.cells.len() {
            let tc = row.tap.cells.get(i).cloned().unwrap_or_default();
            // Legacy horizontal merges fold the following merged cells into this one.
            let mut j = i + 1;
            while row
                .tap
                .cells
                .get(j)
                .is_some_and(|c| c.merged && !c.first_merged)
                && j < row.cells.len()
            {
                j += 1;
            }
            let (l, r) = (
                row.tap.centers.get(i).copied(),
                row.tap.centers.get(j).copied(),
            );
            out.push_str("<w:tc><w:tcPr>");
            if let (Some(l), Some(r)) = (l, r) {
                let (sl, sr) = (snap(l as i32), snap(r as i32));
                let span = grid.iter().filter(|g| **g > sl && **g <= sr).count().max(1);
                let _ = write!(
                    out,
                    "<w:tcW w:w=\"{}\" w:type=\"dxa\"/>",
                    (r as i32 - l as i32).max(0)
                );
                if span > 1 {
                    let _ = write!(out, "<w:gridSpan w:val=\"{span}\"/>");
                }
            }
            if tc.vert_merge {
                out.push_str(if tc.vert_restart {
                    "<w:vMerge w:val=\"restart\"/>"
                } else {
                    "<w:vMerge/>"
                });
            }
            if tc.borders.iter().any(|b| b.is_some()) {
                out.push_str("<w:tcBorders>");
                for (name, b) in ["top", "left", "bottom", "right"].iter().zip(&tc.borders) {
                    out.push_str(&border(name, b));
                }
                out.push_str("</w:tcBorders>");
            }
            if let Some(f) = &tc.shading {
                let _ = write!(
                    out,
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{f}\"/>"
                );
            }
            out.push_str(&cell_margins(
                "tcMar",
                &tc.padding.map(|p| p.map(i32::from)),
            ));
            match tc.valign {
                1 => out.push_str("<w:vAlign w:val=\"center\"/>"),
                2 => out.push_str("<w:vAlign w:val=\"bottom\"/>"),
                _ => {}
            }
            out.push_str("</w:tcPr>");
            // Merged-away cells keep their content only when it has text (as Word shows them).
            let mut content: Vec<&Block> = row.cells[i].iter().collect();
            content.extend(row.cells[i + 1..j].iter().flatten().filter(|b| match b {
                Block::Para(pi) => !paras[*pi].runs.is_empty(),
                Block::Table(_) => true,
            }));
            blocks(w, paras, &content, out);
            out.push_str("</w:tc>");
            i = j;
        }
        out.push_str("</w:tr>");
    }
    out.push_str("</w:tbl>");
}

/// The body of a story: paragraphs and tables. With `sects` (the main text), the paragraph
/// that ends section `k` carries `sects[k]`. Returns the number of top-level tables.
pub(super) fn body(
    w: &mut Part<'_>,
    paras: &[Para],
    sects: Option<&[String]>,
    out: &mut String,
) -> usize {
    let mut section = 0usize;
    let mut tables = 0;
    let mut i = 0;
    while i < paras.len() {
        let p = &paras[i];
        if depth(p) >= 1 && p.end != End::Section {
            let rows = rows(paras, &mut i, 1);
            table(w, paras, &rows, out);
            tables += 1;
            continue;
        }
        let sect = match sects {
            Some(s) if p.end == End::Section && section + 1 < s.len() => {
                section += 1;
                Some(s[section - 1].as_str())
            }
            _ => None,
        };
        paragraph(w, p, sect, out);
        i += 1;
    }
    tables
}

/// `w:pgNumType` of a section: its page number format and restart value, or nothing.
fn page_numbers(s: &Sep) -> String {
    let fmt = match s.page_nfc {
        1 => " w:fmt=\"upperRoman\"",
        2 => " w:fmt=\"lowerRoman\"",
        3 => " w:fmt=\"upperLetter\"",
        4 => " w:fmt=\"lowerLetter\"",
        _ => "",
    };
    let start = if s.page_restart {
        format!(" w:start=\"{}\"", s.page_start)
    } else {
        String::new()
    };
    if fmt.is_empty() && start.is_empty() {
        return String::new();
    }
    format!("<w:pgNumType{fmt}{start}/>")
}

/// `w:pgBorders` of a section, or nothing when it has no page border.
fn page_borders(s: &Sep) -> String {
    let sides: String = ["top", "left", "bottom", "right"]
        .iter()
        .zip(&s.page_borders)
        .filter(|(_, b)| b.as_ref().is_some_and(|b| b.kind != 0))
        .map(|(name, b)| super::xml::border(name, b))
        .collect();
    if sides.is_empty() {
        return String::new();
    }
    let display = match s.page_border_prop & 7 {
        1 => "firstPage",
        2 => "notFirstPage",
        _ => "allPages",
    };
    let from = if (s.page_border_prop >> 5) & 7 == 1 {
        "page"
    } else {
        "text"
    };
    format!("<w:pgBorders w:display=\"{display}\" w:offsetFrom=\"{from}\">{sides}</w:pgBorders>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_page_borders_become_pg_borders_after_the_margins() {
        let mut s = Sep::default();
        assert!(!sect_pr(&s, "").contains("pgBorders"));
        // sprmSBrcTop80 (6 pt single, 24 pt away), sprmSBrcLeft (Brc, red),
        // sprmSPgbProp: all but the first page, from the page edge.
        let mut grpprl = vec![0x2B, 0x70, 48, 1, 0, 24];
        grpprl.extend([0x35, 0xD2, 8, 0xFF, 0, 0, 0, 8, 1, 4, 0]);
        grpprl.extend([0x2F, 0x52, 0x22, 0]);
        s.apply(&grpprl);
        let x = sect_pr(&s, "");
        assert!(
            x.contains(
                "<w:pgBorders w:display=\"notFirstPage\" w:offsetFrom=\"page\">\
             <w:top w:val=\"single\" w:sz=\"48\" w:space=\"24\" w:color=\"auto\"/>\
             <w:left w:val=\"single\" w:sz=\"8\" w:space=\"4\" w:color=\"FF0000\"/></w:pgBorders>"
            ),
            "{x}"
        );
        assert!(x.find("pgBorders") > x.find("pgMar") && x.find("pgBorders") < x.find("w:cols"));
    }

    #[test]
    fn page_number_format_and_restart_become_pg_num_type() {
        let mut s = Sep::default();
        assert!(!sect_pr(&s, "").contains("pgNumType"));
        // sprmSNfcPgn lowerRoman, sprmSFPgnRestart, sprmSPgnStart97 = 3.
        s.apply(&[0x0E, 0x30, 2, 0x11, 0x30, 1, 0x1C, 0x50, 3, 0]);
        let x = sect_pr(&s, "");
        assert!(
            x.contains("<w:pgNumType w:fmt=\"lowerRoman\" w:start=\"3\"/>"),
            "{x}"
        );
        assert!(x.find("pgNumType") > x.find("pgMar") && x.find("pgNumType") < x.find("w:cols"));
        // A start value without the restart flag is not a restart.
        let mut s = Sep::default();
        s.apply(&[0x0E, 0x30, 3, 0x1C, 0x50, 5, 0]);
        assert!(sect_pr(&s, "").contains("<w:pgNumType w:fmt=\"upperLetter\"/>"));
    }
}
