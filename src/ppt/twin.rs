//! The parts of a pptx package a `.ppt` save compares: per slide (in deck order) its shapes
//! with their box, rotation, text and formatting, its notes page, and the shapes of its
//! layout. Both the converted original and the edited twin are read this way, so the save
//! writes back exactly what differs and the gate checks the re-read output the same way.

use std::collections::BTreeMap;

use crate::verifier::package::{read_all, rels_path, resolve_target};
use crate::verifier::xml::{self, Doc, El};

type Parts = BTreeMap<String, Vec<u8>>;

/// A run: its text (line breaks as `\u{b}`) and the character formatting it states.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Run {
    pub text: String,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    /// Points.
    pub size: Option<u16>,
    pub color: Option<[u8; 3]>,
}

/// A paragraph: level, the paragraph formatting it states, and its runs (an empty paragraph
/// has none; `end` holds its end-of-paragraph formatting).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Para {
    pub level: u16,
    pub align: Option<u16>,
    pub bullet: Option<bool>,
    pub bullet_char: Option<char>,
    /// Left margin and first-line indent (relative to the margin), EMU.
    pub margins: (Option<i64>, Option<i64>),
    pub runs: Vec<Run>,
    pub end: Run,
}

impl Para {
    /// The paragraph's text.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

/// One shape of a part.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sh {
    pub id: u32,
    /// A direct child of the shape tree (not a group member).
    pub top: bool,
    /// `sp`, `pic`, `grpSp`, `graphicFrame` or `cxnSp`.
    pub kind: String,
    /// Placeholder type and index.
    pub ph: Option<(String, Option<u32>)>,
    /// `off`/`ext` in EMU.
    pub rect: Option<[i64; 4]>,
    /// Rotation in 60000ths of a degree.
    pub rot: i64,
    pub flips: (bool, bool),
    pub text: Option<Vec<Para>>,
    /// The shape without its box and text (members of a group left out), canonical XML.
    pub rest: String,
}

/// One slide.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Slide {
    pub id: u32,
    pub shapes: Vec<Sh>,
    pub notes: Option<Vec<Sh>>,
    pub layout: Vec<Sh>,
}

