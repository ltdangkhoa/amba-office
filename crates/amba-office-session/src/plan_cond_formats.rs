//! The conditional formats of a sheet as a person sees and changes them: the rules in the order in which
//! they count, with values and formulas as they are typed by the signs of the person.

use amba_office::numfmt::{read_input, stored_formula, FormatOptions, InputSource, Locale};
use amba_office::xlsx::cf_edit::{CfChange, CfPlace, CfStyle};
use amba_office::xlsx::cf_graphics::{CfColor, CfScale, Cfvo, CfvoKind};
use amba_office::xlsx::cond_format::{CfKind, CfRule};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::style_table::{StyleTable, Underline};
use amba_office::xlsx::view::ViewWorkbook;
use serde::Serialize;

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::plan_sort::sheet_of;
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Areas that one rule covers at most.
pub const MAX_RULE_AREAS: usize = 1_000;

/// One rule of a sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CondRule {
    /// Where it is, to name it in a change of this version of the file.
    pub at: CfPlace,
    /// The areas it covers, in A1 form, separated by spaces.
    pub range: String,
    /// The test. Values and formulas are as a person types them: `1,5`, `text` or `=B1*2`.
    pub kind: CfKind,
    /// The look; `None` when it changes nothing or paints by itself.
    pub style: Option<CfStyle>,
    /// The rules after it do not count where it applies.
    pub stop_if_true: bool,
    /// Whether the view draws it. One that it cannot decide is kept in the file all the same.
    pub shown: bool,
}

/// What is typed into a rule for the stored operand `f`.
pub(crate) fn typed(f: &str, opts: &FormatOptions) -> String {
    let f = f.trim();
    if let Ok(n) = f.parse::<f64>() {
        let sign = opts.locale.numbers().decimal();
        let plain = !f.contains(['e', 'E']) && n.is_finite();
        return match plain {
            true => f.replace('.', &sign.to_string()),
            false => format!("={f}"),
        };
    }
    let text = (f.strip_prefix('"')).and_then(|t| t.strip_suffix('"'));
    if let Some(t) = text.filter(|t| !t.replace("\"\"", "").contains('"')) {
        let t = t.replace("\"\"", "\"");
        // One that would be read as something else when it is typed stays a formula.
        if stored(&t, opts) == f {
            return t;
        }
    }
    format!("={f}")
}

/// The operand to store for what was typed: a formula after `=`, a number, a date, a logical or a text.
pub(crate) fn stored(t: &str, opts: &FormatOptions) -> String {
    let t = t.trim();
    if let Some(f) = t.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
        return stored_formula(f.trim(), opts.locale.numbers());
    }
    if let Some(n) = read_input(t, InputSource::Typed, opts) {
        return n.value.to_string();
    }
    if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
        return t.to_ascii_uppercase();
    }
    format!("\"{}\"", t.replace('"', "\"\""))
}

fn scale_mut(kind: &mut CfKind) -> Option<&mut CfScale> {
    match kind {
        CfKind::ColorScale { scale } | CfKind::DataBar { scale } | CfKind::IconSet { scale } => {
            Some(scale)
        }
        _ => None,
    }
}

/// Gives each value and formula of `kind` to `f`; the second argument says whether it is a formula alone.
fn operands(kind: &mut CfKind, mut f: impl FnMut(&mut String, bool)) {
    match kind {
        CfKind::CellIs { formulas, .. } => formulas.iter_mut().for_each(|v| f(v, false)),
        CfKind::Expression { formula } => f(formula, true),
        _ => {
            for v in scale_mut(kind).into_iter().flat_map(|s| &mut s.cfvos) {
                if !matches!(v.kind, CfvoKind::Min | CfvoKind::Max) {
                    f(&mut v.val, v.kind == CfvoKind::Formula);
                }
            }
        }
    }
}

fn style_of(rule: &CfRule, table: &StyleTable) -> Option<CfStyle> {
    let d = table.dxfs.get(rule.dxf_id? as usize)?;
    let hex = |c: amba_office::color::Rgba| format!("{:06X}", c.0 >> 8);
    Some(CfStyle {
        fill: d.fill.as_ref().and_then(|f| f.color).map(hex),
        font_color: d.font.color.map(hex),
        bold: d.font.bold == Some(true),
        italic: d.font.italic == Some(true),
        underline: d.font.underline.is_some_and(|u| u != Underline::None),
        strike: d.font.strike == Some(true),
    })
}

