//! Semantic models for docx and pptx (verifier side).

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::verifier::model_xlsx::hex;
use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::xml::{self, El};

type Parts = BTreeMap<String, Vec<u8>>;

/// Canonical properties element: drops rsid* attributes and sorts.
pub fn props(e: Option<&El>) -> String {
    fn rec(e: &El, out: &mut String) {
        let mut a: Vec<(String, String)> = e
            .attrs
            .iter()
            .filter(|(k, _)| !xml::local(k).starts_with("rsid") && !k.starts_with("xmlns"))
            .map(|(k, v)| (xml::local(k).to_string(), v.clone()))
            .collect();
        a.sort();
        out.push_str(&format!("<{} {:?}>", e.local(), a));
        let mut kids: Vec<String> = e
            .els()
            .filter(|c| !matches!(c.local(), "rsid" | "lang" | "noProof"))
            .map(|c| {
                let mut s = String::new();
                rec(c, &mut s);
                s
            })
            .collect();
        kids.sort();
        out.push_str(&kids.join(""));
    }
    let mut s = String::new();
    if let Some(e) = e {
        if e.attrs
            .iter()
            .all(|(k, _)| k.starts_with("xmlns") || xml::local(k).starts_with("rsid"))
            && e.els().next().is_none()
        {
            return s;
        }
        rec(e, &mut s);
    }
    s
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Para {
    pub style: String,
    pub ppr: String,
    pub text: String,
    /// (rPr, text) for runs, adjacent runs with identical rPr merged
    pub runs: Vec<(String, String)>,
    pub fields: Vec<String>,
    /// non-run inline objects in order (content controls, tracked changes, bookmarks, ...)
    pub inline: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub enum Block {
    P(Para),
    Table {
        tblpr: String,
        rows: Vec<Vec<(String, Vec<Para>)>>,
    },
    Other(String),
}

pub fn para(p: &El) -> Para {
    let ppr = p.child("pPr");
    let style = ppr
        .and_then(|x| x.child("pStyle"))
        .and_then(|s| s.attrs.first().map(|a| a.1.clone()))
        .unwrap_or_else(|| "Normal".into());
    let mut runs: Vec<(String, String)> = vec![];
    let mut fields = vec![];
    // Complex field being read: (instruction so far, dirty)
    let mut open: Option<(String, bool)> = None;
    fn dirty(e: &El) -> bool {
        e.attrs
            .iter()
            .any(|(k, v)| xml::local(k) == "dirty" && matches!(v.as_str(), "true" | "1" | "on"))
    }
    fn field_entry(instr: &str, is_dirty: bool) -> String {
        format!("{}{}", instr.trim(), if is_dirty { " {dirty}" } else { "" })
    }
    fn collect(
        e: &El,
        runs: &mut Vec<(String, String)>,
        fields: &mut Vec<String>,
        open: &mut Option<(String, bool)>,
    ) {
        for c in e.els() {
            match c.local() {
                "r" => {
                    for x in c.els() {
                        match (
                            x.local(),
                            x.get("w:fldCharType").or_else(|| {
                                x.attrs
                                    .iter()
                                    .find(|(k, _)| xml::local(k) == "fldCharType")
                                    .map(|(_, v)| v.as_str())
                            }),
                        ) {
                            ("fldChar", Some("begin")) => *open = Some((String::new(), dirty(x))),
                            ("fldChar", Some("separate" | "end")) => {
                                if let Some((i, d)) = open.take() {
                                    fields.push(field_entry(&i, d));
                                }
                            }
                            ("instrText", _) => {
                                if let Some((i, _)) = open.as_mut() {
                                    i.push_str(&x.text());
                                }
                            }
                            _ => {}
                        }
                    }
                    let rpr = props(c.child("rPr"));
                    let t: String = c
                        .els()
                        .filter(|x| matches!(x.local(), "t" | "tab" | "br"))
                        .map(|x| {
                            if x.local() == "t" {
                                x.text()
                            } else {
                                "\t".into()
                            }
                        })
                        .collect();
                    if let Some(last) = runs.last_mut() {
                        if last.0 == rpr {
                            last.1.push_str(&t);
                            continue;
                        }
                    }
                    runs.push((rpr, t));
                }
                "fldSimple" => {
                    let instr = c
                        .attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "instr")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or_default();
                    fields.push(field_entry(instr, dirty(c)));
                    collect(c, runs, fields, open);
                }
                "hyperlink" | "ins" | "smartTag" | "sdtContent" | "sdt" => {
                    collect(c, runs, fields, open)
                }
                _ => {}
            }
        }
    }
    collect(p, &mut runs, &mut fields, &mut open);
    // A field that continues into the next paragraph (TOC): its instruction is complete here.
    if let Some((i, d)) = open.take() {
        if !i.trim().is_empty() {
            fields.push(field_entry(&i, d));
        }
    }
    runs.retain(|r| !r.1.is_empty());
    let text = runs.iter().map(|r| r.1.as_str()).collect::<String>();
    let ppr_s = {
        // pPr without pStyle and without rPr (paragraph mark formatting)
        let mut c = ppr.cloned().unwrap_or_default();
        c.children
            .retain(|n| !matches!(n, xml::Node::El(e) if matches!(e.local(), "pStyle" | "rPr")));
        props(Some(&c))
    };
    let inline = p
        .els()
        .filter(|e| !matches!(e.local(), "pPr" | "r" | "proofErr"))
        .map(|e| format!("{}{}", e.local(), props(e.child("sdtPr"))))
        .collect();
    Para {
        style,
        ppr: ppr_s,
        text,
        runs,
        fields,
        inline,
    }
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct DocxModel {
    pub blocks: Vec<Block>,
    pub sect: String,
    /// Final section properties without header/footer references.
    pub sect_core: String,
    pub headers_footers: Vec<String>,
    /// Header/footer paragraphs: final section "headerReference:default", earlier sections
    /// "s0:footerReference:default" (0-based section index).
    pub hf: Vec<(String, Vec<Para>)>,
    /// `w:updateFields` in settings.xml (Word refreshes every field on open).
    pub update_fields: bool,
    pub styles: String,
    pub numbering: String,
    pub media: Vec<String>,
    /// Review comments (`word/comments.xml`): "author: text".
    pub comments: Vec<String>,
    /// Footnotes and endnotes text (separator notes excluded).
    pub notes: Vec<String>,
}

pub fn load_docx(parts: &Parts) -> Result<DocxModel, String> {
    let d = xml::parse(parts.get("word/document.xml").ok_or("no document.xml")?)?;
    load_docx_parsed(parts, &d)
}

/// [`load_docx`] with `word/document.xml` already parsed as `d` (a caller that parses it
/// anyway saves a second parse of the largest part).
pub fn load_docx_parsed(parts: &Parts, d: &xml::Doc) -> Result<DocxModel, String> {
    let body = d.root.child("body").ok_or("no body")?;
    let rels = rel_map(parts, "word/document.xml");
    let mut m = DocxModel::default();
    fn table(b: &El) -> Block {
        let rows = b
            .els()
            .filter(|r| r.local() == "tr")
            .map(|r| {
                r.els()
                    .filter(|c| c.local() == "tc")
                    .map(|c| {
                        (
                            props(c.child("tcPr")),
                            c.els().filter(|p| p.local() == "p").map(para).collect(),
                        )
                    })
                    .collect()
            })
            .collect();
        Block::Table {
            tblpr: props(b.child("tblPr")),
            rows,
        }
    }
    for b in body.els() {
        match b.local() {
            "p" => m.blocks.push(Block::P(para(b))),
            "tbl" => m.blocks.push(table(b)),
            // Block-level content control (TOC, cover page, form field): its paragraphs and
            // tables are blocks; the first one carries the control's properties.
            "sdt" => {
                let mut first = true;
                for c in b
                    .child("sdtContent")
                    .map(|c| c.els().collect::<Vec<_>>())
                    .unwrap_or_default()
                {
                    let mut blk = match c.local() {
                        "p" => Block::P(para(c)),
                        "tbl" => table(c),
                        other => Block::Other(other.to_string()),
                    };
                    if first {
                        if let Block::P(p) = &mut blk {
                            p.inline
                                .insert(0, format!("sdtBlock{}", props(b.child("sdtPr"))));
                        }
                        first = false;
                    }
                    m.blocks.push(blk);
                }
            }
            "sectPr" => {
                let mut core = b.clone();
                core.children.retain(|n| !matches!(n, xml::Node::El(e) if matches!(e.local(), "headerReference" | "footerReference")));
                m.sect_core = props(Some(&core));
                let mut s = b.clone();
                for e in s.els_mut() {
                    if matches!(e.local(), "headerReference" | "footerReference") {
                        let id = e
                            .attrs
                            .iter()
                            .find(|(k, _)| xml::local(k) == "id")
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default();
                        let target = rels.get(&id).cloned().unwrap_or_default();
                        let paras: Vec<Para> = parts
                            .get(&target)
                            .and_then(|p| xml::parse(p).ok())
                            .map(|x| x.root.find_all("p").into_iter().map(para).collect())
                            .unwrap_or_default();
                        let text = paras
                            .iter()
                            .map(|p| format!("{p:?}"))
                            .collect::<Vec<_>>()
                            .join("|");
                        let key = format!(
                            "{}:{}",
                            e.local(),
                            e.attrs
                                .iter()
                                .find(|(k, _)| xml::local(k) == "type")
                                .map(|(_, v)| v.as_str())
                                .unwrap_or("")
                        );
                        m.headers_footers.push(format!("{key} {text}"));
                        m.hf.push((key, paras));
                        e.attrs.retain(|(k, _)| xml::local(k) != "id");
                    }
                }
                m.sect = props(Some(&s));
            }
            other => m.blocks.push(Block::Other(other.to_string())),
        }
    }
    // Headers/footers of earlier sections (section breaks live in `w:pPr/w:sectPr`).
    let mut earlier = vec![];
    for b in body.els().filter(|b| b.local() == "p") {
        if let Some(sp) = b.child("pPr").and_then(|p| p.child("sectPr")) {
            earlier.push(sp.clone());
        }
    }
    for (n, sp) in earlier.iter().enumerate() {
        for e in sp
            .els()
            .filter(|e| matches!(e.local(), "headerReference" | "footerReference"))
        {
            let id = e
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "id")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let target = rels.get(&id).cloned().unwrap_or_default();
            let paras: Vec<Para> = parts
                .get(&target)
                .and_then(|p| xml::parse(p).ok())
                .map(|x| x.root.find_all("p").into_iter().map(para).collect())
                .unwrap_or_default();
            let ty = e
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "type")
                .map(|(_, v)| v.as_str())
                .unwrap_or("");
            m.hf.push((format!("s{n}:{}:{ty}", e.local()), paras));
        }
    }
    m.update_fields = parts
        .get("word/settings.xml")
        .and_then(|b| xml::parse(b).ok())
        .and_then(|d| {
            d.root.child("updateFields").map(|u| {
                !matches!(
                    u.attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "val")
                        .map(|(_, v)| v.as_str()),
                    Some("false" | "0" | "off")
                )
            })
        })
        .unwrap_or(false);
    m.styles = parts
        .get("word/styles.xml")
        .and_then(|b| xml::parse(b).ok())
        .map(|x| props(Some(&x.root)))
        .unwrap_or_default();
    m.numbering = parts
        .get("word/numbering.xml")
        .and_then(|b| xml::parse(b).ok())
        .map(|x| props(Some(&x.root)))
        .unwrap_or_default();
    m.media = parts
        .iter()
        .filter(|(k, _)| k.contains("/media/"))
        .map(|(_, v)| hex(&Sha256::digest(v))[..16].to_string())
        .collect();
    m.media.sort();
    if let Some(c) = parts
        .get("word/comments.xml")
        .and_then(|b| xml::parse(b).ok())
    {
        m.comments = c
            .root
            .els()
            .filter(|e| e.local() == "comment")
            .map(|e| {
                format!(
                    "{}: {}",
                    e.attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "author")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or(""),
                    e.find_all("t").iter().map(|t| t.text()).collect::<String>()
                )
            })
            .collect();
    }
    for part in ["word/footnotes.xml", "word/endnotes.xml"] {
        if let Some(c) = parts.get(part).and_then(|b| xml::parse(b).ok()) {
            for n in c.root.els() {
                let ty = n
                    .attrs
                    .iter()
                    .find(|(k, _)| xml::local(k) == "type")
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("normal");
                if ty == "normal" {
                    m.notes.push(format!(
                        "{}: {}",
                        n.local(),
                        n.find_all("t").iter().map(|t| t.text()).collect::<String>()
                    ));
                }
            }
        }
    }
    Ok(m)
}

