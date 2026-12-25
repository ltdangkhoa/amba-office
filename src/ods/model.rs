//! What the converter keeps of a workbook, between reading ODF and writing xlsx.

use std::collections::{BTreeMap, HashMap};

use super::styles::{Border, Props, StyleSheet};

pub(super) const MAX_ROWS: u32 = 1_048_576;
pub(super) const MAX_COLS: u32 = 16_384;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    /// An error literal such as `#DIV/0!`.
    Error(String),
}

pub(super) enum Formula {
    Plain(String),
    /// Array formula anchored on this cell, with its range in A1.
    Array(String, String),
}

pub(super) struct Cell {
    pub xf: u32,
    pub value: Value,
    pub formula: Option<Formula>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct RowInfo {
    /// Points.
    pub height: Option<f64>,
    pub custom: bool,
    pub hidden: bool,
}

pub(super) struct ColInfo {
    pub first: u32,
    pub last: u32,
    /// Characters.
    pub width: Option<f64>,
    pub xf: u32,
    pub hidden: bool,
}

pub(super) struct Sheet {
    pub name: String,
    pub hidden: bool,
    pub cells: BTreeMap<(u32, u32), Cell>,
    pub rows: BTreeMap<u32, RowInfo>,
    pub cols: Vec<ColInfo>,
    /// (first row, first col, last row, last col), zero-based inclusive.
    pub merges: Vec<(u32, u32, u32, u32)>,
    /// Frozen (columns, rows).
    pub frozen: Option<(u32, u32)>,
    pub show_grid: bool,
}

impl Sheet {
    pub fn new(name: String, hidden: bool) -> Self {
        Self {
            name,
            hidden,
            cells: BTreeMap::new(),
            rows: BTreeMap::new(),
            cols: Vec::new(),
            merges: Vec::new(),
            frozen: None,
            show_grid: true,
        }
    }
}

pub(super) struct DefinedName {
    pub name: String,
    pub reference: String,
}

pub(super) struct Book {
    /// The format of some empty cells was left out.
    pub formats_cut: bool,
    pub date1904: bool,
    pub sheets: Vec<Sheet>,
    pub names: Vec<DefinedName>,
    pub active: usize,
    pub xfs: XfTable,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Font {
    pub name: String,
    /// Hundredths of a point.
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Xf {
    pub font: Font,
    pub fill: Option<String>,
    pub borders: [Border; 4],
    pub h_align: Option<&'static str>,
    pub v_align: Option<&'static str>,
    pub wrap: bool,
    pub rotation: i32,
    pub format: Option<String>,
}

/// The cell formats in use. Index 0 is the default, as xlsx needs.
pub(super) struct XfTable {
    pub xfs: Vec<Xf>,
    index: HashMap<Xf, u32>,
    default_font: (String, f64),
}

impl XfTable {
    pub fn new(styles: &StyleSheet) -> Self {
        let mut t = Self {
            xfs: Vec::new(),
            index: HashMap::new(),
            default_font: styles.default_font(),
        };
        let base = t.build(&Props::default(), None, styles);
        t.add(base);
        t
    }

    fn add(&mut self, xf: Xf) -> u32 {
        if let Some(&i) = self.index.get(&xf) {
            return i;
        }
        let i = self.xfs.len() as u32;
        self.index.insert(xf.clone(), i);
        self.xfs.push(xf);
        i
    }

    /// The format index of a style; `fallback` is the number format of a value whose style
    /// names none (a date in a General cell).
    pub fn intern(&mut self, props: &Props, fallback: Option<&str>, styles: &StyleSheet) -> u32 {
        let xf = self.build(props, fallback, styles);
        self.add(xf)
    }

    pub(super) fn build(&self, p: &Props, fallback: Option<&str>, styles: &StyleSheet) -> Xf {
        let (name, size) = &self.default_font;
        let border = |i: usize| p.borders[i].clone().unwrap_or_default();
        Xf {
            font: Font {
                name: p.font_name.clone().unwrap_or_else(|| name.clone()),
                size: (p.font_size.unwrap_or(*size) * 100.0).round() as u32,
                bold: p.bold.unwrap_or(false),
                italic: p.italic.unwrap_or(false),
                underline: p.underline.unwrap_or(false),
                strike: p.strike.unwrap_or(false),
                color: p.color.clone(),
            },
            fill: p.fill.clone().filter(|f| !f.is_empty()),
            borders: [border(0), border(1), border(2), border(3)],
            h_align: p.h_align,
            v_align: p.v_align,
            wrap: p.wrap.unwrap_or(false),
            rotation: p.rotation.unwrap_or(0),
            format: p
                .data_style
                .as_deref()
                .and_then(|n| styles.number_format(n))
                .or_else(|| fallback.map(str::to_string)),
        }
    }
}
