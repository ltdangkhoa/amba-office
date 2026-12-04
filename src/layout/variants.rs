//! The spike's labelled variants (TASK-415, ground truth checked on ONLYOFFICE renders),
//! rebuilt in memory: deliberately broken decks/documents (one defect each, as an agent's
//! edit would produce it) and near-miss controls that look risky but render fine. Bases:
//! the bundled neutral deck/document, the Velis sample deck and the Common Paper NDA
//! (public, in the AMBA repository's `tests/office-corpus/templates/`). Findings the source already had are
//! subtracted, as the guard does.

use crate::verifier::package::Package;
use crate::verifier::xml::{self, Doc, El, Node};
use std::collections::BTreeMap;

use super::{docx, pptx, Finding, Parts};

const EMU: i64 = 12700;
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const VELIS: &str = "pptx/velis-sample.pptx";
const NDA: &str = "docx/commonpaper-mutual-nda-v1.0.docx";

fn el(s: &str) -> El {
    xml::parse(s.as_bytes()).expect("snippet").root
}

fn doc(p: &mut Package, name: &str) -> Doc {
    xml::parse(&p.read(name).expect(name)).expect(name)
}

fn put(p: &mut Package, name: &str, d: &Doc) {
    p.write(name, xml::to_bytes(d));
}

/// A base file of the AMBA repository's corpus. Only variants with a `source` use one; the
/// test leaves them out when the corpus is absent.
fn corpus(rel: &str) -> Package {
    let bytes = crate::host_corpus::read(&format!("templates/{rel}")).expect(rel);
    Package::open(bytes).unwrap()
}

fn find_mut<'a>(e: &'a mut El, pred: &dyn Fn(&El) -> bool) -> Option<&'a mut El> {
    if pred(e) {
        return Some(e);
    }
    e.els_mut().find_map(|c| find_mut(c, pred))
}

fn slide_part(p: &mut Package, n: usize) -> String {
    let pres = doc(p, "ppt/presentation.xml");
    let rels = doc(p, "ppt/_rels/presentation.xml.rels");
    let rid = pres
        .root
        .child("sldIdLst")
        .unwrap()
        .els()
        .nth(n - 1)
        .unwrap()
        .attrs
        .iter()
        .find(|(k, _)| k.ends_with(":id"))
        .unwrap()
        .1
        .clone();
    let t = rels
        .root
        .els()
        .find(|r| r.get("Id") == Some(rid.as_str()))
        .unwrap()
        .get("Target")
        .unwrap()
        .to_string();
    format!(
        "ppt/{}",
        t.trim_start_matches('/').trim_start_matches("ppt/")
    )
}

fn edit_shape(p: &mut Package, slide: usize, id: &str, f: &dyn Fn(&mut El)) {
    let part = slide_part(p, slide);
    let mut d = doc(p, &part);
    let is = |e: &El| {
        matches!(e.local(), "sp" | "pic" | "graphicFrame")
            && crate::verifier::layout::ph::cnv(e).0 == id
    };
    f(find_mut(&mut d.root, &is).unwrap_or_else(|| panic!("shape {id} on slide {slide}")));
    put(p, &part, &d);
}

fn add_to_tree(p: &mut Package, slide: usize, shape: El) {
    let part = slide_part(p, slide);
    let mut d = doc(p, &part);
    find_mut(&mut d.root, &|e| e.local() == "spTree")
        .unwrap()
        .children
        .push(Node::El(shape));
    put(p, &part, &d);
}

/// Replaces a text shape's paragraphs, keeping the first paragraph's pPr and first rPr.
fn set_paragraphs(s: &mut El, texts: &[String]) {
    let tx = s.child_mut("txBody").unwrap();
    let first = tx
        .els()
        .find(|e| e.local() == "p")
        .cloned()
        .unwrap_or_else(|| El::new("a:p"));
    let ppr = first.child("pPr").cloned();
    let rpr = first.find_all("rPr").first().map(|r| (*r).clone());
    tx.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "p"));
    for t in texts {
        let mut p = El::new("a:p");
        p.children.extend(ppr.iter().cloned().map(Node::El));
        let mut r = El::new("a:r");
        r.children.extend(rpr.iter().cloned().map(Node::El));
        r.children.push(Node::El(El::new("a:t").with_text(t)));
        p.children.push(Node::El(r));
        tx.children.push(Node::El(p));
    }
}

