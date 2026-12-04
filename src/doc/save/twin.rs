//! The docx side of a `.doc` save: the top-level blocks of `word/document.xml`, and each
//! paragraph as text runs with the run and paragraph properties the B5a writer encodes.

use crate::ods::dom::{self, Element};

use super::SaveError;

/// A top-level child of `w:body`.
pub(super) struct Block {
    /// A canonical form for equality.
    pub key: String,
    pub el: Element,
}

/// The parts of a docx package, by name.
pub(super) fn parts(docx: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    use crate::zip_limits::{self, Limits};
    let limits = Limits::default().with_max_part_bytes(64 << 20);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).map_err(|e| e.to_string())?;
    zip_limits::check_archive(&mut zip, &limits)?;
    let mut inflated = 0;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let bytes = zip_limits::read_entry_limited(&mut f, &limits, &mut inflated)?;
        out.push((f.name().map_err(|e| e.to_string())?.to_string(), bytes));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The blocks of the body, and the canonical form of the body's own `w:sectPr`.
pub(super) fn body(document_xml: &[u8]) -> Result<(Vec<Block>, String), String> {
    let root = dom::parse(document_xml).map_err(|e| e.to_string())?;
    let body = root.child("w:body").ok_or("the document has no body")?;
    let mut blocks = Vec::new();
    let mut sect = String::new();
    for e in body.elements() {
        if e.name == "w:sectPr" {
            sect = format!("{e:?}");
        } else {
            blocks.push(Block {
                key: format!("{e:?}"),
                el: e.clone(),
            });
        }
    }
    Ok((blocks, sect))
}

/// Run properties the writer understands, read from a `w:rPr`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct RunProps {
    pub style: Option<String>,
    pub ascii: Option<String>,
    pub east_asia: Option<String>,
    pub cs: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    pub strike: Option<bool>,
    pub dstrike: Option<bool>,
    pub outline: Option<bool>,
    pub shadow: Option<bool>,
    pub vanish: Option<bool>,
    pub color: Option<String>,
    pub spacing: Option<i32>,
    pub size: Option<u32>,
    pub highlight: Option<String>,
    pub underline: Option<String>,
    pub shading: Option<String>,
    pub vert: Option<String>,
    /// The tracked change the run is part of (`w:ins` / `w:del`).
    pub rev: Option<Rev>,
    /// Elements the writer cannot encode (canonical form).
    pub other: Vec<String>,
}

/// A tracked insertion or deletion: its author and date. The date is kept to the minute, the
/// precision of a `.doc` `DTTM`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Rev {
    pub del: bool,
    pub author: String,
    pub date: Option<String>,
}

impl Rev {
    pub fn new(del: bool, author: &str, date: Option<&str>) -> Self {
        Rev {
            del,
            author: author.to_string(),
            date: date.filter(|d| d.len() >= 16).map(|d| d[..16].to_string()),
        }
    }

    fn of(e: &Element) -> Self {
        Rev::new(
            e.name == "w:del",
            e.attr("w:author").unwrap_or("Unknown"),
            e.attr("w:date"),
        )
    }
}

/// Paragraph properties the writer understands, read from a `w:pPr`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ParaProps {
    pub style: Option<String>,
    pub jc: Option<String>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow: Option<bool>,
    pub before: Option<i32>,
    pub after: Option<i32>,
    /// (line, rule).
    pub line: Option<(i32, String)>,
    pub left: Option<i32>,
    pub right: Option<i32>,
    /// First-line indent; negative for a hanging indent.
    pub first: Option<i32>,
    /// List membership `(ilvl, numId)`; `numId` 0 takes the paragraph out of its style's list.
    pub num: Option<(u8, u16)>,
    /// Elements the writer cannot encode (canonical form).
    pub other: Vec<String>,
}

