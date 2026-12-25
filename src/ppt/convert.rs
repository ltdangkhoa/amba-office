//! The presentation model (document, masters, slides, notes) and the pptx package.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

use super::persist::{rt, Persist};
use super::shapes::{self, default_styles, Ctx, MasterStyles, Part};
use super::text::{self, TextBlock};
use super::{Converted, Index, PartIndex, PptError, SlideIndex};
use crate::odraw::records::{types, Record};
use crate::odraw::{u32_at, BlipStore, Drawing, Limits};

const MAX_SLIDES: usize = 10_000;
const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DEFAULT_SCHEME: [[u8; 3]; 8] = [
    [0xFF, 0xFF, 0xFF],
    [0, 0, 0],
    [0x80, 0x80, 0x80],
    [0, 0, 0],
    [0x00, 0x99, 0xCC],
    [0x33, 0x33, 0x99],
    [0x00, 0x99, 0x99],
    [0x99, 0xCC, 0x00],
];

/// One entry of a `SlideListWithText`: the persist id, the slide id and the outline text.
struct ListEntry {
    persist: u32,
    slide_id: u32,
    outline: Vec<TextBlock>,
}

fn list(doc: &Record<'_>, instance: u16) -> Vec<ListEntry> {
    let mut out: Vec<ListEntry> = Vec::new();
    let mut texts: Vec<Record<'_>> = Vec::new();
    let Some(l) = doc
        .children
        .iter()
        .find(|c| c.rec_type == rt::SLIDE_LIST_WITH_TEXT && c.instance == instance)
    else {
        return out;
    };
    for c in &l.children {
        if c.rec_type == rt::SLIDE_PERSIST_ATOM {
            if let Some(last) = out.last_mut() {
                last.outline = text::blocks(&std::mem::take(&mut texts));
            }
            let b = c.body();
            out.push(ListEntry {
                persist: u32_at(b, 0),
                slide_id: u32_at(b, 12),
                outline: Vec::new(),
            });
        } else {
            texts.push(c.clone());
        }
    }
    if let Some(last) = out.last_mut() {
        last.outline = text::blocks(&texts);
    }
    out
}

fn scheme_of(r: &Record<'_>) -> Option<[[u8; 3]; 8]> {
    r.children
        .iter()
        .find(|c| c.rec_type == rt::COLOR_SCHEME && c.instance == 1)
        .map(text::scheme)
}

fn drawing_of<'a>(r: &Record<'a>) -> Drawing<'a> {
    r.child(rt::DRAWING)
        .and_then(|d| d.child(shapes::DG))
        .map(Drawing::read)
        .unwrap_or_default()
}

/// The text styles of a main master, resolved per text type and level: a type with no
/// style of its own uses its base type (centre body, half and quarter body: body; centre
/// title: title), and each level builds on the level above it.
fn master_styles(master: &Record<'_>) -> MasterStyles {
    let mut out = default_styles();
    let own: HashMap<u16, Vec<(text::Pf, text::Cf)>> = master
        .children_of(rt::TX_MASTER_STYLE)
        .map(|r| (r.instance, text::master_levels(r)))
        .collect();
    for t in [0usize, 1, 2, 3, 4, 5, 6, 7, 8] {
        let base = match t {
            5 | 7 | 8 => Some(1),
            6 => Some(0),
            _ => None,
        };
        let mut levels = match base {
            Some(b) => out[b].clone(),
            None => out[t].clone(),
        };
        if let Some(l) = own.get(&(t as u16)) {
            for i in 0..levels.len() {
                let above = if i == 0 {
                    levels[0].clone()
                } else {
                    levels[i - 1].clone()
                };
                levels[i] = match l.get(i) {
                    Some((pf, cf)) => (above.0.overlay(pf), above.1.overlay(cf)),
                    None => above,
                };
            }
        }
        out[t] = levels;
    }
    out
}

/// A converted master: its pptx part number, styles, scheme and layouts.
struct Master {
    styles: MasterStyles,
    scheme: [[u8; 3]; 8],
    /// Layout part numbers: the plain layout first, then one per title master.
    layouts: Vec<usize>,
}

