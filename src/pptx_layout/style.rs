//! Text styles as PowerPoint inherits them: list-level paragraph and run properties
//! (`a:lvl1pPr` … `a:lvl9pPr` with their `a:defRPr`) and text body properties (`a:bodyPr`).
//!
//! Every field is optional; a later source overrides only what it sets. The chain for a
//! placeholder's paragraph is: the presentation's `p:defaultTextStyle`, the master's
//! `p:txStyles` (title, body or other style by placeholder type), the master placeholder's
//! `a:lstStyle`, the layout placeholder's, the slide shape's, then the paragraph's own `a:pPr`
//! and the run's `a:rPr`.

use crate::verifier::xml::El;

use crate::text::Align;

/// EMUs per point.
pub(crate) const EMU: f32 = 12_700.0;

pub(crate) fn emu_attr(e: &El, k: &str) -> Option<f32> {
    e.get(k)?
        .parse::<f64>()
        .ok()
        .map(|v| (v / EMU as f64) as f32)
}

pub(crate) fn num_attr(e: &El, k: &str) -> Option<f64> {
    e.get(k)?.parse::<f64>().ok()
}

fn on_off(v: &str) -> bool {
    matches!(v, "1" | "true" | "on")
}

/// Character properties of a run (`a:rPr`, `a:defRPr`, `a:endParaRPr`).
#[derive(Clone, Debug, Default)]
pub(crate) struct RunProps {
    /// Points.
    pub size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// The colour element of the run's `a:solidFill` (resolved per slide).
    pub color: Option<El>,
    /// The run has `a:noFill`: invisible text.
    pub no_fill: Option<bool>,
    pub latin: Option<String>,
    pub ea: Option<String>,
    /// Character spacing, points.
    pub spacing: Option<f32>,
    /// Baseline offset in thousandths of a percent (positive: superscript).
    pub baseline: Option<f64>,
    /// The colour element of `a:highlight`.
    pub highlight: Option<El>,
    /// Caps (`all`, `small`).
    pub caps: Option<String>,
}

impl RunProps {
    pub fn read(r: &El) -> RunProps {
        let mut p = RunProps {
            size: num_attr(r, "sz").map(|v| (v / 100.0) as f32),
            bold: r.get("b").map(on_off),
            italic: r.get("i").map(on_off),
            underline: r.get("u").map(|v| v != "none"),
            strike: r.get("strike").map(|v| v != "noStrike"),
            spacing: num_attr(r, "spc").map(|v| (v / 100.0) as f32),
            baseline: num_attr(r, "baseline"),
            caps: r.get("cap").filter(|c| *c != "none").map(String::from),
            ..RunProps::default()
        };
        for c in r.els() {
            match c.local() {
                "solidFill" => {
                    p.color = c.els().next().cloned();
                    p.no_fill = Some(false);
                }
                // A gradient run fill shows as its first stop.
                "gradFill" => {
                    p.color = c
                        .child("gsLst")
                        .and_then(|l| l.els().next())
                        .and_then(|gs| gs.els().next())
                        .cloned();
                    p.no_fill = Some(false);
                }
                "noFill" => p.no_fill = Some(true),
                "latin" => p.latin = c.get("typeface").map(String::from),
                "ea" => p.ea = c.get("typeface").map(String::from),
                "highlight" => p.highlight = c.els().next().cloned(),
                _ => {}
            }
        }
        p
    }

    pub fn merge(&mut self, o: &RunProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f.clone(); } )* };
        }
        take!(
            size, bold, italic, underline, strike, color, no_fill, latin, ea, spacing, baseline,
            highlight, caps
        );
    }
}

/// A paragraph bullet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Bullet {
    None,
    Char(String),
    AutoNum { scheme: String, start: u32 },
}

/// A spacing value: a percentage of the line (`a:spcPct`, 1.0 = 100 %) or points (`a:spcPts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Spacing {
    Pct(f32),
    Pts(f32),
}

fn spacing(e: Option<&El>) -> Option<Spacing> {
    let e = e?;
    if let Some(p) = e.child("spcPct") {
        return num_attr(p, "val").map(|v| Spacing::Pct((v / 100_000.0) as f32));
    }
    if let Some(p) = e.child("spcPts") {
        return num_attr(p, "val").map(|v| Spacing::Pts((v / 100.0) as f32));
    }
    None
}

