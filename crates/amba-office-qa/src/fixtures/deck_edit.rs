//! The Slides editing corpus of the `p-edit-sweep` QA scenario: a dozen made-up
//! Vietnamese SME decks, each mixing the constructs real files mix (title and body placeholders,
//! multi-level bullets, text boxes, groups, tables, notes, hyperlinks, fields, mixed runs,
//! autofit, vertical text, CJK, master and layout text styles). The building blocks are here;
//! the deck recipes are in `deck_edit_decks`. QA fixture kinds are `pptx-edit-<name>`.
//! The package is the neutral deck template's master, layouts and themes plus the slides written
//! here.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Template parts copied as they are (the master and layouts may be patched, see `Deck::styled`).
const TEMPLATE: &[&str] = &[
    "_rels/.rels",
    "docProps/app.xml",
    "docProps/core.xml",
    "ppt/presProps.xml",
    "ppt/viewProps.xml",
    "ppt/tableStyles.xml",
    "ppt/theme/theme1.xml",
    "ppt/theme/theme2.xml",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideLayouts/slideLayout2.xml",
    "ppt/slideLayouts/slideLayout3.xml",
    "ppt/slideLayouts/slideLayout4.xml",
    "ppt/slideLayouts/slideLayout5.xml",
    "ppt/slideLayouts/slideLayout6.xml",
    "ppt/slideLayouts/slideLayout7.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout2.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout3.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout4.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout5.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout6.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout7.xml.rels",
    "ppt/notesMasters/notesMaster1.xml",
    "ppt/notesMasters/_rels/notesMaster1.xml.rels",
];
const CONTENT_TYPES: &str = "[Content_Types].xml";
const PRESENTATION: &str = "ppt/presentation.xml";
const PRES_RELS: &str = "ppt/_rels/presentation.xml.rels";

/// A part of the engine's neutral deck template, read out of the package it hands out: its folder
/// is not there when the engine is a packed crate.
fn neutral(part: &str) -> &'static str {
    static PARTS: OnceLock<HashMap<String, String>> = OnceLock::new();
    let parts = PARTS.get_or_init(|| {
        let bytes = amba_office::pptx::neutral::template_bytes().expect("the neutral template");
        let mut zip = ZipArchive::new(std::io::Cursor::new(bytes)).expect("the neutral template");
        let mut parts = HashMap::new();
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).expect("a part of the neutral template");
            let mut xml = String::new();
            file.read_to_string(&mut xml).expect("the neutral template is XML");
            let name = file.name().expect("a part of the neutral template");
            parts.insert(name.to_string(), xml);
        }
        parts
    });
    parts.get(part).unwrap_or_else(|| panic!("the neutral template has no {part}"))
}

/// One slide: the layout (1 title, 2 title+content, 3 two content, 4 section, 5 title only, 6 blank).
pub(super) struct Slide {
    pub layout: u8,
    /// The shapes, inside `p:spTree` after the group properties.
    pub shapes: String,
    pub notes: Option<String>,
    /// Relationships of hyperlinks: (external, target); `rId100 + index`.
    pub links: Vec<(bool, String)>,
}

impl Slide {
    pub fn new(layout: u8) -> Self {
        Slide {
            layout,
            shapes: String::new(),
            notes: None,
            links: Vec::new(),
        }
    }
    pub fn add(mut self, xml: impl AsRef<str>) -> Self {
        self.shapes.push_str(xml.as_ref());
        self
    }
    pub fn notes(mut self, text: &str) -> Self {
        self.notes = Some(text.to_string());
        self
    }
    /// A hyperlink relationship (to a web page, or to slide `target` of the deck); its `r:id`.
    pub fn link(&mut self, external: bool, target: &str) -> String {
        self.links.push((external, target.to_string()));
        format!("rId{}", 99 + self.links.len())
    }
}

/// One corpus deck. `styled`: the master's body style and the Title and Content layout get their
/// own text styles, so paragraphs inherit sizes, bullets and margins from them.
pub(super) struct Deck {
    pub name: &'static str,
    pub slides: Vec<Slide>,
    pub styled: bool,
}

// ─── Text ───

pub(super) fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A plain run.
pub(super) fn r(t: &str) -> String {
    format!(
        r#"<a:r><a:rPr lang="vi-VN" dirty="0"/><a:t>{}</a:t></a:r>"#,
        esc(t)
    )
}

/// A run with `rPr` attributes and children (`<a:solidFill>`, `<a:hlinkClick/>` …).
pub(super) fn rf(attrs: &str, inner: &str, t: &str) -> String {
    let lang = if attrs.contains("lang=") {
        ""
    } else {
        r#"lang="vi-VN""#
    };
    format!(
        r#"<a:r><a:rPr {lang} {attrs} dirty="0">{inner}</a:rPr><a:t>{}</a:t></a:r>"#,
        esc(t)
    )
}

pub(super) fn color(rgb: &str) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{rgb}"/></a:solidFill>"#)
}

/// A field run (`slidenum`, `datetime1` …) with its cached text.
pub(super) fn fld(kind: &str, cached: &str) -> String {
    format!(
        r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="{kind}"><a:rPr lang="vi-VN"/><a:t>{}</a:t></a:fld>"#,
        esc(cached)
    )
}