/// What a reference character (0x02 or 0x05) in a paragraph's text stands for, in text order.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Special {
    /// A footnote or endnote reference and the twin's note id.
    Note { endnote: bool, id: String },
    /// A comment reference (0x05) and the twin's comment id.
    Comment(String),
    /// The automatic number at the start of a note's text, or a comment's mark (0x05).
    Mark,
    /// An inline picture (0x01): the twin's drawing id and picture link, and its extent in EMU.
    Picture { key: String, cx: i64, cy: i64 },
    /// A floating picture's anchor (0x08): the canonical form of its drawing without ids.
    Float { key: String },
}

/// A paragraph as the writer sees it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Para {
    pub props: ParaProps,
    /// The paragraph mark's run properties.
    pub mark: RunProps,
    /// Text runs: UTF-16 units and their properties.
    pub runs: Vec<(Vec<u16>, RunProps)>,
    /// One entry per 0x02 or 0x05 in the runs' text.
    pub specials: Vec<Special>,
    /// Comment range marks: (index of the run they precede, start, twin comment id).
    pub marks: Vec<(usize, bool, String)>,
    /// Bookmark starts and ends: (index of the run they precede, start, twin id). The
    /// converter numbers a bookmark by its place in `PlcfBkf`.
    pub bookmarks: Vec<(usize, bool, String)>,
    /// The canonical form of the `w:sectPr` of a paragraph that ends a section.
    pub sect: Option<String>,
}

impl Para {
    /// Runs with equal properties merged, empty runs dropped.
    pub fn merged(&self) -> Vec<(Vec<u16>, RunProps)> {
        let mut out: Vec<(Vec<u16>, RunProps)> = Vec::new();
        for (t, p) in &self.runs {
            if t.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.1 == *p => last.0.extend_from_slice(t),
                _ => out.push((t.clone(), p.clone())),
            }
        }
        out
    }

    /// The comment range marks at their offsets in the text, in order.
    pub fn mark_offsets(&self) -> Vec<(usize, bool, &str)> {
        self.offsets(&self.marks)
    }

    /// The bookmark starts and ends at their offsets in the text, in order.
    pub fn bookmark_offsets(&self) -> Vec<(usize, bool, &str)> {
        self.offsets(&self.bookmarks)
    }

    fn offsets<'a>(&self, marks: &'a [(usize, bool, String)]) -> Vec<(usize, bool, &'a str)> {
        marks
            .iter()
            .map(|(k, start, id)| {
                let at = self.runs[..*k].iter().map(|r| r.0.len()).sum();
                (at, *start, id.as_str())
            })
            .collect()
    }
}

fn val(e: &Element) -> Option<&str> {
    e.attr("w:val")
}

fn toggle(e: &Element) -> Option<bool> {
    Some(!matches!(val(e), Some("0" | "false" | "off")))
}

fn num(e: &Element, attr: &str) -> Option<i32> {
    e.attr(attr).and_then(|v| v.parse().ok())
}

pub(super) fn run_props(rpr: Option<&Element>) -> RunProps {
    let mut p = RunProps::default();
    let Some(rpr) = rpr else { return p };
    for e in rpr.elements() {
        match e.name.as_str() {
            "w:rStyle" => p.style = val(e).map(str::to_string),
            "w:rFonts" => {
                p.ascii = e.attr("w:ascii").map(str::to_string);
                p.east_asia = e.attr("w:eastAsia").map(str::to_string);
                p.cs = e.attr("w:cs").map(str::to_string);
                if e.attr("w:hAnsi") != e.attr("w:ascii") {
                    p.other.push(format!("{e:?}"));
                }
            }
            "w:b" => p.bold = toggle(e),
            "w:i" => p.italic = toggle(e),
            "w:caps" => p.caps = toggle(e),
            "w:smallCaps" => p.small_caps = toggle(e),
            "w:strike" => p.strike = toggle(e),
            "w:dstrike" => p.dstrike = toggle(e),
            "w:outline" => p.outline = toggle(e),
            "w:shadow" => p.shadow = toggle(e),
            "w:vanish" => p.vanish = toggle(e),
            "w:color" => p.color = val(e).map(|v| v.to_ascii_uppercase()),
            "w:spacing" => p.spacing = num(e, "w:val"),
            "w:sz" => p.size = val(e).and_then(|v| v.parse().ok()),
            // The converter writes `szCs` equal to `sz`; the writer sets both together.
            "w:szCs" | "w:bCs" | "w:iCs" | "w:lang" | "w:noProof" => {}
            "w:highlight" => p.highlight = val(e).map(str::to_string),
            "w:u" => p.underline = val(e).map(str::to_string),
            "w:shd" => p.shading = e.attr("w:fill").map(|v| v.to_ascii_uppercase()),
            "w:vertAlign" => p.vert = val(e).map(str::to_string),
            _ => p.other.push(format!("{e:?}")),
        }
    }
    p
}

