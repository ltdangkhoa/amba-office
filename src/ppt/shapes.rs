//! Slide shapes as PresentationML: `p:sp`, `p:pic`, `p:grpSp` and tables as `a:tbl`.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use super::persist::rt;
use super::text::{self, Cf, Pf, TextBlock};
use super::Report;
use crate::metafile;
use crate::odraw::records::types;
use crate::odraw::shape::{flags, pid};
use crate::odraw::to_dml::{self, escape, Rect};
use crate::odraw::{BlipKind, BlipStore, Color, Limits, Shape};

/// EMU per master unit (1/576 inch).
const EMU_PER_MASTER: f64 = 914_400.0 / 576.0;

/// The fully resolved master text styles of one main master, per text type (0..=8) and
/// level (0..5).
pub(crate) type MasterStyles = Vec<Vec<(Pf, Cf)>>;

/// Default styles of a text type with no master: 18 pt (44 pt titles) in the first font, in
/// the scheme's text colour; bodies bulleted.
pub(crate) fn default_styles() -> MasterStyles {
    (0..9)
        .map(|t| {
            (0..5)
                .map(|_| {
                    let title = matches!(t, 0 | 6);
                    let pf = Pf {
                        bullet: Some(matches!(t, 1 | 7 | 8)),
                        ..Pf::default()
                    };
                    let cf = Cf {
                        size: Some(if title { 44 } else { 18 }),
                        font: Some(0),
                        color: Some(if title { 0x0300_0000 } else { 0x0100_0000 }),
                        bold: Some(false),
                        italic: Some(false),
                        underline: Some(false),
                    };
                    (pf, cf)
                })
                .collect()
        })
        .collect()
}

/// What the whole conversion shares: fonts, hyperlinks, pictures, and the media written.
pub(crate) struct Ctx<'a> {
    pub fonts: Vec<String>,
    pub links: HashMap<u32, String>,
    pub store: BlipStore<'a>,
    pub pictures: Option<&'a [u8]>,
    pub limits: Limits,
    /// Media parts written (`ppt/media/image1.png`, bytes).
    pub media: Vec<(String, Vec<u8>)>,
    media_by_pib: HashMap<u32, Option<String>>,
    /// Bytes of [`Ctx::media`].
    media_bytes: usize,
    pub report: Report,
}

impl<'a> Ctx<'a> {
    pub fn new(
        fonts: Vec<String>,
        links: HashMap<u32, String>,
        store: BlipStore<'a>,
        pictures: Option<&'a [u8]>,
    ) -> Self {
        Ctx {
            fonts,
            links,
            store,
            pictures,
            limits: Limits::default(),
            media: Vec::new(),
            media_by_pib: HashMap::new(),
            media_bytes: 0,
            report: Report::default(),
        }
    }

    /// The media part of picture `pib`, written once; `Err((ext, why))` for a metafile that
    /// cannot be drawn (drawn as a labelled placeholder that says why), `Ok(None)` when the
    /// picture is missing.
    fn media(&mut self, pib: u32) -> Result<Option<String>, (&'static str, String)> {
        if let Some(m) = self.media_by_pib.get(&pib) {
            return Ok(m.clone());
        }
        if let Some(e) = self.store.entries.get((pib as usize).wrapping_sub(1)) {
            if e.kind == Some(BlipKind::Pict) {
                return Err(("pict", PICT_WHY.into()));
            }
        }
        let stored = self.pictures.map_or(0, <[u8]>::len);
        let most = MAX_MEDIA.max(stored.saturating_mul(2));
        let blip = self
            .store
            .picture(pib, self.pictures, &self.limits)
            .filter(|b| self.media_bytes.saturating_add(b.data.len()) <= most);
        let name = match blip {
            Some(b) if b.kind == BlipKind::Pict => {
                return Err((b.kind.extension(), PICT_WHY.into()));
            }
            Some(b) => {
                if b.kind.is_metafile() {
                    if let Err(e) = metafile::check(&b.data, &metafile::Limits::default()) {
                        return Err((b.kind.extension(), e.to_string()));
                    }
                }
                let name = format!(
                    "ppt/media/image{}.{}",
                    self.media.len() + 1,
                    b.kind.extension()
                );
                self.media_bytes += b.data.len();
                self.media.push((name.clone(), b.data));
                Some(name)
            }
            None => {
                self.report.missing_pictures += 1;
                None
            }
        };
        self.media_by_pib.insert(pib, name.clone());
        Ok(name)
    }
}