pub(super) fn br() -> &'static str {
    r#"<a:br><a:rPr lang="vi-VN"/></a:br>"#
}

/// A paragraph: `<a:pPr attrs>inner</a:pPr>` (left out when both are empty) and the runs.
pub(super) fn p(attrs: &str, inner: &str, runs: &str) -> String {
    let ppr = if attrs.is_empty() && inner.is_empty() {
        String::new()
    } else {
        format!("<a:pPr {attrs}>{inner}</a:pPr>")
    };
    format!("<a:p>{ppr}{runs}</a:p>")
}

/// A plain paragraph.
pub(super) fn pt(t: &str) -> String {
    p("", "", &r(t))
}

/// A paragraph at bullet level `lvl` (0-based).
pub(super) fn pl(lvl: u8, t: &str) -> String {
    if lvl == 0 {
        pt(t)
    } else {
        p(&format!(r#"lvl="{lvl}""#), "", &r(t))
    }
}

// ─── Shapes ───

const ZERO_XFRM: &str = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm>"#;

/// A placeholder with no position of its own (it inherits from the layout and master).
pub(super) fn ph(id: u32, name: &str, ph_attrs: &str, body_pr: &str, paras: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody>{body_pr}<a:lstStyle/>{paras}</p:txBody></p:sp>"#
    )
}

pub(super) fn title(id: u32, text: &str) -> String {
    ph(id, "Title", r#"type="title""#, "<a:bodyPr/>", &pt(text))
}

pub(super) fn body(id: u32, paras: &str) -> String {
    ph(
        id,
        "Content Placeholder",
        r#"idx="1""#,
        "<a:bodyPr/>",
        paras,
    )
}

/// A slide number placeholder with its field.
pub(super) fn sld_num(id: u32, n: u32) -> String {
    ph(
        id,
        "Slide Number",
        r#"type="sldNum" sz="quarter" idx="12""#,
        "<a:bodyPr/>",
        &p("", "", &fld("slidenum", &n.to_string())),
    )
}

/// (x, y, cx, cy) in EMU.
pub(super) type Rect = (i64, i64, i64, i64);

fn xfrm(rot_vert: &str, (x, y, cx, cy): Rect) -> String {
    format!(r#"<a:xfrm{rot_vert}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>"#)
}

/// A text box (`txBox`); `body_pr` is the whole `a:bodyPr` element, `rot` e.g. ` rot="900000"`.
pub(super) fn textbox(
    id: u32,
    name: &str,
    rot: &str,
    rect: Rect,
    body_pr: &str,
    paras: &str,
) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody>{body_pr}<a:lstStyle/>{paras}</p:txBody></p:sp>"#,
        xfrm(rot, rect)
    )
}

/// A filled shape with text (a rounded rectangle).
pub(super) fn shape(id: u32, name: &str, rect: Rect, fill: &str, paras: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>{}</p:spPr><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/>{paras}</p:txBody></p:sp>"#,
        xfrm("", rect),
        color(fill)
    )
}

/// A group (child and parent coordinates are the same).
pub(super) fn group(id: u32, name: &str, (x, y, cx, cy): Rect, children: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/><a:chOff x="{x}" y="{y}"/><a:chExt cx="{cx}" cy="{cy}"/></a:xfrm></p:grpSpPr>{children}</p:grpSp>"#
    )
}

