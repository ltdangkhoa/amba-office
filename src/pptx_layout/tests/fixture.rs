//! Synthetic decks for the slide renderer's tests: one master, one layout and the slides given,
//! zipped into a package. Every part is written here; no file from outside is used.

use std::io::Write;

use crate::display::{DisplayList, Item};
use crate::text::FontLibrary;

use super::super::{layout_pptx, SlideDeck, SlideOptions};

pub const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart""#;

pub const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="T"><a:themeElements><a:clrScheme name="T"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F2A44"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="1F4E79"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="T"><a:majorFont><a:latin typeface="Cambria"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="T"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="25400"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="38100"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst/><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="95000"/></a:schemeClr></a:solidFill><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:shade val="50000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

/// The master's title and body placeholders and text styles.
pub const MASTER_TREE: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="254000"/><a:ext cx="10922000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Body"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="1778000"/><a:ext cx="10922000" cy="4318000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Master body</a:t></a:r></a:p></p:txBody></p:sp>"#;

pub const TX_STYLES: &str = r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:defRPr sz="4400" b="1"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="228600" indent="-228600"><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr sz="2800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr><a:lvl2pPr marL="685800" indent="-228600"><a:buFont typeface="Arial"/><a:buChar char="–"/><a:defRPr sz="2400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl2pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:otherStyle></p:txStyles>"#;

/// A slide of a synthetic deck.
#[derive(Clone, Default)]
pub struct SlideSpec {
    /// The shapes (children of `p:spTree` after its group properties).
    pub tree: String,
    /// Elements of `p:cSld` before the tree (`p:bg`).
    pub bg: String,
    /// Extra attributes of `p:sld`.
    pub attrs: String,
    /// Relationships besides the layout: (id, type suffix, target relative to the slide).
    pub rels: Vec<(String, String, String)>,
    /// Speaker notes text.
    pub notes: Option<String>,
}

impl SlideSpec {
    pub fn new(tree: impl Into<String>) -> SlideSpec {
        SlideSpec {
            tree: tree.into(),
            ..SlideSpec::default()
        }
    }
}

/// A synthetic deck.
#[derive(Clone)]
pub struct DeckSpec {
    pub master_tree: String,
    pub master_bg: String,
    pub tx_styles: String,
    pub layout_tree: String,
    pub slides: Vec<SlideSpec>,
    /// Extra parts: (path, bytes).
    pub parts: Vec<(String, Vec<u8>)>,
    pub table_styles: Option<String>,
    /// Slide size in EMUs (`p:sldSz`); 16:9 (12 192 000 × 6 858 000) when `None`.
    pub slide_size: Option<(u64, u64)>,
}

impl Default for DeckSpec {
    fn default() -> DeckSpec {
        DeckSpec {
            master_tree: MASTER_TREE.into(),
            master_bg: r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#
                .into(),
            tx_styles: TX_STYLES.into(),
            layout_tree: String::new(),
            slides: Vec::new(),
            parts: Vec::new(),
            table_styles: None,
            slide_size: None,
        }
    }
}

fn tree(inner: &str) -> String {
    format!(
        r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{inner}</p:spTree>"#
    )
}

fn rels(list: &[(String, String, String)]) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (id, kind, target) in list {
        let ty = if kind.starts_with("http") {
            kind.clone()
        } else {
            format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}")
        };
        let ext = if kind == "hyperlink" {
            r#" TargetMode="External""#
        } else {
            ""
        };
        s += &format!(r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"{ext}/>"#);
    }
    s + "</Relationships>"
}

fn r(id: &str, kind: &str, target: &str) -> (String, String, String) {
    (id.into(), kind.into(), target.into())
}

impl DeckSpec {
    pub fn with_slide(mut self, s: SlideSpec) -> DeckSpec {
        self.slides.push(s);
        self
    }

