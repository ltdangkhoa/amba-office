//! Format commands of an Excel-like format bar (TASK-861), built on the op batch so an agent
//! and the owner's viewer write formats the same way:
//!
//! - border presets as per-side `set_format` ops (`border_edges` keeps the sides a preset
//!   does not draw, as Excel's border menu does);
//! - number format presets, Vietnamese accounting style included (`#,##0;(#,##0);"-"`:
//!   negatives in parentheses and a dash for zero, as BCTC templates write them), decimal
//!   steps and the thousands separator, all on the format code;
//! - Excel's built-in cell styles (Normal, Title, Heading 1/2, Total, Good, Bad, Neutral),
//!   used from the workbook's `cellStyles` when it defines them and added to it on first use;
//! - the format readout of one cell ([`cell_format`]) for the bar's state.
//!
//! Areas are 0-based ([`CellRange`]); ops use A1 like every op.

use serde::{Deserialize, Serialize};

use super::ops::{Op, StyleSpec};
use super::paint::format_value;
use super::style_table::{BorderStyle, CellStyle, HAlign, StyleTable, Underline, VAlign};
use super::styles::{BorderEdges, BorderLine};
use super::view::{CellRange, ViewWorkbook};
use super::EResult;
use crate::color::Rgba;
use crate::numfmt::{Locale, NumFormat, Value};

/// A border button of the format bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BorderPreset {
    /// Every line of every cell.
    All,
    /// The area's outline.
    Outside,
    /// The area's outline, thick.
    ThickOutside,
    /// No lines at all.
    None,
    /// The area's top line.
    Top,
    /// The area's bottom line.
    Bottom,
    /// The area's left line.
    Left,
    /// The area's right line.
    Right,
}

fn line(style: &str, color: Option<&str>) -> Option<BorderLine> {
    Some(BorderLine {
        style: style.into(),
        color: color.map(String::from),
    })
}

fn edges_op(sheet: &str, area: CellRange, edges: BorderEdges) -> Op {
    Op::SetFormat {
        sheet: sheet.into(),
        range: area.to_a1(),
        style: Some(StyleSpec {
            border_edges: Some(edges),
            ..Default::default()
        }),
        style_from: None,
    }
}

/// The `set_format` ops drawing `preset` on `area` (`color`: hex `RRGGBB`, `None` automatic).
pub fn border_ops(
    sheet: &str,
    area: CellRange,
    preset: BorderPreset,
    color: Option<&str>,
) -> Vec<Op> {
    let style = if preset == BorderPreset::ThickOutside {
        "medium"
    } else {
        "thin"
    };
    let l = || line(style, color);
    let row = |r: u32| CellRange {
        first_row: r,
        last_row: r,
        ..area
    };
    let col = |c: u32| CellRange {
        first_col: c,
        last_col: c,
        ..area
    };
    let top = || {
        edges_op(
            sheet,
            row(area.first_row),
            BorderEdges {
                top: Some(l()),
                ..Default::default()
            },
        )
    };
    let bottom = || {
        edges_op(
            sheet,
            row(area.last_row),
            BorderEdges {
                bottom: Some(l()),
                ..Default::default()
            },
        )
    };
    let left = || {
        edges_op(
            sheet,
            col(area.first_col),
            BorderEdges {
                left: Some(l()),
                ..Default::default()
            },
        )
    };
    let right = || {
        edges_op(
            sheet,
            col(area.last_col),
            BorderEdges {
                right: Some(l()),
                ..Default::default()
            },
        )
    };
    match preset {
        BorderPreset::All => vec![edges_op(
            sheet,
            area,
            BorderEdges {
                left: Some(l()),
                right: Some(l()),
                top: Some(l()),
                bottom: Some(l()),
            },
        )],
        BorderPreset::None => vec![edges_op(
            sheet,
            area,
            BorderEdges {
                left: Some(None),
                right: Some(None),
                top: Some(None),
                bottom: Some(None),
            },
        )],
        BorderPreset::Outside | BorderPreset::ThickOutside => {
            vec![top(), bottom(), left(), right()]
        }
        BorderPreset::Top => vec![top()],
        BorderPreset::Bottom => vec![bottom()],
        BorderPreset::Left => vec![left()],
        BorderPreset::Right => vec![right()],
    }
}