fn rel_map(parts: &Parts, part: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(b) = parts.get(&rels_path(part)) {
        if let Ok(d) = xml::parse(b) {
            for r in d.root.els() {
                let t = r.get("Target").unwrap_or("");
                out.insert(
                    r.get("Id").unwrap_or("").to_string(),
                    if r.get("TargetMode") == Some("External") {
                        t.to_string()
                    } else {
                        resolve_target(part, t)
                    },
                );
            }
        }
    }
    out
}

fn rel_types(parts: &Parts, part: &str) -> Vec<(String, String, String)> {
    let mut out = vec![];
    if let Some(b) = parts.get(&rels_path(part)) {
        if let Ok(d) = xml::parse(b) {
            for r in d.root.els() {
                let t = r.get("Target").unwrap_or("");
                out.push((
                    r.get("Id").unwrap_or("").to_string(),
                    r.get("Type")
                        .unwrap_or("")
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .to_string(),
                    resolve_target(part, t),
                ));
            }
        }
    }
    out
}

// ---------------- pptx ----------------

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct Shape {
    pub id: String,
    pub name: String,
    pub ph: String,
    pub kind: String,
    pub paras: Vec<Vec<(String, String)>>,
    pub detail: String,
    /// Native chart in a graphic frame (all series, effective data labels).
    pub chart: Option<crate::verifier::model_chart::ChartModel>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Default)]
