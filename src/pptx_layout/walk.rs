//! The shape tree walk: masters, layouts and slides drawn shape by shape into one display list.
//!
//! Positions come from each shape's `a:xfrm` (inherited from the layout or master placeholder
//! when the slide's placeholder has none). Groups map their children's coordinates
//! (`a:chOff`/`a:chExt`) onto their own box; rotations and flips are transforms about the
//! shape's centre (text turns with the shape but is never mirrored; a vertical flip turns it
//! upside down, as in PowerPoint).

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::verifier::xml::El;

use super::charts::{chart_root, choice_has_native_chart, native_chart};
use super::fill::{
    fill_el, paint_arrow, paint_fill, read_fill, src_rect, style_fill, Fill, LineSpec,
};
use super::geom::geometry;
use super::package::Package;
use super::stand_in::{chart_title, paint_stand_in, StandIn};
use super::style::{num_attr, BodyProps, Levels};
use super::table::{paint_table, TableStyles};
use super::text::{body_text, hlink_rid, LaidText, TextCtx};
use super::theme::Colors;
use super::{SlideShape, SlideText};
use crate::display::{Affine, DisplayListBuilder, FillRule, ImageId, LinkTarget, Path, Rect};
use crate::location::Location;
use crate::metafile;
use crate::pptx::shapes::{placeholder, shape_id, shape_name};
use crate::text::{FontLibrary, TextError};

/// Deepest group nesting drawn.
const MAX_GROUP_DEPTH: usize = 16;

/// Which part a shape tree belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Master,
    Layout,
    Slide,
}

/// Child-to-parent coordinate mapping of a group: `x' = dx + x · sx`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Map {
    sx: f32,
    sy: f32,
    dx: f32,
    dy: f32,
}

impl Map {
    pub(super) const EMU: Map = Map {
        sx: 1.0 / 12_700.0,
        sy: 1.0 / 12_700.0,
        dx: 0.0,
        dy: 0.0,
    };

    /// Maps `x' = dx + x · sx` (points from EMU, or a group's child units).
    pub(super) fn new(sx: f32, sy: f32, dx: f32, dy: f32) -> Map {
        Map { sx, sy, dx, dy }
    }

    pub(super) fn rect(&self, x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(
            self.dx + x as f32 * self.sx,
            self.dy + y as f32 * self.sy,
            w as f32 * self.sx,
            h as f32 * self.sy,
        )
    }
}

/// An `a:xfrm`: offset and extent (EMU), rotation (degrees) and flips.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Xfrm {
    pub(super) off: (f64, f64),
    pub(super) ext: (f64, f64),
    rot: f32,
    flip_h: bool,
    flip_v: bool,
}

fn read_xfrm(x: &El) -> Option<Xfrm> {
    let off = x.child("off")?;
    let ext = x.child("ext")?;
    let n = |e: &El, k: &str| num_attr(e, k).unwrap_or(0.0);
    let flag = |k: &str| matches!(x.get(k), Some("1" | "true"));
    Some(Xfrm {
        off: (n(off, "x"), n(off, "y")),
        ext: (n(ext, "cx").max(0.0), n(ext, "cy").max(0.0)),
        rot: (num_attr(x, "rot").unwrap_or(0.0) / 60_000.0) as f32,
        flip_h: flag("flipH"),
        flip_v: flag("flipV"),
    })
}

/// The `a:xfrm` of a shape's `p:spPr` (or a graphic frame's `p:xfrm`).
pub(super) fn own_xfrm(e: &El) -> Option<Xfrm> {
    e.child("spPr")
        .or_else(|| e.child("grpSpPr"))
        .and_then(|s| s.child("xfrm"))
        .or_else(|| e.child("xfrm"))
        .and_then(read_xfrm)
}

/// Placeholder class used to match a slide placeholder to the master's.
pub(super) fn ph_class(t: &str) -> &str {
    match t {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" => t,
        _ => "body",
    }
}