/// Most bytes of pictures written, or twice the bytes of the pictures stored when those are more:
/// several entries of a damaged file may name one picture.
const MAX_MEDIA: usize = 256 * 1024 * 1024;

/// Why a PICT picture is a placeholder.
const PICT_WHY: &str = "PICT is not drawn";

/// What one slide, layout, master or notes part needs while its shapes are written.
pub(crate) struct Part<'s> {
    pub scheme: [[u8; 3]; 8],
    pub styles: &'s MasterStyles,
    /// Outline text of this slide's placeholders (`SlideListWithText`).
    pub outline: Vec<TextBlock>,
    /// Relationships: (id, type suffix, target, external).
    pub rels: Vec<(String, &'static str, String, bool)>,
    /// The place in [`Part::rels`] of each type and target.
    rel_index: HashMap<(&'static str, String), usize>,
    /// Each written shape's `cNvPr` id with the stream offset of its OfficeArt container,
    /// so a save can find the records behind a pptx shape ([`super::Index`]).
    pub map: Vec<(u32, usize)>,
    next_id: u32,
}

impl<'s> Part<'s> {
    pub fn new(scheme: [[u8; 3]; 8], styles: &'s MasterStyles, outline: Vec<TextBlock>) -> Self {
        Part {
            scheme,
            styles,
            outline,
            rels: Vec::new(),
            rel_index: HashMap::new(),
            map: Vec::new(),
            next_id: 2,
        }
    }

    pub fn rel(&mut self, kind: &'static str, target: String, external: bool) -> String {
        let key = (kind, target.clone());
        if let Some(&at) = self.rel_index.get(&key) {
            return self.rels[at].0.clone();
        }
        self.rel_index.insert(key, self.rels.len());
        let id = format!("rId{}", self.rels.len() + 1);
        self.rels.push((id.clone(), kind, target, external));
        id
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    fn resolve(&self) -> impl Fn(Color) -> Option<[u8; 3]> {
        let scheme = self.scheme;
        move |c| match c {
            Color::Scheme(i) => scheme.get(i as usize).copied(),
            _ => None,
        }
    }

    fn text_color(&self, v: u32) -> Option<[u8; 3]> {
        let [r, g, b, i] = v.to_le_bytes();
        match i {
            0xFE => Some([r, g, b]),
            0..=7 => Some(self.scheme[i as usize]),
            _ => None,
        }
    }
}

/// The page box of a top-level shape (its `ClientAnchor`, master units to EMU) or the box of
/// a group member in its group's space (its `ChildAnchor`).
fn rect(s: &Shape<'_>, top: bool) -> Option<Rect> {
    if top {
        let b = s.client_anchor?;
        let v: [i64; 4] = if b.len() >= 16 {
            std::array::from_fn(|i| {
                i32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]) as i64
            })
        } else if b.len() >= 8 {
            std::array::from_fn(|i| i16::from_le_bytes([b[i * 2], b[i * 2 + 1]]) as i64)
        } else {
            return None;
        };
        let [t, l, r, btm] = v.map(|x| (x as f64 * EMU_PER_MASTER).round() as i64);
        Some([l, t, r - l, btm - t])
    } else {
        let [l, t, r, b] = s.child_anchor?.map(i64::from);
        Some([l, t, r - l, b - t])
    }
}

