//! Style resolution: document defaults, then table, paragraph and character styles along
//! their `w:basedOn` chains, with theme fonts and colours from `theme1.xml`.

use std::collections::HashMap;

use crate::verifier::xml::El;

use super::doc_fonts::DocTheme;
use super::props::{attr, child_val, on_off, CellFmt, ParaFmt, RowFmt, RunFmt, TblFmt};

/// One `w:style` element, kept as its property elements.
#[derive(Clone, Debug, Default)]
struct StyleDef {
    kind: String,
    name: String,
    based_on: Option<String>,
    ppr: Option<El>,
    rpr: Option<El>,
    tblpr: Option<El>,
    trpr: Option<El>,
    tcpr: Option<El>,
    /// `w:tblStylePr` by type (`firstRow`, `band1Horz`, ...).
    cond: Vec<(String, El)>,
}

/// Conditional parts of a table style that apply to one cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CellCond {
    pub first_row: bool,
    pub last_row: bool,
    pub first_col: bool,
    pub last_col: bool,
    /// Odd data row (1-based banding after a header row) when banding is on.
    pub band1: bool,
    pub band2: bool,
}

impl CellCond {
    /// Condition names in the order Word applies them (later wins).
    fn names(self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.band1 {
            v.push("band1Horz");
        }
        if self.band2 {
            v.push("band2Horz");
        }
        if self.first_col {
            v.push("firstCol");
        }
        if self.last_col {
            v.push("lastCol");
        }
        if self.first_row {
            v.push("firstRow");
        }
        if self.last_row {
            v.push("lastRow");
        }
        v
    }
}

/// The styles part, the document defaults and the theme.
#[derive(Debug)]
pub(crate) struct StyleSheet {
    pub theme: DocTheme,
    default_rpr: Option<El>,
    default_ppr: Option<El>,
    styles: HashMap<String, StyleDef>,
    default_para: Option<String>,
    default_table: Option<String>,
    cache: HashMap<(Option<String>, Option<String>), (ParaFmt, RunFmt)>,
    /// The document is in Word 2013+ compatibility mode (`compatibilityMode` 15 or later).
    pub word2013: bool,
}

impl StyleSheet {
    /// Reads `w:styles` (may be absent) with `theme`.
    pub(crate) fn new(styles: Option<&El>, theme: DocTheme) -> StyleSheet {
        let mut s = StyleSheet {
            theme,
            default_rpr: None,
            default_ppr: None,
            styles: HashMap::new(),
            default_para: None,
            default_table: None,
            cache: HashMap::new(),
            word2013: false,
        };
        let Some(root) = styles else { return s };
        if let Some(d) = root.child("docDefaults") {
            s.default_rpr = d.child("rPrDefault").and_then(|r| r.child("rPr")).cloned();
            s.default_ppr = d.child("pPrDefault").and_then(|p| p.child("pPr")).cloned();
        }
        for e in root.els().filter(|e| e.local() == "style") {
            let Some(id) = attr(e, "styleId") else {
                continue;
            };
            let kind = attr(e, "type").unwrap_or("paragraph").to_string();
            let is_default = attr(e, "default").is_some_and(|v| matches!(v, "1" | "true" | "on"));
            if is_default && kind == "paragraph" && s.default_para.is_none() {
                s.default_para = Some(id.to_string());
            }
            if is_default && kind == "table" && s.default_table.is_none() {
                s.default_table = Some(id.to_string());
            }
            let def = StyleDef {
                kind,
                name: child_val(e, "name").unwrap_or("").to_string(),
                based_on: child_val(e, "basedOn").map(String::from),
                ppr: e.child("pPr").cloned(),
                rpr: e.child("rPr").cloned(),
                tblpr: e.child("tblPr").cloned(),
                trpr: e.child("trPr").cloned(),
                tcpr: e.child("tcPr").cloned(),
                cond: e
                    .els()
                    .filter(|c| c.local() == "tblStylePr")
                    .filter_map(|c| Some((attr(c, "type")?.to_string(), c.clone())))
                    .collect(),
            };
            s.styles.entry(id.to_string()).or_insert(def);
        }
        s
    }

    /// The style and its ancestors, root first (cycles and chains over 32 deep are cut).
    fn chain(&self, id: &str) -> Vec<&StyleDef> {
        let mut out: Vec<&StyleDef> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        let mut cur = Some(id);
        while let Some(c) = cur {
            if seen.contains(&c) || seen.len() > 32 {
                break;
            }
            let Some(d) = self.styles.get(c) else { break };
            seen.push(c);
            out.push(d);
            cur = d.based_on.as_deref();
        }
        out.reverse();
        out
    }

    /// The paragraph style used when a paragraph names none or an unknown one.
    fn para_style<'a>(&'a self, id: Option<&'a str>) -> Option<&'a str> {
        match id {
            Some(i) if self.styles.get(i).is_some_and(|d| d.kind == "paragraph") => Some(i),
            _ => self.default_para.as_deref(),
        }
    }

