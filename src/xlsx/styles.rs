//! Cell formats: existing `cellXfs` / fonts / fills / number formats are reused; a derived
//! entry is appended only when no identical one exists. Existing entries are never modified.

use crate::verifier::xml::{El, Node};

use super::format::{builtin_style, BUILTIN_STYLES};
use super::{fmt_num, insert_ordered, EResult, Workbook};

const STYLES: &str = "xl/styles.xml";

/// Requested format change, applied on top of a cell's current format.
#[derive(Clone, Debug, Default, PartialEq)]
/// Every field is optional: `None` keeps that property of the base format.
pub struct StyleChange {
    /// Turn bold on (`true`) or off (`false`).
    pub bold: Option<bool>,
    /// Turn italic on (`true`) or off (`false`).
    pub italic: Option<bool>,
    /// Font size in points.
    pub size: Option<f64>,
    /// Font colour, hex `RRGGBB` / `#RRGGBB` / `AARRGGBB` (see [`argb`]).
    pub font_color: Option<String>,
    /// Solid fill colour, same hex forms as `font_color`.
    pub fill: Option<String>,
    /// Number format code (`#,##0.00`); built-in codes reuse their built-in id.
    pub num_format: Option<String>,
    /// Horizontal alignment: `left`, `center`, `right`, `general`, `justify`, `fill`,
    /// `centerContinuous` or `distributed`; anything else is an error.
    pub h_align: Option<String>,
    /// Turn text wrapping on or off.
    pub wrap: Option<bool>,
    /// Single underline on (`true`) or off (`false`).
    pub underline: Option<bool>,
    /// Font name (`Times New Roman`).
    pub font_name: Option<String>,
    /// Vertical alignment: `top`, `center`, `bottom`, `justify` or `distributed`.
    pub v_align: Option<String>,
    /// The cell's four border lines; replaces its border entirely when set.
    pub borders: Option<CellBorders>,
    /// Strikethrough on (`true`) or off (`false`).
    pub strike: Option<bool>,
    /// Per-side border edits on top of the cell's border (after `borders`): a side set to a
    /// line draws it, a side set to `None` removes its line, an absent side is kept.
    pub border_edges: Option<BorderEdges>,
    /// A cell style of the workbook (`cellStyles` name, e.g. `Good`): the format starts from
    /// that style (linked through `xfId`, as Excel's cell style gallery does).
    pub cell_style: Option<String>,
    /// Start from the workbook's default format (`cellXfs` 0) instead of the cell's own, so
    /// the result is exactly this change: a paste replaces the format, as in Excel.
    pub from_default: bool,
}

/// The four border lines of a cell; `None` is no line on that side.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct CellBorders {
    /// Left line.
    #[serde(default)]
    pub left: Option<BorderLine>,
    /// Right line.
    #[serde(default)]
    pub right: Option<BorderLine>,
    /// Top line.
    #[serde(default)]
    pub top: Option<BorderLine>,
    /// Bottom line.
    #[serde(default)]
    pub bottom: Option<BorderLine>,
}

/// One border line.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct BorderLine {
    /// Excel line style: `thin`, `medium`, `thick`, `dashed`, `dotted`, `double`, `hair`, …
    pub style: String,
    /// Line colour, hex `RRGGBB`; `None` is automatic (black).
    #[serde(default)]
    pub color: Option<String>,
}

/// Per-side border edits: `Some(Some(line))` draws the side, `Some(None)` removes its line,
/// `None` keeps it. JSON: `{"bottom": {"style": "thin"}, "top": null}` or the short form
/// `{"bottom": "thin", "top": "none"}`.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct BorderEdges {
    /// Left side.
    #[serde(default, deserialize_with = "edge")]
    pub left: Option<Option<BorderLine>>,
    /// Right side.
    #[serde(default, deserialize_with = "edge")]
    pub right: Option<Option<BorderLine>>,
    /// Top side.
    #[serde(default, deserialize_with = "edge")]
    pub top: Option<Option<BorderLine>>,
    /// Bottom side.
    #[serde(default, deserialize_with = "edge")]
    pub bottom: Option<Option<BorderLine>>,
}