/// Paragraph properties of one list level (`a:lvlNpPr`, `a:pPr`).
#[derive(Clone, Debug, Default)]
pub(crate) struct ParaProps {
    pub align: Option<Align>,
    /// Left margin, points.
    pub mar_l: Option<f32>,
    /// First-line indent relative to the margin, points (negative: hanging).
    pub indent: Option<f32>,
    pub line: Option<Spacing>,
    pub before: Option<Spacing>,
    pub after: Option<Spacing>,
    pub bullet: Option<Bullet>,
    /// `Some(None)` is `a:buClrTx` (the text's colour).
    pub bu_color: Option<Option<El>>,
    /// Bullet size relative to the text, 1.0 = 100 %.
    pub bu_size: Option<f32>,
    /// `Some(None)` is `a:buFontTx`.
    pub bu_font: Option<Option<String>>,
    pub def_run: RunProps,
}

impl ParaProps {
    pub fn read(p: &El) -> ParaProps {
        let align = p.get("algn").map(|a| match a {
            "ctr" => Align::Center,
            "r" => Align::Right,
            "just" => Align::Justify,
            "dist" | "justLow" | "thaiDist" => Align::Distributed,
            _ => Align::Left,
        });
        let mut out = ParaProps {
            align,
            mar_l: emu_attr(p, "marL"),
            indent: emu_attr(p, "indent"),
            line: spacing(p.child("lnSpc")),
            before: spacing(p.child("spcBef")),
            after: spacing(p.child("spcAft")),
            ..ParaProps::default()
        };
        for c in p.els() {
            match c.local() {
                "buNone" => out.bullet = Some(Bullet::None),
                "buChar" => out.bullet = c.get("char").map(|ch| Bullet::Char(ch.to_string())),
                "buAutoNum" => {
                    out.bullet = Some(Bullet::AutoNum {
                        scheme: c.get("type").unwrap_or("arabicPeriod").to_string(),
                        start: c.get("startAt").and_then(|v| v.parse().ok()).unwrap_or(1),
                    })
                }
                "buClr" => out.bu_color = Some(c.els().next().cloned()),
                "buClrTx" => out.bu_color = Some(None),
                "buSzPct" => {
                    out.bu_size = num_attr(c, "val").map(|v| (v / 100_000.0) as f32);
                }
                "buSzTx" => out.bu_size = Some(1.0),
                "buFont" => out.bu_font = Some(c.get("typeface").map(String::from)),
                "buFontTx" => out.bu_font = Some(None),
                "defRPr" => out.def_run = RunProps::read(c),
                _ => {}
            }
        }
        out
    }

    pub fn merge(&mut self, o: &ParaProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f.clone(); } )* };
        }
        take!(align, mar_l, indent, line, before, after, bullet, bu_color, bu_size, bu_font);
        self.def_run.merge(&o.def_run);
    }
}

/// The nine list levels of a list style (`a:lstStyle`, `p:titleStyle`, …).
#[derive(Clone, Debug, Default)]
pub(crate) struct Levels(pub [ParaProps; 9]);

impl Levels {
    /// Reads `a:lvl1pPr` … `a:lvl9pPr`; `a:defPPr` applies to every level first.
    pub fn read(list: &El) -> Levels {
        let mut out = Levels::default();
        if let Some(d) = list.child("defPPr") {
            let d = ParaProps::read(d);
            for l in out.0.iter_mut() {
                l.merge(&d);
            }
        }
        for (i, l) in out.0.iter_mut().enumerate() {
            if let Some(e) = list.child(&format!("lvl{}pPr", i + 1)) {
                l.merge(&ParaProps::read(e));
            }
        }
        out
    }

    pub fn merge(&mut self, o: &Levels) {
        for (a, b) in self.0.iter_mut().zip(o.0.iter()) {
            a.merge(b);
        }
    }

    /// Merges a list style element when there is one.
    pub fn merge_el(&mut self, list: Option<&El>) {
        if let Some(l) = list {
            self.merge(&Levels::read(l));
        }
    }
}

/// Vertical anchoring of a text body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    Top,
    Middle,
    Bottom,
}

/// How a text body fits its shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Autofit {
    /// Text may overflow.
    None,
    /// The shape grows to the text (`a:spAutoFit`): the text is never shrunk.
    Shape,
    /// Text shrinks to fit (`a:normAutofit`): the stored scale and line spacing reduction, or
    /// computed when the file has none.
    Normal {
        font_scale: Option<f32>,
        ln_reduction: Option<f32>,
    },
}