/// The pptx placeholder type and index of a shape's `OEPlaceholderAtom`.
fn placeholder(s: &Shape<'_>) -> Option<(&'static str, u32)> {
    let a = s.client_data.as_ref()?.child(rt::OE_PLACEHOLDER)?.body();
    let position = u32::from_le_bytes(a.get(0..4)?.try_into().ok()?);
    let kind = match *a.get(4)? {
        1 | 13 | 17 => "title",
        3 | 15 => "ctrTitle",
        4 | 16 => "subTitle",
        2 | 6 | 12 | 14 | 18 => "body",
        5 | 11 => "sldImg",
        7 => "dt",
        8 => "sldNum",
        9 => "ftr",
        10 => "hdr",
        19 => "obj",
        20 => "chart",
        21 => "tbl",
        22 => "clipArt",
        23 => "dgm",
        24 => "media",
        25 => "pic",
        _ => return None,
    };
    Some((kind, position))
}

/// Writes one shape (and, for a group, its members). `top` is true for the drawing's
/// top-level shapes, whose anchors are in master units.
pub(crate) fn shape(ctx: &mut Ctx<'_>, part: &mut Part<'_>, s: &Shape<'_>, top: bool) -> String {
    let Some(r) = rect(s, top) else {
        return String::new();
    };
    if s.is_group() {
        if s.props.get(pid::TABLE_PROPERTIES).is_some() {
            if let Some(t) = table(ctx, part, s, r) {
                return t;
            }
            ctx.report.tables_as_groups += 1;
        }
        let id = part.id();
        part.map.push((id, s.offset));
        let child = s
            .group_rect
            .map(|[l, t, rr, b]| [l as i64, t as i64, (rr - l) as i64, (b - t) as i64])
            .unwrap_or(r);
        let mut out = format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"Group {id}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{}</p:grpSpPr>",
            to_dml::group_xfrm(r, child)
        );
        for c in s.children.iter().filter(|c| c.flags & flags::DELETED == 0) {
            out.push_str(&shape(ctx, part, c, false));
        }
        out.push_str("</p:grpSp>");
        return out;
    }
    let r = to_dml::unrotated(r, &s.props);
    let id = part.id();
    part.map.push((id, s.offset));
    let name = s
        .props
        .string(pid::NAME)
        .unwrap_or_else(|| format!("Shape {id}"));
    let link = shape_link(ctx, part, s);
    let ph = placeholder(s);
    let has_text = s.client_textbox.is_some();
    if let (Some(pib), false) = (s.pib(), has_text && s.shape_type != 75) {
        match ctx.media(pib) {
            Ok(Some(media)) => {
                let rid = part.rel("image", media.replacen("ppt/", "../", 1), false);
                let resolve = part.resolve();
                return format!(
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{}\">{link}</p:cNvPr><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}</p:spPr></p:pic>",
                    escape(&name),
                    to_dml::sp_pr(s, r, &resolve, true)
                );
            }
            Ok(None) => {}
            Err((ext, why)) => {
                ctx.report.metafile_placeholders += 1;
                return stand_in(id, &name, r, ext, &why);
            }
        }
    }
    let resolve = part.resolve();
    let sp_pr = to_dml::sp_pr(s, r, &resolve, false);
    let tx_box = if s.shape_type == 202 {
        " txBox=\"1\""
    } else {
        ""
    };
    let ph_xml = ph
        .map(|(t, idx)| format!("<p:ph type=\"{t}\" idx=\"{idx}\"/>"))
        .unwrap_or_default();
    let body = text_body(ctx, part, s, ph.map(|p| p.0));
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\">{link}</p:cNvPr><p:cNvSpPr{tx_box}/><p:nvPr>{ph_xml}</p:nvPr></p:nvSpPr><p:spPr>{sp_pr}</p:spPr>{body}</p:sp>",
        escape(&name)
    )
}