pub struct SlideModel {
    pub layout: String,
    /// Layout part name (`ppt/slideLayouts/slideLayout5.xml`): layout names repeat across masters.
    pub layout_part: String,
    pub shapes: Vec<Shape>,
    pub notes: String,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct PptxModel {
    pub size: String,
    pub slides: Vec<SlideModel>,
    /// canonical XML of masters, layouts and themes (+ their rels targets)
    pub masters_layouts: BTreeMap<String, String>,
}

fn shape_model(sp: &El, parts: &Parts, rels: &BTreeMap<String, String>) -> Shape {
    let mut s = Shape {
        kind: sp.local().to_string(),
        ..Default::default()
    };
    if let Some(nv) = sp.els().find(|e| e.local().starts_with("nv")) {
        if let Some(c) = nv.child("cNvPr") {
            s.name = c.get("name").unwrap_or("").to_string();
            s.id = c.get("id").unwrap_or("").to_string();
        }
        if let Some(ph) = nv.child("nvPr").and_then(|n| n.child("ph")) {
            s.ph = format!(
                "{}#{}",
                ph.get("type").unwrap_or("body"),
                ph.get("idx").unwrap_or("0")
            );
        }
    }
    if let Some(tx) = sp.child("txBody") {
        for p in tx.els().filter(|e| e.local() == "p") {
            let mut runs = vec![];
            for r in p.els().filter(|e| e.local() == "r" || e.local() == "fld") {
                let mut rpr = r.child("rPr").cloned();
                if let Some(x) = rpr.as_mut() {
                    x.attrs
                        .retain(|(k, _)| k != "dirty" && k != "lang" && k != "err");
                }
                runs.push((
                    props(rpr.as_ref()),
                    r.child("t").map(|t| t.text()).unwrap_or_default(),
                ));
            }
            s.paras.push(runs);
        }
    }
    if sp.local() == "graphicFrame" {
        if let Some(tbl) = sp.find_all("tbl").first() {
            let rows: Vec<Vec<String>> = tbl
                .els()
                .filter(|e| e.local() == "tr")
                .map(|r| {
                    r.els()
                        .filter(|c| c.local() == "tc")
                        .map(|c| c.text())
                        .collect()
                })
                .collect();
            s.detail = format!("table {:?}", rows);
        }
        if let Some(ch) = sp.find_all("chart").first() {
            let id = ch
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "id")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            if let Some(cp) = rels.get(&id) {
                if let Some(cb) = parts.get(cp).and_then(|b| xml::parse(b).ok()) {
                    let types: Vec<String> = cb
                        .root
                        .find_all("plotArea")
                        .first()
                        .map(|pa| {
                            pa.els()
                                .filter(|e| e.local().ends_with("Chart"))
                                .map(|e| e.local().to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                    let cats: Vec<String> = cb
                        .root
                        .find_all("cat")
                        .first()
                        .map(|c| c.find_all("v").iter().map(|v| v.text()).collect())
                        .unwrap_or_default();
                    let vals: Vec<String> = cb
                        .root
                        .find_all("val")
                        .first()
                        .map(|c| c.find_all("v").iter().map(|v| v.text()).collect())
                        .unwrap_or_default();
                    s.detail = format!("chart {types:?} cats={cats:?} vals={vals:?}");
                    let wb = rel_types(parts, cp)
                        .into_iter()
                        .find(|(_, ty, _)| ty == "package")
                        .map(|(_, _, t)| t);
                    s.chart = Some(crate::verifier::model_chart::load_chart(&cb, wb));
                }
            } else {
                s.detail = "chart (missing part)".into();
            }
        }
    }
    if sp.local() == "pic" {
        if let Some(b) = sp.find_all("blip").first() {
            let id = b
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "embed")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            s.detail = rels
                .get(&id)
                .and_then(|p| parts.get(p))
                .map(|b| format!("pic {}", &hex(&Sha256::digest(b))[..16]))
                .unwrap_or_else(|| "pic missing".into());
        }
    }
    s
}

pub fn load_pptx(parts: &Parts) -> Result<PptxModel, String> {
    let p = xml::parse(
        parts
            .get("ppt/presentation.xml")
            .ok_or("no presentation.xml")?,
    )?;
    let rels = rel_map(parts, "ppt/presentation.xml");
    let size = p
        .root
        .child("sldSz")
        .map(|s| {
            format!(
                "{}x{}",
                s.get("cx").unwrap_or(""),
                s.get("cy").unwrap_or("")
            )
        })
        .unwrap_or_default();
    let mut m = PptxModel {
        size,
        ..Default::default()
    };
    let ids: Vec<String> = p
        .root
        .child("sldIdLst")
        .map(|l| {
            l.els()
                .filter_map(|e| {
                    e.attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "id" && k.contains(':'))
                        .map(|(_, v)| v.clone())
                })
                .collect()
        })
        .unwrap_or_default();
    for id in ids {
        let Some(sp) = rels.get(&id) else { continue };
        let Some(sb) = parts.get(sp) else { continue };
        let sd = xml::parse(sb)?;
        let srels = rel_map(parts, sp);
        let mut sm = SlideModel::default();
        for (_, ty, target) in rel_types(parts, sp) {
            if ty == "slideLayout" {
                sm.layout_part = target.clone();
                sm.layout = parts
                    .get(&target)
                    .and_then(|b| xml::parse(b).ok())
                    .and_then(|l| {
                        l.root
                            .child("cSld")
                            .and_then(|c| c.get("name").map(String::from))
                    })
                    .unwrap_or_default();
            }
            if ty == "notesSlide" {
                sm.notes = parts
                    .get(&target)
                    .and_then(|b| xml::parse(b).ok())
                    .map(|n| {
                        n.root
                            .find_all("sp")
                            .iter()
                            .filter(|s| {
                                s.find_all("ph").first().and_then(|ph| ph.get("type"))
                                    == Some("body")
                            })
                            .map(|s| s.text())
                            .collect::<Vec<_>>()
                            .join("|")
                    })
                    .unwrap_or_default();
            }
        }
        if let Some(tree) = sd.root.child("cSld").and_then(|c| c.child("spTree")) {
            for sh in tree
                .els()
                .filter(|e| matches!(e.local(), "sp" | "pic" | "graphicFrame" | "grpSp" | "cxnSp"))
            {
                sm.shapes.push(shape_model(sh, parts, &srels));
            }
        }
        m.slides.push(sm);
    }
    for (k, v) in parts {
        if k.starts_with("ppt/slideMasters/")
            || k.starts_with("ppt/slideLayouts/")
            || k.starts_with("ppt/theme/")
        {
            if k.ends_with(".rels") {
                // compare relationship targets, not ids
                let mut t: Vec<String> = xml::parse(v)
                    .map(|d| {
                        d.root
                            .els()
                            .map(|r| {
                                format!(
                                    "{} {}",
                                    r.get("Type").unwrap_or("").rsplit('/').next().unwrap_or(""),
                                    r.get("Target").unwrap_or("")
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                t.sort();
                m.masters_layouts.insert(k.clone(), t.join(","));
            } else {
                m.masters_layouts.insert(
                    k.clone(),
                    xml::parse(v)
                        .map(|d| xml::canonical(&d))
                        .unwrap_or_default(),
                );
            }
        }
    }
    Ok(m)
}
