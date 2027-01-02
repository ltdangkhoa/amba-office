//! `styles.xml` → resolved styles.

use std::collections::HashMap;

use crate::verifier::xml::{parse, El};

use super::*;
use crate::color::{indexed, Rgba};
use crate::numfmt::builtin_code;

/// Colour resolution context: theme and (possibly customised) indexed palette.
pub(super) struct Ctx<'a> {
    theme: &'a Theme,
    indexed: Vec<Option<Rgba>>,
}

impl Ctx<'_> {
    /// A `<color>`-like element (`rgb`, `theme`, `indexed`, `auto`, `tint`) → RGBA;
    /// `None` = automatic.
    fn color(&self, el: Option<&El>) -> Option<Rgba> {
        let el = el?;
        if el.get("auto").is_some_and(truthy) {
            return None;
        }
        let base = if let Some(rgb) = el.get("rgb") {
            Rgba::from_hex(rgb)
        } else if let Some(t) = el.get("theme").and_then(|v| v.parse::<u32>().ok()) {
            self.theme.color(t)
        } else if let Some(i) = el.get("indexed").and_then(|v| v.parse::<usize>().ok()) {
            self.indexed.get(i).copied().flatten()
        } else {
            None
        }?;
        let tint = el
            .get("tint")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        Some(base.tinted(tint))
    }
}

fn truthy(v: &str) -> bool {
    v == "1" || v.eq_ignore_ascii_case("true")
}

/// A boolean child such as `<b/>` or `<b val="0"/>`.
fn flag(parent: &El, name: &str) -> Option<bool> {
    parent.child(name).map(|e| e.get("val").is_none_or(truthy))
}

fn val<'a>(parent: &'a El, name: &str) -> Option<&'a str> {
    parent.child(name).and_then(|e| e.get("val"))
}

fn num<T: std::str::FromStr>(e: &El, attr: &str) -> Option<T> {
    e.get(attr).and_then(|v| v.trim().parse().ok())
}

fn underline(v: Option<&str>) -> Underline {
    match v {
        None | Some("single") => Underline::Single,
        Some("double") => Underline::Double,
        Some("singleAccounting") => Underline::SingleAccounting,
        Some("doubleAccounting") => Underline::DoubleAccounting,
        _ => Underline::None,
    }
}

fn font(e: &El, ctx: &Ctx) -> Font {
    let d = Font::default();
    let name = val(e, "name")
        .map(String::from)
        .unwrap_or_else(|| match val(e, "scheme") {
            Some("major") => ctx.theme.major_font.clone(),
            Some("minor") => ctx.theme.minor_font.clone(),
            _ => d.name.clone(),
        });
    Font {
        name,
        size: val(e, "sz").and_then(|v| v.parse().ok()).unwrap_or(d.size),
        bold: flag(e, "b").unwrap_or(false),
        italic: flag(e, "i").unwrap_or(false),
        underline: e
            .child("u")
            .map(|u| underline(u.get("val")))
            .unwrap_or_default(),
        strike: flag(e, "strike").unwrap_or(false),
        color: ctx.color(e.child("color")),
        vert_align: match val(e, "vertAlign") {
            Some("superscript") => VertAlign::Superscript,
            Some("subscript") => VertAlign::Subscript,
            _ => VertAlign::Baseline,
        },
    }
}

fn diff_font(e: &El, ctx: &Ctx) -> DiffFont {
    DiffFont {
        bold: flag(e, "b"),
        italic: flag(e, "i"),
        underline: e.child("u").map(|u| underline(u.get("val"))),
        strike: flag(e, "strike"),
        color: ctx.color(e.child("color")),
    }
}

fn pattern(v: &str) -> Pattern {
    use Pattern::*;
    match v {
        "solid" => Solid,
        "mediumGray" => MediumGray,
        "darkGray" => DarkGray,
        "lightGray" => LightGray,
        "darkHorizontal" => DarkHorizontal,
        "darkVertical" => DarkVertical,
        "darkDown" => DarkDown,
        "darkUp" => DarkUp,
        "darkGrid" => DarkGrid,
        "darkTrellis" => DarkTrellis,
        "lightHorizontal" => LightHorizontal,
        "lightVertical" => LightVertical,
        "lightDown" => LightDown,
        "lightUp" => LightUp,
        "lightGrid" => LightGrid,
        "lightTrellis" => LightTrellis,
        "gray125" => Gray125,
        "gray0625" => Gray0625,
        _ => None,
    }
}

