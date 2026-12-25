//! New body content in the document's own styles: paragraphs with a named style (unknown
//! style ids are refused), formatting taken from existing paragraphs of the same style,
//! lists through the document's numbering definitions ([`super::new_lists`]), fields (TOC, SEQ,
//! PAGE) marked dirty, page breaks and tables with a table style.

use std::cell::RefCell;

use crate::verifier::xml::{El, Node};
use serde::Deserialize;
use serde_json::Value;

use super::new_lists::{is_item, Lists};
use super::styles::Styles;
use super::text::{build_runs, field_runs, para_text, text_run, RunSpec};
use super::{child_val, p_style};
use crate::opc::EResult;

#[derive(Debug, Clone, Deserialize)]
pub struct TableSpec {
    pub table: Vec<Vec<Value>>,
    #[serde(default)]
    pub style: Option<String>,
    /// First row repeats as a header row (default true with more than one row).
    #[serde(default)]
    pub header: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ParaSpec {
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub runs: Option<Vec<RunSpec>>,
    /// `true` (the style's own numbering, else bullets), `"bullet"` or `"number"`.
    #[serde(default)]
    pub list: Option<Value>,
    /// List level (0-based).
    #[serde(default)]
    pub level: Option<u32>,
    /// A numbered list begins here with this number; the items behind it go on.
    #[serde(default)]
    pub start: Option<u32>,
    /// A paragraph holding one field: `TOC` (table of contents) or any instruction.
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub page_break: Option<bool>,
    /// `left` | `center` | `right` | `justify`.
    #[serde(default)]
    pub align: Option<String>,
}

/// An inline picture in its own paragraph (the file must be listed in `media`).
#[derive(Debug, Clone, Deserialize)]
pub struct ImageSpec {
    pub image: String,
    /// Alternative text.
    #[serde(default)]
    pub alt: Option<String>,
    /// Width in centimetres (default: the picture's own size, at most the text width).
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub style: Option<String>,
    /// Default `center`.
    #[serde(default)]
    pub align: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum BlockSpec {
    Text(String),
    /// `["Heading1", "text"]` — style and text.
    Pair(Vec<String>),
    Table(TableSpec),
    Image(ImageSpec),
    Para(ParaSpec),
}

/// What new content is built from: the document's styles, paragraphs whose formatting new
/// paragraphs of the same style copy, list definitions and the text width.
pub struct Ctx<'a> {
    pub styles: &'a Styles,
    pub peers: Vec<El>,
    /// The document's lists at the place of the edit, when the new content has list items.
    pub(crate) lists: RefCell<Option<Lists>>,
    /// The list definition (`numId`) for bullets, used when the content is built outside an edit.
    #[deprecated(
        since = "0.10.0",
        note = "add list items with the `insert_blocks` operation"
    )]
    pub bullet: Option<String>,
    /// The one for numbered items.
    #[deprecated(
        since = "0.10.0",
        note = "add list items with the `insert_blocks` operation"
    )]
    pub number: Option<String>,
    /// Text width in twips (page width minus margins of the last section).
    pub width: i64,
    /// Style of paragraphs given as plain strings (None = the default paragraph style).
    pub default_style: Option<String>,
    /// Image files pictures may use.
    pub media: &'a [(String, Vec<u8>)],
}

const PPR_ORDER: [&str; 36] = [
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
];

/// Sets (or removes) one paragraph property in schema order.
pub fn set_ppr(ppr: &mut El, local: &str, el: Option<El>) {
    ppr.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == local));
    let Some(el) = el else { return };
    let rank = |l: &str| {
        PPR_ORDER
            .iter()
            .position(|x| *x == l)
            .unwrap_or(PPR_ORDER.len())
    };
    let me = rank(local);
    let pos = ppr
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if rank(e.local()) > me))
        .unwrap_or(ppr.children.len());
    ppr.children.insert(pos, Node::El(el));
}

/// Paragraph properties of an existing paragraph, without section break and revisions.
pub fn clean_ppr(p: &El) -> Option<El> {
    let mut ppr = p.child("pPr")?.clone();
    ppr.children
        .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "sectPr" | "pPrChange")));
    if let Some(r) = ppr.child_mut("rPr") {
        r.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange")));
    }
    Some(ppr)
}