pub(super) fn convert(
    stream: &[u8],
    user: &[u8],
    pictures: Option<&[u8]>,
) -> Result<Converted, PptError> {
    let limits = Limits::default();
    let persist = Persist::read(stream, user)?;
    let doc = persist.object(persist.document, &limits)?;
    if doc.rec_type != rt::DOCUMENT {
        return Err(PptError::Corrupt(
            "the document reference is not a DocumentContainer".into(),
        ));
    }
    let atom = doc
        .child(rt::DOCUMENT_ATOM)
        .map(|a| a.body())
        .unwrap_or(&[]);
    let emu = |v: u32| ((v as i32).max(1) as i64 * 914_400 / 576).clamp(914_400, 51_206_400);
    let (cx, cy) = if atom.len() >= 16 {
        (emu(u32_at(atom, 0)), emu(u32_at(atom, 4)))
    } else {
        (9_144_000, 6_858_000)
    };
    let (ncx, ncy) = if atom.len() >= 16 {
        (emu(u32_at(atom, 8)), emu(u32_at(atom, 12)))
    } else {
        (6_858_000, 9_144_000)
    };
    let fonts: Vec<String> = doc
        .child(rt::ENVIRONMENT)
        .and_then(|e| e.child(rt::FONT_COLLECTION))
        .map(|f| {
            f.children_of(rt::FONT_ENTITY)
                .map(text::font_name)
                .collect()
        })
        .unwrap_or_default();
    for instance in 0..3 {
        persist.check_repeats(list(&doc, instance).iter().map(|e| e.persist))?;
    }
    let links = hyperlinks(&doc);
    let store = doc
        .child(rt::PP_DRAWING_GROUP)
        .and_then(|g| g.child(types::DGG_CONTAINER))
        .map(BlipStore::read)
        .unwrap_or_default();
    let mut ctx = Ctx::new(fonts, links, store, pictures);
    let mut pkg = Package::default();

    // Masters: main masters become slide masters, title masters extra layouts of theirs.
    let mut masters: Vec<Master> = Vec::new();
    let mut master_by_id: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut title_masters = Vec::new();
    for e in list(&doc, 1) {
        let Ok(rec) = persist.object(e.persist, &limits) else {
            ctx.report.skipped.push(format!("master {}", e.slide_id));
            continue;
        };
        if rec.rec_type == rt::SLIDE {
            title_masters.push((e, rec));
            continue;
        }
        if rec.rec_type != rt::MAIN_MASTER {
            continue;
        }
        let m = pkg.master(&mut ctx, &rec, e.outline, masters.len() + 1);
        master_by_id.insert(e.slide_id, (masters.len(), 0));
        masters.push(m);
    }
    if masters.is_empty() {
        let styles = default_styles();
        let n = pkg.layout(&mut ctx, None, 1, &styles, DEFAULT_SCHEME, "Blank");
        pkg.master_part(1, "", DEFAULT_SCHEME, &styles, &ctx, String::new());
        masters.push(Master {
            styles,
            scheme: DEFAULT_SCHEME,
            layouts: vec![n],
        });
    }
    for (e, rec) in title_masters {
        let main = slide_master_ref(&rec)
            .and_then(|id| master_by_id.get(&id))
            .map(|m| m.0)
            .unwrap_or(0);
        let (styles, scheme) = (
            masters[main].styles.clone(),
            scheme_of(&rec).unwrap_or(masters[main].scheme),
        );
        let n = pkg.layout(
            &mut ctx,
            Some((&rec, e.outline)),
            main + 1,
            &styles,
            scheme,
            "Title Slide",
        );
        masters[main].layouts.push(n);
        master_by_id.insert(e.slide_id, (main, masters[main].layouts.len() - 1));
    }
    for (i, m) in masters.iter().enumerate() {
        pkg.finish_master(i + 1, &m.layouts);
    }

    // Notes, by the slide id they belong to.
    let mut notes: HashMap<u32, (Record<'_>, u32)> = HashMap::new();
    for e in list(&doc, 2) {
        if let Ok(rec) = persist.object(e.persist, &limits) {
            if rec.rec_type == rt::NOTES {
                let slide = rec
                    .child(rt::NOTES_ATOM)
                    .map(|a| u32_at(a.body(), 0))
                    .unwrap_or(0);
                notes.insert(slide, (rec, e.persist));
                notes_ids_insert(&mut pkg, e.slide_id, slide);
            }
        }
    }

    let slides = list(&doc, 0);
    if slides.len() > MAX_SLIDES {
        return Err(PptError::Limit(format!("more than {MAX_SLIDES} slides")));
    }
    for e in slides {
        // A preview's deadline or cancel (`crate::preview`).
        if crate::preview::guard::expired() {
            return Err(PptError::Corrupt(
                "stopped: the preview deadline passed or it was cancelled".into(),
            ));
        }
        let rec = match persist.object(e.persist, &limits) {
            Ok(r) if r.rec_type == rt::SLIDE => r,
            _ => {
                pkg.index.incomplete = true;
                ctx.report.skipped.push(format!(
                    "slide {}",
                    ctx.report.slides + ctx.report.skipped.len() + 1
                ));
                continue;
            }
        };
        let (mi, li) = slide_master_ref(&rec)
            .and_then(|id| master_by_id.get(&id).copied())
            .unwrap_or((0, 0));
        let m = &masters[mi];
        let note = notes.remove(&e.slide_id).or_else(|| {
            let nid = rec.child(rt::SLIDE_ATOM).map(|a| u32_at(a.body(), 16))?;
            let sid = pkg.notes_by_id.get(&nid)?;
            notes.remove(sid)
        });
        pkg.index.slides.push(SlideIndex {
            persist: e.persist,
            slide_id: e.slide_id,
            slide: PartIndex {
                persist: e.persist,
                shapes: Vec::new(),
            },
            notes: None,
        });
        pkg.slide(
            &mut ctx,
            &rec,
            e.outline,
            m,
            m.layouts[li.min(m.layouts.len() - 1)],
            note.as_ref(),
        );
        ctx.report.slides += 1;
    }
    let index = std::mem::take(&mut pkg.index);
    let pptx = pkg
        .finish(&ctx, (cx, cy), (ncx, ncy))
        .map_err(|e| PptError::Corrupt(format!("writing the package: {e}")))?;
    Ok(Converted {
        pptx,
        index,
        report: ctx.report,
    })
}

fn notes_ids_insert(pkg: &mut Package, notes_id: u32, slide_id: u32) {
    pkg.notes_by_id.insert(notes_id, slide_id);
}

/// `masterIdRef` of a slide's `SlideAtom`.
fn slide_master_ref(rec: &Record<'_>) -> Option<u32> {
    rec.child(rt::SLIDE_ATOM)
        .map(|a| u32_at(a.body(), 12))
        .filter(|&id| id != 0)
}

/// `ExHyperlink` id to its target URL.
fn hyperlinks(doc: &Record<'_>) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let Some(list) = doc.child(rt::EX_OBJ_LIST) else {
        return out;
    };
    for h in list.children_of(rt::EX_HYPERLINK) {
        let Some(id) = h.child(rt::EX_HYPERLINK_ATOM).map(|a| u32_at(a.body(), 0)) else {
            continue;
        };
        let target = h
            .children_of(rt::CSTRING)
            .find(|s| s.instance == 1)
            .map(|s| String::from_utf16_lossy(&crate::odraw::utf16_units(s.body())));
        if let Some(t) = target.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
            out.insert(id, t);
        }
    }
    out
}

