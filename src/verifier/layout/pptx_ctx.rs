//! Package access and inherited slide context for the pptx layout check: cached part
//! parsing, relationships, slide order and size, theme fonts, the layout/master a slide
//! inherits from, and frame geometry (EMU).

use super::ph::{find_ph, sp_tree};
use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::xml::{self, Doc, El};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub type Parts = BTreeMap<String, Vec<u8>>;

pub const EMU_PT: f64 = 12700.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn area(&self) -> f64 {
        self.w.max(0.0) * self.h.max(0.0)
    }
    pub fn inter(&self, o: &Rect) -> Rect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = (self.x + self.w).min(o.x + o.w);
        let b = (self.y + self.h).min(o.y + o.h);
        Rect {
            x,
            y,
            w: (r - x).max(0.0),
            h: (b - y).max(0.0),
        }
    }
}

pub struct Pkg<'a> {
    parts: &'a Parts,
    docs: HashMap<String, Option<Rc<Doc>>>,
}

impl<'a> Pkg<'a> {
    pub fn new(parts: &'a Parts) -> Self {
        Self {
            parts,
            docs: HashMap::new(),
        }
    }
    pub fn doc(&mut self, name: &str) -> Option<Rc<Doc>> {
        if !self.docs.contains_key(name) {
            let d = self
                .parts
                .get(name)
                .and_then(|b| xml::parse(b).ok())
                .map(Rc::new);
            self.docs.insert(name.to_string(), d);
        }
        self.docs.get(name).cloned().flatten()
    }
    /// `(id, type, target part)` of the internal relationships of `part`.
    pub fn rels(&mut self, part: &str) -> Vec<(String, String, String)> {
        let Some(d) = self.doc(&rels_path(part)) else {
            return Vec::new();
        };
        d.root
            .els()
            .filter(|r| r.get("TargetMode") != Some("External"))
            .map(|r| {
                let ty = r
                    .get("Type")
                    .unwrap_or("")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                (
                    r.get("Id").unwrap_or("").to_string(),
                    ty,
                    resolve_target(part, r.get("Target").unwrap_or("")),
                )
            })
            .collect()
    }
    pub fn rel_of(&mut self, part: &str, ty: &str) -> Option<String> {
        self.rels(part)
            .into_iter()
            .find(|(_, t, _)| t == ty)
            .map(|(_, _, p)| p)
    }

    pub fn slide_size(&mut self) -> Rect {
        let d = self.doc("ppt/presentation.xml");
        let sz = d.as_ref().and_then(|d| d.root.child("sldSz").cloned());
        Rect {
            x: 0.0,
            y: 0.0,
            w: num(sz.as_ref(), "cx").unwrap_or(12_192_000.0),
            h: num(sz.as_ref(), "cy").unwrap_or(6_858_000.0),
        }
    }