fn edge<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<BorderLine>>, D::Error> {
    // A side is a line object or just its style (`"thin"`); `null`, `"none"` or
    // `{"style": "none"}` removes it (strings keep strict tool schemas small).
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Side {
        Style(String),
        Line(BorderLine),
    }
    <Option<Side> as serde::Deserialize>::deserialize(d).map(|side| {
        let line = side.map(|s| match s {
            Side::Style(style) => BorderLine { style, color: None },
            Side::Line(l) => l,
        });
        Some(line.filter(|l| !l.style.trim().eq_ignore_ascii_case("none")))
    })
}

/// Element order inside `<border>`.
const BORDER_ORDER: &[&str] = &[
    "start",
    "end",
    "left",
    "right",
    "top",
    "bottom",
    "diagonal",
    "vertical",
    "horizontal",
];

const BORDER_STYLES: &[&str] = &[
    "thin",
    "medium",
    "thick",
    "dashed",
    "dotted",
    "double",
    "hair",
    "mediumDashed",
    "dashDot",
    "mediumDashDot",
    "dashDotDot",
    "mediumDashDotDot",
    "slantDashDot",
];

/// One side element (`<left style=…><color/></left>`, or an empty `<left/>`).
fn side_el(name: &str, line: Option<&BorderLine>) -> EResult<El> {
    let mut side = El::new(name);
    if let Some(l) = line {
        if !BORDER_STYLES.contains(&l.style.as_str()) {
            return Err(format!("bad border style '{}'", l.style));
        }
        side.set("style", &l.style);
        side.children.push(Node::El(match &l.color {
            Some(c) => El::new("color").with_attr("rgb", &argb(c)?),
            None => El::new("color").with_attr("auto", "1"),
        }));
    }
    Ok(side)
}

/// The `<border>` element of `b`.
fn border_el(b: &CellBorders) -> EResult<El> {
    let mut el = El::new("border");
    for (name, line) in [
        ("left", &b.left),
        ("right", &b.right),
        ("top", &b.top),
        ("bottom", &b.bottom),
    ] {
        el.children.push(Node::El(side_el(name, line.as_ref())?));
    }
    el.children.push(Node::El(El::new("diagonal")));
    Ok(el)
}

/// `border` with the sides of `edges` replaced.
fn edit_border(mut border: El, edges: &BorderEdges) -> EResult<El> {
    for (name, edit) in [
        ("left", &edges.left),
        ("right", &edges.right),
        ("top", &edges.top),
        ("bottom", &edges.bottom),
    ] {
        let Some(line) = edit else { continue };
        border
            .children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == name));
        let pos = BORDER_ORDER.iter().position(|x| *x == name).unwrap_or(0);
        insert_ordered(
            &mut border,
            side_el(name, line.as_ref())?,
            &BORDER_ORDER[pos + 1..],
        );
    }
    Ok(border)
}

/// The `cellStyleXfs` index of the workbook's cell style `name` (`cellStyles`), if any; a
/// built-in name also finds the workbook's entry with its `builtinId`.
pub(crate) fn cell_style_xf(root: &El, name: &str) -> Option<usize> {
    let id = builtin_id(name).map(|id| id.to_string());
    root.child("cellStyles")
        .and_then(|s| {
            s.els()
                .find(|e| {
                    e.get("name")
                        .is_some_and(|n| n.eq_ignore_ascii_case(name.trim()))
                })
                .or_else(|| {
                    let id = id.as_deref()?;
                    s.els().find(|e| e.get("builtinId") == Some(id))
                })
        })
        .and_then(|e| e.get("xfId"))
        .and_then(|v| v.parse::<usize>().ok())
}

/// Excel's built-in cell style `name` (case-insensitive): its canonical name and `builtinId`.
fn builtin_entry(name: &str) -> Option<(&'static str, u32)> {
    BUILTIN_STYLES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
        .copied()
}

