//! Reading DrawingML paint and text properties of chart elements (`c:spPr`, `c:txPr`,
//! `c:rich`) with the caller's theme, and Office's automatic series colours.

use crate::verifier::xml::El;

use super::model::{Line, TextStyle};
use super::ChartTheme;
use crate::color::Rgba;
use crate::dml_color;

/// Colour and font resolution for one chart.
pub(crate) struct Paint<'t> {
    pub theme: &'t dyn ChartTheme,
}

/// A paint that is set (`Some`), explicitly empty (`Some(None)`, `a:noFill`) or absent.
pub(crate) type Explicit<T> = Option<Option<T>>;

impl Paint<'_> {
    /// A colour element.
    pub fn color(&self, c: &El) -> Option<Rgba> {
        dml_color::resolve(c, &|n| self.theme.scheme_color(n))
    }

    fn scheme(&self, name: &str) -> Rgba {
        self.theme.scheme_color(name).unwrap_or(Rgba::BLACK)
    }

    /// `tx1` with a luminance modulation and offset (Office's chart greys).
    pub fn text_grey(&self, lum_mod: u32, lum_off: u32) -> Rgba {
        let el = El::new("schemeClr")
            .with_attr("val", "tx1")
            .with_child(El::new("lumMod").with_attr("val", &lum_mod.to_string()))
            .with_child(El::new("lumOff").with_attr("val", &lum_off.to_string()));
        dml_color::transform(self.scheme("tx1"), &el)
    }

    /// Office's automatic colour of series (or pie point) number `i`: the six accents, then
    /// the accents darker and lighter in turn (the variations of Office's default chart
    /// colours).
    pub fn auto_color(&self, i: usize) -> Rgba {
        const VARIATIONS: [(u32, u32); 9] = [
            (100_000, 0),
            (60_000, 0),
            (80_000, 20_000),
            (80_000, 0),
            (60_000, 40_000),
            (50_000, 0),
            (70_000, 30_000),
            (70_000, 0),
            (50_000, 50_000),
        ];
        let accent = format!("accent{}", i % 6 + 1);
        let base = self.scheme(&accent);
        let (m, o) = VARIATIONS[(i / 6) % VARIATIONS.len()];
        if m == 100_000 {
            return base;
        }
        let el = El::new("schemeClr")
            .with_attr("val", &accent)
            .with_child(El::new("lumMod").with_attr("val", &m.to_string()))
            .with_child(El::new("lumOff").with_attr("val", &o.to_string()));
        dml_color::transform(base, &el)
    }

    /// The fill of a `c:spPr`: solid (or a gradient's first stop), `a:noFill`, or absent.
    pub fn fill(&self, sp_pr: Option<&El>) -> Explicit<Rgba> {
        let sp = sp_pr?;
        for e in sp.els() {
            match e.local() {
                "noFill" => return Some(None),
                "solidFill" => return Some(e.els().next().and_then(|c| self.color(c))),
                "gradFill" => {
                    let first = e
                        .child("gsLst")
                        .and_then(|l| l.els().next())
                        .and_then(|gs| gs.els().next())
                        .and_then(|c| self.color(c));
                    return Some(first);
                }
                "pattFill" => {
                    return Some(
                        e.child("fgClr")
                            .and_then(|f| f.els().next())
                            .and_then(|c| self.color(c)),
                    )
                }
                _ => {}
            }
        }
        None
    }

    /// The outline of a `c:spPr` (`a:ln`): set, `a:noFill`, or absent. `width` is the default
    /// width in points.
    pub fn line(&self, sp_pr: Option<&El>, width: f32) -> Explicit<Line> {
        let ln = sp_pr?.child("ln")?;
        let w = ln
            .get("w")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| v / 12_700.0)
            .unwrap_or(width);
        let mut color = None;
        for e in ln.els() {
            match e.local() {
                "noFill" => return Some(None),
                "solidFill" => color = e.els().next().and_then(|c| self.color(c)),
                "gradFill" => {
                    color = e
                        .child("gsLst")
                        .and_then(|l| l.els().next())
                        .and_then(|gs| gs.els().next())
                        .and_then(|c| self.color(c))
                }
                _ => {}
            }
        }
        let color = color?;
        let dash = match ln.child("prstDash").and_then(|d| d.get("val")) {
            Some("dash" | "sysDash") => vec![3.0, 1.0],
            Some("dot" | "sysDot") => vec![1.0, 1.0],
            Some("lgDash") => vec![8.0, 3.0],
            Some("dashDot" | "sysDashDot") => vec![3.0, 1.0, 1.0, 1.0],
            _ => Vec::new(),
        };
        Some(Some(Line {
            width: w.max(0.0),
            color,
            dash,
        }))
    }

    /// A text style from `c:txPr` or `c:rich` (the first paragraph's `a:defRPr`, then its
    /// first run's `a:rPr`) over `base`.
    pub fn text(&self, tx: Option<&El>, base: &TextStyle) -> TextStyle {
        let mut s = base.clone();
        let Some(tx) = tx else { return s };
        let p = tx.child("p");
        let props = [
            p.and_then(|p| p.child("pPr"))
                .and_then(|p| p.child("defRPr")),
            p.and_then(|p| p.child("r")).and_then(|r| r.child("rPr")),
        ];
        for pr in props.into_iter().flatten() {
            if let Some(sz) = pr.get("sz").and_then(|v| v.parse::<f32>().ok()) {
                if sz > 0.0 {
                    s.size = sz / 100.0;
                }
            }
            if let Some(b) = pr.get("b") {
                s.bold = matches!(b, "1" | "true");
            }
            if let Some(i) = pr.get("i") {
                s.italic = matches!(i, "1" | "true");
            }
            if let Some(c) = pr
                .child("solidFill")
                .and_then(|f| f.els().next())
                .and_then(|c| self.color(c))
            {
                s.color = c;
            }
            if let Some(face) = pr.child("latin").and_then(|l| l.get("typeface")) {
                if !face.is_empty() {
                    s.family = self.theme.font(face);
                }
            }
        }
        s
    }
}

/// The `val` attribute of child `name`.
pub(crate) fn val<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.child(name)?.get("val")
}

/// A `CT_Boolean` child: absent → `None`; present without `val` → true.
pub(crate) fn flag(e: &El, name: &str) -> Option<bool> {
    let c = e.child(name)?;
    Some(!matches!(c.get("val"), Some("0" | "false")))
}

/// A numeric `val` of child `name`.
pub(crate) fn num(e: &El, name: &str) -> Option<f64> {
    val(e, name)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}