/// A `<fill>`. In a differential format a solid fill's colour is its `bgColor` (and the
/// pattern defaults to solid), which is how Excel writes them.
fn fill(e: &El, ctx: &Ctx, dxf: bool) -> Fill {
    if let Some(g) = e.child("gradientFill") {
        let stops: Vec<Option<Rgba>> = g
            .els()
            .filter(|s| s.local() == "stop")
            .map(|s| ctx.color(s.child("color")))
            .collect();
        let first = stops.first().copied().flatten();
        return Fill {
            pattern: Pattern::Gradient,
            fg: first,
            bg: stops.last().copied().flatten(),
            color: first,
        };
    }
    let Some(p) = e.child("patternFill") else {
        return Fill::default();
    };
    let fg = ctx.color(p.child("fgColor"));
    let bg = ctx.color(p.child("bgColor"));
    let pat = match p.get("patternType") {
        Some(t) => pattern(t),
        None if dxf && (fg.is_some() || bg.is_some()) => Pattern::Solid,
        None => Pattern::None,
    };
    let color = match pat {
        Pattern::None => None,
        Pattern::Solid if dxf => Some(bg.or(fg).unwrap_or(Rgba::BLACK)),
        Pattern::Solid => Some(fg.unwrap_or(Rgba::BLACK)),
        p => Some(
            fg.unwrap_or(Rgba::BLACK)
                .over(bg.unwrap_or(Rgba::WHITE), p.coverage()),
        ),
    };
    Fill {
        pattern: pat,
        fg,
        bg,
        color,
    }
}

fn border_style(v: Option<&str>) -> BorderStyle {
    use BorderStyle::*;
    match v {
        Some("thin") => Thin,
        Some("medium") => Medium,
        Some("dashed") => Dashed,
        Some("dotted") => Dotted,
        Some("thick") => Thick,
        Some("double") => Double,
        Some("hair") => Hair,
        Some("mediumDashed") => MediumDashed,
        Some("dashDot") => DashDot,
        Some("mediumDashDot") => MediumDashDot,
        Some("dashDotDot") => DashDotDot,
        Some("mediumDashDotDot") => MediumDashDotDot,
        Some("slantDashDot") => SlantDashDot,
        _ => None,
    }
}

fn border(e: &El, ctx: &Ctx) -> Border {
    let edge = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| e.child(n))
            .map(|s| Edge {
                style: border_style(s.get("style")),
                color: ctx.color(s.child("color")),
            })
            .unwrap_or_default()
    };
    Border {
        left: edge(&["left", "start"]),
        right: edge(&["right", "end"]),
        top: edge(&["top"]),
        bottom: edge(&["bottom"]),
        diagonal: edge(&["diagonal"]),
        diagonal_up: e.get("diagonalUp").is_some_and(truthy),
        diagonal_down: e.get("diagonalDown").is_some_and(truthy),
    }
}

fn alignment(e: Option<&El>) -> Alignment {
    let Some(a) = e else {
        return Alignment::default();
    };
    Alignment {
        horizontal: match a.get("horizontal") {
            Some("left") => HAlign::Left,
            Some("center") => HAlign::Center,
            Some("right") => HAlign::Right,
            Some("fill") => HAlign::Fill,
            Some("justify") => HAlign::Justify,
            Some("centerContinuous") => HAlign::CenterContinuous,
            Some("distributed") => HAlign::Distributed,
            _ => HAlign::General,
        },
        vertical: match a.get("vertical") {
            Some("top") => VAlign::Top,
            Some("center") => VAlign::Center,
            Some("justify") => VAlign::Justify,
            Some("distributed") => VAlign::Distributed,
            _ => VAlign::Bottom,
        },
        wrap: a.get("wrapText").is_some_and(truthy),
        indent: num(a, "indent").unwrap_or(0),
        rotation: num(a, "textRotation").unwrap_or(0),
        shrink_to_fit: a.get("shrinkToFit").is_some_and(truthy),
    }
}

fn diff(d: &El, ctx: &Ctx, custom: &HashMap<u32, String>, locale: Locale) -> DiffStyle {
    DiffStyle {
        font: d
            .child("font")
            .map(|f| diff_font(f, ctx))
            .unwrap_or_default(),
        fill: d.child("fill").map(|f| fill(f, ctx, true)),
        border: d.child("border").map(|b| border(b, ctx)),
        num_fmt: d.child("numFmt").map(|n| {
            let id = num(n, "numFmtId").unwrap_or(0);
            match n.get("formatCode") {
                Some(c) => NumFmt {
                    id,
                    code: c.to_string(),
                },
                None => num_fmt(id, custom, locale),
            }
        }),
    }
}

/// A `<dxf>` that stands outside of the styles part.
pub(super) fn own_diff(d: &El, theme: &Theme, locale: Locale) -> DiffStyle {
    let ctx = Ctx {
        theme,
        indexed: (0..66).map(indexed).collect(),
    };
    diff(d, &ctx, &HashMap::new(), locale)
}

fn num_fmt(id: u32, custom: &HashMap<u32, String>, locale: Locale) -> NumFmt {
    let code = custom
        .get(&id)
        .cloned()
        .or_else(|| builtin_code(id, locale).map(String::from))
        .unwrap_or_else(|| "General".into());
    NumFmt { id, code }
}