fn builtin_id(name: &str) -> Option<u32> {
    builtin_entry(name).map(|(_, id)| id)
}

/// Adds Excel's built-in cell style `name` to a workbook that does not define it, as Excel
/// does on first use: a `cellStyleXfs` entry with the style's font, fill and border (the
/// groups it leaves out flagged `apply*="0"`), and `<cellStyle name xfId builtinId>` pointing
/// at it. Returns the `cellStyleXfs` index, `None` for a name that is not built in.
fn define_builtin_style(root: &mut El, name: &str) -> EResult<Option<usize>> {
    let Some((canonical, id)) = builtin_entry(name) else {
        return Ok(None);
    };
    let Some(spec) = builtin_style(canonical) else {
        return Ok(None);
    };
    if root.child("cellStyleXfs").is_none() {
        let normal = El::new("xf")
            .with_attr("numFmtId", "0")
            .with_attr("fontId", "0")
            .with_attr("fillId", "0")
            .with_attr("borderId", "0");
        insert_ordered(
            root,
            El::new("cellStyleXfs")
                .with_attr("count", "1")
                .with_child(normal),
            &[
                "cellXfs",
                "cellStyles",
                "dxfs",
                "tableStyles",
                "colors",
                "extLst",
            ],
        );
    }
    let xf_id = if id == 0 {
        0
    } else {
        let mut change = spec.change();
        change.from_default = false;
        change.cell_style = None;
        let base = root
            .child("cellStyleXfs")
            .and_then(|x| x.els().next())
            .cloned()
            .unwrap_or_else(|| El::new("xf"));
        let mut xf = El::new("xf");
        for a in ["numFmtId", "fontId", "fillId", "borderId"] {
            xf.set(a, base.get(a).unwrap_or("0"));
        }
        apply_change(root, &mut xf, &change)?;
        // A style entry carries a group unless flagged `0`; drop the cell-side `apply*="1"`.
        xf.attrs.retain(|(k, _)| !k.starts_with("apply"));
        let has_border = change.borders.is_some() || change.border_edges.is_some();
        for (flag, carried) in [
            ("applyNumberFormat", change.num_format.is_some()),
            ("applyFill", change.fill.is_some()),
            ("applyBorder", has_border),
            ("applyAlignment", false),
            ("applyProtection", false),
        ] {
            if !carried {
                xf.set(flag, "0");
            }
        }
        let xfs = root.child_mut("cellStyleXfs").expect("cellStyleXfs");
        xfs.children.push(Node::El(xf));
        set_count(xfs);
        xfs.els().count() - 1
    };
    if root.child("cellStyles").is_none() {
        insert_ordered(
            root,
            El::new("cellStyles"),
            &["dxfs", "tableStyles", "colors", "extLst"],
        );
    }
    let styles = root.child_mut("cellStyles").expect("cellStyles");
    styles.children.push(Node::El(
        El::new("cellStyle")
            .with_attr("name", canonical)
            .with_attr("xfId", &xf_id.to_string())
            .with_attr("builtinId", &id.to_string()),
    ));
    set_count(styles);
    Ok(Some(xf_id))
}

/// A `cellXfs` entry starting from the workbook's cell style `name` (`cellStyleXfs[xfId]`);
/// a built-in style the workbook lacks is added first ([`define_builtin_style`]).
fn xf_of_cell_style(root: &mut El, name: &str) -> EResult<El> {
    let xf_id = match cell_style_xf(root, name) {
        Some(i) => i,
        None => define_builtin_style(root, name)?
            .ok_or_else(|| format!("no cell style named '{name}'"))?,
    };
    let style = root
        .child("cellStyleXfs")
        .and_then(|x| x.els().nth(xf_id))
        .ok_or_else(|| format!("cell style '{name}' has no format"))?;
    let mut xf = El::new("xf");
    for a in ["numFmtId", "fontId", "fillId", "borderId"] {
        xf.set(a, style.get(a).unwrap_or("0"));
    }
    xf.set("xfId", &xf_id.to_string());
    if let Some(al) = style.child("alignment") {
        xf.children.push(Node::El(al.clone()));
        xf.set("applyAlignment", "1");
    }
    Ok(xf)
}

