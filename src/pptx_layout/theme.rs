//! Theme colours, the slide colour map, colour transforms and theme fonts.
//!
//! A DrawingML colour element (`a:srgbClr`, `a:schemeClr`, `a:sysClr`, `a:prstClr`,
//! `a:scrgbClr`, `a:hslClr`) names a base colour and carries transform children applied in
//! order: `lumMod`/`lumOff`, `satMod`/`satOff`, `hueMod`/`hueOff` (HSL), `tint` and `shade`
//! (towards white or black), `alpha`, `alphaMod` and `alphaOff`. Percentages are in
//! thousandths of a percent (`100000` is 100 %).
//!
//! `schemeClr` names either a theme slot (`dk1`, `lt1`, `accent1`, …) or a mapped name
//! (`tx1`, `bg1`, `tx2`, `bg2`) that the master's `p:clrMap` (and a layout's or slide's
//! `p:clrMapOvr`) points to a slot; `phClr` is the colour of the style reference being
//! resolved (shape styles and background references).

use std::collections::HashMap;

use crate::verifier::xml::El;

use crate::color::Rgba;
pub(crate) use crate::dml_color::is_color;
use crate::dml_color::{base_color, transform};

/// The fill, line, effect and background style lists of a theme's `a:fmtScheme`.
#[derive(Clone, Debug, Default)]
pub(crate) struct FormatScheme {
    /// `a:fillStyleLst` children (fills), for `fillRef idx` 1..=3.
    pub fills: Vec<El>,
    /// `a:lnStyleLst` children (`a:ln`), for `lnRef idx` 1..=3.
    pub lines: Vec<El>,
    /// `a:bgFillStyleLst` children (fills), for `bgRef idx` 1001..=1003.
    pub bg_fills: Vec<El>,
    /// `a:effectStyleLst` children (`a:effectStyle`), for `effectRef idx` 1..=3.
    pub effects: Vec<El>,
}

/// A slide master's theme: the colour scheme, the fonts and the format scheme.
#[derive(Clone, Debug)]
pub(crate) struct Theme {
    pub colors: HashMap<String, Rgba>,
    /// Major (headings) fonts: latin, east Asian, complex script.
    pub major: [String; 3],
    /// Minor (body) fonts.
    pub minor: [String; 3],
    pub fmt: FormatScheme,
}

impl Default for Theme {
    /// The Office 2013+ theme.
    fn default() -> Theme {
        let slots = [
            ("dk1", 0x000000),
            ("lt1", 0xFFFFFF),
            ("dk2", 0x44546A),
            ("lt2", 0xE7E6E6),
            ("accent1", 0x4472C4),
            ("accent2", 0xED7D31),
            ("accent3", 0xA5A5A5),
            ("accent4", 0xFFC000),
            ("accent5", 0x5B9BD5),
            ("accent6", 0x70AD47),
            ("hlink", 0x0563C1),
            ("folHlink", 0x954F72),
        ];
        Theme {
            colors: slots
                .iter()
                .map(|(k, v)| (k.to_string(), Rgba((*v << 8) | 0xFF)))
                .collect(),
            major: ["Calibri Light".into(), String::new(), String::new()],
            minor: ["Calibri".into(), String::new(), String::new()],
            fmt: FormatScheme::default(),
        }
    }
}

