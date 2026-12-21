//! Cell formats for the save: the format a style name shows (as the converter reads it),
//! an existing style that shows a wanted format, or a new automatic style written for it.
//!
//! A new style is checked before it is used: read back through the converter it must show
//! exactly the wanted format, or the save is refused with `ods_style_unsupported`.

use std::collections::{HashMap, HashSet};

use super::super::dom;
use super::super::model::{Xf, XfTable};
use super::super::styles::StyleSheet;
use super::super::write::styles_of;
use super::super::xtree::XEl;
use super::{fail, SaveError};
use crate::color::Rgba;
use crate::numfmt::Locale;
use crate::xlsx::style_table::{
    BorderStyle, CellStyle, Edge, Fill, HAlign, Pattern, StyleTable, Underline, VAlign, VertAlign,
};

/// A format as compared: the parts of a [`CellStyle`] a reader shows.
pub(in crate::ods) fn norm(mut s: CellStyle) -> CellStyle {
    s.num_fmt.id = 0;
    s.quote_prefix = false;
    if s.fill.pattern == Pattern::None {
        s.fill = Fill::default();
    } else {
        s.fill.bg = None;
        s.fill.color = None;
    }
    s
}

/// The styles of the package and the ones the save adds.
pub(super) struct Styles {
    sheet: StyleSheet,
    xfs: XfTable,
    shown: HashMap<Option<String>, CellStyle>,
    existing: Option<Vec<(CellStyle, String)>>,
    /// New automatic styles, in the order they go into `office:automatic-styles`.
    pub added: Vec<XEl>,
    taken: HashSet<String>,
    memo: HashMap<String, String>,
    has_default: bool,
}

fn corrupt(e: impl std::fmt::Display) -> SaveError {
    fail("ods_corrupt", e.to_string())
}

fn unsupported(why: impl Into<String>) -> SaveError {
    fail("ods_style_unsupported", why)
}

impl Styles {
    /// The styles of `styles.xml` and of `content.xml`'s style sections (`sections`, as XML).
    pub fn new(styles_xml: Option<&[u8]>, sections: &[String]) -> Result<Self, SaveError> {
        let mut sheet = StyleSheet::default();
        if let Some(xml) = styles_xml {
            let root = dom::parse(xml).map_err(corrupt)?;
            for s in root.elements() {
                sheet.add(s);
            }
        }
        for s in sections {
            sheet.add(&dom::parse(s.as_bytes()).map_err(corrupt)?);
        }
        let xfs = XfTable::new(&sheet);
        let has_default = sheet.cell_style_names().iter().any(|n| n == "Default");
        Ok(Self {
            sheet,
            xfs,
            shown: HashMap::new(),
            existing: None,
            added: Vec::new(),
            taken: HashSet::new(),
            memo: HashMap::new(),
            has_default,
        })
    }

    /// The xlsx cell formats the converter writes for `names`, read back.
    fn compute(&self, names: &[Option<String>]) -> Result<Vec<CellStyle>, SaveError> {
        let mut list: Vec<Xf> = vec![self.xfs.build(&self.sheet.cell(None), None, &self.sheet)];
        for n in names {
            list.push(
                self.xfs
                    .build(&self.sheet.cell(n.as_deref()), None, &self.sheet),
            );
        }
        let xml = styles_of(&list);
        let table = StyleTable::parse(xml.as_bytes(), None, Locale::EnUs).map_err(corrupt)?;
        Ok(table.styles.into_iter().skip(1).map(norm).collect())
    }

    /// Computes the formats of `names` at once (one styles part for all).
    pub fn prefetch(
        &mut self,
        names: impl IntoIterator<Item = Option<String>>,
    ) -> Result<(), SaveError> {
        let todo: Vec<Option<String>> = names
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .filter(|n| !self.shown.contains_key(n))
            .collect();
        if todo.is_empty() {
            return Ok(());
        }
        for (n, s) in todo.iter().cloned().zip(self.compute(&todo)?) {
            self.shown.insert(n, s);
        }
        Ok(())
    }

    /// The format a cell with style `name` shows.
    pub fn shown(&mut self, name: Option<&str>) -> Result<CellStyle, SaveError> {
        let key = name.map(str::to_string);
        if !self.shown.contains_key(&key) {
            self.prefetch([key.clone()])?;
        }
        Ok(self.shown[&key].clone())
    }