    /// The package bytes.
    pub fn bytes(&self) -> Vec<u8> {
        let x = |body: String| {
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{body}"#)
        };
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut put = |p: &str, s: String| files.push((p.to_string(), s.into_bytes()));
        let mut overrides = String::new();
        let mut ids = String::new();
        let mut pres_rels = vec![
            r("rIdM", "slideMaster", "slideMasters/slideMaster1.xml"),
            r("rIdT", "theme", "theme/theme1.xml"),
            r("rIdS", "tableStyles", "tableStyles.xml"),
        ];
        for (i, s) in self.slides.iter().enumerate() {
            let n = i + 1;
            ids += &format!(r#"<p:sldId id="{}" r:id="rIdSl{n}"/>"#, 255 + n);
            pres_rels.push(r(
                &format!("rIdSl{n}"),
                "slide",
                &format!("slides/slide{n}.xml"),
            ));
            overrides += &format!(
                r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
            );
            let mut srels = vec![r("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")];
            srels.extend(s.rels.iter().cloned());
            if let Some(notes) = &s.notes {
                srels.push(r(
                    "rIdN",
                    "notesSlide",
                    &format!("../notesSlides/notesSlide{n}.xml"),
                ));
                put(
                    &format!("ppt/notesSlides/notesSlide{n}.xml"),
                    x(format!(
                        r#"<p:notes {NS}><p:cSld>{}</p:cSld></p:notes>"#,
                        tree(&format!(
                            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image"/><p:cNvSpPr/><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>{notes}</a:t></a:r></a:p></p:txBody></p:sp>"#
                        ))
                    )),
                );
            }
            put(&format!("ppt/slides/_rels/slide{n}.xml.rels"), rels(&srels));
            put(
                &format!("ppt/slides/slide{n}.xml"),
                x(format!(
                    r#"<p:sld {NS} {}><p:cSld>{}{}</p:cSld></p:sld>"#,
                    s.attrs,
                    s.bg,
                    tree(&s.tree)
                )),
            );
        }
        put(
            "[Content_Types].xml",
            x(format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>{overrides}</Types>"#
            )),
        );
        put(
            "_rels/.rels",
            rels(&[r("rId1", "officeDocument", "ppt/presentation.xml")]),
        );
        let (cx, cy) = self.slide_size.unwrap_or((12_192_000, 6_858_000));
        put(
            "ppt/presentation.xml",
            x(format!(
                r#"<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rIdM"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{cx}" cy="{cy}"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#
            )),
        );
        put("ppt/_rels/presentation.xml.rels", rels(&pres_rels));
        put("ppt/theme/theme1.xml", x(THEME.to_string()));
        put("ppt/tableStyles.xml", x(self.table_styles.clone().unwrap_or_else(|| r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"/>"#.into())));
        put(
            "ppt/slideMasters/slideMaster1.xml",
            x(format!(
                r#"<p:sldMaster {NS}><p:cSld>{}{}</p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>{}</p:sldMaster>"#,
                self.master_bg,
                tree(&self.master_tree),
                self.tx_styles
            )),
        );
        put(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            rels(&[
                r("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                r("rId2", "theme", "../theme/theme1.xml"),
            ]),
        );
        put(
            "ppt/slideLayouts/slideLayout1.xml",
            x(format!(
                r#"<p:sldLayout {NS} type="obj"><p:cSld name="Title and Content">{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#,
                tree(&self.layout_tree)
            )),
        );
        put(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            rels(&[r("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]),
        );
        files.extend(self.parts.iter().cloned());

        let mut out = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            zip.start_file(name, opts).unwrap();
            zip.write_all(&data).unwrap();
        }
        zip.finish().unwrap();
        out.into_inner()
    }

    /// Lays the deck out with the bundled fonts.
    pub fn layout(&self) -> SlideDeck {
        layout_pptx(
            &self.bytes(),
            &FontLibrary::bundled(),
            &SlideOptions::default(),
        )
        .unwrap()
    }
}

/// A rectangle shape `id` at (x, y, w, h) points with `sp_pr_extra` in its `p:spPr` and an
/// optional text body (`<a:p>` elements) with `body_pr`.
pub fn shape(
    id: u32,
    (x, y, w, h): (f32, f32, f32, f32),
    sp_pr_extra: &str,
    text: Option<(&str, &str)>,
) -> String {
    let e = |v: f32| (v * 12_700.0).round() as i64;
    let tx = text
        .map(|(body_pr, paras)| {
            format!("<p:txBody><a:bodyPr {body_pr}/><a:lstStyle/>{paras}</p:txBody>")
        })
        .unwrap_or_default();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>{sp_pr_extra}</p:spPr>{tx}</p:sp>"#,
        e(x),
        e(y),
        e(w),
        e(h)
    )
}

/// A placeholder shape on the slide (no position: inherited) with paragraphs.
pub fn placeholder(id: u32, ty: &str, idx: u32, paras: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Ph {id}"/><p:cNvSpPr/><p:nvPr><p:ph type="{ty}" idx="{idx}"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>"#
    )
}

/// One paragraph of plain runs.
pub fn para(text: &str) -> String {
    format!("<a:p><a:r><a:rPr lang=\"vi-VN\"/><a:t>{text}</a:t></a:r></a:p>")
}

/// The glyph runs of a display list, in order.
pub fn runs(list: &DisplayList) -> Vec<&crate::display::GlyphRun> {
    list.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g),
            _ => None,
        })
        .collect()
}

/// The colours of filled paths.
pub fn path_fills(list: &DisplayList) -> Vec<crate::color::Rgba> {
    list.items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

/// A 4 × 2 PNG: left half red, right half blue.
pub fn png() -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(4, 2).unwrap();
    for y in 0..2 {
        for x in 0..4 {
            let c = if x < 2 {
                tiny_skia::ColorU8::from_rgba(255, 0, 0, 255)
            } else {
                tiny_skia::ColorU8::from_rgba(0, 0, 255, 255)
            };
            pm.pixels_mut()[y * 4 + x] = c.premultiply();
        }
    }
    pm.encode_png().unwrap()
}