impl Theme {
    /// Reads a theme part's root (`a:theme`); missing pieces keep the Office defaults.
    pub fn read(root: &El) -> Theme {
        let mut t = Theme::default();
        let Some(el) = root.child("themeElements") else {
            return t;
        };
        if let Some(scheme) = el.child("clrScheme") {
            for slot in scheme.els() {
                let base = slot.els().next().and_then(|c| base_color(c, None));
                if let Some(c) = base {
                    t.colors.insert(slot.local().to_string(), c);
                }
            }
        }
        if let Some(fs) = el.child("fontScheme") {
            for (which, out) in [("majorFont", &mut t.major), ("minorFont", &mut t.minor)] {
                if let Some(f) = fs.child(which) {
                    for (i, script) in ["latin", "ea", "cs"].iter().enumerate() {
                        if let Some(face) = f.child(script).and_then(|e| e.get("typeface")) {
                            if !face.is_empty() || i > 0 {
                                out[i] = face.to_string();
                            }
                        }
                    }
                }
            }
        }
        if let Some(fmt) = el.child("fmtScheme") {
            let list = |name: &str| -> Vec<El> {
                fmt.child(name)
                    .map(|l| l.els().cloned().collect())
                    .unwrap_or_default()
            };
            t.fmt = FormatScheme {
                fills: list("fillStyleLst"),
                lines: list("lnStyleLst"),
                bg_fills: list("bgFillStyleLst"),
                effects: list("effectStyleLst"),
            };
        }
        t
    }

    /// Resolves a theme font reference (`+mj-lt`, `+mn-ea`, …) to a family; other names are
    /// returned as they are.
    pub fn font(&self, typeface: &str) -> String {
        let pick = |set: &[String; 3], script: &str| -> String {
            let i = match script {
                "ea" => 1,
                "cs" => 2,
                _ => 0,
            };
            if set[i].is_empty() {
                set[0].clone()
            } else {
                set[i].clone()
            }
        };
        match typeface.strip_prefix('+') {
            Some(rest) => match rest.split_once('-') {
                Some(("mj", s)) => pick(&self.major, s),
                Some(("mn", s)) => pick(&self.minor, s),
                _ => self.minor[0].clone(),
            },
            None => typeface.to_string(),
        }
    }
}

/// How colours are resolved on one slide: the theme, the colour map in force and the colour of
/// the style reference being resolved (`phClr`).
#[derive(Clone, Debug)]
pub(crate) struct Colors<'a> {
    pub theme: &'a Theme,
    /// Mapped names (`bg1`, `tx1`, …) to theme slots.
    pub map: HashMap<String, String>,
    pub ph: Option<Rgba>,
}

impl<'a> Colors<'a> {
    /// The master's `p:clrMap` (Office's default mapping when it is missing).
    pub fn new(theme: &'a Theme, clr_map: Option<&El>) -> Colors<'a> {
        let mut map: HashMap<String, String> = [
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        if let Some(m) = clr_map {
            for (k, v) in &m.attrs {
                if !k.contains(':') && k != "xmlns" {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
        Colors {
            theme,
            map,
            ph: None,
        }
    }

    /// Applies a layout's or slide's `p:clrMapOvr` (an `a:overrideClrMapping` replaces the map).
    pub fn override_with(&mut self, ovr: Option<&El>) {
        if let Some(m) = ovr.and_then(|o| o.child("overrideClrMapping")) {
            for (k, v) in &m.attrs {
                if !k.contains(':') && k != "xmlns" {
                    self.map.insert(k.clone(), v.clone());
                }
            }
        }
    }

    /// The same colours with `phClr` set.
    pub fn with_ph(&self, ph: Option<Rgba>) -> Colors<'a> {
        Colors { ph, ..self.clone() }
    }

    /// A scheme colour name (mapped names included).
    pub fn scheme(&self, name: &str) -> Option<Rgba> {
        if name == "phClr" {
            return self.ph.or_else(|| self.scheme("tx1"));
        }
        let slot = self.map.get(name).map(String::as_str).unwrap_or(name);
        self.theme.colors.get(slot).copied()
    }

    /// Resolves a colour element (see the module docs).
    pub fn resolve(&self, c: &El) -> Option<Rgba> {
        base_color(c, Some(&|n: &str| self.scheme(n))).map(|base| transform(base, c))
    }

    /// The first colour element among `parent`'s children, resolved.
    pub fn child_color(&self, parent: &El) -> Option<Rgba> {
        parent
            .els()
            .find(|e| is_color(e))
            .and_then(|c| self.resolve(c))
    }
}