/// Run properties of the run holding most of a paragraph's text.
pub fn dominant_rpr(p: &El) -> Option<El> {
    let mut best: Option<(usize, Option<El>)> = None;
    p.walk(&mut |e| {
        if e.local() == "r" {
            let n: usize = e
                .els()
                .filter(|x| x.local() == "t")
                .map(|t| t.text().chars().count())
                .sum();
            if n > 0 && best.as_ref().is_none_or(|b| n > b.0) {
                best = Some((n, e.child("rPr").cloned()));
            }
        }
    });
    let mut r = best.and_then(|b| b.1)?;
    r.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "rPrChange" | "moveFrom" | "moveTo")));
    Some(r)
}

pub fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// The largest first number of a list. Microsoft documents this limit of Word for the start of line
/// numbering ([MS-OI29500] 17.6.8) and none for `w:startOverride`; it is taken here to be safe.
const MAX_START: u32 = 32_767;

impl<'a> Ctx<'a> {
    /// New content in `styles`, `width` twips wide ([`text_width`]), without paragraphs to copy from and
    /// without pictures: set `peers`, `default_style` and `media` for those.
    pub fn new(styles: &'a Styles, width: i64) -> Self {
        #[allow(deprecated)]
        Self {
            styles,
            peers: vec![],
            lists: RefCell::new(None),
            bullet: None,
            number: None,
            width,
            default_style: None,
            media: &[],
        }
    }
}