/// A metafile picture that cannot be drawn: a labelled box that says why (Decision D7).
fn stand_in(id: u32, name: &str, r: Rect, ext: &str, why: &str) -> String {
    let [x, y, w, h] = r;
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\" descr=\"{ext} picture\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"F2F2F2\"/></a:solidFill><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"A6A6A6\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln></p:spPr><p:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"1200\"><a:solidFill><a:srgbClr val=\"7F7F7F\"/></a:solidFill></a:rPr><a:t>{} picture ({})</a:t></a:r></a:p></p:txBody></p:sp>",
        escape(name),
        w.max(0),
        h.max(0),
        ext.to_uppercase(),
        escape(why)
    )
}

/// `<a:hlinkClick>` of a shape whose click action is a hyperlink.
fn shape_link(ctx: &Ctx<'_>, part: &mut Part<'_>, s: &Shape<'_>) -> String {
    let Some(id) = s
        .client_data
        .as_ref()
        .and_then(|d| d.child(rt::INTERACTIVE_INFO))
        .and_then(text::link_id)
    else {
        return String::new();
    };
    link_xml(ctx, part, id)
}

fn link_xml(ctx: &Ctx<'_>, part: &mut Part<'_>, id: u32) -> String {
    match ctx.links.get(&id) {
        Some(url) => {
            let rid = part.rel("hyperlink", url.clone(), true);
            format!("<a:hlinkClick r:id=\"{rid}\"/>")
        }
        None => String::new(),
    }
}

/// The text block of a shape: its own text atoms, or the outline text its
/// `OutlineTextRefAtom` points at.
fn block_of(part: &Part<'_>, s: &Shape<'_>) -> Option<TextBlock> {
    let tb = s.client_textbox.as_ref()?;
    if let Some(r) = tb.child(rt::OUTLINE_TEXT_REF) {
        let i = u32::from_le_bytes(r.body().get(0..4)?.try_into().ok()?) as usize;
        return part.outline.get(i).cloned();
    }
    text::blocks(&tb.children).into_iter().next()
}

/// The text type used for a shape's styles: its placeholder's, else its block's.
fn style_type(ph: Option<&str>, block: &TextBlock) -> usize {
    match ph {
        Some("title") => 0,
        Some("ctrTitle") => 6,
        Some("subTitle") => 5,
        Some("body") if block.text_type == 2 => 2,
        Some("body") => 1,
        _ => (block.text_type as usize).min(8),
    }
}

fn text_body(ctx: &Ctx<'_>, part: &mut Part<'_>, s: &Shape<'_>, ph: Option<&str>) -> String {
    let Some(block) = block_of(part, s) else {
        return if ph.is_some() {
            "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody>"
                .into()
        } else {
            String::new()
        };
    };
    format!(
        "<p:txBody>{}<a:lstStyle/>{}</p:txBody>",
        to_dml::body_pr(&s.props),
        paragraphs(ctx, part, &block, style_type(ph, &block))
    )
}

/// The `a:p` elements of a block, each run with its resolved formatting.
fn paragraphs(ctx: &Ctx<'_>, part: &mut Part<'_>, block: &TextBlock, style: usize) -> String {
    let mut out = String::new();
    let styles = part.styles.get(style).cloned().unwrap_or_default();
    for (level, pf, runs) in text::paragraphs(block) {
        let (base_pf, base_cf) = styles.get(level as usize).cloned().unwrap_or_default();
        let pf = base_pf.overlay(&pf);
        out.push_str("<a:p>");
        out.push_str(&ppr(ctx, part, level, &pf, &base_cf));
        let mut last = base_cf.clone();
        for (t, cf, link) in &runs {
            let cf = base_cf.overlay(cf);
            for (k, piece) in t.split('\u{b}').enumerate() {
                if k > 0 {
                    let _ = write!(out, "<a:br>{}</a:br>", rpr(ctx, part, &cf, "a:rPr", None));
                }
                if !piece.is_empty() {
                    let _ = write!(
                        out,
                        "<a:r>{}<a:t>{}</a:t></a:r>",
                        rpr(ctx, part, &cf, "a:rPr", *link),
                        escape(piece)
                    );
                }
            }
            last = cf;
        }
        out.push_str(&rpr(ctx, part, &last, "a:endParaRPr", None));
        out.push_str("</a:p>");
    }
    out
}