    /// A style name showing `target` (normalized): an existing style, or a new automatic one.
    /// `current` is tried first.
    pub fn style_for(
        &mut self,
        target: &CellStyle,
        current: Option<&str>,
    ) -> Result<Option<String>, SaveError> {
        if self.shown(current)? == *target {
            return Ok(current.map(str::to_string));
        }
        if self.existing.is_none() {
            let mut names: Vec<String> = self.sheet.cell_style_names();
            names.sort();
            let keys: Vec<Option<String>> = names.iter().cloned().map(Some).collect();
            self.prefetch(keys.clone())?;
            self.existing = Some(
                names
                    .into_iter()
                    .map(|n| (self.shown[&Some(n.clone())].clone(), n))
                    .collect(),
            );
        }
        if let Some((_, n)) = self
            .existing
            .as_ref()
            .and_then(|e| e.iter().find(|(s, _)| s == target))
        {
            return Ok(Some(n.clone()));
        }
        let name = self.synthesize(target)?;
        if let Some(e) = self.existing.as_mut() {
            e.push((target.clone(), name.clone()));
        }
        Ok(Some(name))
    }

    /// An unused style name starting with `prefix`.
    fn fresh(&mut self, prefix: &str) -> String {
        let mut i = self.taken.len() + 1;
        loop {
            let n = format!("{prefix}{i}");
            if !self.taken.contains(&n) && !self.sheet.has_name(&n) {
                self.taken.insert(n.clone());
                return n;
            }
            i += 1;
        }
    }

    /// Adds `els` to the converter's view and to the styles to write.
    fn register(&mut self, els: Vec<XEl>) -> Result<(), SaveError> {
        let mut xml = String::from("<office:automatic-styles>");
        for e in &els {
            xml.push_str(&e.to_xml(&[]));
        }
        xml.push_str("</office:automatic-styles>");
        self.sheet
            .add(&dom::parse(xml.as_bytes()).map_err(corrupt)?);
        self.added.extend(els);
        Ok(())
    }

    fn synthesize(&mut self, t: &CellStyle) -> Result<String, SaveError> {
        let data = if t.num_fmt.code == "General" {
            None
        } else {
            Some(self.data_style(&t.num_fmt.code)?)
        };
        let name = self.fresh("ambaCE");
        let mut el = XEl::new("style:style")
            .with("style:name", &name)
            .with("style:family", "table-cell");
        if self.has_default {
            el.set("style:parent-style-name", "Default");
        }
        if let Some(d) = &data {
            el.set("style:data-style-name", d);
        }
        el.push(cell_properties(t)?);
        if let Some(p) = paragraph_properties(t)? {
            el.push(p);
        }
        el.push(text_properties(t)?);
        self.register(vec![el])?;
        let shown = self.shown(Some(&name))?;
        if shown != *t {
            return Err(unsupported(format!(
                "the cell format cannot be written to .ods exactly ({})",
                differ(&shown, t)
            )));
        }
        Ok(name)
    }

    /// A data style for the number format `code`: an existing one or a new one.
    fn data_style(&mut self, code: &str) -> Result<String, SaveError> {
        if let Some(n) = self.memo.get(code) {
            return Ok(n.clone());
        }
        let mut names = self.sheet.data_style_names();
        names.sort();
        if let Some(n) = names
            .into_iter()
            .find(|n| self.sheet.data_style_code(n).as_deref() == Some(code))
        {
            self.memo.insert(code.to_string(), n.clone());
            return Ok(n);
        }
        let name = self.fresh("ambaN");
        let el = number_style(&name, code)
            .ok_or_else(|| unsupported(format!("number format {code}")))?;
        self.register(vec![el])?;
        if self.sheet.data_style_code(&name).as_deref() != Some(code) {
            return Err(unsupported(format!("number format {code}")));
        }
        self.memo.insert(code.to_string(), name.clone());
        Ok(name)
    }

    /// A column style of `width` characters (`None`: the default width).
    pub fn column(&mut self, width: Option<f64>) -> Result<Option<String>, SaveError> {
        let Some(w) = width else { return Ok(None) };
        let key = format!("co:{w}");
        if let Some(n) = self.memo.get(&key) {
            return Ok(Some(n.clone()));
        }
        let name = self.fresh("ambaCO");
        let pt = (w * 7.0 + 5.0) * 0.75;
        let mut el = XEl::new("style:style")
            .with("style:name", &name)
            .with("style:family", "table-column");
        el.push(
            XEl::new("style:table-column-properties")
                .with("fo:break-before", "auto")
                .with("style:column-width", &format!("{}pt", round(pt))),
        );
        self.register(vec![el])?;
        self.memo.insert(key, name.clone());
        Ok(Some(name))
    }

