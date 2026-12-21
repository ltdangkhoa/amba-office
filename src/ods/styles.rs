//! ODF styles: named and automatic cell, column, row and table styles with their parent chains,
//! font declarations, and the number data styles that become xlsx number format codes.

use std::collections::HashMap;

use super::dom::Element;

/// One side of a cell border. An empty `style` is an explicit "no border".
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub(super) struct Border {
    pub style: &'static str,
    pub color: Option<String>,
}

/// The cell formatting an ODF style sets; `None` inherits.
#[derive(Debug, Clone, Default)]
pub(super) struct Props {
    pub data_style: Option<String>,
    pub font_name: Option<String>,
    /// Points.
    pub font_size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub color: Option<String>,
    /// `RRGGBB`; an empty string is "no fill".
    pub fill: Option<String>,
    /// Left, right, top, bottom.
    pub borders: [Option<Border>; 4],
    pub h_align: Option<&'static str>,
    pub v_align: Option<&'static str>,
    pub wrap: Option<bool>,
    pub rotation: Option<i32>,
}

impl Props {
    /// Fields set in `top` replace those of `self`.
    fn overlay(&mut self, top: &Props) {
        macro_rules! take {
            ($($f:ident),*) => { $( if top.$f.is_some() { self.$f = top.$f.clone(); } )* };
        }
        take!(
            data_style, font_name, font_size, bold, italic, underline, strike, color, fill,
            h_align, v_align, wrap, rotation
        );
        for (mine, theirs) in self.borders.iter_mut().zip(&top.borders) {
            if theirs.is_some() {
                *mine = theirs.clone();
            }
        }
    }
}

#[derive(Default)]
struct StyleDef {
    parent: Option<String>,
    props: Props,
    /// Column width or row height in points.
    size: Option<f64>,
    optimal: bool,
    hidden: bool,
}

/// All styles of a package, read from `styles.xml` and `content.xml`.
#[derive(Default)]
pub(super) struct StyleSheet {
    cells: HashMap<String, StyleDef>,
    columns: HashMap<String, StyleDef>,
    rows: HashMap<String, StyleDef>,
    tables: HashMap<String, StyleDef>,
    default_cell: Props,
    data: HashMap<String, Element>,
    fonts: HashMap<String, String>,
}

/// Local name of a qualified one: `style:style` gives `style`.
fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

impl StyleSheet {
    /// Adds the `office:font-face-decls`, `office:styles` or `office:automatic-styles` element.
    pub fn add(&mut self, section: &Element) {
        for e in section.elements() {
            match e.name.as_str() {
                "style:font-face" => {
                    let family = e.attr("svg:font-family").or(e.attr("style:name"));
                    if let (Some(name), Some(family)) = (e.attr("style:name"), family) {
                        self.fonts.insert(
                            name.to_string(),
                            family.trim_matches(['\'', '"']).to_string(),
                        );
                    }
                }
                "style:default-style" if e.attr("style:family") == Some("table-cell") => {
                    self.default_cell = cell_props(e, &self.fonts);
                }
                "style:style" => self.add_style(e),
                n if n.starts_with("number:") && n.ends_with("-style") => {
                    if let Some(name) = e.attr("style:name") {
                        self.data.insert(name.to_string(), e.clone());
                    }
                }
                _ => {}
            }
        }
    }

    fn add_style(&mut self, e: &Element) {
        let Some(name) = e.attr("style:name") else {
            return;
        };
        let mut def = StyleDef {
            parent: e.attr("style:parent-style-name").map(str::to_string),
            ..StyleDef::default()
        };
        let family = e.attr("style:family").unwrap_or_default();
        if family == "table-cell" {
            def.props = cell_props(e, &self.fonts);
            def.props.data_style = e.attr("style:data-style-name").map(str::to_string);
        }
        if let Some(p) = e.child("style:table-column-properties") {
            def.size = p.attr("style:column-width").and_then(length_pt);
        }
        if let Some(p) = e.child("style:table-row-properties") {
            def.size = p.attr("style:row-height").and_then(length_pt);
            def.optimal = p.attr("style:use-optimal-row-height") == Some("true");
        }
        if let Some(p) = e.child("style:table-properties") {
            def.hidden = p.attr("table:display") == Some("false");
        }
        let map = match family {
            "table-cell" => &mut self.cells,
            "table-column" => &mut self.columns,
            "table-row" => &mut self.rows,
            "table" => &mut self.tables,
            _ => return,
        };
        map.insert(name.to_string(), def);
    }