pub(super) fn para_props(ppr: Option<&Element>) -> (ParaProps, RunProps) {
    let mut p = ParaProps::default();
    let mut mark = RunProps::default();
    let Some(ppr) = ppr else {
        return (p, mark);
    };
    for e in ppr.elements() {
        match e.name.as_str() {
            "w:pStyle" => p.style = val(e).map(str::to_string),
            "w:jc" => p.jc = val(e).map(str::to_string),
            "w:keepNext" => p.keep_next = toggle(e),
            "w:keepLines" => p.keep_lines = toggle(e),
            "w:pageBreakBefore" => p.page_break_before = toggle(e),
            "w:widowControl" => p.widow = toggle(e),
            "w:spacing" => {
                p.before = num(e, "w:before");
                p.after = num(e, "w:after");
                p.line = num(e, "w:line")
                    .map(|l| (l, e.attr("w:lineRule").unwrap_or("auto").to_string()));
                if e.attr("w:beforeAutospacing").is_some() || e.attr("w:afterAutospacing").is_some()
                {
                    p.other.push(format!("{e:?}"));
                }
            }
            "w:ind" => {
                p.left = num(e, "w:left").or_else(|| num(e, "w:start"));
                p.right = num(e, "w:right").or_else(|| num(e, "w:end"));
                p.first = num(e, "w:firstLine").or_else(|| num(e, "w:hanging").map(|h| -h));
            }
            "w:rPr" => mark = run_props(Some(e)),
            "w:numPr" => {
                let get = |n: &str| e.child(n).and_then(val).and_then(|v| v.parse::<u32>().ok());
                match get("w:numId") {
                    Some(id) if id <= 0x7FFF => {
                        p.num = Some((get("w:ilvl").unwrap_or(0).min(8) as u8, id as u16));
                    }
                    _ => p.other.push(format!("{e:?}")),
                }
            }
            _ => p.other.push(format!("{e:?}")),
        }
    }
    (p, mark)
}

/// What a paragraph holds that B5a cannot write, as (code, what).
fn refusal(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "w:hyperlink" | "w:fldSimple" | "w:fldChar" | "w:instrText" | "w:delInstrText" => {
            ("doc_field_unsupported", "fields and links")
        }
        "w:bookmarkStart" | "w:bookmarkEnd" => ("doc_bookmark_unsupported", "bookmarks"),
        "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo" | "w:delText" => {
            ("doc_revision_unsupported", "tracked changes")
        }
        "w:drawing" | "w:pict" | "w:object" => ("doc_picture_unsupported", "pictures and shapes"),
        "w:sectPr" => ("doc_section_unsupported", "section breaks"),
        "w:tbl" => ("doc_table_nested_unsupported", "tables inside tables"),
        _ => return None,
    })
}

fn refuse(name: &str) -> SaveError {
    match refusal(name) {
        Some((code, what)) => SaveError::new(
            code,
            format!("{what} cannot be saved into a .doc yet; save a .docx copy"),
        ),
        None => SaveError::new(
            "doc_edit_unsupported",
            format!("{name} cannot be saved into a .doc yet; save a .docx copy"),
        ),
    }
}

