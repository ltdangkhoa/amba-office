//! Geometric layout checks for a Word document, per section text column:
//! - `imageTooWide`: an inline picture wider than the column (or its table cell), a floating
//!   one wider than the page;
//! - `tableTooWide`: grid (+ indent) wider than the column, or an auto-fit table whose
//!   unbreakable cell content cannot fit;
//! - `longString`: an unbroken token wider than the column (Word breaks it mid-word).

use super::text::{wrap, Run};
use super::{hash_el, Finding, Metrics, IMAGE_TOO_WIDE, LONG_STRING, TABLE_TOO_WIDE};
use crate::verifier::package::resolve_target;
use crate::verifier::xml::{self, El};
use std::collections::{BTreeMap, HashMap};

pub type Parts = BTreeMap<String, Vec<u8>>;

/// Layout estimate of one body block that does not fit its text column (for
/// `document_inspect`).
#[derive(Clone, Debug, PartialEq)]
pub struct BlockFit {
    /// Body block number (1-based, as `document_inspect` numbers them).
    pub block: usize,
    pub sub: &'static str,
    /// How much wider than the column (or cell / page) the content is (pt).
    pub overflow_pt: f64,
    pub detail: String,
}

const TOL: f64 = 1.02;

fn num(e: Option<&El>, k: &str) -> Option<f64> {
    let e = e?;
    e.attrs
        .iter()
        .find(|(a, _)| xml::local(a) == k)
        .and_then(|(_, v)| v.parse::<f64>().ok())
}

fn attr<'a>(e: Option<&'a El>, k: &str) -> Option<&'a str> {
    e?.attrs
        .iter()
        .find(|(a, _)| xml::local(a) == k)
        .map(|(_, v)| v.as_str())
}

#[derive(Default, Clone)]
struct RStyle {
    size: Option<f64>,
    font: Option<String>,
    bold: Option<bool>,
}

struct Styles {
    by_id: HashMap<String, El>,
    default_para: Option<String>,
    doc: RStyle,
    major: String,
    minor: String,
}

fn rpr_of(r: Option<&El>, minor: &str, major: &str) -> RStyle {
    let Some(r) = r else { return RStyle::default() };
    let f = r.child("rFonts");
    let font = attr(f, "ascii").map(String::from).or_else(|| {
        attr(f, "asciiTheme").map(|t| {
            if t.starts_with("major") {
                major.to_string()
            } else {
                minor.to_string()
            }
        })
    });
    RStyle {
        size: num(r.child("sz"), "val").map(|v| v / 2.0),
        font,
        bold: r
            .child("b")
            .map(|b| attr(Some(b), "val").is_none_or(|v| v != "0" && v != "false")),
    }
}

fn merge(a: RStyle, b: &RStyle) -> RStyle {
    RStyle {
        size: a.size.or(b.size),
        font: a.font.or(b.font.clone()),
        bold: a.bold.or(b.bold),
    }
}

impl Styles {
    fn load(parts: &Parts) -> Self {
        let theme = parts
            .keys()
            .find(|k| k.starts_with("word/theme/"))
            .and_then(|k| xml::parse(&parts[k]).ok());
        let tf = |k: &str| {
            theme
                .as_ref()
                .and_then(|t| {
                    t.root
                        .find_all(k)
                        .first()
                        .and_then(|f| f.child("latin"))
                        .and_then(|l| l.get("typeface"))
                        .map(String::from)
                })
                .unwrap_or_else(|| "Calibri".into())
        };
        let (major, minor) = (tf("majorFont"), tf("minorFont"));
        let mut s = Styles {
            by_id: HashMap::new(),
            default_para: None,
            doc: RStyle::default(),
            major,
            minor,
        };
        if let Some(d) = parts
            .get("word/styles.xml")
            .and_then(|b| xml::parse(b).ok())
        {
            let dd = d
                .root
                .child("docDefaults")
                .and_then(|x| x.child("rPrDefault"))
                .and_then(|x| x.child("rPr"));
            s.doc = rpr_of(dd, &s.minor, &s.major);
            for st in d.root.els().filter(|e| e.local() == "style") {
                let id = attr(Some(st), "styleId").unwrap_or("").to_string();
                if attr(Some(st), "type") == Some("paragraph")
                    && attr(Some(st), "default") == Some("1")
                {
                    s.default_para = Some(id.clone());
                }
                s.by_id.insert(id, st.clone());
            }
        }
        s.doc.size = s.doc.size.or(Some(10.0));
        s.doc.font = s.doc.font.clone().or(Some(s.minor.clone()));
        s
    }

    fn style_rpr(&self, id: Option<&str>) -> RStyle {
        let mut out = RStyle::default();
        let mut cur = id.map(String::from);
        for _ in 0..12 {
            let Some(st) = cur.as_deref().and_then(|i| self.by_id.get(i)) else {
                break;
            };
            out = merge(out, &rpr_of(st.child("rPr"), &self.minor, &self.major));
            cur = attr(st.child("basedOn"), "val").map(String::from);
        }
        out
    }
}