    /// The effective cell formatting of a style: the default cell style, then the parent chain
    /// from the root down to `name`.
    pub fn cell(&self, name: Option<&str>) -> Props {
        let mut chain = Vec::new();
        let mut at = name;
        while let Some(n) = at {
            let Some(def) = self.cells.get(n) else { break };
            chain.push(def);
            if chain.len() > 16 {
                break;
            }
            at = def.parent.as_deref();
        }
        let mut out = self.default_cell.clone();
        for def in chain.into_iter().rev() {
            out.overlay(&def.props);
        }
        out
    }

    /// The default font and size, which xlsx font 0 carries.
    pub fn default_font(&self) -> (String, f64) {
        (
            self.default_cell
                .font_name
                .clone()
                .unwrap_or_else(|| "Liberation Sans".into()),
            self.default_cell.font_size.unwrap_or(10.0),
        )
    }

    /// Width of a column style in points.
    pub fn column_width(&self, name: Option<&str>) -> Option<f64> {
        name.and_then(|n| self.columns.get(n)).and_then(|d| d.size)
    }

    /// Height in points of a row style, and whether it is the automatic height.
    pub fn row_height(&self, name: Option<&str>) -> Option<(f64, bool)> {
        let def = name.and_then(|n| self.rows.get(n))?;
        def.size.map(|h| (h, def.optimal))
    }

    pub fn table_hidden(&self, name: Option<&str>) -> bool {
        name.and_then(|n| self.tables.get(n))
            .is_some_and(|d| d.hidden)
    }

    /// The names of the cell styles (named and automatic).
    pub fn cell_style_names(&self) -> Vec<String> {
        self.cells.keys().cloned().collect()
    }

    /// The names of the number data styles.
    pub fn data_style_names(&self) -> Vec<String> {
        self.data.keys().cloned().collect()
    }

    /// Whether a style of `family` (`table-cell`, `table-column`, `table-row`, `table`) or a
    /// data style has this name.
    pub fn has_name(&self, name: &str) -> bool {
        self.cells.contains_key(name)
            || self.columns.contains_key(name)
            || self.rows.contains_key(name)
            || self.tables.contains_key(name)
            || self.data.contains_key(name)
    }

    /// The xlsx number format code of a data style, `General` included.
    pub fn data_style_code(&self, name: &str) -> Option<String> {
        self.data_code(name, 0)
    }

    /// The xlsx number format code of a data style, `None` for General.
    pub fn number_format(&self, name: &str) -> Option<String> {
        let code = self.data_code(name, 0)?;
        (code != "General").then_some(code)
    }

    fn data_code(&self, name: &str, depth: u8) -> Option<String> {
        let style = self.data.get(name)?;
        let kind = local(&style.name);
        let mut code = match kind {
            "boolean-style" => return Some("General".into()),
            "text-style" => "@".to_string(),
            _ => self.parts(style, kind == "percentage-style"),
        };
        if code.is_empty() {
            code = "General".into();
        }
        if let Some(color) = style
            .child("style:text-properties")
            .and_then(|p| p.attr("fo:color"))
            .and_then(color_name)
        {
            code = format!("[{color}]{code}");
        }
        // `style:map` picks another style by a condition on the value (negative numbers).
        if depth == 0 {
            if let Some(map) = style.child("style:map") {
                let cond = map
                    .attr("style:condition")
                    .unwrap_or_default()
                    .replace(' ', "");
                let other = map
                    .attr("style:apply-style-name")
                    .and_then(|n| self.data_code(n, 1));
                if let Some(other) = other {
                    return Some(
                        if cond.starts_with("value()>=0") || cond.starts_with("value()>0") {
                            format!("{other};{code}")
                        } else if cond.starts_with("value()<0") {
                            format!("{code};{other}")
                        } else {
                            code
                        },
                    );
                }
            }
        }
        Some(code)
    }