/// A spacing value: percent of a line when positive, master units (points × 8) when negative.
fn spacing(tag: &str, v: i16) -> String {
    if v >= 0 {
        format!("<a:{tag}><a:spcPct val=\"{}\"/></a:{tag}>", v as i64 * 1000)
    } else {
        format!(
            "<a:{tag}><a:spcPts val=\"{}\"/></a:{tag}>",
            (-(v as i64)) * 100 / 8
        )
    }
}

fn ppr(ctx: &Ctx<'_>, part: &Part<'_>, level: u16, pf: &Pf, cf: &Cf) -> String {
    let mut attrs = String::new();
    if level > 0 {
        let _ = write!(attrs, " lvl=\"{level}\"");
    }
    let emu = |v: u16| (v as f64 * EMU_PER_MASTER).round() as i64;
    let mar = pf.left_margin.map(emu);
    if let Some(m) = mar {
        let _ = write!(attrs, " marL=\"{m}\"");
    }
    if let Some(i) = pf.indent.map(emu) {
        let _ = write!(attrs, " indent=\"{}\"", i - mar.unwrap_or(0));
    }
    if let Some(a) = pf.align {
        let a = match a {
            1 => "ctr",
            2 => "r",
            3 => "just",
            4 => "dist",
            _ => "l",
        };
        let _ = write!(attrs, " algn=\"{a}\"");
    }
    let mut kids = String::new();
    if let Some(v) = pf.line_spacing {
        kids.push_str(&spacing("lnSpc", v));
    }
    if let Some(v) = pf.space_before {
        kids.push_str(&spacing("spcBef", v));
    }
    if let Some(v) = pf.space_after {
        kids.push_str(&spacing("spcAft", v));
    }
    if pf.bullet == Some(true) {
        if let Some(rgb) = pf.bullet_color.and_then(|c| part.text_color(c)) {
            let _ = write!(
                kids,
                "<a:buClr><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:buClr>",
                rgb[0], rgb[1], rgb[2]
            );
        }
        match pf.bullet_size {
            Some(s) if s > 0 => {
                let _ = write!(kids, "<a:buSzPct val=\"{}\"/>", s as i64 * 1000);
            }
            Some(s) if s < 0 => {
                let _ = write!(kids, "<a:buSzPts val=\"{}\"/>", -(s as i64) * 100);
            }
            _ => {}
        }
        let font = pf
            .bullet_font
            .or(cf.font)
            .and_then(|f| ctx.fonts.get(f as usize));
        if let Some(f) = font {
            let _ = write!(kids, "<a:buFont typeface=\"{}\"/>", escape(f));
        }
        let ch = pf.bullet_char.unwrap_or('\u{2022}');
        let _ = write!(kids, "<a:buChar char=\"{}\"/>", escape(&ch.to_string()));
    } else {
        kids.push_str("<a:buNone/>");
    }
    format!("<a:pPr{attrs}>{kids}</a:pPr>")
}