/// Text width (pt) available in each section, by body block index.
fn section_widths(body: &El) -> Vec<(usize, f64, f64)> {
    let width = |sp: Option<&El>| {
        let w = num(sp.and_then(|s| s.child("pgSz")), "w").unwrap_or(11906.0);
        let m = sp.and_then(|s| s.child("pgMar"));
        let text = w
            - num(m, "left").unwrap_or(1440.0)
            - num(m, "right").unwrap_or(1440.0)
            - num(m, "gutter").unwrap_or(0.0);
        (text / 20.0, w / 20.0)
    };
    let mut v = Vec::new();
    for (i, b) in body.els().enumerate() {
        if let Some(sp) = b.child("pPr").and_then(|p| p.child("sectPr")) {
            let (t, p) = width(Some(sp));
            v.push((i, t, p));
        }
    }
    let (t, p) = width(body.child("sectPr"));
    v.push((usize::MAX, t, p));
    v
}

struct Ctx<'a> {
    m: &'a dyn Metrics,
    st: &'a Styles,
    out: Vec<Finding>,
    fits: Vec<BlockFit>,
    page_pt: f64,
    block: usize,
    hash: String,
}

impl Ctx<'_> {
    fn add(&mut self, sub: &'static str, where_: String, detail: String, overflow_pt: f64) {
        let key = format!("{sub}:{}", self.hash);
        self.fits.push(BlockFit {
            block: self.block,
            sub,
            overflow_pt,
            detail: detail.clone(),
        });
        self.out.push(Finding {
            sub,
            at: self.block,
            shape: where_,
            detail,
            key,
        });
    }
}

fn para_text_short(p: &El) -> String {
    p.find_all("t")
        .iter()
        .map(|t| t.text())
        .collect::<String>()
        .chars()
        .take(30)
        .collect()
}

fn paragraph(c: &mut Ctx<'_>, p: &El, avail_pt: f64, in_cell: bool) -> (f64, String) {
    let ppr = p.child("pPr");
    let pstyle = attr(ppr.and_then(|x| x.child("pStyle")), "val")
        .map(String::from)
        .or(c.st.default_para.clone());
    let base = merge(c.st.style_rpr(pstyle.as_deref()), &c.st.doc);
    let ind = ppr.and_then(|x| x.child("ind"));
    let indent = (num(ind, "left").or(num(ind, "start")).unwrap_or(0.0)
        + num(ind, "right").or(num(ind, "end")).unwrap_or(0.0))
        / 20.0;
    let avail = avail_pt - indent.max(0.0);
    let mut runs = Vec::new();
    for r in p.find_all("r") {
        let rs = merge(
            rpr_of(r.child("rPr"), &c.st.minor, &c.st.major),
            &c.st
                .style_rpr(attr(r.child("rPr").and_then(|x| x.child("rStyle")), "val")),
        );
        let rs = merge(rs, &base);
        let mut text = String::new();
        for e in r.els() {
            match e.local() {
                "t" => text.push_str(&e.text()),
                "tab" => text.push('\t'),
                "br" | "cr" => text.push('\n'),
                _ => {}
            }
        }
        runs.push(Run {
            text,
            size_pt: rs.size.unwrap_or(11.0),
            family: rs.font.clone().unwrap_or_default(),
            bold: rs.bold.unwrap_or(false),
        });
        for d in r.find_all("drawing") {
            for (inline, e) in d.els().map(|e| (e.local() == "inline", e)) {
                let cx = num(e.child("extent"), "cx").unwrap_or(0.0) / 12700.0;
                let limit = if inline { avail } else { c.page_pt };
                if cx > limit * TOL {
                    let what = if in_cell {
                        "cell"
                    } else if inline {
                        "text column"
                    } else {
                        "page"
                    };
                    let name =
                        format!("picture {:?}", attr(e.child("docPr"), "name").unwrap_or(""));
                    c.add(
                        IMAGE_TOO_WIDE,
                        name,
                        format!("{cx:.0}pt wide, {what} {limit:.0}pt"),
                        cx - limit,
                    );
                }
            }
        }
    }
    let w = wrap(c.m, &runs, avail, true);
    if w.widest_token_pt > avail * TOL && !in_cell {
        let detail = format!(
            "{:.0}pt token in {avail:.0}pt: {}…",
            w.widest_token_pt,
            w.widest_token.chars().take(24).collect::<String>()
        );
        c.add(
            LONG_STRING,
            format!("paragraph '{}'", para_text_short(p)),
            detail,
            w.widest_token_pt - avail,
        );
    }
    (w.widest_token_pt, w.widest_token)
}