    fn parts(&self, style: &Element, percent: bool) -> String {
        let mut out = String::new();
        let mut hours_12 = false;
        let has = |n: &str| style.elements().any(|e| e.name == n);
        if has("number:am-pm") {
            hours_12 = true;
        }
        let long = |e: &Element| e.attr("number:style") == Some("long");
        for e in style.elements() {
            match e.name.as_str() {
                "number:text" => out.push_str(&literal(&e.text(), percent)),
                "number:number" => out.push_str(&number_code(e)),
                "number:scientific-number" => {
                    out.push_str(&number_code(e));
                    let digits: usize = e
                        .attr("number:min-exponent-digits")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(2);
                    out.push_str("E+");
                    out.push_str(&"0".repeat(digits.max(1)));
                }
                "number:fraction" => {
                    let int: usize = e
                        .attr("number:min-integer-digits")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    let den = match e.attr("number:denominator-value") {
                        Some(v) if v.parse::<u32>().is_ok() => v.to_string(),
                        _ => "?".repeat(
                            e.attr("number:min-denominator-digits")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(1usize)
                                .max(1),
                        ),
                    };
                    let num = "?".repeat(
                        e.attr("number:min-numerator-digits")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1usize)
                            .max(1),
                    );
                    out.push_str(&format!("{}{num}/{den}", if int > 0 { "# " } else { "" }));
                }
                "number:currency-symbol" => out.push_str(&literal(&e.text(), false)),
                "number:day" => out.push_str(if long(e) { "dd" } else { "d" }),
                "number:day-of-week" => out.push_str(if long(e) { "dddd" } else { "ddd" }),
                "number:month" => {
                    out.push_str(match (e.attr("number:textual") == Some("true"), long(e)) {
                        (true, true) => "mmmm",
                        (true, false) => "mmm",
                        (false, true) => "mm",
                        (false, false) => "m",
                    })
                }
                "number:year" => out.push_str(if long(e) { "yyyy" } else { "yy" }),
                "number:quarter" => out.push_str(if long(e) { "\"Q\"0" } else { "0" }),
                "number:hours" => {
                    let overflow = e.attr("number:truncate-on-overflow") == Some("false");
                    out.push_str(match (overflow && !hours_12, long(e)) {
                        (true, _) => "[h]",
                        (false, true) => "hh",
                        (false, false) => "h",
                    });
                }
                "number:minutes" => out.push_str(if long(e) { "mm" } else { "m" }),
                "number:seconds" => {
                    out.push_str(if long(e) { "ss" } else { "s" });
                    let places: usize = e
                        .attr("number:decimal-places")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    if places > 0 {
                        out.push('.');
                        out.push_str(&"0".repeat(places));
                    }
                }
                "number:am-pm" => out.push_str("AM/PM"),
                "number:text-content" => out.push('@'),
                _ => {}
            }
        }
        out
    }
}

/// `0`, `#,##0.00`, and thousands scaling from `number:display-factor`.
fn number_code(e: &Element) -> String {
    let places: usize = e
        .attr("number:decimal-places")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let min_int: usize = e
        .attr("number:min-integer-digits")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let grouping = e.attr("number:grouping") == Some("true");
    let mut int = if grouping {
        let mut digits = "#".repeat(4usize.saturating_sub(min_int)) + &"0".repeat(min_int);
        digits.insert(digits.len() - 3, ',');
        digits
    } else if min_int == 0 {
        "#".to_string()
    } else {
        "0".repeat(min_int)
    };
    if places > 0 {
        int.push('.');
        int.push_str(&"0".repeat(places));
    }
    let factor: f64 = e
        .attr("number:display-factor")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    if factor >= 1000.0 {
        int.push_str(&",".repeat(((factor.log10() / 3.0).round() as usize).min(3)));
    }
    int
}