/// A number format button of the format bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberPreset {
    /// `General`.
    General,
    /// `#,##0.00`.
    Number,
    /// Whole amounts, Vietnamese accounting style: `#,##0;(#,##0);"-"`.
    Accounting,
    /// Two decimals, Vietnamese accounting style: `#,##0.00;(#,##0.00);"-"`.
    Accounting2,
    /// `0%`.
    Percent,
    /// `dd/mm/yyyy`.
    Date,
    /// Text (`@`).
    Text,
}

/// The format code of `preset`.
pub fn number_code(preset: NumberPreset) -> &'static str {
    match preset {
        NumberPreset::General => "General",
        NumberPreset::Number => "#,##0.00",
        NumberPreset::Accounting => r#"#,##0;(#,##0);"-""#,
        NumberPreset::Accounting2 => r#"#,##0.00;(#,##0.00);"-""#,
        NumberPreset::Percent => "0%",
        NumberPreset::Date => "dd/mm/yyyy",
        NumberPreset::Text => "@",
    }
}

/// Which preset a format code is (`custom` for anything else), for the bar's readout.
pub fn number_kind(code: &str) -> &'static str {
    let plain = unquoted(code);
    if code.eq_ignore_ascii_case("general") {
        "general"
    } else if code == "@" {
        "text"
    } else if NumFormat::parse(code).is_date_time() {
        "date"
    } else if plain.contains('%') {
        "percent"
    } else if plain.contains(';') && plain.contains('(') {
        "accounting"
    } else if plain.contains('0') || plain.contains('#') {
        "number"
    } else {
        "custom"
    }
}

/// `code` without quoted text, `[...]` brackets and escaped characters.
fn unquoted(code: &str) -> String {
    let mut out = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '[' => {
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            c => out.push(c),
        }
    }
    out
}

/// Byte ranges of `section` that are format characters (outside quotes, brackets, escapes).
fn live_spans(section: &str) -> Vec<(usize, char)> {
    let mut out = vec![];
    let mut it = section.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => {
                for (_, d) in it.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '[' => {
                for (_, d) in it.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                it.next();
            }
            c => out.push((i, c)),
        }
    }
    out
}

/// Splits a code into its `;` sections (quotes and brackets respected).
fn sections(code: &str) -> Vec<&str> {
    let mut cuts = vec![];
    for (i, c) in live_spans(code) {
        if c == ';' {
            cuts.push(i);
        }
    }
    let mut out = vec![];
    let mut start = 0;
    for cut in cuts {
        out.push(&code[start..cut]);
        start = cut + 1;
    }
    out.push(&code[start..]);
    out
}

/// One section with `delta` decimals more (or fewer); a section without digit placeholders
/// (text, a date) is left alone.
fn step_section(section: &str, delta: i32) -> String {
    let live = live_spans(section);
    let digits: Vec<usize> = live
        .iter()
        .filter(|(_, c)| matches!(c, '0' | '#' | '?'))
        .map(|(i, _)| *i)
        .collect();
    let Some(&last) = digits.last() else {
        return section.to_string();
    };
    let dot = live.iter().find(|(_, c)| *c == '.').map(|(i, _)| *i);
    let mut s = section.to_string();
    match (dot, delta > 0) {
        (Some(_), true) => s.insert(last + 1, '0'),
        (None, true) => s.insert_str(last + 1, ".0"),
        (Some(d), false) if last > d => {
            s.remove(last);
            if last == d + 1 {
                s.remove(d);
            }
        }
        _ => {}
    }
    s
}

/// `code` with one decimal more (`delta` > 0) or one fewer; `General` becomes `0.0` / `0`.
pub fn step_decimals(code: &str, delta: i32) -> String {
    if code.eq_ignore_ascii_case("general") {
        return if delta > 0 { "0.0".into() } else { "0".into() };
    }
    if code == "@" || NumFormat::parse(code).is_date_time() {
        return code.to_string();
    }
    sections(code)
        .iter()
        .map(|s| step_section(s, delta))
        .collect::<Vec<_>>()
        .join(";")
}

/// `code` with the thousands separator (`#,##0` grouping), keeping its decimals; `General`,
/// text and dates become `#,##0`.
pub fn with_thousands(code: &str) -> String {
    let plain = unquoted(code);
    if code.eq_ignore_ascii_case("general") || code == "@" || NumFormat::parse(code).is_date_time()
    {
        return "#,##0".into();
    }
    if plain.contains(',') {
        return code.to_string();
    }
    let decimals = plain
        .split(';')
        .next()
        .and_then(|s| s.split_once('.'))
        .map_or(0, |(_, d)| d.chars().filter(|c| *c == '0').count());
    let base = if decimals > 0 {
        format!("#,##0.{}", "0".repeat(decimals))
    } else {
        "#,##0".into()
    };
    if plain.contains('%') {
        return format!("{base}%");
    }
    base
}