/// The rules of `sheet` in the order in which they count.
pub fn cond_rules(
    wb: &ViewWorkbook,
    sheet: &str,
    locale: Locale,
) -> Result<Vec<CondRule>, SessionError> {
    let view = sheet_of(wb, sheet)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let opts = table.format_options();
    let mut all = Vec::new();
    for (block, b) in view.conditional_formats().iter().enumerate() {
        for (rule, r) in b.rules.iter().enumerate() {
            let mut kind = r.kind.clone();
            operands(&mut kind, |v, formula| {
                *v = match formula {
                    true => format!("={}", v.trim()),
                    false => typed(v, &opts),
                };
            });
            // A page knows no theme.
            for c in scale_mut(&mut kind).into_iter().flat_map(|s| &mut s.colors) {
                if let Some(rgb) = c.resolve(&table.theme) {
                    *c = CfColor {
                        rgb: Some(rgb),
                        ..CfColor::default()
                    };
                }
            }
            let shown = CondRule {
                at: CfPlace { block, rule },
                range: b.sqref.clone(),
                kind,
                style: style_of(r, &table),
                stop_if_true: r.stop_if_true,
                shown: r.supported,
            };
            all.push((r.priority, shown));
        }
    }
    all.sort_by_key(|(p, _)| *p);
    Ok(all.into_iter().map(|(_, r)| r).collect())
}

/// The areas that were typed (`$A$1:$B$5; D:D`), as a file holds them.
pub(crate) fn range(typed: &str) -> Result<String, SessionError> {
    let wrong = || SessionError::invalid("bad_range", format!("{typed} is no range of cells"));
    let clean = typed.trim().trim_start_matches('=').replace('$', "");
    let parts = clean.split([' ', ',', ';', '\n', '\t']);
    let mut out = Vec::new();
    for p in parts.filter(|p| !p.is_empty()) {
        let (a, b) = p.split_once(':').unwrap_or((p, p));
        let lines = |t: &str| t.chars().all(|c| c.is_ascii_digit());
        let cols = |t: &str| t.chars().all(|c| c.is_ascii_alphabetic());
        let whole = p.contains(':') && !a.is_empty() && !b.is_empty();
        let (a, b) = if whole && lines(a) && lines(b) {
            (format!("A{a}"), format!("XFD{b}"))
        } else if whole && cols(a) && cols(b) {
            (format!("{a}1"), format!("{b}{MAX_ROWS}"))
        } else {
            (a.to_string(), b.to_string())
        };
        let cell = |t: &str| {
            let (col, row) = amba_office::a1::parse_cell_ref(&t.to_ascii_uppercase())?;
            let at = (u32::try_from(row).ok()?, u32::try_from(col).ok()?);
            ((1..=MAX_ROWS).contains(&at.0) && (1..=MAX_COLS).contains(&at.1)).then_some(at)
        };
        let (p, q) = cell(&a).zip(cell(&b)).ok_or_else(wrong)?;
        let area = CellArea {
            first_row: p.0.min(q.0) - 1,
            first_col: p.1.min(q.1) - 1,
            last_row: p.0.max(q.0) - 1,
            last_col: p.1.max(q.1) - 1,
        };
        out.push(area.a1());
    }
    if out.is_empty() || out.len() > MAX_RULE_AREAS {
        return Err(wrong());
    }
    Ok(out.join(" "))
}

/// The operation for `change`, whose values, formulas and ranges are as a person typed them.
pub fn cond_format_op(
    wb: &ViewWorkbook,
    sheet: &str,
    mut change: CfChange,
    locale: Locale,
) -> Result<Op, SessionError> {
    sheet_of(wb, sheet)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let opts = table.format_options();
    let (areas, kind) = match &mut change {
        CfChange::Add { range, rule, .. } => (Some(range), Some(rule)),
        CfChange::Set { range, rule, .. } => (range.as_mut(), rule.as_mut()),
        CfChange::Clear { range } => (range.as_mut(), None),
        _ => (None, None),
    };
    if let Some(areas) = areas {
        *areas = range(areas)?;
    }
    if let Some(kind) = kind {
        let mut empty = false;
        // `50%` is the share 50 here, not the number 0.5.
        for v in scale_mut(kind).into_iter().flat_map(|s| &mut s.cfvos) {
            if matches!(v.kind, CfvoKind::Percent | CfvoKind::Percentile) {
                v.val = v.val.trim().trim_end_matches('%').to_string();
            }
        }
        operands(kind, |v, formula| {
            let bare = v.trim().trim_start_matches('=').trim();
            empty |= bare.is_empty();
            *v = match formula {
                true => stored_formula(bare, opts.locale.numbers()),
                false => stored(v, &opts),
            };
        });
        let text = |v: &Cfvo| v.val.starts_with('"');
        if scale_mut(kind).is_some_and(|s| s.cfvos.iter().any(text)) {
            return Err(SessionError::invalid(
                "no_number",
                "a threshold of the rule is no number",
            ));
        }
        if empty {
            return Err(SessionError::invalid(
                "no_value",
                "a value of the rule is missing",
            ));
        }
    }
    Ok(Op::EditConditionalFormats {
        sheet: sheet.to_string(),
        change,
    })
}

#[cfg(test)]
#[path = "plan_cond_formats_tests.rs"]
mod tests;
