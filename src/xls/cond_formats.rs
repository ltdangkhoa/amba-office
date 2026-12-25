//! Conditional formats of a BIFF8 sheet (CONDFMT with its CF rules, CONDFMT12 with its CF12
//! rules) carried into the xlsx twin's `<conditionalFormatting>` and `<dxfs>`, so the grid
//! draws them like an `.xlsx` file's (X2P-F3). Saving back to `.xls` keeps the records
//! themselves ([`super::ranges`]); this is the display side only.
//!
//! Read ([MS-XLS] 2.4.42, 2.4.43, 2.4.44, 2.4.45, 2.5.82 DXFN):
//! - cell-value (`cellIs`) and formula (`expression`) rules, with the formulas printed for
//!   the first cell of the rule's ranges;
//! - CF12 colour scales, data bars and icon sets with their thresholds and colours, top-N
//!   filters, and the `aboveAverage`, duplicate, unique, blank, error and time-period
//!   templates of formula rules;
//! - the differential format: font colour, bold, italic, underline and strike, the fill and
//!   the borders.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::globals::Book;
use super::ranges::{layout, Rect, CF, CF12, CONDFMT, CONDFMT12};
use super::{a1, formula};
use crate::xlsx_pack::esc;

/// One `<conditionalFormatting>` block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CondFormat {
    /// The space-separated A1 ranges.
    pub sqref: String,
    pub rules: Vec<Rule>,
}

/// One `<cfRule>`, its attributes and children already written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    /// The attributes after `type` and before `priority` (`type="cellIs" operator="…"`).
    pub attrs: String,
    pub priority: u32,
    pub stop: bool,
    /// The `<dxf>` body, when the rule has a format.
    pub dxf: Option<String>,
    /// The children (`<formula>`, `<colorScale>`, …).
    pub body: String,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn f64_at(b: &[u8], i: usize) -> f64 {
    b.get(i..i + 8)
        .and_then(|x| x.try_into().ok())
        .map_or(0.0, f64::from_le_bytes)
}

const OPERATORS: [&str; 8] = [
    "between",
    "notBetween",
    "equal",
    "notEqual",
    "greaterThan",
    "lessThan",
    "greaterThanOrEqual",
    "lessThanOrEqual",
];

const UNDERLINES: [(u8, &str); 4] = [
    (1, "single"),
    (2, "double"),
    (0x21, "singleAccounting"),
    (0x22, "doubleAccounting"),
];

const LINES: [&str; 14] = [
    "",
    "thin",
    "medium",
    "dashed",
    "dotted",
    "thick",
    "double",
    "hair",
    "mediumDashed",
    "dashDot",
    "mediumDashDot",
    "dashDotDot",
    "mediumDashDotDot",
    "slantDashDot",
];

const PATTERNS: [&str; 19] = [
    "none",
    "solid",
    "mediumGray",
    "darkGray",
    "lightGray",
    "darkHorizontal",
    "darkVertical",
    "darkDown",
    "darkUp",
    "darkGrid",
    "darkTrellis",
    "lightHorizontal",
    "lightVertical",
    "lightDown",
    "lightUp",
    "lightGrid",
    "lightTrellis",
    "gray125",
    "gray0625",
];