impl Ctx<'_> {
    /// The list of an item that is built outside an edit: the one it has, or the one the caller named.
    fn named_list(&self, bullet: bool, own: Option<String>, start: Option<u32>) -> EResult<String> {
        if start.is_some() {
            return Err("list 'start' needs the `insert_blocks` operation".into());
        }
        #[allow(deprecated)]
        let (named, word) = if bullet {
            (&self.bullet, "bullet")
        } else {
            (&self.number, "numbered")
        };
        own.or_else(|| named.clone())
            .ok_or_else(|| format!("there is no {word} list definition for the new item"))
    }

    fn peer(&self, style: Option<&str>) -> Option<&El> {
        let default = self.styles.default_of("paragraph").map(|s| s.id.as_str());
        let norm = |s: Option<String>| s.filter(|x| Some(x.as_str()) != default);
        let want = norm(style.map(String::from));
        // Prefer a peer with text: an empty paragraph may carry odd local formatting.
        let same: Vec<&El> = self
            .peers
            .iter()
            .filter(|p| norm(p_style(p)) == want)
            .collect();
        same.iter()
            .find(|p| !para_text(p).trim().is_empty())
            .or(same.first())
            .copied()
    }

    /// Builds a paragraph. Returns it and whether a field that needs a refresh was written.
    pub fn paragraph(&self, spec: &ParaSpec) -> EResult<(El, bool)> {
        let style = match spec.style.as_deref().or(self.default_style.as_deref()) {
            Some(s) => Some(self.styles.resolve(s, "paragraph")?),
            None => None,
        };
        let default = self.styles.default_of("paragraph").map(|s| s.id.clone());
        let style = style.filter(|s| Some(s) != default.as_ref());
        let peer = self.peer(style.as_deref());
        let mut ppr = peer.and_then(clean_ppr).unwrap_or_else(|| El::new("w:pPr"));
        set_ppr(
            &mut ppr,
            "pStyle",
            style
                .as_ref()
                .map(|s| El::new("w:pStyle").with_attr("w:val", s)),
        );
        if peer.is_none() {
            ppr.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "rPr"));
        }
        // Lists: the style's numbering, else a list definition the document already has.
        let style_num = style
            .as_deref()
            .and_then(|s| self.styles.style_num(s))
            .or_else(|| {
                default
                    .as_deref()
                    .and_then(|d| self.styles.style_num(d))
                    .filter(|_| style.is_none())
            });
        let own = ppr
            .child("numPr")
            .and_then(|n| child_val(n, "numId"))
            .or(style_num.as_ref().map(|x| x.0.clone()));
        let want = match &spec.list {
            None | Some(Value::Bool(false)) | Some(Value::Null) => None,
            Some(Value::Bool(true)) => Some(if own.is_some() { "own" } else { "bullet" }),
            Some(Value::String(s)) if s == "bullet" || s == "number" => Some(s.as_str()),
            Some(other) => {
                return Err(format!(
                    "'list' must be true, \"bullet\" or \"number\", not {other}"
                ))
            }
        };
        // A paragraph that is an item only by its style goes on with the list opened before it.
        let follows = spec.list.is_none()
            && spec.style.is_some()
            && own.as_deref().is_some_and(|id| {
                let lists = self.lists.borrow();
                lists.as_ref().is_some_and(|l| l.follows(id))
            });
        if is_item(spec) || follows {
            self.number_item(&mut ppr, style.as_deref(), style_num, own, want, spec)?;
        }
        if let Some(a) = &spec.align {
            let v = match a.as_str() {
                "left" | "start" => "left",
                "center" | "centre" => "center",
                "right" | "end" => "right",
                "justify" | "both" => "both",
                other => {
                    return Err(format!(
                        "'align' must be left, center, right or justify, not '{other}'"
                    ))
                }
            };
            set_ppr(&mut ppr, "jc", Some(El::new("w:jc").with_attr("w:val", v)));
        }
        let base = peer.and_then(dominant_rpr);
        let mut needs_update = false;
        let mut runs = vec![];
        if spec.page_break == Some(true) {
            runs.push(El::new("w:r").with_child(El::new("w:br").with_attr("w:type", "page")));
        }
        if let Some(f) = &spec.field {
            let instr = if f.trim().eq_ignore_ascii_case("TOC") {
                r#"TOC \o "1-3" \h \z \u"#
            } else {
                f.as_str()
            };
            needs_update |= !matches!(
                instr
                    .split_whitespace()
                    .next()
                    .map(|s| s.to_ascii_uppercase())
                    .as_deref(),
                Some("PAGE" | "NUMPAGES")
            );
            runs.extend(field_runs(
                base.as_ref(),
                instr,
                spec.result.as_deref().unwrap_or(""),
            ));
        }
        if let Some(rs) = &spec.runs {
            let (r, u) = build_runs(rs, base.as_ref(), self.styles)?;
            runs.extend(r);
            needs_update |= u;
        } else if let Some(t) = spec.text.as_deref().filter(|t| !t.is_empty()) {
            runs.push(text_run(base.as_ref(), t));
        }
        let mut p = El::new("w:p");
        if ppr.els().next().is_some() {
            p.children.push(Node::El(ppr));
        }
        p.children.extend(runs.into_iter().map(Node::El));
        if let Some(lists) = self.lists.borrow_mut().as_mut() {
            lists.count(&p);
        }
        Ok((p, needs_update))
    }

    /// Puts a list item in its list. `own` is the list its style or the paragraph it copies has,
    /// `want` the kind the spec asks for.
    fn number_item(
        &self,
        ppr: &mut El,
        style: Option<&str>,
        style_num: Option<(String, u32)>,
        own: Option<String>,
        want: Option<&str>,
        spec: &ParaSpec,
    ) -> EResult<()> {
        if spec.level.is_some_and(|l| l > 8) {
            return Err("list 'level' must be 0–8".into());
        }
        let own = own.filter(|id| id != "0");
        let kind = |id: &str| {
            if self.styles.is_bullet(id, 0) {
                "bullet"
            } else {
                "number"
            }
        };
        let bullet = match (want.filter(|w| *w != "own"), &own) {
            (Some(k), _) => k == "bullet",
            (None, Some(id)) => kind(id) == "bullet",
            (None, None) if want.is_some() => true,
            (None, None) if spec.start.is_some() => false,
            (None, None) if spec.level.is_some_and(|l| l > 0) => {
                return Err("'level' needs a list paragraph (set 'list' or a list style)".into())
            }
            (None, None) => return Ok(()),
        };
        if bullet && spec.start.is_some() {
            return Err("'start' needs a numbered list".into());
        }
        if spec.start.is_some_and(|n| n > MAX_START) {
            return Err(format!(
                "list 'start' must be 0–{MAX_START}: a larger number is not safe in Word"
            ));
        }
        let base = own.filter(|id| (kind(id) == "bullet") == bullet);
        let copied = ppr.child("numPr").map(|n| {
            let level = child_val(n, "ilvl")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            (child_val(n, "numId").unwrap_or_default(), level)
        });
        // Without a level the item stands at the one its style or the paragraph it copies has.
        let own_level = copied.as_ref().or(style_num.as_ref()).map(|n| n.1);
        let level = spec
            .level
            .or(own_level.filter(|_| base.is_some()))
            .unwrap_or(0)
            .min(8);
        let mut lists = self.lists.borrow_mut();
        let id = match lists.as_mut() {
            Some(lists) => lists.item(bullet, base, level, spec.start)?,
            None => self.named_list(bullet, base, spec.start)?,
        };
        let by_style = style_num
            .as_ref()
            .is_some_and(|s| *s == (id.clone(), level));
        // The indents of a copied paragraph belong to its own list level.
        if copied
            .as_ref()
            .or(style_num.as_ref())
            .is_none_or(|n| n.1 != level)
        {
            set_ppr(ppr, "ind", None);
        }
        if copied.is_none() && by_style {
            return Ok(());
        }
        let np = El::new("w:numPr")
            .with_child(El::new("w:ilvl").with_attr("w:val", &level.to_string()))
            .with_child(El::new("w:numId").with_attr("w:val", &id));
        set_ppr(ppr, "numPr", Some(np));
        // A list named by the paragraph brings its level's indents; the style's go on to win.
        if style_num.is_some_and(|s| s.1 == level) && ppr.child("ind").is_none() {
            if let Some(ind) = style.and_then(|s| self.styles.list_ind(s)) {
                set_ppr(ppr, "ind", Some(ind));
            }
        }
        Ok(())
    }

    pub fn table(&self, spec: &TableSpec) -> EResult<El> {
        let cols = spec.table.iter().map(|r| r.len()).max().unwrap_or(0);
        if spec.table.is_empty() || cols == 0 {
            return Err("a table needs at least one row with one cell".into());
        }
        if cols > 63 {
            return Err("a Word table has at most 63 columns".into());
        }
        if let Some(lists) = self.lists.borrow_mut().as_mut() {
            lists.apart();
        }
        let style = match &spec.style {
            Some(s) => Some(self.styles.resolve(s, "table")?),
            None => self
                .styles
                .get("TableGrid")
                .filter(|s| s.kind == "table")
                .map(|s| s.id.clone())
                .or_else(|| self.styles.default_of("table").map(|s| s.id.clone())),
        };
        let w = (self.width / cols as i64).max(200).to_string();
        let mut pr = El::new("w:tblPr");
        if let Some(s) = &style {
            pr.children
                .push(Node::El(El::new("w:tblStyle").with_attr("w:val", s)));
        }
        pr.children.push(Node::El(
            El::new("w:tblW")
                .with_attr("w:w", "0")
                .with_attr("w:type", "auto"),
        ));
        pr.children.push(Node::El(
            El::new("w:tblLook")
                .with_attr("w:val", "04A0")
                .with_attr("w:firstRow", "1")
                .with_attr("w:lastRow", "0")
                .with_attr("w:firstColumn", "1")
                .with_attr("w:lastColumn", "0")
                .with_attr("w:noHBand", "0")
                .with_attr("w:noVBand", "1"),
        ));
        let mut grid = El::new("w:tblGrid");
        for _ in 0..cols {
            grid.children
                .push(Node::El(El::new("w:gridCol").with_attr("w:w", &w)));
        }
        let mut tbl = El::new("w:tbl").with_child(pr).with_child(grid);
        let header = spec.header.unwrap_or(spec.table.len() > 1);
        for (ri, row) in spec.table.iter().enumerate() {
            let mut tr = El::new("w:tr");
            if ri == 0 && header {
                tr.children.push(Node::El(
                    El::new("w:trPr").with_child(El::new("w:tblHeader")),
                ));
            }
            for ci in 0..cols {
                let mut tc = El::new("w:tc").with_child(
                    El::new("w:tcPr").with_child(
                        El::new("w:tcW")
                            .with_attr("w:w", &w)
                            .with_attr("w:type", "dxa"),
                    ),
                );
                tc.children
                    .extend(self.cell_paragraphs(row.get(ci))?.into_iter().map(Node::El));
                tr.children.push(Node::El(tc));
            }
            tbl.children.push(Node::El(tr));
        }
        Ok(tbl)
    }

    /// A cell value: text (`\n` = new paragraph), `{runs: [...]}` (formatted text, links) or
    /// `{blocks: [...]}` (paragraphs and list items).
    fn cell_paragraphs(&self, v: Option<&Value>) -> EResult<Vec<El>> {
        if let Some(blocks) = v.and_then(|v| v.get("blocks")) {
            let specs: Vec<ParaSpec> = serde_json::from_value(blocks.clone())
                .map_err(|e| format!("table cell blocks: {e}"))?;
            let paras: Vec<El> = specs
                .iter()
                .map(|s| -> EResult<El> {
                    match &s.runs {
                        // Text of a cell takes the table's look, not that of the body's paragraphs.
                        Some(r) if !is_item(s) && s.style.is_none() => {
                            let mut p = El::new("w:p");
                            let runs = build_runs(r, None, self.styles)?.0;
                            p.children.extend(runs.into_iter().map(Node::El));
                            Ok(p)
                        }
                        _ => Ok(self.paragraph(s)?.0),
                    }
                })
                .collect::<EResult<_>>()?;
            return Ok(if paras.is_empty() {
                vec![El::new("w:p")]
            } else {
                paras
            });
        }
        if let Some(Value::Object(o)) = v {
            if let Some(r) = o.get("runs") {
                let specs: Vec<RunSpec> = serde_json::from_value(r.clone())
                    .map_err(|e| format!("table cell runs: {e}"))?;
                let (runs, _) = build_runs(&specs, None, self.styles)?;
                let mut p = El::new("w:p");
                p.children.extend(runs.into_iter().map(Node::El));
                return Ok(vec![p]);
            }
        }
        let text = v.map(cell_text).unwrap_or_default();
        Ok(text
            .split('\n')
            .map(|line| {
                let mut p = El::new("w:p");
                if !line.is_empty() {
                    p.children.push(Node::El(text_run(None, line)));
                }
                p
            })
            .collect())
    }

    /// A paragraph holding one inline picture.
    pub fn image(&self, spec: &ImageSpec) -> EResult<El> {
        let bytes = super::media::find_media(self.media, &spec.image)?;
        let (cx, cy) =
            super::media::picture_size(bytes, super::media::max_width(self.width), spec.width)?;
        let align = Some(spec.align.clone().unwrap_or_else(|| "center".into()));
        let (mut p, _) = self.paragraph(&ParaSpec {
            style: spec.style.clone(),
            align,
            ..Default::default()
        })?;
        p.children.push(Node::El(super::media::picture_run(
            &spec.image,
            cx,
            cy,
            spec.alt.as_deref().unwrap_or(""),
        )));
        Ok(p)
    }

    /// Builds one block (paragraph or table).
    pub fn block(&self, spec: &BlockSpec) -> EResult<(El, bool)> {
        match spec {
            BlockSpec::Text(t) => self.paragraph(&ParaSpec {
                text: Some(t.clone()),
                ..Default::default()
            }),
            BlockSpec::Pair(v) => match v.as_slice() {
                [style, text] => self.paragraph(&ParaSpec {
                    style: Some(style.clone()),
                    text: Some(text.clone()),
                    ..Default::default()
                }),
                _ => Err("a block given as an array must be [style, text]".into()),
            },
            BlockSpec::Table(t) => Ok((self.table(t)?, false)),
            BlockSpec::Image(i) => Ok((self.image(i)?, false)),
            BlockSpec::Para(p) => self.paragraph(p),
        }
    }
}

/// Text width of the last section in twips.
pub fn text_width(sect: Option<&El>) -> i64 {
    let n = |e: Option<&El>, k: &str| {
        e.and_then(|e| super::attr(e, k))
            .and_then(|v| v.parse::<i64>().ok())
    };
    let pg = sect.and_then(|s| s.child("pgSz"));
    let mar = sect.and_then(|s| s.child("pgMar"));
    let w = n(pg, "w").unwrap_or(11906)
        - n(mar, "left").unwrap_or(1440)
        - n(mar, "right").unwrap_or(1440);
    w.max(1440)
}