/// The placeholder of `tree` matching (`ty`, `idx`): by index, then type, then class.
pub(crate) fn find_ph<'t>(root: &'t El, ty: &str, idx: u32, by_idx: bool) -> Option<&'t El> {
    let tree = root.child("cSld")?.child("spTree")?;
    let phs: Vec<(&El, (String, u32))> = tree
        .els()
        .filter_map(|e| placeholder(e).map(|p| (e, p)))
        .collect();
    if by_idx && idx != 0 {
        if let Some((e, _)) = phs.iter().find(|(_, (_, i))| *i == idx) {
            return Some(e);
        }
    }
    phs.iter()
        .find(|(_, (t, _))| t == ty)
        .or_else(|| phs.iter().find(|(_, (t, _))| ph_class(t) == ph_class(ty)))
        .map(|(e, _)| *e)
}

/// What every shape of one slide is drawn with.
pub(crate) struct SlideSources {
    pub master: Rc<El>,
    pub layout: Option<Rc<El>>,
    /// The presentation's `p:defaultTextStyle`.
    pub defaults: Levels,
    /// The master's title, body and other text styles.
    pub tx_styles: [Levels; 3],
    pub table_styles: Rc<TableStyles>,
}

pub(crate) struct Walker<'p, 'c> {
    pub b: DisplayListBuilder,
    pub pkg: &'p mut Package,
    pub fonts: &'p FontLibrary,
    pub colors: Colors<'c>,
    pub src: &'p SlideSources,
    pub index: u32,
    pub regions: bool,
    pub texts: Vec<SlideText>,
    pub shapes: Vec<SlideShape>,
    pub fallbacks: &'p mut BTreeMap<String, u32>,
    /// UI language of stand-in labels ([`super::SlideOptions::locale`]).
    pub locale: String,
    ctm: Affine,
    saved: Vec<Affine>,
    paragraphs: u32,
    /// The current part (for relationship ids) and top-level shape id.
    pub(super) part: String,
    top_id: String,
    /// The shape being drawn belongs to the slide itself, not its layout or master (its text,
    /// a group child's and a table cell's too, can be edited).
    slide_layer: bool,
}

/// Where the owner's text edit addresses a laid-out text body: the id of the shape (or table
/// frame) holding it and the table cell.
type EditAt = Option<(u32, Option<(u32, u32)>)>;

/// What a picture shape draws.
enum Shown {
    Image(ImageId),
    Metafile(
        metafile::Kind,
        Result<metafile::Rendered, metafile::MetafileError>,
    ),
}

impl<'p, 'c> Walker<'p, 'c> {
    pub fn new(
        b: DisplayListBuilder,
        pkg: &'p mut Package,
        fonts: &'p FontLibrary,
        colors: Colors<'c>,
        src: &'p SlideSources,
        index: u32,
        fallbacks: &'p mut BTreeMap<String, u32>,
    ) -> Walker<'p, 'c> {
        Walker {
            b,
            pkg,
            fonts,
            colors,
            src,
            index,
            regions: true,
            texts: Vec::new(),
            shapes: Vec::new(),
            fallbacks,
            locale: String::new(),
            ctm: Affine::IDENTITY,
            saved: Vec::new(),
            paragraphs: 0,
            part: String::new(),
            top_id: String::new(),
            slide_layer: false,
        }
    }

    fn push_tf(&mut self, t: Affine) {
        self.saved.push(self.ctm);
        self.ctm = self.ctm.then_after(t);
        self.b.push_transform(t);
    }

    fn pop_tf(&mut self) {
        if let Some(t) = self.saved.pop() {
            self.ctm = t;
            self.b.pop();
        }
    }

    fn image(
        pkg: &mut Package,
        b: &mut DisplayListBuilder,
        part: &str,
        rid: &str,
    ) -> Option<ImageId> {
        let pic = pkg.picture(part, rid)?;
        Some(b.image(&pic.0, &pic.1))
    }

