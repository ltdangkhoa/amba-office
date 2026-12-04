//! Built-in table and pivot styles (`TableStyleLight1` … `TableStyleDark11`,
//! `PivotStyleLight1` … `PivotStyleDark28`), authored as families after the ECMA-376
//! `presetTableStyles` definitions: each family is one layout, and its members differ only in
//! the theme colour (dk1 for the first, then accent1–accent6). Colours stay theme-relative,
//! so a workbook's theme recolours them as in Excel.

use crate::color::Rgba;
use crate::xlsx::style_table::{BorderStyle, Edge, Fill, Pattern, Theme};

use super::{Element, ElementStyle};

/// A theme colour slot with a tint: lt1 = 0, dk1 = 1, accent n = 3 + n.
#[derive(Clone, Copy)]
struct Col(u32, f64);

const LT1: Col = Col(0, 0.0);
const DK1: Col = Col(1, 0.0);

impl Col {
    fn tint(self, t: f64) -> Col {
        Col(self.0, t)
    }
    fn rgba(self, theme: &Theme) -> Rgba {
        let base = theme.color(self.0).unwrap_or(Rgba::BLACK);
        if self.1 == 0.0 {
            base
        } else {
            base.tinted(self.1)
        }
    }
}

struct Build<'t> {
    theme: &'t Theme,
    out: Vec<(Element, ElementStyle)>,
}

impl Build<'_> {
    fn el(&mut self, el: Element) -> &mut ElementStyle {
        if let Some(i) = self.out.iter().position(|(e, _)| *e == el) {
            return &mut self.out[i].1;
        }
        self.out.push((el, ElementStyle::default()));
        &mut self.out.last_mut().unwrap().1
    }
    fn fill(&mut self, el: Element, c: Col) -> &mut Self {
        let rgba = c.rgba(self.theme);
        self.el(el).fill = Some(Fill {
            pattern: Pattern::Solid,
            fg: Some(rgba),
            bg: None,
            color: Some(rgba),
        });
        self
    }
    fn font(&mut self, el: Element, c: Col, bold: bool) -> &mut Self {
        let rgba = c.rgba(self.theme);
        let s = self.el(el);
        s.font.color = Some(rgba);
        if bold {
            s.font.bold = Some(true);
        }
        self
    }
    fn bold(&mut self, el: Element) -> &mut Self {
        self.el(el).font.bold = Some(true);
        self
    }
    /// Edges in [`ElementStyle::edges`] order: left, right, top, bottom, vertical, horizontal.
    fn edges(&mut self, el: Element, which: &[usize], style: BorderStyle, c: Col) -> &mut Self {
        let edge = Edge {
            style,
            color: Some(c.rgba(self.theme)),
        };
        let s = self.el(el);
        for &i in which {
            s.edges[i] = Some(edge);
        }
        self
    }
}

const L: usize = 0;
const R: usize = 1;
const T: usize = 2;
const B: usize = 3;
const V: usize = 4;
const H: usize = 5;
const OUTER: [usize; 4] = [L, R, T, B];
const ALL: [usize; 6] = [L, R, T, B, V, H];

use BorderStyle::{Double, Medium, Thin};
use Element::*;