/// The `item` entries of list `name`. An entry wrapped in `mc:AlternateContent` (Hancom
/// Office writes its extended fonts so) counts once, as its `mc:Fallback`, so the indexes
/// cells use stay in step.
fn list<'a>(root: &'a El, name: &str, item: &str) -> Vec<&'a El> {
    let entry = |e: &'a El| match e.local() {
        "AlternateContent" => e
            .child("Fallback")
            .or_else(|| e.child("Choice"))
            .and_then(|c| c.els().find(|x| x.local() == item)),
        l if l == item => Some(e),
        _ => None,
    };
    root.child(name)
        .map(|l| l.els().filter_map(entry).collect())
        .unwrap_or_default()
}

/// What [`parse_styles`] reads from `styles.xml`.
pub(super) struct Parsed {
    pub styles: Vec<CellStyle>,
    pub dxfs: Vec<DiffStyle>,
    pub style_ids: Vec<u32>,
    pub named: Vec<NamedStyle>,
    pub table_styles: Vec<crate::xlsx::table_style::CustomStyle>,
    pub default_table_style: Option<String>,
}

pub(super) fn parse_styles(xml: &[u8], theme: &Theme, locale: Locale) -> Result<Parsed, String> {
    let doc = parse(xml)?;
    let root = &doc.root;
    let mut palette: Vec<Option<Rgba>> = (0..66).map(indexed).collect();
    if let Some(custom) = root.child("colors").and_then(|c| c.child("indexedColors")) {
        for (i, c) in custom.els().filter(|e| e.local() == "rgbColor").enumerate() {
            if i < 64 {
                palette[i] = c.get("rgb").and_then(Rgba::from_hex);
            }
        }
    }
    let ctx = Ctx {
        theme,
        indexed: palette,
    };
    let custom: HashMap<u32, String> = list(root, "numFmts", "numFmt")
        .into_iter()
        .filter_map(|n| Some((num(n, "numFmtId")?, n.get("formatCode")?.to_string())))
        .collect();
    let fonts: Vec<Font> = list(root, "fonts", "font")
        .into_iter()
        .map(|f| font(f, &ctx))
        .collect();
    let fills: Vec<Fill> = list(root, "fills", "fill")
        .into_iter()
        .map(|f| fill(f, &ctx, false))
        .collect();
    let borders: Vec<Border> = list(root, "borders", "border")
        .into_iter()
        .map(|b| border(b, &ctx))
        .collect();
    let style_xfs = list(root, "cellStyleXfs", "xf");
    // The entry's own ids always render; the apply* flags only steer how a change to the
    // cell style propagates (ECMA-376 18.8.45, as Excel, LibreOffice and x2t draw it).
    let pick = |xf: &El, attr: &str| -> u32 { num(xf, attr).unwrap_or(0) };
    let mut styles: Vec<CellStyle> = list(root, "cellXfs", "xf")
        .into_iter()
        .map(|xf| CellStyle {
            font: fonts
                .get(pick(xf, "fontId") as usize)
                .cloned()
                .unwrap_or_default(),
            fill: fills
                .get(pick(xf, "fillId") as usize)
                .cloned()
                .unwrap_or_default(),
            border: borders
                .get(pick(xf, "borderId") as usize)
                .copied()
                .unwrap_or_default(),
            alignment: alignment(xf.child("alignment")),
            num_fmt: num_fmt(pick(xf, "numFmtId"), &custom, locale),
            quote_prefix: xf.get("quotePrefix").is_some_and(truthy),
        })
        .collect();
    let style_ids: Vec<u32> = list(root, "cellXfs", "xf")
        .into_iter()
        .map(|xf| num(xf, "xfId").unwrap_or(0))
        .collect();
    // Named cell styles take every part from their own `cellStyleXfs` entry.
    let named: Vec<NamedStyle> = list(root, "cellStyles", "cellStyle")
        .into_iter()
        .filter_map(|c| {
            let xf_id: u32 = num(c, "xfId")?;
            let xf = style_xfs.get(xf_id as usize)?;
            let part = |a: &str| num::<usize>(xf, a).unwrap_or(0);
            Some(NamedStyle {
                name: c.get("name")?.to_string(),
                xf_id,
                builtin_id: num(c, "builtinId"),
                style: CellStyle {
                    font: fonts.get(part("fontId")).cloned().unwrap_or_default(),
                    fill: fills.get(part("fillId")).cloned().unwrap_or_default(),
                    border: borders.get(part("borderId")).copied().unwrap_or_default(),
                    alignment: alignment(xf.child("alignment")),
                    num_fmt: num_fmt(part("numFmtId") as u32, &custom, locale),
                    quote_prefix: false,
                },
            })
        })
        .collect();
    if styles.is_empty() {
        styles.push(CellStyle {
            font: fonts.first().cloned().unwrap_or_default(),
            ..Default::default()
        });
    }
    let dxfs = list(root, "dxfs", "dxf")
        .into_iter()
        .map(|d| diff(d, &ctx, &custom, locale))
        .collect();
    let (table_styles, default_table_style) = crate::xlsx::table_style::parse_custom_styles(root);
    Ok(Parsed {
        styles,
        dxfs,
        style_ids,
        named,
        table_styles,
        default_table_style,
    })
}