    /// Slide parts in presentation order.
    pub fn slide_parts(&mut self) -> Vec<String> {
        let Some(p) = self.doc("ppt/presentation.xml") else {
            return Vec::new();
        };
        let rels: HashMap<String, String> = self
            .rels("ppt/presentation.xml")
            .into_iter()
            .map(|(id, _, t)| (id, t))
            .collect();
        p.root
            .child("sldIdLst")
            .map(|l| {
                l.els()
                    .filter_map(|s| {
                        s.attrs
                            .iter()
                            .find(|(k, _)| xml::local(k) == "id" && k.contains(':'))
                            .and_then(|(_, v)| rels.get(v).cloned())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Major and minor Latin theme fonts of a master (Calibri when unset).
    pub fn theme_fonts(&mut self, master: Option<&str>) -> (String, String) {
        let theme = master
            .and_then(|m| self.rel_of(m, "theme"))
            .and_then(|t| self.doc(&t));
        let get = |k: &str| {
            theme
                .as_ref()
                .and_then(|t| {
                    t.root
                        .find_all(k)
                        .first()
                        .and_then(|f| f.child("latin"))
                        .and_then(|l| l.get("typeface"))
                        .map(String::from)
                })
                .unwrap_or_else(|| "Calibri".into())
        };
        (get("majorFont"), get("minorFont"))
    }
}

pub fn num(e: Option<&El>, k: &str) -> Option<f64> {
    e?.get(k)?.parse::<f64>().ok()
}

pub fn xfrm_of(e: &El) -> Option<&El> {
    e.child("spPr")
        .or_else(|| e.child("grpSpPr"))
        .and_then(|s| s.child("xfrm"))
        .or_else(|| e.child("xfrm"))
}

/// The shape's own frame (EMU), if it writes one.
pub fn own_frame(e: &El) -> Option<Rect> {
    let x = xfrm_of(e)?;
    let (off, ext) = (x.child("off"), x.child("ext"));
    Some(Rect {
        x: num(off, "x")?,
        y: num(off, "y")?,
        w: num(ext, "cx")?,
        h: num(ext, "cy")?,
    })
}

/// Group transform: child coordinates → slide coordinates.
#[derive(Clone, Copy)]
pub struct Xf {
    pub ox: f64,
    pub oy: f64,
    pub sx: f64,
    pub sy: f64,
    pub cx: f64,
    pub cy: f64,
}

impl Xf {
    pub const ID: Xf = Xf {
        ox: 0.0,
        oy: 0.0,
        sx: 1.0,
        sy: 1.0,
        cx: 0.0,
        cy: 0.0,
    };
    pub fn apply(&self, r: Rect) -> Rect {
        Rect {
            x: self.ox + (r.x - self.cx) * self.sx,
            y: self.oy + (r.y - self.cy) * self.sy,
            w: r.w * self.sx,
            h: r.h * self.sy,
        }
    }
    /// Transform of a `p:grpSp`'s children.
    pub fn group(&self, e: &El) -> Xf {
        let x = xfrm_of(e);
        let g = |c: &str, k: &str| num(x.and_then(|x| x.child(c)), k);
        match (
            g("off", "x"),
            g("off", "y"),
            g("ext", "cx"),
            g("ext", "cy"),
            g("chOff", "x"),
            g("chOff", "y"),
            g("chExt", "cx"),
            g("chExt", "cy"),
        ) {
            (Some(ox), Some(oy), Some(ex), Some(ey), Some(cx), Some(cy), Some(cex), Some(cey)) => {
                let o = self.apply(Rect {
                    x: ox,
                    y: oy,
                    w: ex,
                    h: ey,
                });
                Xf {
                    ox: o.x,
                    oy: o.y,
                    sx: if cex > 0.0 { o.w / cex } else { self.sx },
                    sy: if cey > 0.0 { o.h / cey } else { self.sy },
                    cx,
                    cy,
                }
            }
            _ => *self,
        }
    }
}

/// What one slide inherits.
pub struct SlideCtx {
    pub layout: Option<Rc<Doc>>,
    pub master: Option<Rc<Doc>>,
    pub major: String,
    pub minor: String,
    pub defaults: Option<El>,
    pub slide: Rect,
}

impl SlideCtx {
    pub fn load(pkg: &mut Pkg<'_>, part: &str, defaults: Option<El>, slide: Rect) -> Self {
        let layout_part = pkg.rel_of(part, "slideLayout");
        let master_part = layout_part
            .as_deref()
            .and_then(|l| pkg.rel_of(l, "slideMaster"));
        let (major, minor) = pkg.theme_fonts(master_part.as_deref());
        SlideCtx {
            layout: layout_part.as_deref().and_then(|l| pkg.doc(l)),
            master: master_part.as_deref().and_then(|m| pkg.doc(m)),
            major,
            minor,
            defaults,
            slide,
        }
    }

    /// The layout and master placeholders a slide placeholder inherits from (closest first).
    pub fn ph_chain(&self, ty: &str, idx: &str) -> Vec<El> {
        let mut v = Vec::new();
        for d in [&self.layout, &self.master].into_iter().flatten() {
            if let Some(e) = sp_tree(d).and_then(|t| find_ph(t, ty, idx)) {
                v.push(e.clone());
            }
        }
        v
    }

    /// Master text style for a placeholder type (`None`: not a placeholder → defaults).
    pub fn master_style(&self, ty: Option<&str>) -> Option<El> {
        let name = match ty {
            Some("title" | "ctrTitle") => "titleStyle",
            Some("dt" | "ftr" | "sldNum" | "hdr") => "otherStyle",
            Some(_) => "bodyStyle",
            None => return self.defaults.clone(),
        };
        self.master
            .as_ref()?
            .root
            .child("txStyles")?
            .child(name)
            .cloned()
    }

    pub fn family(&self, face: &str) -> String {
        match face {
            "+mj-lt" => self.major.clone(),
            "+mn-lt" => self.minor.clone(),
            f => f.to_string(),
        }
    }
}