/// A table cell: `attrs` is e.g. ` gridSpan="2"`; `paras` the cell's paragraphs.
pub(super) fn tc(attrs: &str, paras: &str) -> String {
    format!(r#"<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/>{paras}</a:txBody><a:tcPr/></a:tc>"#)
}

/// A merged-away cell.
pub(super) fn tc_merged(attrs: &str) -> String {
    tc(attrs, r#"<a:p><a:endParaRPr lang="vi-VN"/></a:p>"#)
}

/// A table of `cols` equal columns; each row is its cells' XML.
pub(super) fn table(
    id: u32,
    name: &str,
    (x, y, cx): (i64, i64, i64),
    cols: usize,
    rows: &[Vec<String>],
) -> String {
    let w = cx / cols as i64;
    let grid: String = (0..cols)
        .map(|_| format!(r#"<a:gridCol w="{w}"/>"#))
        .collect();
    let trs: String = rows
        .iter()
        .map(|r| format!(r#"<a:tr h="420000">{}</a:tr>"#, r.concat()))
        .collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{name}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid>{grid}</a:tblGrid>{trs}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        420_000 * rows.len() as i64
    )
}

// ─── Package ───

fn slide_xml(s: &Slide) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{ZERO_XFRM}</p:grpSpPr>{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        s.shapes
    )
}

fn slide_rels(s: &Slide, n: usize) -> String {
    let mut x = format!(
        r#"<Relationship Id="rId1" Type="{REL}/slideLayout" Target="../slideLayouts/slideLayout{}.xml"/>"#,
        s.layout
    );
    if s.notes.is_some() {
        x += &format!(
            r#"<Relationship Id="rId2" Type="{REL}/notesSlide" Target="../notesSlides/notesSlide{n}.xml"/>"#
        );
    }
    for (i, (external, target)) in s.links.iter().enumerate() {
        let id = 100 + i;
        if *external {
            x += &format!(
                r#"<Relationship Id="rId{id}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,
                esc(target)
            );
        } else {
            x += &format!(r#"<Relationship Id="rId{id}" Type="{REL}/slide" Target="{target}"/>"#);
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{x}</Relationships>"#
    )
}

fn notes_xml(text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{ZERO_XFRM}</p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg" idx="2"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" sz="quarter" idx="3"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
        pt(text)
    )
}

fn notes_rels(n: usize) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/notesMaster" Target="../notesMasters/notesMaster1.xml"/><Relationship Id="rId2" Type="{REL}/slide" Target="../slides/slide{n}.xml"/></Relationships>"#
    )
}

/// The master and layout text styles of a `styled` deck: bigger italic body with square bullets,
/// and a Title and Content layout whose body has its own first-level style.
fn style(name: &str, xml: &str) -> String {
    match name {
        "ppt/slideMasters/slideMaster1.xml" => xml.replacen(
            r#"<a:buChar char="•"/><a:defRPr sz="2000" kern="1200">"#,
            r#"<a:buChar char="▪"/><a:defRPr sz="2400" i="1" kern="1200">"#,
            1,
        ),
        "ppt/slideLayouts/slideLayout2.xml" => xml.replacen(
            r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Click to edit Master text styles"#,
            r#"<p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr marL="342900" indent="-342900"><a:defRPr sz="2200" b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:rPr lang="en-US"/><a:t>Click to edit Master text styles"#,
            1,
        ),
        _ => xml.to_string(),
    }
}

/// The deck's package parts.
pub(super) fn package(deck: &Deck) -> Vec<(String, Vec<u8>)> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut ct_extra = String::new();
    let mut ids = String::new();
    let mut rels = String::new();
    for (i, s) in deck.slides.iter().enumerate() {
        let n = i + 1;
        parts.push((
            format!("ppt/slides/slide{n}.xml"),
            slide_xml(s).into_bytes(),
        ));
        parts.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            slide_rels(s, n).into_bytes(),
        ));
        ct_extra += &format!(
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        );
        if let Some(text) = &s.notes {
            parts.push((
                format!("ppt/notesSlides/notesSlide{n}.xml"),
                notes_xml(text).into_bytes(),
            ));
            parts.push((
                format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
                notes_rels(n).into_bytes(),
            ));
            ct_extra += &format!(
                r#"<Override PartName="/ppt/notesSlides/notesSlide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#
            );
        }
        ids += &format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i);
        rels += &format!(
            r#"<Relationship Id="rId{}" Type="{REL}/slide" Target="slides/slide{n}.xml"/>"#,
            10 + i
        );
    }
    let ct = neutral(CONTENT_TYPES)
        .replace(
            "presentationml.template.main+xml",
            "presentationml.presentation.main+xml",
        )
        .replace("</Types>", &format!("{ct_extra}</Types>"));
    let pres = neutral(PRESENTATION).replace(
        "</p:notesMasterIdLst>",
        &format!("</p:notesMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst>"),
    );
    let pres_rels = neutral(PRES_RELS).replace("</Relationships>", &format!("{rels}</Relationships>"));
    parts.push(("[Content_Types].xml".into(), ct.into_bytes()));
    parts.push(("ppt/presentation.xml".into(), pres.into_bytes()));
    parts.push((
        "ppt/_rels/presentation.xml.rels".into(),
        pres_rels.into_bytes(),
    ));
    for name in TEMPLATE {
        let xml = neutral(name);
        let xml = if deck.styled {
            style(name, xml)
        } else {
            xml.to_string()
        };
        parts.push(((*name).to_string(), xml.into_bytes()));
    }
    parts
}

/// The deck as a `.pptx` at `path`.
pub(super) fn write_deck(deck: &Deck, path: &Path) -> Result<(), String> {
    write_parts(&package(deck), path)
}

/// Package parts as a `.pptx` at `path`.
pub(super) fn write_parts(parts: &[(String, Vec<u8>)], path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        zip.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        zip.write_all(body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Fixture kind `pptx-edit-<name>`, or None for any other kind.
pub fn pptx_edit(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let name = kind.strip_prefix("pptx-edit-")?;
    let deck = super::deck_edit_decks::decks()
        .into_iter()
        .find(|d| d.name == name)?;
    Some(write_deck(&deck, path))
}

/// Every fixture kind of the corpus, in order.
pub fn pptx_edit_kinds() -> Vec<String> {
    super::deck_edit_decks::decks()
        .iter()
        .map(|d| format!("pptx-edit-{}", d.name))
        .collect()
}

/// Writes the whole corpus into `dir` (created), one `<name>.pptx` each.
pub fn write_corpus(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    super::deck_edit_decks::decks()
        .iter()
        .map(|d| {
            let p = dir.join(format!("{}.pptx", d.name));
            write_deck(d, &p).map(|()| p)
        })
        .collect()
}