impl StyleChange {
    /// `true` when no field is set (applying it changes nothing).
    pub fn is_empty(&self) -> bool {
        *self == StyleChange::default()
    }
}

/// Excel's built-in number formats that need no `<numFmt>` entry.
const BUILTIN_NUMFMTS: &[(u32, &str)] = &[
    (0, "General"),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (14, "mm-dd-yy"),
    (49, "@"),
];

/// `FF`-prefixed ARGB from `RRGGBB` / `#RRGGBB` / `AARRGGBB`.
pub fn argb(color: &str) -> EResult<String> {
    let c = color.trim().trim_start_matches('#').to_ascii_uppercase();
    if !c.chars().all(|x| x.is_ascii_hexdigit()) || !(c.len() == 6 || c.len() == 8) {
        return Err(format!("bad colour '{color}' (use RRGGBB hex)"));
    }
    Ok(if c.len() == 6 { format!("FF{c}") } else { c })
}

pub(crate) fn key(e: &El) -> String {
    format!("{:?}{:?}", e.attrs, e.children)
}

fn set_count(list: &mut El) {
    let n = list.els().count();
    list.set("count", &n.to_string());
}

/// Index of an identical element in `list`, or append it.
fn find_or_append(list: &mut El, el: El) -> usize {
    let k = key(&el);
    if let Some(i) = list.els().position(|e| key(e) == k) {
        return i;
    }
    list.children.push(Node::El(el));
    set_count(list);
    list.els().count() - 1
}

impl Workbook {
    /// Whether `cellXfs` has an entry `index` (0 always exists, styled or not).
    pub fn check_style_index(&mut self, index: u32) -> EResult<()> {
        if index == 0 {
            return Ok(());
        }
        let d = self.doc(STYLES)?;
        let n = d.root.child("cellXfs").map_or(0, |x| x.els().count());
        if (index as usize) < n {
            Ok(())
        } else {
            Err(format!("no cell format #{index}"))
        }
    }

    /// A `cellXfs` index equal to `base` with `change` applied (reused when it exists).
    pub fn derive_style(&mut self, base: u32, change: &StyleChange) -> EResult<u32> {
        if change.is_empty() {
            return Ok(base);
        }
        let d = self.doc(STYLES)?;
        let root = &mut d.root;
        let xf_base = root
            .child("cellXfs")
            .and_then(|x| x.els().nth(base as usize))
            .cloned()
            .ok_or_else(|| format!("no cell format #{base}"))?;
        let mut xf = match &change.cell_style {
            Some(name) => xf_of_cell_style(root, name)?,
            None => xf_base.clone(),
        };
        apply_change(root, &mut xf, change)?;
        if key(&xf) == key(&xf_base) {
            return Ok(base);
        }
        let xfs = root
            .child_mut("cellXfs")
            .ok_or("styles.xml has no cellXfs")?;
        let id = find_or_append(xfs, xf);
        self.touch(STYLES);
        Ok(id as u32)
    }