    /// A row style of `height` points, fixed (`custom`) or automatic.
    pub fn row(&mut self, height: Option<f64>, custom: bool) -> Result<String, SaveError> {
        let key = format!("ro:{height:?}:{custom}");
        if let Some(n) = self.memo.get(&key) {
            return Ok(n.clone());
        }
        let name = self.fresh("ambaRO");
        let mut p = XEl::new("style:table-row-properties");
        if let Some(h) = height {
            p.set("style:row-height", &format!("{}pt", round(h)));
        }
        p.set(
            "style:use-optimal-row-height",
            if custom { "false" } else { "true" },
        );
        p.set("fo:break-before", "auto");
        let mut el = XEl::new("style:style")
            .with("style:name", &name)
            .with("style:family", "table-row");
        el.push(p);
        self.register(vec![el])?;
        self.memo.insert(key, name.clone());
        Ok(name)
    }

    /// The (height, automatic) of a row style.
    pub fn row_height(&self, name: Option<&str>) -> Option<(f64, bool)> {
        self.sheet.row_height(name)
    }

    /// A table style shown or hidden.
    pub fn table(&mut self, hidden: bool) -> Result<String, SaveError> {
        let key = format!("ta:{hidden}");
        if let Some(n) = self.memo.get(&key) {
            return Ok(n.clone());
        }
        let name = self.fresh("ambaTA");
        let mut el = XEl::new("style:style")
            .with("style:name", &name)
            .with("style:family", "table")
            .with("style:master-page-name", "Default");
        el.push(
            XEl::new("style:table-properties")
                .with("table:display", if hidden { "false" } else { "true" })
                .with("style:writing-mode", "lr-tb"),
        );
        self.register(vec![el])?;
        self.memo.insert(key, name.clone());
        Ok(name)
    }

    /// Whether a table style hides its sheet.
    pub fn table_hidden(&self, name: Option<&str>) -> bool {
        self.sheet.table_hidden(name)
    }

    /// The number format code of a cell style's data style.
    pub fn number_format(&self, style: Option<&str>) -> Option<String> {
        let props = self.sheet.cell(style);
        props
            .data_style
            .as_deref()
            .and_then(|n| self.sheet.number_format(n))
    }
}