/// The parts of the package being written.
#[derive(Default)]
struct Package {
    parts: Vec<(String, String)>,
    masters: Vec<usize>,
    layouts: usize,
    slides: usize,
    notes: usize,
    /// Notes id (`SlidePersistAtom.slideId` of a notes entry) to the slide id it belongs to.
    notes_by_id: HashMap<u32, u32>,
    /// Master part bodies waiting for their layout list (xml with a `{LAYOUTS}` mark).
    pending: HashMap<usize, String>,
    /// Relationships of the master parts' own shapes (pictures, hyperlinks).
    master_rels: HashMap<usize, Vec<Rel>>,
    /// Where each slide and notes page came from, for the save.
    index: Index,
}

/// A relationship: id, type suffix, target, external.
type Rel = (String, &'static str, String, bool);

fn rels_xml(rels: &[Rel]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for (id, kind, target, external) in rels {
        let mode = if *external {
            " TargetMode=\"External\""
        } else {
            ""
        };
        let _ = write!(
            out,
            "<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{}\"{mode}/>",
            crate::odraw::to_dml::escape(target)
        );
    }
    out.push_str("</Relationships>");
    out
}

fn xml(body: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{body}")
}

impl Package {
    fn add(&mut self, name: String, content: String) {
        self.parts.push((name, content));
    }

    fn rels_of(&mut self, part: &str, rels: &[Rel]) {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        self.add(format!("{dir}/_rels/{file}.rels"), rels_xml(rels));
    }

    fn master(
        &mut self,
        ctx: &mut Ctx<'_>,
        rec: &Record<'_>,
        outline: Vec<TextBlock>,
        n: usize,
    ) -> Master {
        let styles = master_styles(rec);
        let scheme = scheme_of(rec).unwrap_or(DEFAULT_SCHEME);
        let layout = self.layout(ctx, None, n, &styles, scheme, "Blank");
        let drawing = drawing_of(rec);
        let mut part = Part::new(scheme, &styles, outline);
        let tree = shapes::tree(ctx, &mut part, &drawing, false);
        let bg = shapes::background(&part, drawing.background.as_ref());
        let rels = part.rels.clone();
        self.master_part(n, &tree, scheme, &styles, ctx, bg);
        self.pending_rels(n, rels);
        Master {
            styles,
            scheme,
            layouts: vec![layout],
        }
    }

    fn pending_rels(&mut self, n: usize, rels: Vec<Rel>) {
        self.master_rels.insert(n, rels);
    }

    /// The slide master part, with its layout list filled in by [`Package::finish_master`].
    fn master_part(
        &mut self,
        n: usize,
        tree: &str,
        scheme: [[u8; 3]; 8],
        styles: &MasterStyles,
        ctx: &Ctx<'_>,
        bg: String,
    ) {
        let bg = if bg.is_empty() {
            let c = scheme[0];
            format!("<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>", c[0], c[1], c[2])
        } else {
            bg
        };
        let body = format!(
            "<p:sldMaster {NS}><p:cSld>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{tree}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>{{LAYOUTS}}<p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle></p:txStyles></p:sldMaster>",
            levels_xml(ctx, &styles[0], scheme),
            levels_xml(ctx, &styles[1], scheme),
            levels_xml(ctx, &styles[4], scheme)
        );
        self.pending.insert(n, body);
        self.masters.push(n);
        self.add(
            format!("ppt/theme/theme{n}.xml"),
            theme(
                scheme,
                ctx.fonts.first().map(String::as_str).unwrap_or("Arial"),
            ),
        );
    }

    fn finish_master(&mut self, n: usize, layouts: &[usize]) {
        let Some(body) = self.pending.remove(&n) else {
            return;
        };
        let mut ids = String::from("<p:sldLayoutIdLst>");
        let mut rels = self.master_rels.remove(&n).unwrap_or_default();
        for (k, l) in layouts.iter().enumerate() {
            let rid = format!("rIdL{}", k + 1);
            let _ = write!(
                ids,
                "<p:sldLayoutId id=\"{}\" r:id=\"{rid}\"/>",
                2_147_483_648u64 + (n * 1000 + l) as u64
            );
            rels.push((
                rid,
                "slideLayout",
                format!("../slideLayouts/slideLayout{l}.xml"),
                false,
            ));
        }
        ids.push_str("</p:sldLayoutIdLst>");
        rels.push((
            "rIdT".into(),
            "theme",
            format!("../theme/theme{n}.xml"),
            false,
        ));
        let part = format!("ppt/slideMasters/slideMaster{n}.xml");
        self.add(part.clone(), xml(&body.replace("{LAYOUTS}", &ids)));
        self.rels_of(&part, &rels);
    }

    /// A slide layout: empty, or the shapes of a title master.
    fn layout(
        &mut self,
        ctx: &mut Ctx<'_>,
        title: Option<(&Record<'_>, Vec<TextBlock>)>,
        master: usize,
        styles: &MasterStyles,
        scheme: [[u8; 3]; 8],
        name: &str,
    ) -> usize {
        self.layouts += 1;
        let n = self.layouts;
        let mut rels: Vec<Rel> = Vec::new();
        let (tree, bg) = match title {
            Some((rec, outline)) => {
                let drawing = drawing_of(rec);
                let mut part = Part::new(scheme, styles, outline);
                let tree = shapes::tree(ctx, &mut part, &drawing, false);
                let bg = if drawing.background.is_some() {
                    shapes::background(&part, drawing.background.as_ref())
                } else {
                    String::new()
                };
                rels = part.rels;
                (tree, bg)
            }
            None => (String::new(), String::new()),
        };
        rels.push((
            "rIdM".into(),
            "slideMaster",
            format!("../slideMasters/slideMaster{master}.xml"),
            false,
        ));
        let part = format!("ppt/slideLayouts/slideLayout{n}.xml");
        self.add(
            part.clone(),
            xml(&format!(
                "<p:sldLayout {NS} preserve=\"1\"><p:cSld name=\"{name}\">{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
            )),
        );
        self.rels_of(&part, &rels);
        n
    }

    fn slide(
        &mut self,
        ctx: &mut Ctx<'_>,
        rec: &Record<'_>,
        outline: Vec<TextBlock>,
        m: &Master,
        layout: usize,
        note: Option<&(Record<'_>, u32)>,
    ) {
        self.slides += 1;
        let n = self.slides;
        let flags = rec
            .child(rt::SLIDE_ATOM)
            .map(|a| crate::odraw::u16_at(a.body(), 20))
            .unwrap_or(0x7);
        let scheme = if flags & 0x2 != 0 {
            m.scheme
        } else {
            scheme_of(rec).unwrap_or(m.scheme)
        };
        let drawing = drawing_of(rec);
        let mut part = Part::new(scheme, &m.styles, outline);
        let tree = shapes::tree(ctx, &mut part, &drawing, false);
        if let Some(last) = self.index.slides.last_mut() {
            last.slide.shapes = std::mem::take(&mut part.map);
        }
        let bg = if flags & 0x4 == 0 {
            shapes::background(&part, drawing.background.as_ref())
        } else {
            String::new()
        };
        let show = if flags & 0x1 == 0 {
            " showMasterSp=\"0\""
        } else {
            ""
        };
        part.rel(
            "slideLayout",
            format!("../slideLayouts/slideLayout{layout}.xml"),
            false,
        );
        if let Some((note, persist)) = note {
            self.notes += 1;
            let k = self.notes;
            part.rel(
                "notesSlide",
                format!("../notesSlides/notesSlide{k}.xml"),
                false,
            );
            let shapes = self.notes_part(ctx, note, k, n, m);
            if let Some(last) = self.index.slides.last_mut() {
                last.notes = Some(PartIndex {
                    persist: *persist,
                    shapes,
                });
            }
        }
        let name = format!("ppt/slides/slide{n}.xml");
        self.add(
            name.clone(),
            xml(&format!(
                "<p:sld {NS}{show}><p:cSld>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
            )),
        );
        let rels = part.rels.clone();
        self.rels_of(&name, &rels);
    }

    fn notes_part(
        &mut self,
        ctx: &mut Ctx<'_>,
        rec: &Record<'_>,
        k: usize,
        slide: usize,
        m: &Master,
    ) -> Vec<(u32, usize)> {
        let scheme = scheme_of(rec).unwrap_or(m.scheme);
        let drawing = drawing_of(rec);
        let mut part = Part::new(scheme, &m.styles, Vec::new());
        let tree = shapes::tree(ctx, &mut part, &drawing, false);
        part.rel("slide", format!("../slides/slide{slide}.xml"), false);
        part.rel(
            "notesMaster",
            "../notesMasters/notesMaster1.xml".into(),
            false,
        );
        let map = std::mem::take(&mut part.map);
        let name = format!("ppt/notesSlides/notesSlide{k}.xml");
        self.add(
            name.clone(),
            xml(&format!(
                "<p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
            )),
        );
        let rels = part.rels.clone();
        self.rels_of(&name, &rels);
        map
    }

    fn finish(
        mut self,
        ctx: &Ctx<'_>,
        size: (i64, i64),
        notes_size: (i64, i64),
    ) -> zip::result::ZipResult<Vec<u8>> {
        let mut pres_rels: Vec<Rel> = Vec::new();
        let mut masters = String::from("<p:sldMasterIdLst>");
        for (i, n) in self.masters.clone().iter().enumerate() {
            let rid = format!("rId{}", pres_rels.len() + 1);
            let _ = write!(
                masters,
                "<p:sldMasterId id=\"{}\" r:id=\"{rid}\"/>",
                2_147_483_648u64 + (i as u64) * 10_000
            );
            pres_rels.push((
                rid,
                "slideMaster",
                format!("slideMasters/slideMaster{n}.xml"),
                false,
            ));
        }
        masters.push_str("</p:sldMasterIdLst>");
        // Always present, so speaker notes can be added to a deck that has none yet.
        let notes_master = {
            let rid = format!("rId{}", pres_rels.len() + 1);
            pres_rels.push((
                rid.clone(),
                "notesMaster",
                "notesMasters/notesMaster1.xml".into(),
                false,
            ));
            let theme_n = self.masters.len() + 1;
            self.add(
                format!("ppt/theme/theme{theme_n}.xml"),
                theme(
                    DEFAULT_SCHEME,
                    ctx.fonts.first().map(String::as_str).unwrap_or("Arial"),
                ),
            );
            self.add(
                "ppt/notesMasters/notesMaster1.xml".into(),
                xml(&format!("<p:notesMaster {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/></p:notesMaster>")),
            );
            self.rels_of(
                "ppt/notesMasters/notesMaster1.xml",
                &[(
                    "rId1".into(),
                    "theme",
                    format!("../theme/theme{theme_n}.xml"),
                    false,
                )],
            );
            format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"{rid}\"/></p:notesMasterIdLst>")
        };
        let mut slides = String::new();
        if self.slides > 0 {
            slides.push_str("<p:sldIdLst>");
            for s in 1..=self.slides {
                let rid = format!("rId{}", pres_rels.len() + 1);
                let _ = write!(slides, "<p:sldId id=\"{}\" r:id=\"{rid}\"/>", 255 + s);
                pres_rels.push((rid, "slide", format!("slides/slide{s}.xml"), false));
            }
            slides.push_str("</p:sldIdLst>");
        }
        let n = self.masters.len();
        pres_rels.push((
            format!("rId{}", pres_rels.len() + 1),
            "theme",
            format!("theme/theme{n}.xml"),
            false,
        ));
        self.add(
            "ppt/presentation.xml".into(),
            xml(&format!(
                "<p:presentation {NS} saveSubsetFonts=\"1\">{masters}{notes_master}{slides}<p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"{}\" cy=\"{}\"/></p:presentation>",
                size.0, size.1, notes_size.0, notes_size.1
            )),
        );
        self.rels_of("ppt/presentation.xml", &pres_rels);
        self.add(
            "_rels/.rels".into(),
            rels_xml(&[(
                "rId1".into(),
                "officeDocument",
                "ppt/presentation.xml".into(),
                false,
            )]),
        );
        let mut ct = String::from("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>");
        let mut exts: Vec<&str> = ctx
            .media
            .iter()
            .filter_map(|(n, _)| n.rsplit_once('.').map(|e| e.1))
            .collect();
        exts.sort_unstable();
        exts.dedup();
        for e in exts {
            let mime = match e {
                "png" => "image/png",
                "jpeg" => "image/jpeg",
                "bmp" => "image/bmp",
                "tiff" => "image/tiff",
                "emf" => "image/x-emf",
                "wmf" => "image/x-wmf",
                _ => "application/octet-stream",
            };
            let _ = write!(ct, "<Default Extension=\"{e}\" ContentType=\"{mime}\"/>");
        }
        let pml = "application/vnd.openxmlformats-officedocument.presentationml";
        for (name, _) in &self.parts {
            let kind = if name == "ppt/presentation.xml" {
                "presentation.main+xml"
            } else if name.starts_with("ppt/slides/") && !name.contains("_rels") {
                "slide+xml"
            } else if name.starts_with("ppt/slideLayouts/") && !name.contains("_rels") {
                "slideLayout+xml"
            } else if name.starts_with("ppt/slideMasters/") && !name.contains("_rels") {
                "slideMaster+xml"
            } else if name.starts_with("ppt/notesSlides/") && !name.contains("_rels") {
                "notesSlide+xml"
            } else if name.starts_with("ppt/notesMasters/") && !name.contains("_rels") {
                "notesMaster+xml"
            } else if name.starts_with("ppt/theme/") {
                let _ = write!(ct, "<Override PartName=\"/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>");
                continue;
            } else {
                continue;
            };
            let _ = write!(
                ct,
                "<Override PartName=\"/{name}\" ContentType=\"{pml}.{kind}\"/>"
            );
        }
        ct.push_str("</Types>");
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = crate::zip_write::options(zip::CompressionMethod::Deflated);
        w.start_file("[Content_Types].xml", opts)?;
        w.write_all(xml(&ct).as_bytes())?;
        for (name, content) in &self.parts {
            w.start_file(name.as_str(), opts)?;
            w.write_all(content.as_bytes())?;
        }
        let stored = crate::zip_write::options(zip::CompressionMethod::Stored);
        for (name, bytes) in &ctx.media {
            w.start_file(name.as_str(), stored)?;
            w.write_all(bytes)?;
        }
        Ok(w.finish()?.into_inner())
    }
}

/// `a:lvl1pPr`..`a:lvl5pPr` of a master text style.
fn levels_xml(ctx: &Ctx<'_>, levels: &[(text::Pf, text::Cf)], scheme: [[u8; 3]; 8]) -> String {
    let mut out = String::new();
    for (i, (pf, cf)) in levels.iter().enumerate().take(5) {
        let mut attrs = String::new();
        if let Some(m) = pf.left_margin {
            let mar = m as i64 * 914_400 / 576;
            let _ = write!(attrs, " marL=\"{mar}\"");
            if let Some(ind) = pf.indent {
                let _ = write!(attrs, " indent=\"{}\"", ind as i64 * 914_400 / 576 - mar);
            }
        }
        let bullet = if pf.bullet == Some(true) {
            format!(
                "<a:buChar char=\"{}\"/>",
                crate::odraw::to_dml::escape(&pf.bullet_char.unwrap_or('\u{2022}').to_string())
            )
        } else {
            "<a:buNone/>".into()
        };
        let mut rpr = String::new();
        if let Some(s) = cf.size {
            let _ = write!(rpr, " sz=\"{}\"", (s as u32 * 100).clamp(100, 400_000));
        }
        if cf.bold == Some(true) {
            rpr.push_str(" b=\"1\"");
        }
        let mut kids = String::new();
        if let Some(c) = cf.color {
            let [r, g, b, idx] = c.to_le_bytes();
            let rgb = if idx == 0xFE {
                Some([r, g, b])
            } else {
                scheme.get(idx as usize).copied()
            };
            if let Some(c) = rgb {
                let _ = write!(
                    kids,
                    "<a:solidFill><a:srgbClr val=\"{:02X}{:02X}{:02X}\"/></a:solidFill>",
                    c[0], c[1], c[2]
                );
            }
        }
        if let Some(f) = cf.font.and_then(|f| ctx.fonts.get(f as usize)) {
            let _ = write!(
                kids,
                "<a:latin typeface=\"{}\"/>",
                crate::odraw::to_dml::escape(f)
            );
        }
        let _ = write!(
            out,
            "<a:lvl{}pPr{attrs}>{bullet}<a:defRPr{rpr}>{kids}</a:defRPr></a:lvl{}pPr>",
            i + 1,
            i + 1
        );
    }
    out
}

/// A theme with the master's colour scheme and its first font.
fn theme(s: [[u8; 3]; 8], font: &str) -> String {
    let c = |i: usize| {
        format!(
            "<a:srgbClr val=\"{:02X}{:02X}{:02X}\"/>",
            s[i][0], s[i][1], s[i][2]
        )
    };
    let font = crate::odraw::to_dml::escape(font);
    xml(&format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"PowerPoint 97-2003\"><a:themeElements><a:clrScheme name=\"ppt\"><a:dk1>{}</a:dk1><a:lt1>{}</a:lt1><a:dk2>{}</a:dk2><a:lt2>{}</a:lt2><a:accent1>{}</a:accent1><a:accent2>{}</a:accent2><a:accent3>{}</a:accent3><a:accent4>{}</a:accent4><a:accent5>{}</a:accent5><a:accent6>{}</a:accent6><a:hlink>{}</a:hlink><a:folHlink>{}</a:folHlink></a:clrScheme><a:fontScheme name=\"ppt\"><a:majorFont><a:latin typeface=\"{font}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont><a:minorFont><a:latin typeface=\"{font}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme><a:fmtScheme name=\"ppt\"><a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"25400\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"38100\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        c(1), c(0), c(3), c(2), c(4), c(5), c(6), c(7), c(4), c(5), c(6), c(7)
    ))
}