/// Literal text of a format: plain separators stay, everything else is quoted. In a
/// percentage style a `%` keeps its meaning (scale by 100).
fn literal(text: &str, percent: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let plain = |c: char| {
        matches!(c, '-' | '/' | ':' | ' ' | ',' | '.' | '(' | ')' | '+') || (percent && c == '%')
    };
    if text.chars().all(plain) {
        return text.to_string();
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The Excel colour name of a nearby colour in a format section.
fn color_name(hex: &str) -> Option<&'static str> {
    let rgb = parse_color(hex)?;
    Some(match rgb.as_str() {
        "FF0000" => "Red",
        "0000FF" => "Blue",
        "00FF00" | "008000" => "Green",
        "FFFF00" => "Yellow",
        "FF00FF" => "Magenta",
        "00FFFF" => "Cyan",
        "000000" => "Black",
        _ => return None,
    })
}

/// `#rrggbb` as `RRGGBB`.
pub(super) fn parse_color(s: &str) -> Option<String> {
    let h = s.strip_prefix('#')?;
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_ascii_uppercase())
}

/// A CSS-like length (`2.258cm`, `0.74pt`, `0.1in`) in points.
pub(super) fn length_pt(s: &str) -> Option<f64> {
    let s = s.trim();
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    let n: f64 = s[..end].parse().ok()?;
    let per = match &s[end..] {
        "pt" | "" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "px" => 0.75,
        _ => return None,
    };
    Some(n * per)
}

fn cell_props(e: &Element, fonts: &HashMap<String, String>) -> Props {
    let mut p = Props::default();
    if let Some(t) = e.child("style:text-properties") {
        let family = t.attr("fo:font-family").or_else(|| {
            t.attr("style:font-name")
                .and_then(|n| fonts.get(n).map(String::as_str))
        });
        p.font_name = family.map(|f| f.trim_matches(['\'', '"']).to_string());
        p.font_size = t
            .attr("fo:font-size")
            .filter(|v| !v.ends_with('%'))
            .and_then(length_pt);
        p.bold = t
            .attr("fo:font-weight")
            .map(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 700));
        p.italic = t
            .attr("fo:font-style")
            .map(|s| s == "italic" || s == "oblique");
        p.underline = t.attr("style:text-underline-style").map(|s| s != "none");
        p.strike = t.attr("style:text-line-through-style").map(|s| s != "none");
        p.color = t.attr("fo:color").and_then(parse_color);
    }
    if let Some(c) = e.child("style:table-cell-properties") {
        if let Some(bg) = c.attr("fo:background-color") {
            p.fill = Some(parse_color(bg).unwrap_or_default());
        }
        if let Some(all) = c.attr("fo:border") {
            p.borders = std::array::from_fn(|_| Some(border(all)));
        }
        for (slot, attr) in p.borders.iter_mut().zip([
            "fo:border-left",
            "fo:border-right",
            "fo:border-top",
            "fo:border-bottom",
        ]) {
            if let Some(v) = c.attr(attr) {
                *slot = Some(border(v));
            }
        }
        p.v_align = c.attr("style:vertical-align").and_then(|v| match v {
            "top" => Some("top"),
            "middle" => Some("center"),
            "bottom" => Some("bottom"),
            _ => None,
        });
        p.wrap = c.attr("fo:wrap-option").map(|w| w == "wrap");
        p.rotation = c.attr("style:rotation-angle").and_then(|v| v.parse().ok());
        if c.attr("style:text-align-source") == Some("value-type") {
            return p;
        }
    }
    if let Some(a) = e
        .child("style:paragraph-properties")
        .and_then(|p| p.attr("fo:text-align"))
    {
        p.h_align = match a {
            "start" | "left" => Some("left"),
            "end" | "right" => Some("right"),
            "center" => Some("center"),
            "justify" => Some("justify"),
            _ => None,
        };
    }
    p
}

/// `0.74pt solid #000000` as a border.
fn border(v: &str) -> Border {
    let mut width = 0.0;
    let mut style = "";
    let mut color = None;
    for part in v.split_whitespace() {
        if let Some(w) = length_pt(part).filter(|_| {
            part.chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c == '.')
        }) {
            width = w;
        } else if let Some(c) = parse_color(part) {
            color = Some(c);
        } else {
            style = part;
        }
    }
    let style = match style {
        "double" => "double",
        "dashed" => "dashed",
        "dotted" => "dotted",
        "solid" if width < 0.4 => "hair",
        "solid" if width <= 1.0 => "thin",
        "solid" if width <= 2.0 => "medium",
        "solid" => "thick",
        _ => "",
    };
    Border {
        style,
        color: color.filter(|_| !style.is_empty()),
    }
}