fn table(c: &mut Ctx<'_>, t: &El, avail_pt: f64) {
    let pr = t.child("tblPr");
    let cols: Vec<f64> = t
        .child("tblGrid")
        .map(|g| {
            g.els()
                .filter_map(|c| num(Some(c), "w"))
                .map(|w| w / 20.0)
                .collect()
        })
        .unwrap_or_default();
    let ind = num(pr.and_then(|p| p.child("tblInd")), "w").unwrap_or(0.0) / 20.0;
    let tw = pr.and_then(|p| p.child("tblW"));
    let declared = match attr(tw, "type") {
        Some("dxa") => num(tw, "w").unwrap_or(0.0) / 20.0,
        Some("pct") => {
            let v = attr(tw, "w").unwrap_or("0");
            let pct = v.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
            avail_pt
                * if v.ends_with('%') {
                    pct / 100.0
                } else {
                    pct / 5000.0
                }
        }
        _ => 0.0,
    };
    let grid: f64 = cols.iter().sum();
    let fixed = attr(pr.and_then(|p| p.child("tblLayout")), "type") == Some("fixed");
    let mar = pr.and_then(|p| p.child("tblCellMar"));
    let cell_mar = (num(mar.and_then(|m| m.child("left").or(m.child("start"))), "w")
        .unwrap_or(108.0)
        + num(mar.and_then(|m| m.child("right").or(m.child("end"))), "w").unwrap_or(108.0))
        / 20.0;
    let mut min_cols = cols.clone();
    let mut widest_tok = (0.0f64, String::new());
    for tr in t.els().filter(|e| e.local() == "tr") {
        let mut col = 0usize;
        for tc in tr.els().filter(|e| e.local() == "tc") {
            let span = num(tc.child("tcPr").and_then(|p| p.child("gridSpan")), "val").unwrap_or(1.0)
                as usize;
            let w: f64 = cols.iter().skip(col).take(span).sum();
            let mut widest = 0.0f64;
            for b in tc.els() {
                match b.local() {
                    "p" => {
                        let (pw, tok) = paragraph(c, b, w - cell_mar, true);
                        if pw > widest {
                            widest = pw;
                            if pw + cell_mar > widest_tok.0 {
                                widest_tok = (pw + cell_mar, tok);
                            }
                        }
                    }
                    "tbl" => table(c, b, w - cell_mar),
                    _ => {}
                }
            }
            if span == 1 && col < min_cols.len() {
                min_cols[col] = min_cols[col].max(widest + cell_mar);
            }
            col += span;
        }
    }
    let width = grid.max(declared) + ind.max(0.0);
    let content = if fixed {
        0.0
    } else {
        min_cols.iter().sum::<f64>() + ind.max(0.0)
    };
    let first = t
        .find_all("t")
        .iter()
        .map(|x| x.text())
        .collect::<String>()
        .chars()
        .take(24)
        .collect::<String>();
    if width > avail_pt * TOL {
        c.add(
            TABLE_TOO_WIDE,
            format!("table '{first}'"),
            format!("grid {width:.0}pt in {avail_pt:.0}pt"),
            width - avail_pt,
        );
    } else if content > avail_pt * TOL {
        let detail = format!(
            "unbreakable content needs {content:.0}pt in {avail_pt:.0}pt (widest {:.0}pt: {}…)",
            widest_tok.0,
            widest_tok.1.chars().take(24).collect::<String>()
        );
        c.add(
            TABLE_TOO_WIDE,
            format!("table '{first}'"),
            detail,
            content - avail_pt,
        );
    }
}

fn blocks(c: &mut Ctx<'_>, parent: &El, avail_pt: f64) {
    for b in parent.els() {
        match b.local() {
            "p" => {
                paragraph(c, b, avail_pt, false);
            }
            "tbl" => table(c, b, avail_pt),
            "sdt" => {
                if let Some(content) = b.child("sdtContent") {
                    blocks(c, content, avail_pt);
                }
            }
            _ => {}
        }
    }
}

/// Findings and the blocks that do not fit, of a Word document's body.
pub fn check_docx(parts: &Parts, m: &dyn Metrics) -> (Vec<Finding>, Vec<BlockFit>) {
    let st = Styles::load(parts);
    let main = parts
        .get("_rels/.rels")
        .and_then(|b| xml::parse(b).ok())
        .and_then(|d| {
            d.root
                .els()
                .find(|r| {
                    r.get("Type")
                        .is_some_and(|t| t.ends_with("/officeDocument"))
                })
                .and_then(|r| r.get("Target"))
                .map(|t| resolve_target("", t))
        })
        .unwrap_or_else(|| "word/document.xml".into());
    let Some(doc) = parts
        .get(main.trim_start_matches('/'))
        .and_then(|b| xml::parse(b).ok())
    else {
        return Default::default();
    };
    let Some(body) = doc.root.child("body") else {
        return Default::default();
    };
    let sections = section_widths(body);
    let mut c = Ctx {
        m,
        st: &st,
        out: Vec::new(),
        fits: Vec::new(),
        page_pt: 0.0,
        block: 0,
        hash: String::new(),
    };
    for (i, b) in body.els().enumerate() {
        let (_, text_w, page_w) = sections
            .iter()
            .find(|(end, _, _)| *end >= i)
            .copied()
            .unwrap_or((0, 451.0, 595.0));
        c.page_pt = page_w;
        c.block = i + 1;
        c.hash = hash_el(b);
        let wrapper = El {
            name: "w:wrap".into(),
            attrs: vec![],
            children: vec![xml::Node::El(b.clone())],
        };
        blocks(&mut c, &wrapper, text_w);
    }
    (c.out, c.fits)
}