fn icv_attr(book: &Book, icv: u32) -> Option<String> {
    book.rgb((icv & 0x7F) as u16)
        .map(|rgb| format!(r#"rgb="FF{rgb:06X}""#))
}

/// A DXFN ([MS-XLS] 2.5.82) as a `<dxf>` body: font, fill and borders.
fn dxf(book: &Book, b: &[u8]) -> String {
    let flags = u32_at(b, 0);
    let user_fmt = u16_at(b, 4) & 1 != 0;
    let mut at = 6;
    if flags & (1 << 25) != 0 {
        at += if user_fmt { u16_at(b, at) as usize } else { 2 };
    }
    let mut out = String::new();
    if flags & (1 << 26) != 0 {
        let f = b.get(at..at + 118).unwrap_or(&[]);
        at += 118;
        if f.len() == 118 {
            let ts = u32_at(f, 68);
            let ts_ninch = u32_at(f, 88);
            out.push_str("<font>");
            if u32_at(f, 100) == 0 && u16_at(f, 72) >= 700 {
                out.push_str("<b/>");
            }
            if ts_ninch & 2 == 0 && ts & 2 != 0 {
                out.push_str("<i/>");
            }
            if ts_ninch & 0x80 == 0 && ts & 0x80 != 0 {
                out.push_str("<strike/>");
            }
            if u32_at(f, 96) == 0 {
                if let Some((_, u)) = UNDERLINES.iter().find(|(k, _)| *k == f[76]) {
                    let _ = write!(out, r#"<u val="{u}"/>"#);
                }
            }
            let icv = u32_at(f, 80);
            if icv != u32::MAX {
                if let Some(c) = icv_attr(book, icv) {
                    let _ = write!(out, "<color {c}/>");
                }
            }
            out.push_str("</font>");
        }
    }
    if flags & (1 << 27) != 0 {
        at += 8;
    }
    let mut border = String::new();
    if flags & (1 << 28) != 0 {
        let (w0, w1) = (u32_at(b, at), u32_at(b, at + 4));
        at += 8;
        let sides = [
            ("left", w0 & 0xF, (w0 >> 16) & 0x7F, 10),
            ("right", (w0 >> 4) & 0xF, (w0 >> 23) & 0x7F, 11),
            ("top", (w0 >> 8) & 0xF, w1 & 0x7F, 12),
            ("bottom", (w0 >> 12) & 0xF, (w1 >> 7) & 0x7F, 13),
        ];
        for (tag, dg, icv, ninch) in sides {
            let line = LINES.get(dg as usize).copied().unwrap_or("");
            if flags & (1 << ninch) != 0 || line.is_empty() {
                continue;
            }
            let _ = write!(border, r#"<{tag} style="{line}">"#);
            if let Some(c) = icv_attr(book, icv) {
                let _ = write!(border, "<color {c}/>");
            }
            let _ = write!(border, "</{tag}>");
        }
    }
    if flags & (1 << 29) != 0 {
        let (w0, w1) = (u16_at(b, at), u16_at(b, at + 2));
        let fls = (w0 >> 10) & 0x3F;
        out.push_str("<fill><patternFill");
        if flags & (1 << 16) == 0 {
            if let Some(p) = PATTERNS.get(fls as usize) {
                let _ = write!(out, r#" patternType="{p}""#);
            }
        }
        out.push('>');
        for (ninch, icv, tag) in [
            (17, (w1 & 0x7F) as u32, "fgColor"),
            (18, ((w1 >> 7) & 0x7F) as u32, "bgColor"),
        ] {
            if flags & (1 << ninch) == 0 {
                if let Some(c) = icv_attr(book, icv) {
                    let _ = write!(out, "<{tag} {c}/>");
                }
            }
        }
        out.push_str("</patternFill></fill>");
    }
    if !border.is_empty() {
        let _ = write!(out, "<border>{border}</border>");
    }
    out
}

/// A CFColor ([MS-XLS] 2.5.24) as `<color>` attributes.
fn cf_color(book: &Book, b: &[u8], at: usize) -> String {
    let value = u32_at(b, at + 4);
    let tint = f64_at(b, at + 8);
    let base = match u32_at(b, at) {
        1 => icv_attr(book, value),
        2 => Some(format!(
            r#"rgb="FF{:02X}{:02X}{:02X}""#,
            value & 0xFF,
            (value >> 8) & 0xFF,
            (value >> 16) & 0xFF
        )),
        3 => Some(format!(r#"theme="{value}""#)),
        _ => None,
    };
    match base {
        Some(c) if tint != 0.0 => format!(r#"{c} tint="{tint}""#),
        Some(c) => c,
        None => r#"rgb="FF000000""#.into(),
    }
}

/// Prints formula tokens for the cell `base`.
struct Printer<'a> {
    book: &'a Book,
    names: &'a [String],
    base: (u32, u16),
}

impl Printer<'_> {
    fn formula(&self, b: &[u8], (at, n): (usize, usize)) -> Option<String> {
        if n == 0 {
            return None;
        }
        let ctx = formula::Ctx {
            book: self.book,
            sheet_names: self.names,
            base: self.base,
        };
        formula::decode(b.get(at..at + n)?, &[], &ctx).ok()
    }

    /// A CFVO ([MS-XLS] 2.5.25) at `at`: `<cfvo>` and the offset after it.
    fn cfvo(&self, b: &[u8], at: usize, gte: Option<bool>) -> Option<(String, usize)> {
        let kind = *b.get(at)?;
        let cce = u16_at(b, at + 1) as usize;
        let name = match kind {
            2 => "min",
            3 => "max",
            4 => "percent",
            5 => "percentile",
            7 => "formula",
            _ => "num",
        };
        let mut next = at + 3 + cce;
        let val = if cce > 0 {
            self.formula(b, (at + 3, cce))
        } else if !matches!(kind, 2 | 3) {
            next += 8;
            Some(formula::number_text(f64_at(b, at + 3)))
        } else {
            None
        };
        let mut x = format!(r#"<cfvo type="{name}""#);
        if let Some(v) = val {
            let _ = write!(x, r#" val="{}""#, esc(&v));
        }
        if gte == Some(false) {
            x.push_str(r#" gte="0""#);
        }
        x.push_str("/>");
        Some((x, next))
    }

    /// The colour scale, data bar or icon set of a CF12 at `at` (its rgbCT).
    fn graphic(&self, ct: u8, b: &[u8], at: usize) -> Option<(&'static str, String, String)> {
        let mut body = String::new();
        let mut attrs = String::new();
        let kind = match ct {
            3 => {
                let (interp, grad) = (*b.get(at + 3)? as usize, *b.get(at + 4)? as usize);
                let mut p = at + 6;
                body.push_str("<colorScale>");
                for _ in 0..interp {
                    let (x, next) = self.cfvo(b, p, None)?;
                    body.push_str(&x);
                    p = next + 8;
                }
                for i in 0..grad {
                    let c = cf_color(self.book, b, p + i * 24 + 8);
                    let _ = write!(body, "<color {c}/>");
                }
                body.push_str("</colorScale>");
                "colorScale"
            }
            4 => {
                let flags = *b.get(at + 3)?;
                let (lo, hi) = (*b.get(at + 4)?, *b.get(at + 5)?);
                let color = cf_color(self.book, b, at + 6);
                let (a, p) = self.cfvo(b, at + 22, None)?;
                let (z, _) = self.cfvo(b, p, None)?;
                let _ = write!(body, r#"<dataBar minLength="{lo}" maxLength="{hi}""#);
                if flags & 2 == 0 {
                    body.push_str(r#" showValue="0""#);
                }
                let _ = write!(body, ">{a}{z}<color {color}/></dataBar>");
                "dataBar"
            }
            6 => {
                let (states, set, flags) = (*b.get(at + 3)?, *b.get(at + 4)?, *b.get(at + 5)?);
                let name = crate::xlsx::cf_graphics::ICON_SETS
                    .get(set as usize)
                    .map_or("3TrafficLights1", |s| s.0);
                let _ = write!(body, r#"<iconSet iconSet="{name}""#);
                if flags & 1 != 0 {
                    body.push_str(r#" showValue="0""#);
                }
                if flags & 4 != 0 {
                    body.push_str(r#" reverse="1""#);
                }
                body.push('>');
                let mut p = at + 6;
                for _ in 0..states {
                    // fEqual follows the CFVO; peek it by reading the CFVO first.
                    let (_, next) = self.cfvo(b, p, None)?;
                    let equal = *b.get(next)? != 0;
                    let (x, _) = self.cfvo(b, p, Some(equal))?;
                    body.push_str(&x);
                    p = next + 5;
                }
                body.push_str("</iconSet>");
                "iconSet"
            }
            5 => {
                if u16_at(b, at) == 0 {
                    return None;
                }
                let flags = *b.get(at + 3)?;
                let _ = write!(attrs, r#" rank="{}""#, u16_at(b, at + 4));
                if flags & 2 != 0 {
                    attrs.push_str(r#" percent="1""#);
                }
                if flags & 1 == 0 {
                    attrs.push_str(r#" bottom="1""#);
                }
                "top10"
            }
            _ => return None,
        };
        Some((kind, attrs, body))
    }
}

/// The `type` and further attributes of a CF12 formula rule's template (`icfTemplate`),
/// when it names one the twin can show; the template parameters start at `params`.
fn template(t: u16, b: &[u8], params: usize) -> Option<String> {
    let period = |p: &str| format!(r#"type="timePeriod" timePeriod="{p}""#);
    let avg = |above: bool, equal: bool| {
        let mut s = String::from(r#"type="aboveAverage""#);
        if !above {
            s.push_str(r#" aboveAverage="0""#);
        }
        if equal {
            s.push_str(r#" equalAverage="1""#);
        }
        let sd = u16_at(b, params);
        if sd > 0 {
            let _ = write!(s, r#" stdDev="{sd}""#);
        }
        s
    };
    let plain = |t: &str| format!(r#"type="{t}""#);
    Some(match t {
        0x07 => plain("uniqueValues"),
        0x09 => plain("containsBlanks"),
        0x0A => plain("notContainsBlanks"),
        0x0B => plain("containsErrors"),
        0x0C => plain("notContainsErrors"),
        0x0F => period("today"),
        0x10 => period("tomorrow"),
        0x11 => period("yesterday"),
        0x12 => period("last7Days"),
        0x13 => period("lastMonth"),
        0x14 => period("nextMonth"),
        0x15 => period("thisWeek"),
        0x16 => period("nextWeek"),
        0x17 => period("lastWeek"),
        0x18 => period("thisMonth"),
        0x19 => avg(true, false),
        0x1A => avg(false, false),
        0x1B => plain("duplicateValues"),
        0x1D => avg(true, true),
        0x1E => avg(false, true),
        _ => return None,
    })
}

/// A CF or CF12 body as a [`Rule`]; `None` when it cannot be read.
fn rule(id: u16, b: &[u8], p: &Printer<'_>, book: &Book, order: u32) -> Option<Rule> {
    let l = layout(id, b)?;
    let (head, dxf_at, dxf_len) = if id == CF {
        let dxf_end = l.formulas.first()?.0;
        (0, 6, dxf_end.checked_sub(6)?)
    } else {
        let cb = u32_at(b, 18) as usize;
        (12, 22, cb)
    };
    let (ct, cp) = (*b.get(head)?, *b.get(head + 1)?);
    let fmla = |i: usize| l.formulas.get(i).and_then(|&s| p.formula(b, s));
    let mut r = Rule {
        priority: order,
        dxf: (dxf_len > 0)
            .then(|| dxf(book, b.get(dxf_at..dxf_at + dxf_len).unwrap_or(&[])))
            .filter(|d| !d.is_empty()),
        ..Rule::default()
    };
    if id == CF12 {
        let (at, n) = l.formulas[2];
        let rest = at + n;
        r.stop = *b.get(rest)? & 1 != 0;
        r.priority = u16_at(b, rest + 1) as u32;
        let params = rest + 6;
        let after = params + *b.get(rest + 5)? as usize;
        if matches!(ct, 3..=6) {
            let (kind, attrs, body) = p.graphic(ct, b, after)?;
            r.attrs = format!(r#"type="{kind}"{attrs}"#);
            r.body = body;
            if ct != 5 {
                r.dxf = None;
            }
            return Some(r);
        }
        if ct == 2 {
            if let Some(t) = template(u16_at(b, rest + 3), b, params) {
                r.attrs = t;
                return Some(r);
            }
        }
    }
    match ct {
        1 => {
            let op = OPERATORS.get(cp.checked_sub(1)? as usize)?;
            r.attrs = format!(r#"type="cellIs" operator="{op}""#);
            let n = if cp <= 2 { 2 } else { 1 };
            for i in 0..n {
                let _ = write!(r.body, "<formula>{}</formula>", esc(&fmla(i)?));
            }
        }
        2 => {
            r.attrs = r#"type="expression""#.into();
            let _ = write!(r.body, "<formula>{}</formula>", esc(&fmla(0)?));
        }
        _ => return None,
    }
    Some(r)
}

/// The conditional formats of a sheet from its range records, in stream order.
pub(crate) fn read(records: &[(u16, Vec<u8>)], book: &Book, names: &[String]) -> Vec<CondFormat> {
    let mut out: Vec<CondFormat> = Vec::new();
    let mut base: Option<(u32, u16)> = None;
    let mut order = 0;
    for (id, b) in records {
        match *id {
            CONDFMT | CONDFMT12 => {
                let rects: Vec<Rect> = layout(*id, b)
                    .and_then(|l| l.rects)
                    .map(|r| r.3)
                    .unwrap_or_default();
                base = rects.first().map(|r| (r[0] as u32, r[2]));
                if base.is_some() {
                    let sqref = rects
                        .iter()
                        .map(|r| {
                            let (a, z) =
                                (a1(r[0] as u32, r[2] as u32), a1(r[1] as u32, r[3] as u32));
                            if a == z {
                                a
                            } else {
                                format!("{a}:{z}")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    out.push(CondFormat {
                        sqref,
                        rules: Vec::new(),
                    });
                }
            }
            CF | CF12 => {
                let (Some(base), Some(block)) = (base, out.last_mut()) else {
                    continue;
                };
                order += 1;
                let p = Printer { book, names, base };
                if let Some(r) = rule(*id, b, &p, book, order) {
                    block.rules.push(r);
                }
            }
            _ => {}
        }
    }
    out.retain(|c| !c.rules.is_empty());
    out
}

/// Whether a sheet record belongs to [`read`].
pub(crate) fn wanted(id: u16) -> bool {
    matches!(id, CONDFMT | CF | CONDFMT12 | CF12)
}

/// The `<dxf>` elements of a workbook, each once.
#[derive(Default)]
pub(crate) struct Dxfs {
    pub list: Vec<String>,
    index: HashMap<String, usize>,
}

impl Dxfs {
    /// The place of `dxf` in the list, added when it is new.
    fn id(&mut self, dxf: &str) -> usize {
        if let Some(&id) = self.index.get(dxf) {
            return id;
        }
        self.index.insert(dxf.to_string(), self.list.len());
        self.list.push(dxf.to_string());
        self.list.len() - 1
    }
}

/// The sheet's `<conditionalFormatting>` elements; formats are added to `dxfs` and
/// referenced by index.
pub(crate) fn xml(formats: &[CondFormat], dxfs: &mut Dxfs) -> String {
    let mut s = String::new();
    for f in formats {
        let _ = write!(s, r#"<conditionalFormatting sqref="{}">"#, f.sqref);
        for r in &f.rules {
            let _ = write!(s, "<cfRule {}", r.attrs);
            if let Some(d) = &r.dxf {
                let id = dxfs.id(d);
                let _ = write!(s, r#" dxfId="{id}""#);
            }
            let _ = write!(s, r#" priority="{}""#, r.priority);
            if r.stop {
                s.push_str(r#" stopIfTrue="1""#);
            }
            if r.body.is_empty() {
                s.push_str("/>");
            } else {
                let _ = write!(s, ">{}</cfRule>", r.body);
            }
        }
        s.push_str("</conditionalFormatting>");
    }
    s
}

#[cfg(test)]
#[path = "tests_cond_formats.rs"]
mod tests;