/// Excel's built-in cell styles of the format bar, with their `builtinId`.
pub const BUILTIN_STYLES: &[(&str, u32)] = &[
    ("Normal", 0),
    ("Title", 15),
    ("Heading 1", 16),
    ("Heading 2", 17),
    ("Total", 25),
    ("Good", 26),
    ("Bad", 27),
    ("Neutral", 28),
];

/// The format of a built-in cell style (Excel 2013+ defaults) for a workbook that does not
/// define it; `Normal` is the default format.
pub fn builtin_style(name: &str) -> Option<StyleSpec> {
    let thick = |c: &str| line("thick", Some(c));
    let base = StyleSpec {
        replace: true,
        ..Default::default()
    };
    let spec = match name.trim().to_ascii_lowercase().as_str() {
        "normal" => base,
        "title" => StyleSpec {
            size: Some(18.0),
            font_color: Some("44546A".into()),
            font: Some("Calibri Light".into()),
            ..base
        },
        "heading 1" => StyleSpec {
            bold: Some(true),
            size: Some(15.0),
            font_color: Some("44546A".into()),
            border_edges: Some(BorderEdges {
                bottom: Some(thick("4472C4")),
                ..Default::default()
            }),
            ..base
        },
        "heading 2" => StyleSpec {
            bold: Some(true),
            size: Some(13.0),
            font_color: Some("44546A".into()),
            border_edges: Some(BorderEdges {
                bottom: Some(thick("A2B8E1")),
                ..Default::default()
            }),
            ..base
        },
        "total" => StyleSpec {
            bold: Some(true),
            border_edges: Some(BorderEdges {
                top: Some(line("thin", Some("4472C4"))),
                bottom: Some(line("double", Some("4472C4"))),
                ..Default::default()
            }),
            ..base
        },
        "good" => StyleSpec {
            fill: Some("C6EFCE".into()),
            font_color: Some("006100".into()),
            ..base
        },
        "bad" => StyleSpec {
            fill: Some("FFC7CE".into()),
            font_color: Some("9C0006".into()),
            ..base
        },
        "neutral" => StyleSpec {
            fill: Some("FFEB9C".into()),
            font_color: Some("9C5700".into()),
            ..base
        },
        _ => return None,
    };
    Some(spec)
}

/// One entry of the cell style picker: its name and a preview of its look.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleChoice {
    /// The name to apply (the workbook's own name when it defines the style).
    pub name: String,
    /// One of Excel's built-in styles.
    pub builtin: bool,
    /// Preview: bold text.
    pub bold: bool,
    /// Preview: font size in points.
    pub size: f64,
    /// Preview: text colour `RRGGBB` (`None` automatic).
    pub font_color: Option<String>,
    /// Preview: fill colour `RRGGBB`.
    pub fill: Option<String>,
    /// Preview: a bottom line.
    pub underlined: bool,
}

fn hex(c: Option<Rgba>) -> Option<String> {
    c.map(|c| format!("{:06X}", c.0 >> 8))
}

fn spec_hex(c: &Option<String>) -> Option<String> {
    c.as_ref()
        .map(|s| s.trim_start_matches('#').to_ascii_uppercase())
}

/// The picker's styles: the built-in ones (the workbook's version when it has one), then up
/// to 20 custom styles of the workbook.
pub fn style_choices(table: &StyleTable) -> Vec<StyleChoice> {
    let of_style = |name: &str, builtin: bool, s: &CellStyle| StyleChoice {
        name: name.into(),
        builtin,
        bold: s.font.bold,
        size: s.font.size,
        font_color: hex(s.font.color),
        fill: hex(s.fill.color),
        underlined: s.border.bottom.style != BorderStyle::None,
    };
    let mut out = vec![];
    for (name, id) in BUILTIN_STYLES {
        let own = table
            .named
            .iter()
            .find(|n| n.builtin_id == Some(*id) || n.name.eq_ignore_ascii_case(name));
        match (own, builtin_style(name)) {
            (Some(n), _) => out.push(of_style(&n.name, true, &n.style)),
            (None, Some(spec)) => out.push(StyleChoice {
                name: (*name).into(),
                builtin: true,
                bold: spec.bold.unwrap_or(false),
                size: spec.size.unwrap_or(11.0),
                font_color: spec_hex(&spec.font_color),
                fill: spec_hex(&spec.fill),
                underlined: spec
                    .border_edges
                    .as_ref()
                    .is_some_and(|e| matches!(e.bottom, Some(Some(_)))),
            }),
            (None, None) => {}
        }
    }
    let custom: Vec<StyleChoice> = table
        .named
        .iter()
        .filter(|n| n.builtin_id.is_none() && !out.iter().any(|c| c.name == n.name))
        .take(20)
        .map(|n| of_style(&n.name, false, &n.style))
        .collect();
    out.extend(custom);
    out
}