/// `x` rounded to 4 decimals, without trailing zeros.
fn round(x: f64) -> String {
    let s = format!("{:.4}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The first part two formats differ in, for the refusal message.
fn differ(a: &CellStyle, b: &CellStyle) -> &'static str {
    if a.num_fmt != b.num_fmt {
        "number format"
    } else if a.font != b.font {
        "font"
    } else if a.fill != b.fill {
        "fill"
    } else if a.border != b.border {
        "border"
    } else {
        "alignment"
    }
}

fn hex(c: Rgba) -> String {
    format!("#{:06X}", c.0 >> 8)
}

fn edge(e: &Edge) -> Result<String, SaveError> {
    let line = match e.style {
        BorderStyle::None => return Ok("none".into()),
        BorderStyle::Thin => "0.74pt solid",
        BorderStyle::Medium => "1.76pt solid",
        BorderStyle::Thick => "2.49pt solid",
        BorderStyle::Hair => "0.05pt solid",
        BorderStyle::Dashed => "0.74pt dashed",
        BorderStyle::Dotted => "0.74pt dotted",
        BorderStyle::Double => "2.01pt double",
        other => return Err(unsupported(format!("border {other:?}"))),
    };
    Ok(match e.color {
        Some(c) => format!("{line} {}", hex(c)),
        None => line.to_string(),
    })
}

fn cell_properties(t: &CellStyle) -> Result<XEl, SaveError> {
    let mut p = XEl::new("style:table-cell-properties");
    match t.fill.pattern {
        Pattern::None => p.set("fo:background-color", "transparent"),
        Pattern::Solid => match t.fill.fg {
            Some(c) => p.set("fo:background-color", &hex(c)),
            None => return Err(unsupported("a solid fill without a colour")),
        },
        other => return Err(unsupported(format!("fill pattern {other:?}"))),
    }
    let b = &t.border;
    if b.diagonal.style != BorderStyle::None {
        return Err(unsupported("diagonal borders"));
    }
    p.set("fo:border-left", &edge(&b.left)?);
    p.set("fo:border-right", &edge(&b.right)?);
    p.set("fo:border-top", &edge(&b.top)?);
    p.set("fo:border-bottom", &edge(&b.bottom)?);
    let a = &t.alignment;
    p.set(
        "style:vertical-align",
        match a.vertical {
            VAlign::Top => "top",
            VAlign::Center => "middle",
            VAlign::Bottom => "bottom",
            other => return Err(unsupported(format!("vertical alignment {other:?}"))),
        },
    );
    p.set("fo:wrap-option", if a.wrap { "wrap" } else { "no-wrap" });
    if a.rotation > 90 || a.indent > 0 || a.shrink_to_fit {
        return Err(unsupported("rotation past 90°, indent or shrink to fit"));
    }
    if a.rotation > 0 {
        p.set("style:rotation-angle", &a.rotation.to_string());
    }
    p.set(
        "style:text-align-source",
        if a.horizontal == HAlign::General {
            "value-type"
        } else {
            "fix"
        },
    );
    Ok(p)
}

fn paragraph_properties(t: &CellStyle) -> Result<Option<XEl>, SaveError> {
    let align = match t.alignment.horizontal {
        HAlign::General => return Ok(None),
        HAlign::Left => "start",
        HAlign::Center => "center",
        HAlign::Right => "end",
        HAlign::Justify => "justify",
        other => return Err(unsupported(format!("horizontal alignment {other:?}"))),
    };
    Ok(Some(
        XEl::new("style:paragraph-properties").with("fo:text-align", align),
    ))
}

fn text_properties(t: &CellStyle) -> Result<XEl, SaveError> {
    let f = &t.font;
    if f.vert_align != VertAlign::Baseline {
        return Err(unsupported("superscript or subscript"));
    }
    let family = if f.name.contains(' ') {
        format!("'{}'", f.name)
    } else {
        f.name.clone()
    };
    let mut p = XEl::new("style:text-properties")
        .with("fo:font-family", &family)
        .with("fo:font-size", &format!("{}pt", round(f.size)))
        .with("fo:font-weight", if f.bold { "bold" } else { "normal" })
        .with("fo:font-style", if f.italic { "italic" } else { "normal" });
    match f.underline {
        Underline::None => p.set("style:text-underline-style", "none"),
        Underline::Single => {
            p.set("style:text-underline-style", "solid");
            p.set("style:text-underline-width", "auto");
            p.set("style:text-underline-color", "font-color");
        }
        other => return Err(unsupported(format!("underline {other:?}"))),
    }
    p.set(
        "style:text-line-through-style",
        if f.strike { "solid" } else { "none" },
    );
    if let Some(c) = f.color {
        p.set("fo:color", &hex(c));
    }
    Ok(p)
}

/// The colour of a `[Red]`-style section prefix.
fn section_color(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "red" => "#FF0000",
        "blue" => "#0000FF",
        "green" => "#00FF00",
        "yellow" => "#FFFF00",
        "magenta" => "#FF00FF",
        "cyan" => "#00FFFF",
        "black" => "#000000",
        _ => return None,
    })
}