/// The slides of a package, in deck order.
pub(crate) fn read(pptx: &[u8]) -> Result<Vec<Slide>, String> {
    let parts = read_all(pptx)?;
    let pres = "ppt/presentation.xml";
    let doc = parse(&parts, pres).ok_or("no presentation part")?;
    let rels = rels_of(&parts, pres);
    let mut out = Vec::new();
    for s in doc.root.find_all("sldId") {
        let id: u32 = s.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
        let rid = s.get("r:id").unwrap_or("");
        let part = rels
            .iter()
            .find(|r| r.0 == rid)
            .map(|r| r.2.clone())
            .ok_or_else(|| format!("slide {id} has no part"))?;
        let srels = rels_of(&parts, &part);
        let linked = |kind: &str| srels.iter().find(|r| r.1 == kind).map(|r| r.2.clone());
        out.push(Slide {
            id,
            shapes: shapes_of(&parts, &part),
            notes: linked("notesSlide").map(|n| shapes_of(&parts, &n)),
            layout: linked("slideLayout")
                .map(|l| shapes_of(&parts, &l))
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

fn parse(parts: &Parts, name: &str) -> Option<Doc> {
    xml::parse(parts.get(name)?).ok()
}

/// (id, type suffix, resolved target).
fn rels_of(parts: &Parts, part: &str) -> Vec<(String, String, String)> {
    let Some(d) = parse(parts, &rels_path(part)) else {
        return vec![];
    };
    d.root
        .els()
        .map(|r| {
            let kind = r.get("Type").unwrap_or("").rsplit('/').next().unwrap_or("");
            (
                r.get("Id").unwrap_or("").to_string(),
                kind.to_string(),
                resolve_target(part, r.get("Target").unwrap_or("")),
            )
        })
        .collect()
}

fn shapes_of(parts: &Parts, part: &str) -> Vec<Sh> {
    let mut out = Vec::new();
    if let Some(d) = parse(parts, part) {
        if let Some(tree) = d.root.child("cSld").and_then(|c| c.child("spTree")) {
            walk(tree, true, &mut out);
        }
    }
    out
}

const KINDS: [&str; 5] = ["sp", "pic", "grpSp", "graphicFrame", "cxnSp"];

fn walk(tree: &El, top: bool, out: &mut Vec<Sh>) {
    for e in tree.els().filter(|e| KINDS.contains(&e.local())) {
        out.push(shape(e, top));
        if e.local() == "grpSp" {
            walk(e, false, out);
        }
    }
}

fn shape(e: &El, top: bool) -> Sh {
    let nv = e.els().find(|c| c.local().starts_with("nv"));
    let id = nv
        .and_then(|n| n.child("cNvPr"))
        .and_then(|c| c.get("id"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let ph = nv
        .and_then(|n| n.child("nvPr"))
        .and_then(|n| n.child("ph"))
        .map(|p| {
            (
                p.get("type").unwrap_or("body").to_string(),
                p.get("idx").and_then(|v| v.parse().ok()),
            )
        });
    let xfrm = e
        .els()
        .find(|c| c.local() == "spPr" || c.local() == "grpSpPr")
        .and_then(|p| p.child("xfrm"))
        .or_else(|| e.child("xfrm"));
    let num = |el: Option<&El>, k: &str| {
        el.and_then(|x| x.get(k))
            .and_then(|v| v.parse::<i64>().ok())
    };
    let rect = xfrm.and_then(|x| {
        let (off, ext) = (x.child("off"), x.child("ext"));
        Some([
            num(off, "x")?,
            num(off, "y")?,
            num(ext, "cx")?,
            num(ext, "cy")?,
        ])
    });
    let flag = |k: &str| {
        xfrm.and_then(|x| x.get(k))
            .is_some_and(|v| v == "1" || v == "true")
    };
    let mut rest = e.clone();
    rest.children.retain(|n| match n {
        xml::Node::El(c) => {
            c.local() != "txBody" && c.local() != "xfrm" && !KINDS.contains(&c.local())
        }
        _ => true,
    });
    for c in rest.els_mut() {
        if c.local() == "spPr" || c.local() == "grpSpPr" {
            c.children
                .retain(|n| !matches!(n, xml::Node::El(x) if x.local() == "xfrm"));
        }
    }
    Sh {
        id,
        top,
        kind: e.local().to_string(),
        ph,
        rect,
        rot: num(xfrm, "rot").unwrap_or(0),
        flips: (flag("flipH"), flag("flipV")),
        text: e.child("txBody").map(paragraphs),
        rest: xml::canonical(&Doc {
            decl: None,
            root: rest,
        }),
    }
}

fn paragraphs(body: &El) -> Vec<Para> {
    body.els()
        .filter(|p| p.local() == "p")
        .map(|p| {
            let ppr = p.child("pPr");
            let get = |k: &str| ppr.and_then(|x| x.get(k));
            let mut para = Para {
                level: get("lvl").and_then(|v| v.parse().ok()).unwrap_or(0),
                align: get("algn").map(|a| match a {
                    "ctr" => 1,
                    "r" => 2,
                    "just" => 3,
                    "dist" => 4,
                    _ => 0,
                }),
                margins: (
                    get("marL").and_then(|v| v.parse().ok()),
                    get("indent").and_then(|v| v.parse().ok()),
                ),
                ..Para::default()
            };
            if let Some(x) = ppr {
                if x.child("buNone").is_some() {
                    para.bullet = Some(false);
                } else if let Some(c) = x.child("buChar") {
                    para.bullet = Some(true);
                    para.bullet_char = c.get("char").and_then(|s| s.chars().next());
                } else if x.child("buAutoNum").is_some() {
                    para.bullet = Some(true);
                }
            }
            for r in p.els() {
                match r.local() {
                    "r" | "fld" => {
                        let mut run = props(r.child("rPr"));
                        run.text = r.child("t").map(|t| t.text()).unwrap_or_default();
                        para.runs.push(run);
                    }
                    "br" => {
                        let mut run = props(r.child("rPr"));
                        run.text = "\u{b}".into();
                        para.runs.push(run);
                    }
                    "endParaRPr" => para.end = props(Some(r)),
                    _ => {}
                }
            }
            para
        })
        .collect()
}

fn props(rpr: Option<&El>) -> Run {
    let Some(r) = rpr else {
        return Run::default();
    };
    let flag = |k: &str| r.get(k).map(|v| v == "1" || v == "true");
    Run {
        text: String::new(),
        bold: flag("b"),
        italic: flag("i"),
        underline: r.get("u").map(|u| u != "none"),
        size: r
            .get("sz")
            .and_then(|v| v.parse::<u32>().ok())
            .map(|v| (v / 100) as u16),
        color: r
            .child("solidFill")
            .and_then(|f| f.child("srgbClr"))
            .and_then(|c| c.get("val"))
            .and_then(|v| u32::from_str_radix(v, 16).ok())
            .map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8]),
    }
}