/// The format of one cell as the format bar shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellFormat {
    /// Font family.
    pub font_name: String,
    /// Font size in points.
    pub font_size: f64,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Any underline.
    pub underline: bool,
    /// Strikethrough.
    pub strike: bool,
    /// `RRGGBB`, `None` automatic.
    pub font_color: Option<String>,
    /// `RRGGBB`, `None` no fill.
    pub fill: Option<String>,
    /// Horizontal alignment.
    pub h_align: HAlign,
    /// Vertical alignment.
    pub v_align: VAlign,
    /// Text wraps.
    pub wrap: bool,
    /// The number format code.
    pub num_format: String,
    /// [`number_kind`] of the code.
    pub number_kind: &'static str,
    /// The merged range holding the cell.
    pub merged: Option<CellRange>,
    /// The cell's named style (`xfId`), when not `Normal`.
    pub cell_style: Option<String>,
    /// The cell style picker's entries.
    pub styles: Vec<StyleChoice>,
}

/// What a number format code makes of a cell, for the "other formats" dialog's live preview.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NumberPreview {
    /// The text the cell would show.
    pub text: String,
    /// The cell holds no value, so a sample number was formatted instead.
    pub sample: bool,
}

/// The number the preview formats when the cell is empty.
const PREVIEW_SAMPLE: f64 = 1234567.891;

/// The text of the cell (`row`, `col`, 0-based) of `sheet` formatted with `code`, in the
/// workbook's date system and `locale`; an empty cell shows a sample number (1,234,567.891) instead.
pub fn preview_number_format(
    wb: &ViewWorkbook,
    sheet: &str,
    row: u32,
    col: u32,
    code: &str,
    locale: Locale,
) -> EResult<NumberPreview> {
    let s = wb.sheet(sheet)?;
    let opts = wb.style_table(locale)?.format_options();
    let cell = s.cell(row, col);
    let value = cell
        .as_ref()
        .map_or(Value::Empty, |c| format_value(c.value));
    let sample = matches!(value, Value::Empty);
    let value = if sample {
        Value::Number(PREVIEW_SAMPLE)
    } else {
        value
    };
    Ok(NumberPreview {
        text: NumFormat::parse(code).format(value, &opts).text,
        sample,
    })
}

/// The format of the cell (`row`, `col`, 0-based) of `sheet`: its own style, else its row's,
/// else its column's.
pub fn cell_format(
    wb: &ViewWorkbook,
    sheet: &str,
    row: u32,
    col: u32,
    locale: Locale,
) -> EResult<CellFormat> {
    let s = wb.sheet(sheet)?;
    let table = wb.style_table(locale)?;
    let xf = s
        .cell(row, col)
        .map(|c| c.style)
        .or_else(|| {
            s.row_metas()
                .iter()
                .find(|(r, _)| *r == row)
                .and_then(|(_, m)| m.style)
        })
        .or_else(|| {
            s.col_spans()
                .iter()
                .find(|c| c.min <= col && col <= c.max)
                .and_then(|c| c.style)
        })
        .unwrap_or(0);
    let st = table.style(xf);
    let style_id = table.style_ids.get(xf as usize).copied().unwrap_or(0);
    let cell_style = table
        .named
        .iter()
        .find(|n| n.xf_id == style_id && n.builtin_id != Some(0))
        .filter(|_| style_id != 0)
        .map(|n| n.name.clone());
    Ok(CellFormat {
        font_name: st.font.name.clone(),
        font_size: st.font.size,
        bold: st.font.bold,
        italic: st.font.italic,
        underline: st.font.underline != Underline::None,
        strike: st.font.strike,
        font_color: hex(st.font.color),
        fill: hex(st.fill.color),
        h_align: st.alignment.horizontal,
        v_align: st.alignment.vertical,
        wrap: st.alignment.wrap,
        num_format: st.num_fmt.code.clone(),
        number_kind: number_kind(&st.num_fmt.code),
        merged: s.merges().iter().find(|m| m.contains(row, col)).copied(),
        cell_style,
        styles: style_choices(&table),
    })
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