    /// Draws a part's shape tree (`p:cSld/p:spTree`).
    pub fn tree(&mut self, root: &El, part: &str, layer: Layer) -> Result<(), TextError> {
        let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) else {
            return Ok(());
        };
        self.part = part.to_string();
        self.children(tree, layer, Map::EMU, None, 0, true)
    }

    pub(super) fn children(
        &mut self,
        parent: &El,
        layer: Layer,
        map: Map,
        group_fill: Option<&Fill>,
        depth: usize,
        top: bool,
    ) -> Result<(), TextError> {
        for e in parent.els() {
            let e = match e.local() {
                // Newer content with a fallback: draw the fallback (a picture of it); when it
                // draws nothing (none, or a picture that cannot be decoded), the newer content
                // (a chart frame then draws its stand-in).
                "AlternateContent" => {
                    let before = self.b.items().len();
                    // A chart drawn natively wins over its stored picture.
                    if let Some(choice) = e.child("Choice").filter(|c| {
                        choice_has_native_chart(self.pkg, &self.part, c, &self.colors, &self.locale)
                    }) {
                        self.children(choice, layer, map, group_fill, depth, top)?;
                        continue;
                    }
                    if let Some(alt) = e.child("Fallback") {
                        self.children(alt, layer, map, group_fill, depth, top)?;
                    }
                    if self.b.items().len() == before {
                        if let Some(choice) = e.child("Choice") {
                            self.children(choice, layer, map, group_fill, depth, top)?;
                        }
                    }
                    continue;
                }
                _ => e,
            };
            if layer != Layer::Slide && placeholder(e).is_some() {
                continue;
            }
            if top {
                self.top_id = shape_id(e).map(|i| i.to_string()).unwrap_or_default();
                self.slide_layer = layer == Layer::Slide;
            }
            let before = self.b.items().len();
            match e.local() {
                "sp" | "cxnSp" => self.shape(e, layer, map, group_fill)?,
                "pic" => {
                    self.picture(e, layer, map);
                }
                "graphicFrame" => self.frame(e, layer, map)?,
                "grpSp" if depth < MAX_GROUP_DEPTH => {
                    self.group(e, layer, map, group_fill, depth)?
                }
                _ => {}
            }
            if top && layer == Layer::Slide && self.b.items().len() > before {
                if let Some((r, frame, rot)) = self.bounds(e, layer, map) {
                    if self.regions {
                        let shape = Some(self.top_id.clone()).filter(|s| !s.is_empty());
                        self.b.region(
                            r,
                            Location::Slide {
                                index: self.index,
                                shape,
                            },
                        );
                    }
                    self.shapes.push(SlideShape {
                        id: self.top_id.clone(),
                        name: shape_name(e),
                        kind: if e.local() == "pic" {
                            "picture"
                        } else {
                            "shape"
                        }
                        .into(),
                        element: crate::pptx::shapes::kind(e).into(),
                        rect: r,
                        frame: Some(frame),
                        rot,
                    });
                }
            }
        }
        Ok(())
    }

    /// Inherited placeholders of a slide shape: (layout's, master's).
    pub(super) fn inherited(&self, e: &El, layer: Layer) -> (Option<Rc<El>>, Option<Rc<El>>) {
        if layer != Layer::Slide {
            return (None, None);
        }
        let Some((ty, idx)) = placeholder(e) else {
            return (None, None);
        };
        let layout = self
            .src
            .layout
            .as_ref()
            .and_then(|l| find_ph(l, &ty, idx, true).cloned().map(Rc::new));
        let mty = layout
            .as_ref()
            .and_then(|l| placeholder(l))
            .map(|p| p.0)
            .unwrap_or(ty);
        let master = find_ph(&self.src.master, &mty, 0, false)
            .cloned()
            .map(Rc::new);
        (layout, master)
    }

    fn xfrm_of(&self, e: &El, inh: &(Option<Rc<El>>, Option<Rc<El>>)) -> Option<Xfrm> {
        own_xfrm(e)
            .or_else(|| inh.0.as_deref().and_then(own_xfrm))
            .or_else(|| inh.1.as_deref().and_then(own_xfrm))
    }

    /// Page bounding box of a shape (for its hit region), its unrotated box and its rotation
    /// in degrees.
    pub(super) fn bounds(&self, e: &El, layer: Layer, map: Map) -> Option<(Rect, Rect, f32)> {
        let inh = self.inherited(e, layer);
        let x = self.xfrm_of(e, &inh)?;
        let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
        let hit = aabb(&self.ctm.then_after(spin(r, x.rot, false, false)), r);
        Some((hit, aabb(&self.ctm, r), x.rot))
    }

    fn shape(
        &mut self,
        e: &El,
        layer: Layer,
        map: Map,
        group_fill: Option<&Fill>,
    ) -> Result<(), TextError> {
        let inh = self.inherited(e, layer);
        let Some(x) = self.xfrm_of(e, &inh) else {
            return Ok(());
        };
        let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
        let sp_prs: Vec<&El> = [Some(e), inh.0.as_deref(), inh.1.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(|s| s.child("spPr"))
            .collect();
        let style = e.child("style");
        let colors = self.colors.clone();

        // Geometry from the nearest spPr that has one.
        let geom_pr = sp_prs
            .iter()
            .copied()
            .find(|s| s.child("prstGeom").is_some() || s.child("custGeom").is_some());
        let geom = geometry(geom_pr, r);
        if let Some(name) = &geom.fallback {
            *self.fallbacks.entry(name.clone()).or_default() += 1;
        }
        let mut fill = sp_prs
            .iter()
            .find_map(|s| fill_el(s))
            .and_then(|f| read_fill(f, &colors))
            .or_else(|| {
                style
                    .and_then(|s| s.child("fillRef"))
                    .and_then(|f| style_fill(f, &colors))
            })
            .unwrap_or(Fill::None);
        if fill == Fill::Group {
            fill = group_fill.cloned().unwrap_or(Fill::None);
        }
        let mut line = style
            .and_then(|s| s.child("lnRef"))
            .and_then(|l| LineSpec::style_ref(l, &colors))
            .unwrap_or_default();
        for s in sp_prs.iter().rev() {
            if let Some(ln) = s.child("ln") {
                line.merge(&LineSpec::read(ln, &colors));
            }
        }

        self.push_tf(spin(r, x.rot, x.flip_h, x.flip_v));
        // A link on the shape itself (`p:cNvPr`/`a:hlinkClick`) covers its box; rotated shapes
        // get none (a link rectangle is axis-aligned).
        let t = self.ctm;
        if t.b.abs() < 1e-5 && t.c.abs() < 1e-5 && t.a > 0.0 {
            let rid = e
                .child("nvSpPr")
                .and_then(|n| n.child("cNvPr"))
                .and_then(hlink_rid);
            if let Some(url) = rid.and_then(|rid| self.external_target(&rid)) {
                self.b.link(aabb(&t, r), LinkTarget::Uri(url));
            }
        }
        let part = self.part.clone();
        let stroke = line.finish();
        let img = match &fill {
            Fill::Picture { rid, .. } => Self::image(self.pkg, &mut self.b, &part, rid),
            _ => None,
        };
        for gp in geom.paths.iter().filter(|g| g.fill) {
            paint_fill(&mut self.b, &gp.path, r, &fill, img);
        }
        if let Some((st, color)) = &stroke {
            for gp in geom.paths.iter().filter(|g| g.stroke) {
                self.b.stroke_path(gp.path.clone(), st.clone(), *color);
            }
            if let Some([h_tip, h_from, t_tip, t_from]) = geom.ends {
                if let Some(Some(a)) = line.head {
                    paint_arrow(&mut self.b, h_tip, h_from, a, st, *color);
                }
                if let Some(Some(a)) = line.tail {
                    paint_arrow(&mut self.b, t_tip, t_from, a, st, *color);
                }
            }
        }
        self.pop_tf();

        // Text, turned with the shape but not mirrored.
        if let Some(tx) = e.child("txBody") {
            let ty = placeholder(e).map(|p| p.0);
            let mut levels = self.src.defaults.clone();
            if let Some(t) = &ty {
                let i = match ph_class(t) {
                    "title" => 0,
                    "body" => 1,
                    _ => 2,
                };
                levels.merge(&self.src.tx_styles[i]);
            }
            for inherited in [inh.1.as_deref(), inh.0.as_deref()].into_iter().flatten() {
                levels.merge_el(inherited.child("txBody").and_then(|t| t.child("lstStyle")));
            }
            if let Some(c) = style
                .and_then(|s| s.child("fontRef"))
                .and_then(|f| f.els().next())
            {
                for l in levels.0.iter_mut() {
                    l.def_run.color = Some(c.clone());
                }
            }
            levels.merge_el(tx.child("lstStyle"));
            let mut body = BodyProps::default();
            for src in [inh.1.as_deref(), inh.0.as_deref(), Some(e)]
                .into_iter()
                .flatten()
            {
                if let Some(bp) = src.child("txBody").and_then(|t| t.child("bodyPr")) {
                    body.merge(&BodyProps::read(bp));
                }
            }
            let turn = x.rot + if x.flip_v { 180.0 } else { 0.0 };
            self.push_tf(spin(r, turn, false, false));
            let ctx = TextCtx {
                fonts: self.fonts,
                colors: &colors,
                slide_number: self.index + 1,
            };
            let laid = ctx.paint(&mut self.b, tx, &levels, &body, r)?;
            let at = shape_id(e)
                .filter(|_| self.slide_layer && e.local() == "sp" && !self.top_id.is_empty())
                .map(|id| (id, None));
            self.collect(&laid, at);
            self.pop_tf();
        }
        Ok(())
    }

    /// Draws a picture; false when it has no position or no image that can be decoded.
    fn picture(&mut self, e: &El, layer: Layer, map: Map) -> bool {
        let inh = self.inherited(e, layer);
        let Some(x) = self.xfrm_of(e, &inh) else {
            return false;
        };
        let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
        let Some(bf) = e.child("blipFill") else {
            return false;
        };
        let Some(Fill::Picture { rid, crop }) = read_fill(bf, &self.colors) else {
            return false;
        };
        let geom = geometry(e.child("spPr"), r);
        let part = self.part.clone();
        let Some(pic) = self.pkg.picture(&part, &rid) else {
            return false;
        };
        let shown = if let Some(kind) = metafile::sniff(&pic.1) {
            let limits = metafile::Limits::default();
            Shown::Metafile(kind, metafile::render(&pic.1, self.fonts, &limits))
        } else {
            Shown::Image(self.b.image(&pic.0, &pic.1))
        };
        let alpha = bf
            .child("blip")
            .and_then(|b| b.child("alphaModFix"))
            .and_then(|a| num_attr(a, "amt"))
            .map(|a| (a / 100_000.0) as f32);
        self.push_tf(spin(r, x.rot, x.flip_h, x.flip_v));
        if let Some(a) = alpha {
            self.b.push_opacity(a);
        }
        let clip = geom
            .paths
            .first()
            .map(|g| g.path.clone())
            .unwrap_or_else(|| Path::rect(r));
        self.b.push_clip_path(clip, FillRule::NonZero);
        let crop = crop.or_else(|| bf.child("srcRect").and_then(src_rect));
        match shown {
            Shown::Image(id) => {
                self.b.draw_image(id, r, crop);
            }
            Shown::Metafile(_, Ok(m)) => {
                // The cropped part fills the frame: draw the whole picture larger, behind
                // the clip.
                let c = crop.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0));
                if c.w > 0.0 && c.h > 0.0 {
                    let full = Rect::new(
                        r.x - c.x / c.w * r.w,
                        r.y - c.y / c.h * r.h,
                        r.w / c.w,
                        r.h / c.h,
                    );
                    self.b.draw_list(&m.list, full);
                }
            }
            Shown::Metafile(kind, Err(why)) => {
                let ext = if kind == metafile::Kind::Emf {
                    "EMF"
                } else {
                    "WMF"
                };
                let label = format!("{ext} picture ({why})");
                paint_stand_in(
                    &mut self.b,
                    self.fonts,
                    r,
                    StandIn::Object,
                    Some(&label),
                    &self.locale,
                    "PowerPoint",
                );
            }
        }
        self.b.pop();
        if alpha.is_some() {
            self.b.pop();
        }
        if let Some(ln) = e.child("spPr").and_then(|s| s.child("ln")) {
            if let Some((st, c)) = LineSpec::read(ln, &self.colors).finish() {
                for gp in &geom.paths {
                    self.b.stroke_path(gp.path.clone(), st.clone(), c);
                }
            }
        }
        self.pop_tf();
        true
    }

    fn group(
        &mut self,
        e: &El,
        layer: Layer,
        map: Map,
        group_fill: Option<&Fill>,
        depth: usize,
    ) -> Result<(), TextError> {
        let pr = e.child("grpSpPr");
        let xf = pr.and_then(|p| p.child("xfrm"));
        let Some(x) = xf.and_then(read_xfrm) else {
            return self.children(e, layer, map, group_fill, depth + 1, false);
        };
        let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
        let ch = |k: &str, a: &str| xf.and_then(|x| x.child(k)).and_then(|c| num_attr(c, a));
        let (cox, coy) = (
            ch("chOff", "x").unwrap_or(x.off.0),
            ch("chOff", "y").unwrap_or(x.off.1),
        );
        let (cex, cey) = (
            ch("chExt", "cx").unwrap_or(x.ext.0),
            ch("chExt", "cy").unwrap_or(x.ext.1),
        );
        let sx = if cex > 0.0 { r.w / cex as f32 } else { map.sx };
        let sy = if cey > 0.0 { r.h / cey as f32 } else { map.sy };
        let child = Map {
            sx,
            sy,
            dx: r.x - cox as f32 * sx,
            dy: r.y - coy as f32 * sy,
        };
        let own_fill = pr
            .and_then(fill_el)
            .and_then(|f| read_fill(f, &self.colors));
        let fill = own_fill.as_ref().or(group_fill);
        self.push_tf(spin(r, x.rot, x.flip_h, x.flip_v));
        let res = self.children(e, layer, child, fill, depth + 1, false);
        self.pop_tf();
        res
    }

    /// A graphic frame: a table, a chart drawn natively, or a stand-in for a chart that is
    /// not, SmartArt or an embedded object (an embedded object's stored picture when it has
    /// one). Its position may come from the
    /// layout placeholder it fills.
    fn frame(&mut self, e: &El, layer: Layer, map: Map) -> Result<(), TextError> {
        let inh = self.inherited(e, layer);
        let Some(x) = self.xfrm_of(e, &inh) else {
            return Ok(());
        };
        let r = map.rect(x.off.0, x.off.1, x.ext.0, x.ext.1);
        let data = e.child("graphic").and_then(|g| g.child("graphicData"));
        let uri = data.and_then(|d| d.get("uri")).unwrap_or("");
        if let Some(tbl) = data.and_then(|d| d.child("tbl")) {
            let colors = self.colors.clone();
            let ctx = TextCtx {
                fonts: self.fonts,
                colors: &colors,
                slide_number: self.index + 1,
            };
            let texts = paint_table(
                &mut self.b,
                &ctx,
                tbl,
                r,
                &self.src.defaults,
                &self.src.table_styles,
            )?;
            let frame_id = shape_id(e).filter(|_| self.slide_layer && !self.top_id.is_empty());
            for (cell, t) in &texts {
                self.collect(t, frame_id.map(|id| (id, Some(*cell))));
            }
            return Ok(());
        }
        let kind = StandIn::of_uri(uri);
        if kind == StandIn::Chart {
            let part = self.part.clone();
            if let Some(chart) = native_chart(self.pkg, &part, data, &self.colors, &self.locale) {
                self.push_tf(spin(r, x.rot, false, false));
                crate::chart::draw(
                    &mut self.b,
                    self.fonts,
                    &chart,
                    r,
                    &crate::chart::DrawOptions {
                        format: super::charts::format_options(&self.locale),
                        ..Default::default()
                    },
                );
                self.pop_tf();
                return Ok(());
            }
        }
        // An embedded object's picture of itself (`p:oleObj/p:pic`).
        if kind == StandIn::Object {
            if let Some(pic) = data.and_then(|d| d.find_all("pic").into_iter().next()) {
                if self.picture(pic, Layer::Slide, map) {
                    return Ok(());
                }
            }
        }
        let title = match kind {
            StandIn::Chart => self.chart_title(data),
            _ => None,
        }
        .or_else(|| Some(shape_name(e)).filter(|n| !n.trim().is_empty()));
        *self
            .fallbacks
            .entry(kind.fallback_key().into())
            .or_default() += 1;
        self.push_tf(spin(r, x.rot, false, false));
        paint_stand_in(
            &mut self.b,
            self.fonts,
            r,
            kind,
            title.as_deref(),
            &self.locale,
            "PowerPoint",
        );
        self.pop_tf();
        Ok(())
    }

    /// The title of the chart a graphic frame shows (`c:chart r:id` -> `c:title`).
    fn chart_title(&mut self, data: Option<&El>) -> Option<String> {
        let part = self.part.clone();
        chart_title(&*chart_root(self.pkg, &part, data)?)
    }

    /// Records a text body's lines in page coordinates.
    /// The address of hyperlink relationship `rid` of the current part, when it is external.
    fn external_target(&mut self, rid: &str) -> Option<String> {
        let part = self.part.clone();
        self.pkg
            .rels(&part)
            .iter()
            .find(|r| r.id == rid && r.external)
            .map(|r| r.target.clone())
    }

    fn collect(&mut self, laid: &LaidText, at: EditAt) {
        let t = match laid.transform {
            Some(inner) => self.ctm.then_after(inner),
            None => self.ctm,
        };
        let axis = t.b.abs() < 1e-5 && t.c.abs() < 1e-5 && t.a > 0.0;
        if axis {
            for (rect, rid) in &laid.links {
                if let Some(url) = self.external_target(rid) {
                    self.b.link(aabb(&t, *rect), LinkTarget::Uri(url));
                }
            }
        }
        for l in &laid.lines {
            self.texts.push(SlideText {
                shape: self.top_id.clone(),
                paragraph: self.paragraphs + l.paragraph as u32,
                shape_para: at.map(|_| l.paragraph as u32),
                edit_shape: at
                    .map(|(id, _)| id.to_string())
                    .filter(|id| *id != self.top_id || at.is_some_and(|a| a.1.is_some())),
                cell: at.and_then(|a| a.1),
                start: l.start,
                text: l.text.clone(),
                rect: aabb(&t, l.rect),
                carets: if axis {
                    l.carets.iter().map(|(c, x)| (*c, t.a * x + t.e)).collect()
                } else {
                    Vec::new()
                },
            });
        }
        self.paragraphs += laid.paragraphs.len() as u32;
    }
}