fn rpr(ctx: &Ctx<'_>, part: &mut Part<'_>, cf: &Cf, tag: &str, link: Option<u32>) -> String {
    let mut attrs = String::from(" lang=\"en-US\"");
    if let Some(s) = cf.size {
        let _ = write!(attrs, " sz=\"{}\"", (s as u32 * 100).clamp(100, 400_000));
    }
    if let Some(b) = cf.bold {
        let _ = write!(attrs, " b=\"{}\"", b as u8);
    }
    if let Some(i) = cf.italic {
        let _ = write!(attrs, " i=\"{}\"", i as u8);
    }
    if cf.underline == Some(true) {
        attrs.push_str(" u=\"sng\"");
    }
    let mut kids = String::new();
    if let Some(rgb) = cf.color.and_then(|c| part.text_color(c)) {
        let _ = write!(
            kids,
            "<a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill>",
            rgb[0], rgb[1], rgb[2]
        );
    }
    if let Some(f) = cf.font.and_then(|f| ctx.fonts.get(f as usize)) {
        let _ = write!(
            kids,
            "<a:latin typeface=\"{0}\"/><a:cs typeface=\"{0}\"/>",
            escape(f)
        );
    }
    if let Some(id) = link {
        kids.push_str(&link_xml(ctx, part, id));
    }
    format!("<{tag}{attrs}>{kids}</{tag}>")
}

/// A table group as a `graphicFrame` with `a:tbl`, when its cells (the members that are not
/// lines) tile a grid exactly; `None` otherwise.
fn table(ctx: &mut Ctx<'_>, part: &mut Part<'_>, s: &Shape<'_>, r: Rect) -> Option<String> {
    let cells: Vec<(&Shape<'_>, [i32; 4])> = s
        .children
        .iter()
        .filter(|c| !to_dml::is_line(c.shape_type) && !c.is_group())
        .filter_map(|c| c.child_anchor.map(|a| (c, a)))
        .collect();
    let lines: Vec<&Shape<'_>> = s
        .children
        .iter()
        .filter(|c| to_dml::is_line(c.shape_type))
        .collect();
    if cells.is_empty() || cells.len() > 10_000 {
        return None;
    }
    let xs: Vec<i32> = cells
        .iter()
        .flat_map(|(_, a)| [a[0], a[2]])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ys: Vec<i32> = cells
        .iter()
        .flat_map(|(_, a)| [a[1], a[3]])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let (cols, rows) = (xs.len() - 1, ys.len() - 1);
    if cols == 0 || rows == 0 || cols * rows > 10_000 {
        return None;
    }
    // Each grid slot covered by exactly one cell; the cell starting there is its owner.
    let mut owner: Vec<Option<(usize, usize, usize)>> = vec![None; cols * rows];
    let mut covered = vec![false; cols * rows];
    for (k, (_, a)) in cells.iter().enumerate() {
        let (c0, c1) = (xs.binary_search(&a[0]).ok()?, xs.binary_search(&a[2]).ok()?);
        let (r0, r1) = (ys.binary_search(&a[1]).ok()?, ys.binary_search(&a[3]).ok()?);
        if c1 <= c0 || r1 <= r0 {
            return None;
        }
        for row in r0..r1 {
            for col in c0..c1 {
                if std::mem::replace(&mut covered[row * cols + col], true) {
                    return None;
                }
            }
        }
        owner[r0 * cols + c0] = Some((k, c1 - c0, r1 - r0));
    }
    if covered.iter().any(|c| !c) {
        return None;
    }
    let [gl, gt, gr, gb] = s.group_rect.unwrap_or([xs[0], ys[0], xs[cols], ys[rows]]);
    let sx = r[2] as f64 / ((gr - gl) as f64).max(1.0);
    let sy = r[3] as f64 / ((gb - gt) as f64).max(1.0);
    let resolve = part.resolve();
    let border = lines
        .first()
        .map(|l| to_dml::line(l, &resolve, false))
        .unwrap_or_default();
    let border = |tag: &str| {
        border
            .replacen("<a:ln", &format!("<a:{tag}"), 1)
            .replace("</a:ln>", &format!("</a:{tag}>"))
    };
    let borders = if lines.is_empty() {
        String::new()
    } else {
        ["lnL", "lnR", "lnT", "lnB"].map(border).concat()
    };
    let id = part.id();
    let mut out = format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\"/><a:tblGrid>",
        r[0], r[1], r[2].max(0), r[3].max(0)
    );
    for c in 0..cols {
        let _ = write!(
            out,
            "<a:gridCol w=\"{}\"/>",
            ((xs[c + 1] - xs[c]) as f64 * sx).round() as i64
        );
    }
    out.push_str("</a:tblGrid>");
    for row in 0..rows {
        let _ = write!(
            out,
            "<a:tr h=\"{}\">",
            ((ys[row + 1] - ys[row]) as f64 * sy).round() as i64
        );
        for col in 0..cols {
            match owner[row * cols + col] {
                Some((k, span_c, span_r)) => {
                    let cell = cells[k].0;
                    let mut attrs = String::new();
                    if span_c > 1 {
                        let _ = write!(attrs, " gridSpan=\"{span_c}\"");
                    }
                    if span_r > 1 {
                        let _ = write!(attrs, " rowSpan=\"{span_r}\"");
                    }
                    let paras = match block_of(part, cell) {
                        Some(b) => paragraphs(ctx, part, &b, style_type(None, &b)),
                        None => "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>".into(),
                    };
                    let resolve = part.resolve();
                    let fill = to_dml::fill(cell, &resolve);
                    let p = &cell.props;
                    let ins = |id: u16, d: u32| p.get(id).unwrap_or(d);
                    let _ = write!(
                        out,
                        "<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/>{paras}</a:txBody><a:tcPr marL=\"{}\" marR=\"{}\" marT=\"{}\" marB=\"{}\">{borders}{fill}</a:tcPr></a:tc>",
                        ins(pid::DX_TEXT_LEFT, 91440),
                        ins(pid::DX_TEXT_RIGHT, 91440),
                        ins(pid::DY_TEXT_TOP, 45720),
                        ins(pid::DY_TEXT_BOTTOM, 45720)
                    );
                }
                None => {
                    let merge = if covered_by_left(&owner, cols, row, col) {
                        " hMerge=\"1\""
                    } else {
                        " vMerge=\"1\""
                    };
                    let _ = write!(out, "<a:tc{merge}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></a:txBody><a:tcPr/></a:tc>");
                }
            }
        }
        out.push_str("</a:tr>");
    }
    out.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
    Some(out)
}