fn set_xfrm(s: &mut El, x: i64, y: i64, cx: i64, cy: i64) {
    let mut x_el = el(&format!(
        r#"<a:xfrm xmlns:a="{NS_A}"><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>"#
    ));
    x_el.attrs.clear();
    if let Some(sppr) = s.child_mut("spPr") {
        sppr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "xfrm"));
        sppr.children.insert(0, Node::El(x_el));
    } else if let Some(x) = s.child_mut("xfrm") {
        x_el.name = x.name.clone();
        *x = x_el;
    }
}

fn set_fit(s: &mut El, scale: u32, red: u32) {
    let body = s.child_mut("txBody").unwrap().child_mut("bodyPr").unwrap();
    body.children.retain(
        |n| !matches!(n, Node::El(e) if e.local().ends_with("Autofit") || e.local() == "spAutoFit"),
    );
    body.children.push(Node::El(
        El::new("a:normAutofit")
            .with_attr("fontScale", &scale.to_string())
            .with_attr("lnSpcReduction", &red.to_string()),
    ));
}

fn set_run_size(s: &mut El, sz: u32) {
    s.walk_mut(&mut |e| {
        if e.local() == "rPr" || e.local() == "endParaRPr" {
            e.set("sz", &sz.to_string());
        }
    });
}