/// The elements of built-in style `name`, or `None` when the name is not a built-in.
pub fn builtin(name: &str, theme: &Theme) -> Option<Vec<(Element, ElementStyle)>> {
    let (pivot, rest) = match name.strip_prefix("TableStyle") {
        Some(r) => (false, r),
        None => (true, name.strip_prefix("PivotStyle")?),
    };
    let (kind, n) = ["Light", "Medium", "Dark"]
        .iter()
        .find_map(|k| Some((*k, rest.strip_prefix(k)?.parse::<u32>().ok()?)))?;
    let mut b = Build {
        theme,
        out: Vec::new(),
    };
    // Members of a 7-wide family: dk1, then accent1–6.
    let c7 = |i: u32| if i == 0 { DK1 } else { Col(3 + i, 0.0) };
    if pivot {
        pivot_style(&mut b, kind, c7((n - 1) % 7));
        return Some(b.out);
    }
    match (kind, n) {
        ("Light", 1..=7) => {
            let c = c7(n - 1);
            let text = if n == 1 { DK1 } else { c.tint(-0.25) };
            b.font(WholeTable, text, false)
                .edges(WholeTable, &[T, B], Thin, c)
                .bold(HeaderRow)
                .edges(HeaderRow, &[B], Thin, c)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Thin, c)
                .bold(FirstColumn)
                .bold(LastColumn)
                .fill(FirstRowStripe, c.tint(if n == 1 { 0.85 } else { 0.8 }))
                .fill(FirstColumnStripe, c.tint(if n == 1 { 0.85 } else { 0.8 }));
        }
        ("Light", 8..=14) => {
            let c = c7(n - 8);
            b.edges(WholeTable, &OUTER, Thin, c)
                .fill(HeaderRow, c)
                .font(HeaderRow, LT1, true)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, c)
                .bold(FirstColumn)
                .bold(LastColumn)
                .edges(FirstRowStripe, &[T, B], Thin, c)
                .edges(FirstColumnStripe, &[L, R], Thin, c);
        }
        ("Light", 15..=21) => {
            let c = c7(n - 15);
            b.edges(WholeTable, &ALL, Thin, c)
                .bold(HeaderRow)
                .edges(HeaderRow, &[B], Thin, c)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, c)
                .bold(FirstColumn)
                .bold(LastColumn)
                .fill(FirstRowStripe, c.tint(if n == 15 { 0.85 } else { 0.8 }))
                .fill(FirstColumnStripe, c.tint(if n == 15 { 0.85 } else { 0.8 }));
        }
        ("Medium", 1..=7) => {
            let c = c7(n - 1);
            let line = c.tint(if n == 1 { 0.25 } else { 0.4 });
            b.edges(WholeTable, &[L, R, T, B, H], Thin, line)
                .fill(HeaderRow, c)
                .font(HeaderRow, LT1, true)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, c)
                .bold(FirstColumn)
                .bold(LastColumn)
                .fill(FirstRowStripe, c.tint(if n == 1 { 0.85 } else { 0.8 }))
                .fill(FirstColumnStripe, c.tint(if n == 1 { 0.85 } else { 0.8 }));
        }
        ("Medium", 8..=14) => {
            let c = c7(n - 8);
            let light = c.tint(if n == 8 { 0.85 } else { 0.8 });
            b.fill(WholeTable, light)
                .edges(WholeTable, &[V, H], Thin, LT1)
                .fill(HeaderRow, c)
                .font(HeaderRow, LT1, true)
                .edges(HeaderRow, &[B], Medium, LT1)
                .fill(TotalRow, c)
                .font(TotalRow, LT1, true)
                .edges(TotalRow, &[T], Medium, LT1)
                .fill(FirstColumn, c)
                .font(FirstColumn, LT1, true)
                .fill(LastColumn, c)
                .font(LastColumn, LT1, true)
                .fill(FirstRowStripe, c.tint(if n == 8 { 0.65 } else { 0.6 }))
                .fill(FirstColumnStripe, c.tint(if n == 8 { 0.65 } else { 0.6 }));
        }
        ("Medium", 15..=21) => {
            let c = c7(n - 15);
            b.edges(WholeTable, &[T, B, H], Thin, DK1)
                .fill(HeaderRow, c)
                .font(HeaderRow, LT1, true)
                .edges(HeaderRow, &[B], Thin, DK1)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, DK1)
                .fill(FirstColumn, c)
                .font(FirstColumn, LT1, true)
                .fill(LastColumn, c)
                .font(LastColumn, LT1, true)
                .fill(FirstRowStripe, DK1.tint(0.85))
                .fill(FirstColumnStripe, DK1.tint(0.85));
        }
        ("Medium", 22..=28) => {
            let c = c7(n - 22);
            let light = c.tint(if n == 22 { 0.85 } else { 0.8 });
            b.fill(WholeTable, light)
                .edges(
                    WholeTable,
                    &ALL,
                    Thin,
                    c.tint(if n == 22 { 0.5 } else { 0.4 }),
                )
                .bold(HeaderRow)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, c)
                .bold(FirstColumn)
                .bold(LastColumn)
                .fill(FirstRowStripe, c.tint(if n == 22 { 0.65 } else { 0.6 }))
                .fill(FirstColumnStripe, c.tint(if n == 22 { 0.65 } else { 0.6 }));
        }
        ("Dark", 1..=7) => {
            let c = if n == 1 { DK1.tint(0.35) } else { c7(n - 1) };
            let dark = if n == 1 {
                DK1.tint(0.15)
            } else {
                c.tint(-0.25)
            };
            b.fill(WholeTable, c)
                .font(WholeTable, LT1, false)
                .fill(HeaderRow, DK1)
                .font(HeaderRow, LT1, true)
                .edges(HeaderRow, &[B], Medium, LT1)
                .fill(TotalRow, if n == 1 { DK1 } else { c.tint(-0.5) })
                .font(TotalRow, LT1, true)
                .edges(TotalRow, &[T], Medium, LT1)
                .fill(FirstColumn, dark)
                .font(FirstColumn, LT1, true)
                .fill(LastColumn, dark)
                .font(LastColumn, LT1, true)
                .fill(FirstRowStripe, dark)
                .fill(FirstColumnStripe, dark);
        }
        ("Dark", 8..=11) => {
            // Pairs: dk1/dk1, accent1/accent2, accent3/accent4, accent5/accent6.
            let (c, head) = match n {
                8 => (DK1, DK1),
                _ => (Col(2 + 2 * (n - 8), 0.0), Col(3 + 2 * (n - 8), 0.0)),
            };
            b.fill(WholeTable, c.tint(if n == 8 { 0.85 } else { 0.8 }))
                .fill(HeaderRow, head)
                .font(HeaderRow, LT1, true)
                .bold(TotalRow)
                .edges(TotalRow, &[T], Double, DK1)
                .bold(FirstColumn)
                .bold(LastColumn)
                .fill(FirstRowStripe, c.tint(if n == 8 { 0.65 } else { 0.6 }))
                .fill(FirstColumnStripe, c.tint(if n == 8 { 0.65 } else { 0.6 }));
        }
        _ => return None,
    }
    Some(b.out)
}

/// Pivot styles: lines above and below the table, a header with a line under it, bold
/// subheadings, subtotals and grand totals. Light styles tint the header and grand total
/// row (PivotStyleLight16, Excel's default, is accent1); medium and dark ones fill the
/// header with the colour itself.
fn pivot_style(b: &mut Build<'_>, kind: &str, c: Col) {
    let light = c.tint(0.8);
    b.edges(WholeTable, &[T, B], Thin, c)
        .bold(HeaderRow)
        .edges(HeaderRow, &[B], Thin, c)
        .bold(TotalRow)
        .edges(TotalRow, &[T], Thin, c)
        .bold(LastColumn)
        .bold(FirstRowSubheading)
        .bold(FirstSubtotalRow);
    match kind {
        "Light" => {
            b.fill(HeaderRow, light).fill(TotalRow, light);
        }
        _ => {
            b.fill(HeaderRow, c)
                .font(HeaderRow, LT1, true)
                .fill(TotalRow, light);
        }
    }
}