/// Whether slot (row, col) is covered by a cell that starts in the same row (a horizontal
/// merge) rather than in a row above.
fn covered_by_left(
    owner: &[Option<(usize, usize, usize)>],
    cols: usize,
    row: usize,
    col: usize,
) -> bool {
    (0..col)
        .rev()
        .any(|c| owner[row * cols + c].is_some_and(|(_, span, _)| c + span > col))
}

/// `<p:bg>` from a drawing's background shape, else the scheme's background colour.
pub(crate) fn background(part: &Part<'_>, bg: Option<&Shape<'_>>) -> String {
    let resolve = part.resolve();
    let fill = match bg {
        Some(s) => {
            let f = to_dml::fill(s, &resolve);
            if f == "<a:noFill/>" {
                None
            } else {
                Some(f)
            }
        }
        None => None,
    };
    let fill = fill.unwrap_or_else(|| {
        let c = part.scheme[0];
        format!(
            "<a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill>",
            c[0], c[1], c[2]
        )
    });
    format!("<p:bg><p:bgPr>{fill}<a:effectLst/></p:bgPr></p:bg>")
}

/// The shapes of a drawing container (`Drawing` record), as `spTree` content.
pub(crate) fn tree(
    ctx: &mut Ctx<'_>,
    part: &mut Part<'_>,
    drawing: &crate::odraw::Drawing<'_>,
    skip_placeholders: bool,
) -> String {
    let mut out = String::new();
    for s in drawing.shapes() {
        if skip_placeholders && placeholder(s).is_some() {
            continue;
        }
        out.push_str(&shape(ctx, part, s, true));
    }
    out
}

/// The record type of a drawing container inside a `Drawing` record.
pub(crate) const DG: u16 = types::DG_CONTAINER;