/// Reads a `w:p` the writer can encode, or refuses with the reason.
pub(super) fn para(p: &Element) -> Result<Para, SaveError> {
    if p.name != "w:p" {
        return Err(refuse(&p.name));
    }
    let mut out = Para::default();
    for c in p.elements() {
        match c.name.as_str() {
            "w:pPr" => {
                // A section break: its page setup is kept, the paragraph ends with 0x0C.
                let mut c = c.clone();
                c.children.retain(|n| match n {
                    crate::ods::dom::Node::Element(e) if e.name == "w:sectPr" => {
                        // Without relationship ids, which renumber when a part is added.
                        let mut e = e.clone();
                        for c in e.children.iter_mut() {
                            if let crate::ods::dom::Node::Element(c) = c {
                                c.attrs.retain(|(k, _)| k != "r:id");
                            }
                        }
                        out.sect = Some(format!("{e:?}"));
                        false
                    }
                    _ => true,
                });
                let c = &c;
                let mark_rev = c
                    .child("w:rPr")
                    .and_then(|r| r.elements().find(|e| refusal(&e.name).is_some()));
                if let Some(bad) = c
                    .elements()
                    .find(|e| refusal(&e.name).is_some())
                    .or(mark_rev)
                {
                    return Err(refuse(&bad.name));
                }
                (out.props, out.mark) = para_props(Some(c));
            }
            "w:r" => run(c, None, &mut out)?,
            "w:ins" | "w:del" => {
                let rev = Rev::of(c);
                for r in c.elements() {
                    match r.name.as_str() {
                        "w:r" => run(r, Some(&rev), &mut out)?,
                        other => return Err(refuse(other)),
                    }
                }
            }
            "w:commentRangeStart" | "w:commentRangeEnd" => {
                let id = c.attr("w:id").unwrap_or_default().to_string();
                let start = c.name == "w:commentRangeStart";
                out.marks.push((out.runs.len(), start, id));
            }
            "w:bookmarkStart" | "w:bookmarkEnd" => {
                let id = c.attr("w:id").unwrap_or_default().to_string();
                let start = c.name == "w:bookmarkStart";
                out.bookmarks.push((out.runs.len(), start, id));
            }
            "w:proofErr" => {}
            other => return Err(refuse(other)),
        }
    }
    Ok(out)
}

/// Reads a `w:r` into `out`, part of the tracked change `rev` when it has one.
fn run(c: &Element, rev: Option<&Rev>, out: &mut Para) -> Result<(), SaveError> {
    let mut props = run_props(c.child("w:rPr"));
    props.rev = rev.cloned();
    let mut text = Vec::new();
    for k in c.elements() {
        match k.name.as_str() {
            "w:rPr" => {}
            "w:t" | "w:delText" if (k.name == "w:delText") == rev.is_some_and(|r| r.del) => {
                text.extend(clean(&k.text()).encode_utf16())
            }
            "w:tab" => text.push(0x09),
            "w:br" => match k.attr("w:type") {
                Some("page") => text.push(0x0C),
                None | Some("textWrapping") => text.push(0x0B),
                Some(_) => return Err(refuse("w:br")),
            },
            "w:noBreakHyphen" => text.push(0x1E),
            "w:softHyphen" => text.push(0x1F),
            "w:lastRenderedPageBreak" => {}
            // Field characters and codes as the `.doc` holds them (BIN18, `fields`).
            "w:fldChar" => text.push(match k.attr("w:fldCharType") {
                Some("begin") => 0x13,
                Some("separate") => 0x14,
                Some("end") => 0x15,
                _ => return Err(refuse("w:fldChar")),
            }),
            "w:instrText" | "w:delInstrText"
                if (k.name == "w:delInstrText") == rev.is_some_and(|r| r.del) =>
            {
                text.extend(clean(&k.text()).encode_utf16())
            }
            "w:footnoteReference" | "w:endnoteReference" => {
                let id = k.attr("w:id").unwrap_or_default().to_string();
                let endnote = k.name == "w:endnoteReference";
                text.push(0x02);
                out.specials.push(Special::Note { endnote, id });
            }
            "w:footnoteRef" | "w:endnoteRef" => {
                text.push(0x02);
                out.specials.push(Special::Mark);
            }
            "w:commentReference" => {
                text.push(0x05);
                let id = k.attr("w:id").unwrap_or_default().to_string();
                out.specials.push(Special::Comment(id));
            }
            "w:annotationRef" => {
                text.push(0x05);
                out.specials.push(Special::Mark);
            }
            "w:drawing" if k.child("wp:inline").is_some() => {
                text.push(0x01);
                out.specials.push(picture(k)?);
            }
            "w:drawing" if k.child("wp:anchor").is_some() => {
                text.push(0x08);
                out.specials.push(Special::Float { key: float_key(k) });
            }
            other => return Err(refuse(other)),
        }
    }
    out.runs.push((text, props));
    Ok(())
}