/// One piece of a format code.
#[derive(Debug)]
enum Tok {
    Text(String),
    Number {
        int: u32,
        places: u32,
        grouping: bool,
        factor: u32,
    },
    Scientific {
        int: u32,
        places: u32,
        exp: u32,
    },
    Date(&'static str, bool),
    Seconds(bool, u32),
    Hours(bool, bool),
    AmPm,
    TextContent,
}

/// A data style element for a one-section format code, `None` when it has no ODF form here.
fn number_style(name: &str, code: &str) -> Option<XEl> {
    let chars: Vec<char> = code.chars().collect();
    let mut i = 0;
    let mut color = None;
    if chars.first() == Some(&'[') && !code.to_ascii_lowercase().starts_with("[h]") {
        let end = chars.iter().position(|&c| c == ']')?;
        let inner: String = chars[1..end].iter().collect();
        color = Some(section_color(&inner)?);
        i = end + 1;
    }
    let mut toks: Vec<Tok> = Vec::new();
    let text = |toks: &mut Vec<Tok>, s: &str| {
        if let Some(Tok::Text(t)) = toks.last_mut() {
            t.push_str(s);
        } else {
            toks.push(Tok::Text(s.to_string()));
        }
    };
    let lower = |j: usize| chars.get(j).map(|c| c.to_ascii_lowercase());
    let run = |j: usize, c: char| {
        chars[j..]
            .iter()
            .take_while(|x| x.to_ascii_lowercase() == c)
            .count()
    };
    while i < chars.len() {
        let c = chars[i];
        match c.to_ascii_lowercase() {
            '"' => {
                let end = chars[i + 1..].iter().position(|&c| c == '"')? + i + 1;
                text(&mut toks, &chars[i + 1..end].iter().collect::<String>());
                i = end + 1;
            }
            '\\' => {
                text(&mut toks, &chars.get(i + 1)?.to_string());
                i += 2;
            }
            ';' | '*' | '_' | '?' | 'e' => return None,
            '[' => {
                if !chars[i..]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase()
                    .starts_with("[h]")
                {
                    return None;
                }
                toks.push(Tok::Hours(true, true));
                i += 3;
            }
            '@' => {
                toks.push(Tok::TextContent);
                i += 1;
            }
            '#' | '0' => {
                let start = i;
                while i < chars.len() && matches!(chars[i], '#' | '0' | ',' | '.') {
                    i += 1;
                }
                let core: String = chars[start..i].iter().collect();
                let (int_part, frac) = core.split_once('.').unwrap_or((&core, ""));
                if frac.contains(['#', ',', '.']) {
                    return None;
                }
                let factor = int_part.len() - int_part.trim_end_matches(',').len();
                let int_digits = int_part.trim_end_matches(',');
                let grouping = int_digits.contains(',');
                let min_int = int_digits.chars().filter(|&c| c == '0').count() as u32;
                let places = frac.len() as u32;
                if lower(i) == Some('e') && matches!(chars.get(i + 1), Some('+')) {
                    let exp = chars[i + 2..].iter().take_while(|&&c| c == '0').count() as u32;
                    if exp == 0 {
                        return None;
                    }
                    i += 2 + exp as usize;
                    toks.push(Tok::Scientific {
                        int: min_int,
                        places,
                        exp,
                    });
                    continue;
                }
                toks.push(Tok::Number {
                    int: min_int,
                    places,
                    grouping,
                    factor: factor as u32,
                });
            }
            'y' => {
                let n = run(i, 'y');
                toks.push(Tok::Date("number:year", n > 2));
                i += n;
            }
            'd' => {
                let n = run(i, 'd');
                toks.push(match n {
                    1 | 2 => Tok::Date("number:day", n == 2),
                    _ => Tok::Date("number:day-of-week", n > 3),
                });
                i += n;
            }
            'h' => {
                let n = run(i, 'h');
                toks.push(Tok::Hours(n > 1, false));
                i += n;
            }
            's' => {
                let n = run(i, 's');
                i += n;
                let mut places = 0;
                if chars.get(i) == Some(&'.') {
                    places = chars[i + 1..].iter().take_while(|&&c| c == '0').count() as u32;
                    i += 1 + places as usize;
                }
                toks.push(Tok::Seconds(n > 1, places));
            }
            'm' => {
                let n = run(i, 'm');
                let after_hours = toks
                    .iter()
                    .rev()
                    .find(|t| !matches!(t, Tok::Text(_)))
                    .is_some_and(|t| matches!(t, Tok::Hours(..)));
                let before_seconds = chars[i + n..]
                    .iter()
                    .find(|c| c.is_ascii_alphabetic())
                    .is_some_and(|c| c.eq_ignore_ascii_case(&'s'));
                if n <= 2 && (after_hours || before_seconds) {
                    toks.push(Tok::Date("number:minutes", n == 2));
                } else {
                    toks.push(match n {
                        1 => Tok::Date("number:month", false),
                        2 => Tok::Date("number:month", true),
                        3 => Tok::Date("number:month-textual", false),
                        _ => Tok::Date("number:month-textual", true),
                    });
                }
                i += n;
            }
            'a' if chars[i..]
                .iter()
                .collect::<String>()
                .to_ascii_uppercase()
                .starts_with("AM/PM") =>
            {
                toks.push(Tok::AmPm);
                i += 5;
            }
            _ if c.is_ascii_alphabetic() => return None,
            _ => {
                text(&mut toks, &c.to_string());
                i += 1;
            }
        }
    }
    let has = |f: &dyn Fn(&Tok) -> bool| toks.iter().any(f);
    let dated = has(&|t| matches!(t, Tok::Date(n, _) if !n.ends_with("minutes")));
    let timed = has(&|t| matches!(t, Tok::Hours(..) | Tok::Seconds(..) | Tok::AmPm))
        || has(&|t| matches!(t, Tok::Date(n, _) if n.ends_with("minutes")));
    let numbers = toks
        .iter()
        .filter(|t| matches!(t, Tok::Number { .. } | Tok::Scientific { .. }))
        .count();
    let text_content = has(&|t| matches!(t, Tok::TextContent));
    let percent = toks
        .iter()
        .any(|t| matches!(t, Tok::Text(s) if s.contains('%')));
    let kind = if text_content {
        if numbers > 0 || dated || timed {
            return None;
        }
        "number:text-style"
    } else if dated {
        if numbers > 0 {
            return None;
        }
        "number:date-style"
    } else if timed {
        if numbers > 0 {
            return None;
        }
        "number:time-style"
    } else if numbers == 1 {
        if percent {
            "number:percentage-style"
        } else {
            "number:number-style"
        }
    } else {
        return None;
    };
    let mut el = XEl::new(kind).with("style:name", name);
    if let Some(c) = color {
        el.push(XEl::new("style:text-properties").with("fo:color", c));
    }
    for t in toks {
        el.push(match t {
            Tok::Text(s) => {
                let mut e = XEl::new("number:text");
                e.children
                    .push(super::super::xtree::XNode::Text(super::super::xtree::esc(
                        &s,
                    )));
                e
            }
            Tok::Number {
                int,
                places,
                grouping,
                factor,
            } => {
                let mut e = XEl::new("number:number")
                    .with("number:decimal-places", &places.to_string())
                    .with("number:min-integer-digits", &int.to_string());
                if places > 0 {
                    e.set("number:min-decimal-places", &places.to_string());
                }
                if grouping {
                    e.set("number:grouping", "true");
                }
                if factor > 0 {
                    e.set("number:display-factor", &10u64.pow(3 * factor).to_string());
                }
                e
            }
            Tok::Scientific { int, places, exp } => XEl::new("number:scientific-number")
                .with("number:decimal-places", &places.to_string())
                .with("number:min-integer-digits", &int.to_string())
                .with("number:min-exponent-digits", &exp.to_string()),
            Tok::Date(n, long) => {
                let (tag, textual) = match n {
                    "number:month-textual" => ("number:month", true),
                    other => (other, false),
                };
                let mut e = XEl::new(tag);
                if long {
                    e.set("number:style", "long");
                }
                if textual {
                    e.set("number:textual", "true");
                }
                e
            }
            Tok::Hours(long, elapsed) => {
                let mut e = XEl::new("number:hours");
                if long {
                    e.set("number:style", "long");
                }
                if elapsed {
                    e.set("number:truncate-on-overflow", "false");
                }
                e
            }
            Tok::Seconds(long, places) => {
                let mut e = XEl::new("number:seconds");
                if long {
                    e.set("number:style", "long");
                }
                if places > 0 {
                    e.set("number:decimal-places", &places.to_string());
                }
                e
            }
            Tok::AmPm => XEl::new("number:am-pm"),
            Tok::TextContent => XEl::new("number:text-content"),
        });
    }
    Some(el)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_of(code: &str) -> Option<String> {
        let el = number_style("N1", code)?;
        let mut s = StyleSheet::default();
        let xml = format!(
            "<office:automatic-styles>{}</office:automatic-styles>",
            el.to_xml(&[])
        );
        s.add(&dom::parse(xml.as_bytes()).unwrap());
        s.data_style_code("N1")
    }

    #[test]
    fn number_formats_read_back_the_same() {
        for code in [
            "0",
            "0.00",
            "#,##0",
            "#,##0.00",
            "0%",
            "0.00%",
            "0.00E+00",
            "@",
            "yyyy-mm-dd",
            "dd/mm/yyyy",
            "m/d/yyyy",
            "hh:mm:ss",
            "h:mm",
            "d mmm yyyy",
            "hh:mm AM/PM",
            "[h]:mm:ss",
            "[Red]0.00",
            "#,##0,",
            "yyyy-mm-dd hh:mm:ss",
        ] {
            assert_eq!(code_of(code).as_deref(), Some(code), "{code}");
        }
        assert_eq!(code_of("0.0#"), None);
        assert_eq!(code_of("0;(0)"), None);
    }
}