/// Text body properties (`a:bodyPr`).
#[derive(Clone, Debug, Default)]
pub(crate) struct BodyProps {
    /// Left, top, right, bottom insets, points.
    pub insets: [Option<f32>; 4],
    pub anchor: Option<Anchor>,
    /// `false` for `wrap="none"`.
    pub wrap: Option<bool>,
    pub autofit: Option<Autofit>,
    pub vert: Option<String>,
    /// `vertOverflow`: text taller than the inset box (default overflow).
    pub vert_overflow: Option<Overflow>,
    /// `horzOverflow`: text wider than the inset box (default overflow; `ellipsis` is
    /// read as clip, the schema allows only overflow and clip there).
    pub horz_overflow: Option<Overflow>,
}

/// What text past its inset box does (`a:bodyPr/@vertOverflow`, `@horzOverflow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Overflow {
    /// Drawn past the box (the default).
    Spill,
    /// Cut at the box's edge.
    Clip,
    /// Only the lines that fit whole are drawn; the cut is at the last of them.
    Ellipsis,
}

fn overflow(v: Option<&str>) -> Option<Overflow> {
    v.map(|v| match v {
        "clip" => Overflow::Clip,
        "ellipsis" => Overflow::Ellipsis,
        _ => Overflow::Spill,
    })
}

impl BodyProps {
    pub fn read(b: &El) -> BodyProps {
        let mut out = BodyProps {
            insets: [
                emu_attr(b, "lIns"),
                emu_attr(b, "tIns"),
                emu_attr(b, "rIns"),
                emu_attr(b, "bIns"),
            ],
            anchor: b.get("anchor").map(|a| match a {
                "ctr" => Anchor::Middle,
                "b" => Anchor::Bottom,
                _ => Anchor::Top,
            }),
            wrap: b.get("wrap").map(|w| w != "none"),
            vert: b.get("vert").map(String::from),
            autofit: None,
            vert_overflow: overflow(b.get("vertOverflow")),
            horz_overflow: overflow(b.get("horzOverflow")),
        };
        for c in b.els() {
            out.autofit = match c.local() {
                "noAutofit" => Some(Autofit::None),
                "spAutoFit" => Some(Autofit::Shape),
                "normAutofit" => Some(Autofit::Normal {
                    font_scale: num_attr(c, "fontScale").map(|v| (v / 100_000.0) as f32),
                    ln_reduction: num_attr(c, "lnSpcReduction").map(|v| (v / 100_000.0) as f32),
                }),
                _ => continue,
            };
        }
        out
    }

    pub fn merge(&mut self, o: &BodyProps) {
        for (a, b) in self.insets.iter_mut().zip(o.insets) {
            if b.is_some() {
                *a = b;
            }
        }
        if o.anchor.is_some() {
            self.anchor = o.anchor;
        }
        if o.wrap.is_some() {
            self.wrap = o.wrap;
        }
        if o.autofit.is_some() {
            self.autofit = o.autofit;
        }
        if o.vert.is_some() {
            self.vert = o.vert.clone();
        }
        if o.vert_overflow.is_some() {
            self.vert_overflow = o.vert_overflow;
        }
        if o.horz_overflow.is_some() {
            self.horz_overflow = o.horz_overflow;
        }
    }

    /// Insets with PowerPoint's defaults (0.1 in left and right, 0.05 in top and bottom).
    pub fn insets(&self) -> [f32; 4] {
        let d = [7.2, 3.6, 7.2, 3.6];
        [0, 1, 2, 3].map(|i| self.insets[i].unwrap_or(d[i]))
    }
}

/// The text label of auto-number `n` (1-based) in `scheme` (`arabicPeriod`, `romanUcParenR`, …).
pub(crate) fn autonum_label(scheme: &str, n: u32) -> String {
    let n = n.max(1);
    let (body, rest) = if let Some(r) = scheme.strip_prefix("arabic") {
        (n.to_string(), r)
    } else if let Some(r) = scheme.strip_prefix("romanUc") {
        (roman(n), r)
    } else if let Some(r) = scheme.strip_prefix("romanLc") {
        (roman(n).to_lowercase(), r)
    } else if let Some(r) = scheme.strip_prefix("alphaUc") {
        (alpha(n), r)
    } else if let Some(r) = scheme.strip_prefix("alphaLc") {
        (alpha(n).to_lowercase(), r)
    } else {
        (n.to_string(), "Period")
    };
    match rest {
        "Period" => format!("{body}."),
        "ParenR" => format!("{body})"),
        "ParenBoth" => format!("({body})"),
        "Minus" => format!("{body} -"),
        _ => body,
    }
}

fn roman(mut n: u32) -> String {
    const T: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn alpha(n: u32) -> String {
    let mut n = n;
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    s.iter().rev().collect()
}