/// The first element named `name` under `e`, depth first.
fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.elements().find_map(|c| {
        if c.name == name {
            Some(c)
        } else {
            find(c, name)
        }
    })
}

/// An inline `w:drawing` the converter wrote for a picture of the `.doc`.
fn picture(d: &Element) -> Result<Special, SaveError> {
    let attr = |e: &str, a: &str| find(d, e).and_then(|e| e.attr(a)).map(str::to_string);
    let size = |a: &str| attr("wp:extent", a).and_then(|v| v.parse::<i64>().ok());
    match (
        attr("wp:docPr", "id"),
        attr("a:blip", "r:embed"),
        size("cx"),
        size("cy"),
    ) {
        (Some(id), Some(link), Some(cx), Some(cy)) if cx > 0 && cy > 0 => Ok(Special::Picture {
            key: format!("{id}|{link}"),
            cx,
            cy,
        }),
        _ => Err(refuse("w:drawing")),
    }
}

/// The canonical form of a floating `w:drawing` without its drawing ids and links, which the
/// converter numbers in document order; the drawing itself is never edited.
fn float_key(d: &Element) -> String {
    fn strip(e: &mut Element) {
        e.attrs
            .retain(|(k, _)| !matches!(k.as_str(), "id" | "r:embed" | "r:link" | "r:id"));
        for c in e.children.iter_mut() {
            if let crate::ods::dom::Node::Element(c) = c {
                strip(c);
            }
        }
    }
    let mut d = d.clone();
    strip(&mut d);
    format!("{d:?}")
}

/// One cell of a table: its properties and paragraphs.
#[derive(Debug, Clone)]
pub(super) struct Cell {
    pub pr: Option<Element>,
    pub paras: Vec<Para>,
}

/// One row: its properties, cells and a key equal for rows whose properties are equal.
#[derive(Debug, Clone)]
pub(super) struct Row {
    pub key: String,
    pub pr: Option<Element>,
    pub cells: Vec<Cell>,
}

/// A table without nested tables.
#[derive(Debug, Clone)]
pub(super) struct Table {
    pub pr: Option<Element>,
    /// `w:gridCol` widths in twips.
    pub grid: Vec<i32>,
    pub rows: Vec<Row>,
}

/// A top-level block the writer can encode.
#[derive(Debug, Clone)]
pub(super) enum Item {
    Para(Box<Para>),
    Table(Table),
}

/// Reads a `w:tbl` whose cells hold only paragraphs.
pub(super) fn table(t: &Element) -> Result<Table, SaveError> {
    let pr = t.child("w:tblPr").cloned();
    let grid_el = t.child("w:tblGrid");
    let grid = grid_el
        .map(|g| {
            g.elements()
                .filter(|c| c.name == "w:gridCol")
                .map(|c| num(c, "w:w").unwrap_or(0))
                .collect()
        })
        .unwrap_or_default();
    let mut rows = Vec::new();
    for tr in t.elements() {
        match tr.name.as_str() {
            "w:tblPr" | "w:tblGrid" => continue,
            "w:tr" => {}
            other => return Err(refuse(other)),
        }
        let rpr = tr.child("w:trPr").cloned();
        let mut cells = Vec::new();
        let mut key = format!("{pr:?}{grid_el:?}{rpr:?}");
        for tc in tr.elements() {
            match tc.name.as_str() {
                "w:trPr" | "w:tblPrEx" => continue,
                "w:tc" => {}
                other => return Err(refuse(other)),
            }
            let cpr = tc.child("w:tcPr").cloned();
            key.push_str(&format!("|{cpr:?}"));
            let paras = tc
                .elements()
                .filter(|e| e.name != "w:tcPr")
                .map(para)
                .collect::<Result<Vec<_>, _>>()?;
            if paras.is_empty() {
                return Err(SaveError::new(
                    "doc_table_unsupported",
                    "a table cell without a paragraph cannot be saved into a .doc",
                ));
            }
            cells.push(Cell { pr: cpr, paras });
        }
        if cells.is_empty() {
            return Err(SaveError::new(
                "doc_table_unsupported",
                "a table row without cells cannot be saved into a .doc",
            ));
        }
        rows.push(Row {
            key,
            pr: rpr,
            cells,
        });
    }
    Ok(Table { pr, grid, rows })
}