    /// Paragraph and paragraph-mark run formatting of a paragraph style, inside a table of
    /// `table_style` when given: document defaults, the table style, then the paragraph style
    /// chain.
    pub(crate) fn para(
        &mut self,
        style: Option<&str>,
        table_style: Option<&str>,
    ) -> (ParaFmt, RunFmt) {
        let key = (
            self.para_style(style).map(String::from),
            table_style.map(String::from),
        );
        if let Some(v) = self.cache.get(&key) {
            return v.clone();
        }
        let mut p = ParaFmt {
            justify_shrink: self.word2013,
            ..ParaFmt::default()
        };
        let mut r = RunFmt::default();
        if let Some(d) = &self.default_ppr {
            p.apply(d, &self.theme);
        }
        if let Some(d) = &self.default_rpr {
            r.apply(d, &self.theme);
        }
        if let Some(ts) = table_style {
            for d in self.chain(ts) {
                if let Some(e) = &d.ppr {
                    p.apply(e, &self.theme);
                }
                if let Some(e) = &d.rpr {
                    r.apply(e, &self.theme);
                }
            }
        }
        if let Some(ps) = key.0.as_deref() {
            for d in self.chain(ps) {
                if let Some(e) = &d.ppr {
                    p.apply(e, &self.theme);
                }
                if let Some(e) = &d.rpr {
                    r.apply(e, &self.theme);
                }
            }
        }
        self.cache.insert(key, (p.clone(), r.clone()));
        (p, r)
    }

    /// Applies a character style chain on top of `r`.
    pub(crate) fn apply_char_style(&self, id: &str, r: &mut RunFmt) {
        for d in self.chain(id).into_iter().filter(|d| d.kind == "character") {
            if let Some(e) = &d.rpr {
                r.apply(e, &self.theme);
            }
        }
    }

    /// Heading level (1-based) of a paragraph style by name when it has no outline level:
    /// "heading N".
    pub(crate) fn heading_by_name(&self, style: Option<&str>) -> Option<u32> {
        let id = self.para_style(style)?;
        let d = self.styles.get(id)?;
        for n in [d.name.as_str(), id] {
            let k: String = n
                .chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect();
            if let Some(level) = k
                .strip_prefix("heading")
                .and_then(|d| d.parse::<u32>().ok())
                .filter(|l| (1..=9).contains(l))
            {
                return Some(level);
            }
        }
        None
    }

    /// The table style a table uses: its own `w:tblStyle`, else the default table style.
    pub(crate) fn table_style<'a>(&'a self, id: Option<&'a str>) -> Option<&'a str> {
        match id {
            Some(i) if self.styles.contains_key(i) => Some(i),
            _ => self.default_table.as_deref(),
        }
    }

    /// Table, row and cell formatting the table style gives (before direct formatting).
    pub(crate) fn table_base(&self, style: Option<&str>) -> (TblFmt, RowFmt, CellFmt) {
        let mut t = TblFmt::default();
        let mut row = RowFmt::default();
        let mut c = CellFmt {
            span: 1,
            ..CellFmt::default()
        };
        if let Some(s) = style {
            for d in self.chain(s) {
                if let Some(e) = &d.tblpr {
                    t.apply(e, &self.theme);
                }
                if let Some(e) = &d.trpr {
                    row.apply(e);
                }
                if let Some(e) = &d.tcpr {
                    c.apply(e, &self.theme);
                }
            }
        }
        (t, row, c)
    }

    /// Conditional formatting of a table style for one cell: the cell properties, the
    /// paragraph properties and the run properties of each matching `w:tblStylePr`, in
    /// application order.
    pub(crate) fn table_cond(&self, style: Option<&str>, cond: CellCond) -> Vec<&El> {
        let Some(s) = style else { return Vec::new() };
        let chain = self.chain(s);
        let mut out = Vec::new();
        for name in cond.names() {
            for d in &chain {
                for (ty, e) in &d.cond {
                    if ty == name {
                        out.push(e);
                    }
                }
            }
        }
        out
    }
}

/// `w:tblLook` flags: which conditional parts of the table style are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TblLook {
    pub first_row: bool,
    pub last_row: bool,
    pub first_col: bool,
    pub last_col: bool,
    pub h_band: bool,
}

impl Default for TblLook {
    /// Word's defaults for a new table: header row, first column and banded rows.
    fn default() -> TblLook {
        TblLook {
            first_row: true,
            last_row: false,
            first_col: true,
            last_col: false,
            h_band: true,
        }
    }
}

impl TblLook {
    /// Reads `w:tblLook` in either form: separate attributes or the hex `w:val` bit mask.
    pub(crate) fn of(e: &El) -> TblLook {
        let mut l = TblLook::default();
        if let Some(v) = attr(e, "val").and_then(|v| u32::from_str_radix(v, 16).ok()) {
            l.first_row = v & 0x0020 != 0;
            l.last_row = v & 0x0040 != 0;
            l.first_col = v & 0x0080 != 0;
            l.last_col = v & 0x0100 != 0;
            l.h_band = v & 0x0200 == 0;
        }
        let flag = |name: &str| attr(e, name).map(|v| matches!(v, "1" | "true" | "on"));
        if let Some(f) = flag("firstRow") {
            l.first_row = f;
        }
        if let Some(f) = flag("lastRow") {
            l.last_row = f;
        }
        if let Some(f) = flag("firstColumn") {
            l.first_col = f;
        }
        if let Some(f) = flag("lastColumn") {
            l.last_col = f;
        }
        if let Some(f) = flag("noHBand") {
            l.h_band = !f;
        }
        l
    }
}

/// Whether an element is on (for `w:titlePg`, `w:evenAndOddHeaders`).
pub(crate) fn flag(parent: &El, child: &str) -> bool {
    parent.child(child).is_some_and(on_off)
}