/// Rotation and flips of a box about its centre.
fn spin(r: Rect, rot: f32, flip_h: bool, flip_v: bool) -> Affine {
    if rot == 0.0 && !flip_h && !flip_v {
        return Affine::IDENTITY;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    Affine::translate(cx, cy)
        .then_after(Affine::rotate(rot))
        .then_after(Affine::scale(
            if flip_h { -1.0 } else { 1.0 },
            if flip_v { -1.0 } else { 1.0 },
        ))
        .then_after(Affine::translate(-cx, -cy))
}

/// The axis-aligned box around `r` mapped by `t`.
fn aabb(t: &Affine, r: Rect) -> Rect {
    let pts = [
        (r.x, r.y),
        (r.right(), r.y),
        (r.x, r.bottom()),
        (r.right(), r.bottom()),
    ]
    .map(|(x, y)| t.apply(x, y));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Notes text of a notes slide part's root: its body placeholder's paragraphs.
pub(crate) fn notes_text(root: &El) -> String {
    let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) else {
        return String::new();
    };
    tree.els()
        .filter(|e| placeholder(e).is_some_and(|(t, _)| t == "body"))
        .filter_map(|e| e.child("txBody"))
        .map(|tx| body_text(tx).join("\n"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// The fill of a background (`p:bg`): `p:bgPr` or a theme reference `p:bgRef`.
pub(crate) fn background_fill(bg: &El, colors: &Colors<'_>) -> Option<Fill> {
    if let Some(pr) = bg.child("bgPr") {
        return fill_el(pr).and_then(|f| read_fill(f, colors));
    }
    bg.child("bgRef").and_then(|r| style_fill(r, colors))
}