/// Reads a top-level block: a paragraph or a table.
pub(super) fn item(e: &Element) -> Result<Item, SaveError> {
    if e.name == "w:tbl" {
        table(e).map(Item::Table)
    } else {
        para(e).map(|p| Item::Para(Box::new(p)))
    }
}

/// The blocks of a header or footer part (`w:hdr`, `w:ftr`).
pub(super) fn story(xml: &[u8]) -> Result<Vec<Block>, String> {
    let root = dom::parse(xml).map_err(|e| e.to_string())?;
    Ok(root
        .elements()
        .map(|e| Block {
            key: format!("{e:?}"),
            el: e.clone(),
        })
        .collect())
}

/// The notes of a `w:footnotes` / `w:endnotes` part by id, each as its blocks; the separator
/// notes (with a `w:type`) are left out.
pub(super) fn notes(xml: &[u8]) -> Result<Vec<(String, Vec<Block>)>, String> {
    let root = dom::parse(xml).map_err(|e| e.to_string())?;
    Ok(root
        .elements()
        .filter(|n| n.attr("w:type").is_none())
        .map(|n| {
            let blocks = n
                .elements()
                .map(|e| Block {
                    key: format!("{e:?}"),
                    el: e.clone(),
                })
                .collect();
            (n.attr("w:id").unwrap_or_default().to_string(), blocks)
        })
        .collect())
}

/// A comment of `word/comments.xml`: its id, author, initials and blocks.
pub(super) struct Comment {
    pub id: String,
    pub author: String,
    pub initials: String,
    /// `w:date`, which only the optional `ATRDPost10` table keeps.
    pub date: String,
    pub blocks: Vec<Block>,
}

impl Comment {
    /// What the `.doc` keeps of the comment (the date lives in an optional table).
    pub fn key(&self) -> (String, String, Vec<String>) {
        let keys = self.blocks.iter().map(|b| b.key.clone()).collect();
        (self.author.clone(), self.initials.clone(), keys)
    }
}

/// The comments of a `w:comments` part, in part order.
pub(super) fn comments(xml: &[u8]) -> Result<Vec<Comment>, String> {
    let root = dom::parse(xml).map_err(|e| e.to_string())?;
    Ok(root
        .elements()
        .filter(|c| c.name == "w:comment")
        .map(|c| Comment {
            id: c.attr("w:id").unwrap_or_default().to_string(),
            author: c.attr("w:author").unwrap_or_default().to_string(),
            initials: c.attr("w:initials").unwrap_or_default().to_string(),
            date: c.attr("w:date").unwrap_or_default().to_string(),
            blocks: c
                .elements()
                .map(|e| Block {
                    key: format!("{e:?}"),
                    el: e.clone(),
                })
                .collect(),
        })
        .collect())
}

/// The ids of the `tag` elements (`w:footnoteReference`, ...) under `e`, in document order.
pub(super) fn ref_ids(e: &Element, tag: &str, out: &mut Vec<String>) {
    for c in e.elements() {
        if c.name == tag {
            out.push(c.attr("w:id").unwrap_or_default().to_string());
        }
        ref_ids(c, tag, out);
    }
}

/// Text without the characters a `.doc` reserves for marks and objects.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| (*c as u32) >= 0x20 || *c == '\t')
        .collect()
}