fn textbox(id: u32, x: i64, y: i64, cx: i64, cy: i64, texts: &[&str], sz: u32) -> El {
    let paras: String = texts
        .iter()
        .map(|t| format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="{sz}"/><a:t>{t}</a:t></a:r></a:p>"#))
        .collect();
    el(&format!(
        r#"<p:sp xmlns:p="{NS_P}" xmlns:a="{NS_A}"><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square" rtlCol="0"><a:noAutofit/></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>"#
    ))
}

fn table(id: u32, x: i64, y: i64, rows: usize) -> El {
    let w = 3_400_000i64;
    let grid: String = (0..3).map(|_| format!(r#"<a:gridCol w="{w}"/>"#)).collect();
    let trs: String = (0..rows)
        .map(|r| {
            let cells: String = (0..3)
                .map(|c| format!(r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1600"/><a:t>Row {r} col {c} value {}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#, 1000 + r * 37))
                .collect();
            format!(r#"<a:tr h="370840">{cells}</a:tr>"#)
        })
        .collect();
    el(&format!(
        r#"<p:graphicFrame xmlns:p="{NS_P}" xmlns:a="{NS_A}"><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Table {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{}" cy="{}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid>{grid}</a:tblGrid>{trs}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        w * 3,
        370_840 * rows as i64
    ))
}

pub fn bullets(n: usize, words: usize) -> Vec<String> {
    let base = [
        "Revenue", "grew", "in", "the", "northern", "region", "after", "the", "new", "pricing",
        "model", "and", "channel", "partners", "were", "added",
    ];
    (0..n)
        .map(|i| {
            format!(
                "Point {}: {}",
                i + 1,
                (0..words)
                    .map(|k| base[(i + k) % base.len()])
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect()
}

/// The neutral template with two slides built as `pptx_write` builds them (placeholders
/// copied from the layout with an empty `spPr`): Title and Content (title #2, body #3);
/// Key Figures (title #2, KPI cards #3–#6, body #7).
fn neutral_deck() -> Package {
    let mut p = Package::open(crate::pptx::neutral::template_bytes().unwrap()).unwrap();
    let ph = |id: u32, name: &str, ph: &str, paras: &[String]| {
        let ps: String = paras
            .iter()
            .map(|t| format!(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>{t}</a:t></a:r></a:p>"#))
            .collect();
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{ps}</p:txBody></p:sp>"#
        )
    };
    let slide = |shapes: String| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
        )
    };
    let s1 = slide(
        ph(
            2,
            "Title 1",
            r#"<p:ph type="title"/>"#,
            &["Quarterly results".into()],
        ) + &ph(
            3,
            "Content Placeholder 2",
            r#"<p:ph idx="1"/>"#,
            &bullets(4, 6),
        ),
    );
    let card = |i: u32, idx: u32, label: &str, value: &str| {
        ph(
            2 + i,
            &format!("KPI Card {i}"),
            &format!(r#"<p:ph type="body" sz="quarter" idx="{idx}"/>"#),
            &[label.into(), value.into()],
        )
    };
    let s2 = slide(
        ph(
            2,
            "Title 1",
            r#"<p:ph type="title"/>"#,
            &["Key figures".into()],
        ) + &card(1, 13, "Revenue", "12.4 bn")
            + &card(2, 14, "EBIT margin", "14 %")
            + &card(3, 15, "New markets", "3")
            + &card(4, 16, "Customers", "1,240")
            + &ph(
                7,
                "Content Placeholder 7",
                r#"<p:ph idx="1"/>"#,
                &bullets(2, 6),
            ),
    );
    let layout_rel = |n: u32| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_R}/slideLayout" Target="../slideLayouts/slideLayout{n}.xml"/></Relationships>"#
        )
    };
    p.write("ppt/slides/slide1.xml", s1.into_bytes());
    p.write("ppt/slides/slide2.xml", s2.into_bytes());
    p.write(
        "ppt/slides/_rels/slide1.xml.rels",
        layout_rel(2).into_bytes(),
    );
    p.write(
        "ppt/slides/_rels/slide2.xml.rels",
        layout_rel(7).into_bytes(),
    );
    let mut rels = doc(&mut p, "ppt/_rels/presentation.xml.rels");
    for n in 1..=2 {
        rels.root.children.push(Node::El(el(&format!(
            r#"<Relationship Id="rIdS{n}" Type="{NS_R}/slide" Target="slides/slide{n}.xml"/>"#
        ))));
    }
    put(&mut p, "ppt/_rels/presentation.xml.rels", &rels);
    let mut pres = doc(&mut p, "ppt/presentation.xml");
    let pos = pres
        .root
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if e.local() == "sldSz"))
        .unwrap();
    pres.root.children.insert(pos, Node::El(el(&format!(r#"<p:sldIdLst xmlns:p="{NS_P}" xmlns:r="{NS_R}"><p:sldId id="256" r:id="rIdS1"/><p:sldId id="257" r:id="rIdS2"/></p:sldIdLst>"#))));
    put(&mut p, "ppt/presentation.xml", &pres);
    p
}

fn neutral_doc() -> Package {
    Package::open(crate::docx::neutral::template_bytes().unwrap()).unwrap()
}

/// Inserts body blocks before the final `w:sectPr`.
fn docx_insert(p: &mut Package, blocks: &str) {
    let mut d = doc(p, "word/document.xml");
    let body = d.root.child_mut("body").unwrap();
    let pos = body
        .children
        .iter()
        .rposition(|n| matches!(n, Node::El(e) if e.local() == "sectPr"))
        .unwrap_or(body.children.len());
    let wrapped = el(&format!(
        r#"<w:x xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="{NS_A}" xmlns:r="{NS_R}">{blocks}</w:x>"#
    ));
    for (k, n) in wrapped.children.into_iter().enumerate() {
        body.children.insert(pos + k, n);
    }
    put(p, "word/document.xml", &d);
}

fn picture_para(cx: i64, cy: i64) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="901" name="Chart picture"/></wp:inline></w:drawing></w:r></w:p>"#
    )
}

fn docx_table(cols: &[i64], cells: &[&str], fixed: bool) -> String {
    let grid: String = cols
        .iter()
        .map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#))
        .collect();
    let layout = if fixed {
        r#"<w:tblLayout w:type="fixed"/>"#
    } else {
        ""
    };
    let row = |r: usize| -> String {
        let tcs: String = cols
            .iter()
            .enumerate()
            .map(|(c, w)| format!(r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/></w:tcPr><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc>"#, cells.get(r * cols.len() + c).copied().unwrap_or("cell")))
            .collect();
        format!("<w:tr>{tcs}</w:tr>")
    };
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/>{layout}</w:tblPr><w:tblGrid>{grid}</w:tblGrid>{}{}</w:tbl><w:p/>"#,
        row(0),
        row(1)
    )
}

fn para(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

pub struct Variant {
    pub name: &'static str,
    pub deck: bool,
    /// `(sub-kind, slide or block)` (0 = any position); empty = near-miss control.
    pub expect: Vec<(&'static str, usize)>,
    pub source: Option<&'static str>,
    pub build: Box<dyn Fn() -> Package>,
}

const LONG: &str = "Our approach combines a phased roll-out across all regional sales teams with weekly reviews of the pricing model and partner channels";

fn token() -> String {
    format!("INV202610{}", "0".repeat(112))
}

pub fn variants() -> Vec<Variant> {
    let v = |name, deck, expect, source, build: Box<dyn Fn() -> Package>| Variant {
        name,
        deck,
        expect,
        source,
        build,
    };
    let edit =
        |slide: usize, id: &'static str, f: Box<dyn Fn(&mut El)>| -> Box<dyn Fn() -> Package> {
            Box::new(move || {
                let mut p = neutral_deck();
                edit_shape(&mut p, slide, id, &*f);
                p
            })
        };
    let add = |slide: usize, shape: Box<dyn Fn() -> El>| -> Box<dyn Fn() -> Package> {
        Box::new(move || {
            let mut p = neutral_deck();
            add_to_tree(&mut p, slide, shape());
            p
        })
    };
    let velis =
        |slide: usize, id: &'static str, f: Box<dyn Fn(&mut El)>| -> Box<dyn Fn() -> Package> {
            Box::new(move || {
                let mut p = corpus(VELIS);
                edit_shape(&mut p, slide, id, &*f);
                p
            })
        };
    let word = |blocks: Box<dyn Fn() -> String>| -> Box<dyn Fn() -> Package> {
        Box::new(move || {
            let mut p = neutral_doc();
            docx_insert(&mut p, &blocks());
            p
        })
    };
    let table_variant = |rows: usize| -> Box<dyn Fn() -> Package> {
        Box::new(move || {
            let mut p = neutral_deck();
            edit_shape(&mut p, 2, "7", &|s| set_paragraphs(s, &[]));
            add_to_tree(&mut p, 2, table(30, 838_200, 3_611_563, rows));
            p
        })
    };
    let tf = "textOverflow";
    vec![
        v("n00-clean", true, vec![], None, Box::new(neutral_deck)),
        v(
            "n01-body-30-bullets",
            true,
            vec![(tf, 1)],
            None,
            edit(1, "3", Box::new(|s| set_paragraphs(s, &bullets(30, 12)))),
        ),
        v(
            "n02-body-9-bullets",
            true,
            vec![],
            None,
            edit(1, "3", Box::new(|s| set_paragraphs(s, &bullets(9, 8)))),
        ),
        v(
            "n03-textbox-overflow",
            true,
            vec![(tf, 1)],
            None,
            add(
                1,
                Box::new(|| {
                    textbox(
                        20,
                        838_200,
                        5_900_000,
                        4_000_000,
                        400_000,
                        &[LONG, LONG],
                        1600,
                    )
                }),
            ),
        ),
        v(
            "n04-textbox-off-right",
            true,
            vec![("offSlide", 1)],
            None,
            add(
                1,
                Box::new(|| {
                    textbox(
                        20,
                        10_800_000,
                        300_000,
                        3_000_000,
                        500_000,
                        &["Source: internal finance team, October 2026"],
                        1400,
                    )
                }),
            ),
        ),
        v(
            "n05-textbox-right-edge",
            true,
            vec![],
            None,
            add(
                1,
                Box::new(|| {
                    textbox(
                        20,
                        9_192_000,
                        300_000,
                        3_000_000,
                        500_000,
                        &["Source: finance, Oct 2026"],
                        1400,
                    )
                }),
            ),
        ),
        v(
            "n06-textbox-over-body",
            true,
            vec![("overlap", 1)],
            None,
            add(
                1,
                Box::new(|| {
                    textbox(
                        20,
                        1_500_000,
                        1_950_000,
                        6_000_000,
                        600_000,
                        &["Note: figures are preliminary and unaudited"],
                        2000,
                    )
                }),
            ),
        ),
        v(
            "n07-textbox-in-empty-frame",
            true,
            vec![],
            None,
            add(
                1,
                Box::new(|| {
                    textbox(
                        20,
                        1_000_000,
                        5_200_000,
                        6_000_000,
                        500_000,
                        &["Note: figures are preliminary"],
                        1600,
                    )
                }),
            ),
        ),
        v(
            "n08-table-14-rows",
            true,
            vec![("offSlide", 2)],
            None,
            table_variant(14),
        ),
        v("n09-table-5-rows", true, vec![], None, table_variant(5)),
        v(
            "n10-kpi-long-label",
            true,
            vec![(tf, 2)],
            None,
            edit(
                2,
                "3",
                Box::new(|s| set_paragraphs(s, &[LONG.into(), LONG.into(), "12.4 bn".into()])),
            ),
        ),
        v(
            "n11-kpi-two-lines",
            true,
            vec![],
            None,
            edit(
                2,
                "3",
                Box::new(|s| {
                    set_paragraphs(s, &["Revenue (consolidated, FY)".into(), "12.4 bn".into()])
                }),
            ),
        ),
        v(
            "n12-body-shrunk-40",
            true,
            vec![("tinyFont", 1)],
            None,
            edit(
                1,
                "3",
                Box::new(|s| {
                    set_paragraphs(s, &bullets(26, 8));
                    set_fit(s, 40_000, 20_000);
                }),
            ),
        ),
        v(
            "n13-body-shrunk-85",
            true,
            vec![],
            None,
            edit(
                1,
                "3",
                Box::new(|s| {
                    set_paragraphs(s, &bullets(11, 8));
                    set_fit(s, 85_000, 10_000);
                }),
            ),
        ),
        v(
            "v00-clean",
            true,
            vec![],
            Some(VELIS),
            Box::new(|| corpus(VELIS)),
        ),
        v(
            "v01-content-40-bullets",
            true,
            vec![(tf, 3)],
            Some(VELIS),
            velis(3, "4", Box::new(|s| set_paragraphs(s, &bullets(40, 12)))),
        ),
        v(
            "v02-subtitle-overflow",
            true,
            vec![(tf, 2)],
            Some(VELIS),
            velis(2, "9", Box::new(|s| set_paragraphs(s, &[LONG.into()]))),
        ),
        v(
            "v03-subtitle-short",
            true,
            vec![],
            Some(VELIS),
            velis(
                2,
                "9",
                Box::new(|s| {
                    set_paragraphs(s, &["Phased roll-out across regional sales teams".into()])
                }),
            ),
        ),
        v(
            "v04-picture-off-right",
            true,
            vec![("offSlide", 7)],
            Some(VELIS),
            velis(
                7,
                "18",
                Box::new(|s| set_xfrm(s, 740 * EMU, 352 * EMU, 212 * EMU, 150 * EMU)),
            ),
        ),
        v(
            "v05-picture-over-text",
            true,
            vec![("overlap", 9)],
            Some(VELIS),
            velis(
                9,
                "14",
                Box::new(|s| set_xfrm(s, 80 * EMU, 185 * EMU, 300 * EMU, 200 * EMU)),
            ),
        ),
        v(
            "v06-columns-collide",
            true,
            vec![("overlap", 6)],
            Some(VELIS),
            velis(
                6,
                "4",
                Box::new(|s| set_xfrm(s, 73 * EMU, 127 * EMU, 640 * EMU, 422 * EMU)),
            ),
        ),
        v(
            "v07-title-8pt",
            true,
            vec![("tinyFont", 3)],
            Some(VELIS),
            velis(3, "2", Box::new(|s| set_run_size(s, 800))),
        ),
        v(
            "v08-title-12pt",
            true,
            vec![],
            Some(VELIS),
            velis(3, "2", Box::new(|s| set_run_size(s, 1200))),
        ),
        v("d00-clean", false, vec![], None, Box::new(neutral_doc)),
        v(
            "d01-picture-too-wide",
            false,
            vec![("imageTooWide", 0)],
            None,
            word(Box::new(|| {
                para("Dashboard") + &picture_para(9_000_000, 3_000_000)
            })),
        ),
        v(
            "d02-picture-fits",
            false,
            vec![],
            None,
            word(Box::new(|| {
                para("Dashboard") + &picture_para(5_700_000, 2_500_000)
            })),
        ),
        v(
            "d03-table-grid-too-wide",
            false,
            vec![("tableTooWide", 0)],
            None,
            word(Box::new(|| {
                para("Budget") + &docx_table(&[4000, 4000, 4000], &[], true)
            })),
        ),
        v(
            "d04-table-grid-fits",
            false,
            vec![],
            None,
            word(Box::new(|| {
                para("Budget") + &docx_table(&[3000, 3000, 3000], &[], true)
            })),
        ),
        v(
            "d05-table-unbreakable",
            false,
            vec![("tableTooWide", 0)],
            None,
            word(Box::new(|| {
                para("Invoices")
                    + &docx_table(
                        &[3000, 3000, 3000],
                        &["Invoice", &token(), "Amount", "A", "B", "C"],
                        false,
                    )
            })),
        ),
        v(
            "d06-long-token",
            false,
            vec![("longString", 0)],
            None,
            word(Box::new(|| {
                para("Reference")
                    + &para(&format!(
                        "Payment reference {} (see bank statement)",
                        token()
                    ))
            })),
        ),
        v(
            "d07-long-url",
            false,
            vec![],
            None,
            word(Box::new(|| {
                para("See https://example.com/standards/professional-services-agreement/1.1/cover-page-and-key-terms/appendix-b-acceptance-criteria-and-rejection-periods")
            })),
        ),
        v(
            "d08-picture-in-cell",
            false,
            vec![("imageTooWide", 0)],
            None,
            word(Box::new(|| {
                let pic = picture_para(3_500_000, 1_500_000)
                    .replace("<w:p>", "")
                    .replace("</w:p>", "");
                para("Charts")
                    + &docx_table(&[3000, 3000, 3000], &["Chart", "x", "y"], true).replacen(
                        r#"<w:r><w:t xml:space="preserve">x</w:t></w:r>"#,
                        &pic,
                        1,
                    )
            })),
        ),
        v(
            "c00-nda-clean",
            false,
            vec![],
            Some(NDA),
            Box::new(|| corpus(NDA)),
        ),
        v(
            "c01-nda-wide-table",
            false,
            vec![("tableTooWide", 0)],
            Some(NDA),
            Box::new(|| {
                let mut p = corpus(NDA);
                docx_insert(
                    &mut p,
                    &docx_table(
                        &[3400, 3400, 3400, 3400],
                        &["Party", "Address", "Signatory", "Date"],
                        true,
                    ),
                );
                p
            }),
        ),
    ]
}

pub fn parts_of(p: Package) -> Parts {
    crate::verifier::package::read_all(&p.save().unwrap()).unwrap()
}

pub fn findings(parts: &Parts, deck: bool) -> Vec<Finding> {
    if deck {
        pptx(parts).findings
    } else {
        docx(parts).0
    }
}

/// `found` minus the source's findings (multiset over `key`).
pub fn subtract(found: Vec<Finding>, source: &[Finding]) -> Vec<Finding> {
    let mut base: BTreeMap<&str, usize> = BTreeMap::new();
    for s in source {
        *base.entry(s.key.as_str()).or_default() += 1;
    }
    found
        .into_iter()
        .filter(|f| match base.get_mut(f.key.as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .collect()
}