    /// Number format code of a `cellXfs` index.
    pub fn num_format_of(&mut self, xf: u32) -> EResult<String> {
        let d = self.doc(STYLES)?;
        let id: u32 = d
            .root
            .child("cellXfs")
            .and_then(|x| x.els().nth(xf as usize))
            .and_then(|x| x.get("numFmtId"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        self.num_format_code(id)
    }

    /// Number format code of a `numFmtId` (built-in or from `numFmts`).
    pub fn num_format_code(&mut self, id: u32) -> EResult<String> {
        if let Some((_, c)) = BUILTIN_NUMFMTS.iter().find(|(i, _)| *i == id) {
            return Ok(c.to_string());
        }
        let d = self.doc(STYLES)?;
        Ok(d.root
            .child("numFmts")
            .and_then(|n| {
                n.els()
                    .find(|e| e.get("numFmtId") == Some(id.to_string().as_str()))
            })
            .and_then(|e| e.get("formatCode"))
            .map(String::from)
            .unwrap_or_else(|| format!("builtin #{id}")))
    }

    /// Appends a differential format (conditional formatting) and returns its index.
    pub(crate) fn add_dxf(
        &mut self,
        fill: Option<&str>,
        font_color: Option<&str>,
        bold: bool,
    ) -> EResult<usize> {
        let mut dxf = El::new("dxf");
        if font_color.is_some() || bold {
            let mut f = El::new("font");
            if bold {
                f.children.push(Node::El(El::new("b")));
            }
            if let Some(c) = font_color {
                f.children
                    .push(Node::El(El::new("color").with_attr("rgb", &argb(c)?)));
            }
            dxf.children.push(Node::El(f));
        }
        if let Some(c) = fill {
            dxf.children.push(Node::El(El::new("fill").with_child(
                El::new("patternFill").with_child(El::new("bgColor").with_attr("rgb", &argb(c)?)),
            )));
        }
        self.push_dxf(dxf)
    }

    /// The differential format of a filter by the colour `color` (`RRGGBB`) of the fill (`cell`) or the
    /// text; `None` is no fill, or the text colour of a plain cell. One that is there already is used.
    pub(crate) fn filter_dxf(&mut self, cell: bool, color: Option<&str>) -> EResult<u32> {
        let rgb = color.map(argb).transpose()?;
        let part = if cell {
            let mut p = El::new("patternFill");
            // Unlike a conditional format's, this fill has its colour in front, as a cell's does.
            let (pattern, front) = match &rgb {
                Some(c) => ("solid", El::new("fgColor").with_attr("rgb", c)),
                None => ("none", El::new("fgColor").with_attr("indexed", "64")),
            };
            p.set("patternType", pattern);
            let back = match &rgb {
                Some(c) => El::new("bgColor").with_attr("rgb", c),
                None => El::new("bgColor").with_attr("indexed", "65"),
            };
            El::new("fill").with_child(p.with_child(front).with_child(back))
        } else {
            let color = match &rgb {
                Some(c) => El::new("color").with_attr("rgb", c),
                None => self
                    .doc(STYLES)?
                    .root
                    .child("fonts")
                    .and_then(|f| f.els().next()?.child("color").cloned())
                    .unwrap_or_else(|| El::new("color").with_attr("auto", "1")),
            };
            El::new("font").with_child(color)
        };
        self.same_dxf(El::new("dxf").with_child(part))
    }

    /// The differential format of a conditional format that looks like `style`. One that is there already
    /// is used. What a look does not tell (borders, a number format) is taken from the one it replaces, `old`.
    pub(crate) fn cf_dxf(
        &mut self,
        style: &super::cf_edit::CfStyle,
        old: Option<usize>,
    ) -> EResult<u32> {
        let mut font = El::new("font");
        let flags = [
            ("b", style.bold),
            ("i", style.italic),
            ("strike", style.strike),
        ];
        for (name, _) in flags.iter().filter(|f| f.1) {
            font.children.push(Node::El(El::new(name)));
        }
        if style.underline {
            font.children.push(Node::El(El::new("u")));
        }
        if let Some(c) = &style.font_color {
            let color = El::new("color").with_attr("rgb", &argb(c)?);
            font.children.push(Node::El(color));
        }
        let mut dxf = El::new("dxf");
        if font.els().next().is_some() {
            dxf.children.push(Node::El(font));
        }
        if let Some(c) = &style.fill {
            let back = El::new("bgColor").with_attr("rgb", &argb(c)?);
            let fill = El::new("fill").with_child(El::new("patternFill").with_child(back));
            dxf.children.push(Node::El(fill));
        }
        let old = match old {
            Some(i) => (self.doc(STYLES)?.root.child("dxfs")).and_then(|d| d.els().nth(i).cloned()),
            None => None,
        };
        if let Some(old) = old {
            let kept = old.els().filter(|e| !matches!(e.local(), "font" | "fill"));
            dxf.children.extend(kept.cloned().map(Node::El));
            const ORDER: [&str; 6] = [
                "font",
                "numFmt",
                "fill",
                "alignment",
                "border",
                "protection",
            ];
            dxf.children.sort_by_key(|n| match n {
                Node::El(e) => ORDER
                    .iter()
                    .position(|o| *o == e.local())
                    .unwrap_or(ORDER.len()),
                _ => ORDER.len(),
            });
        }
        self.same_dxf(dxf)
    }

    /// The place of `dxf` among the differential formats, added when none is the same.
    fn same_dxf(&mut self, dxf: El) -> EResult<u32> {
        let text = |e: &El| {
            let mut s = String::new();
            crate::verifier::xml::write_el(e, &mut s);
            s
        };
        let want = text(&dxf);
        let same = self
            .doc(STYLES)?
            .root
            .child("dxfs")
            .and_then(|d| d.els().position(|e| text(e) == want));
        let at = match same {
            Some(at) => at,
            None => self.push_dxf(dxf)?,
        };
        u32::try_from(at).map_err(|e| e.to_string())
    }

    fn push_dxf(&mut self, dxf: El) -> EResult<usize> {
        let d = self.doc(STYLES)?;
        if d.root.child("dxfs").is_none() {
            insert_ordered(
                &mut d.root,
                El::new("dxfs").with_attr("count", "0"),
                &["tableStyles", "colors", "extLst"],
            );
        }
        let dx = d.root.child_mut("dxfs").expect("dxfs");
        dx.children.push(Node::El(dxf));
        set_count(dx);
        let n = dx.els().count();
        self.touch(STYLES);
        Ok(n - 1)
    }
}

/// Applies the property changes of `change` (not its `cell_style`) to `xf`, adding fonts,
/// fills, borders and number formats to `root` as needed.
fn apply_change(root: &mut El, xf: &mut El, change: &StyleChange) -> EResult<()> {
    if let Some(code) = &change.num_format {
        let id = numfmt_id(root, code);
        xf.set("numFmtId", &id.to_string());
        xf.set("applyNumberFormat", "1");
    }
    if change.bold.is_some()
        || change.italic.is_some()
        || change.size.is_some()
        || change.font_color.is_some()
        || change.underline.is_some()
        || change.strike.is_some()
        || change.font_name.is_some()
    {
        let fonts = root.child_mut("fonts").ok_or("styles.xml has no fonts")?;
        let fid: usize = xf.get("fontId").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut f = fonts
            .els()
            .nth(fid)
            .or_else(|| fonts.els().next())
            .cloned()
            .ok_or("no font")?;
        const FONT_ORDER: &[&str] = &[
            "b",
            "i",
            "strike",
            "condense",
            "extend",
            "outline",
            "shadow",
            "u",
            "vertAlign",
            "sz",
            "color",
            "name",
            "family",
            "charset",
            "scheme",
        ];
        let set_flag = |f: &mut El, name: &str, on: Option<bool>| {
            if let Some(on) = on {
                f.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == name));
                if on {
                    let pos = FONT_ORDER.iter().position(|x| *x == name).unwrap_or(0);
                    insert_ordered(f, El::new(name), &FONT_ORDER[pos + 1..]);
                }
            }
        };
        set_flag(&mut f, "b", change.bold);
        set_flag(&mut f, "i", change.italic);
        set_flag(&mut f, "u", change.underline);
        set_flag(&mut f, "strike", change.strike);
        if let Some(name) = change.font_name.as_deref().map(str::trim) {
            if name.is_empty() || name.len() > 31 {
                return Err(format!("bad font name '{name}'"));
            }
            f.children
                .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "name" | "family" | "charset" | "scheme")));
            insert_ordered(
                &mut f,
                El::new("name").with_attr("val", name),
                &FONT_ORDER[12..],
            );
        }
        if let Some(sz) = change.size {
            f.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "sz"));
            insert_ordered(
                &mut f,
                El::new("sz").with_attr("val", &fmt_num(sz)),
                &FONT_ORDER[10..],
            );
        }
        if let Some(c) = &change.font_color {
            f.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "color"));
            // `auto`: the automatic colour, i.e. no colour element.
            if !c.trim().eq_ignore_ascii_case("auto") {
                insert_ordered(
                    &mut f,
                    El::new("color").with_attr("rgb", &argb(c)?),
                    &FONT_ORDER[11..],
                );
            }
        }
        let id = find_or_append(fonts, f);
        xf.set("fontId", &id.to_string());
        xf.set("applyFont", "1");
    }
    if change
        .fill
        .as_deref()
        .is_some_and(|c| c.trim().eq_ignore_ascii_case("none"))
    {
        xf.set("fillId", "0");
        xf.set("applyFill", "1");
    } else if let Some(c) = &change.fill {
        let fills = root.child_mut("fills").ok_or("styles.xml has no fills")?;
        let fill = El::new("fill").with_child(
            El::new("patternFill")
                .with_attr("patternType", "solid")
                .with_child(El::new("fgColor").with_attr("rgb", &argb(c)?))
                .with_child(El::new("bgColor").with_attr("indexed", "64")),
        );
        let id = find_or_append(fills, fill);
        xf.set("fillId", &id.to_string());
        xf.set("applyFill", "1");
    }
    if change.borders.is_some() || change.border_edges.is_some() {
        let borders = root
            .child_mut("borders")
            .ok_or("styles.xml has no borders")?;
        let mut border = match &change.borders {
            Some(b) => border_el(b)?,
            None => {
                let bid: usize = xf.get("borderId").and_then(|v| v.parse().ok()).unwrap_or(0);
                borders
                    .els()
                    .nth(bid)
                    .cloned()
                    .unwrap_or_else(|| El::new("border"))
            }
        };
        if let Some(edges) = &change.border_edges {
            border = edit_border(border, edges)?;
        }
        let id = find_or_append(borders, border);
        xf.set("borderId", &id.to_string());
        xf.set("applyBorder", "1");
    }
    if change.h_align.is_some() || change.wrap.is_some() || change.v_align.is_some() {
        let mut al = xf
            .child("alignment")
            .cloned()
            .unwrap_or_else(|| El::new("alignment"));
        if let Some(h) = &change.h_align {
            if ![
                "left",
                "center",
                "right",
                "general",
                "justify",
                "fill",
                "centerContinuous",
                "distributed",
            ]
            .contains(&h.as_str())
            {
                return Err(format!("bad horizontal alignment '{h}'"));
            }
            al.set("horizontal", h);
        }
        if let Some(v) = &change.v_align {
            if !["top", "center", "bottom", "justify", "distributed"].contains(&v.as_str()) {
                return Err(format!("bad vertical alignment '{v}'"));
            }
            al.set("vertical", v);
        }
        if let Some(wr) = change.wrap {
            al.set("wrapText", if wr { "1" } else { "0" });
        }
        xf.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "alignment"));
        xf.children.insert(0, Node::El(al));
        xf.set("applyAlignment", "1");
    }
    Ok(())
}

fn numfmt_id(root: &mut El, code: &str) -> u32 {
    if let Some((id, _)) = BUILTIN_NUMFMTS.iter().find(|(_, c)| *c == code) {
        return *id;
    }
    if root.child("numFmts").is_none() {
        root.children
            .insert(0, Node::El(El::new("numFmts").with_attr("count", "0")));
    }
    let nf = root.child_mut("numFmts").expect("numFmts");
    if let Some(id) = nf
        .els()
        .find(|e| e.get("formatCode") == Some(code))
        .and_then(|e| e.get("numFmtId"))
        .and_then(|v| v.parse().ok())
    {
        return id;
    }
    let id = nf
        .els()
        .filter_map(|e| e.get("numFmtId").and_then(|v| v.parse::<u32>().ok()))
        .max()
        .unwrap_or(163)
        .max(163)
        + 1;
    nf.children.push(Node::El(
        El::new("numFmt")
            .with_attr("numFmtId", &id.to_string())
            .with_attr("formatCode", code),
    ));
    set_count(nf);
    id
}
