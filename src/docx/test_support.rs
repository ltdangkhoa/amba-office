//! Fixtures and helpers for document engine tests (the synthetic documents in `tests/corpus`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::verifier::model_doc::{self, Block};
use crate::verifier::package::read_all;
use serde_json::Value;

use super::ops::parse_ops;
use crate::edit_docx::{edit_docx_bytes, DocEdited};
use crate::gate::GateReport;
use crate::gate_docx::verify_docx_edit;

pub fn fixture(name: &str) -> Vec<u8> {
    crate::host_corpus::fixture(name)
}

/// The AMBA repository's `tests/office-corpus` (the app's own tests read it).
pub fn corpus_dir() -> PathBuf {
    crate::host_corpus::dir().expect("tests/office-corpus of the AMBA repository")
}

/// A third-party template of that corpus (`templates/docx/<name>`).
pub fn template(name: &str) -> Vec<u8> {
    let p = corpus_dir().join("templates/docx").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn try_run(input: &[u8], ops: Value, tracked: bool) -> Result<(DocEdited, GateReport), String> {
    let ops = parse_ops(&ops)?;
    let e = edit_docx_bytes(input, &ops, tracked, None, false)?;
    let g = verify_docx_edit(input, &e.bytes, &e.scope, e.untracked.as_deref());
    Ok((e, g))
}

/// Applies ops and asserts the gate passes.
pub fn run(input: &[u8], ops: Value) -> DocEdited {
    run_t(input, ops, false)
}

pub fn run_t(input: &[u8], ops: Value, tracked: bool) -> DocEdited {
    let (e, g) = try_run(input, ops, tracked).unwrap_or_else(|e| panic!("edit failed: {e}"));
    assert!(g.ok, "gate rejected: {:?}", g.problems);
    e
}

pub fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    read_all(bytes).unwrap()
}

pub fn part_text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(
        parts(bytes)
            .remove(name)
            .unwrap_or_else(|| panic!("no part {name}")),
    )
    .unwrap()
}

/// Parts whose bytes differ, plus added and removed parts.
pub fn changed(a: &[u8], b: &[u8]) -> Vec<String> {
    let (pa, pb) = (parts(a), parts(b));
    let mut v: Vec<String> = pa
        .iter()
        .filter(|(k, x)| pb.get(*k) != Some(x))
        .map(|(k, _)| k.clone())
        .collect();
    v.extend(pb.keys().filter(|k| !pa.contains_key(*k)).cloned());
    v
}

/// (style, text) of every body paragraph, tables as "<table r×c>".
pub fn body(bytes: &[u8]) -> Vec<(String, String)> {
    let m = model_doc::load_docx(&parts(bytes)).unwrap();
    m.blocks
        .iter()
        .map(|b| match b {
            Block::P(p) => (p.style.clone(), p.text.clone()),
            Block::Table { rows, .. } => (
                "<table>".into(),
                format!(
                    "{}x{}",
                    rows.len(),
                    rows.first().map(|r| r.len()).unwrap_or(0)
                ),
            ),
            Block::Other(o) => (o.clone(), String::new()),
        })
        .collect()
}

pub fn texts(bytes: &[u8]) -> String {
    body(bytes)
        .into_iter()
        .map(|x| x.1)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Cell texts of the n-th table (0-based) per the verifier's model.
pub fn table_cells(bytes: &[u8], n: usize) -> Vec<Vec<String>> {
    let m = model_doc::load_docx(&parts(bytes)).unwrap();
    m.blocks
        .iter()
        .filter_map(|b| {
            if let Block::Table { rows, .. } = b {
                Some(rows)
            } else {
                None
            }
        })
        .nth(n)
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    r.iter()
                        .map(|c| {
                            c.1.iter()
                                .map(|p| p.text.clone())
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn inspect(bytes: &[u8]) -> Value {
    super::Document::open(bytes.to_vec())
        .unwrap()
        .inspect(1, 500)
        .unwrap()
}

/// The same package as a Word template (`.dotx` main content type).
pub fn as_dotx(docx: &[u8]) -> Vec<u8> {
    let mut p = crate::verifier::package::Package::open(docx.to_vec()).unwrap();
    let ct = p
        .read_str("[Content_Types].xml")
        .unwrap()
        .replace(super::CT_DOC_MAIN, super::CT_TEMPLATE_MAIN);
    p.write("[Content_Types].xml", ct.into_bytes());
    p.save().unwrap()
}

/// The verifier's model of a document after "accept all changes".
pub fn accepted(bytes: &[u8]) -> Vec<(String, String)> {
    let a = crate::verifier::revisions::accept_all(&parts(bytes));
    let m = model_doc::load_docx(&a).unwrap();
    m.blocks
        .iter()
        .filter_map(|b| {
            if let Block::P(p) = b {
                Some((p.style.clone(), p.text.clone()))
            } else {
                None
            }
        })
        .collect()
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A small document: styles (Normal, Heading1/2, ListBullet with bullets, Header, Footer,
/// Strong, TableGrid), bullet and decimal numbering, settings, one section; `body` is the
/// body XML before the final sectPr.
pub fn mini(body: &str) -> Vec<u8> {
    mini_with(body, &[])
}

/// [`mini`] with a header part `word/header1.xml` and a footer part `word/footer1.xml` (the
/// default ones of the one section) whose content is the given paragraphs' XML.
pub fn mini_hf(body: &str, header: &str, footer: &str) -> Vec<u8> {
    mini_with(body, &[("header", header), ("footer", footer)])
}

fn mini_with(body: &str, hf: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let styles = format!(
        r#"<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Header"><w:name w:val="header"/></w:style><w:style w:type="paragraph" w:styleId="Footer"><w:name w:val="footer"/></w:style><w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="lowerLetter"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
    );
    let mut refs = String::new();
    let mut rels_extra = String::new();
    let mut ct_extra = String::new();
    let mut extra: Vec<(String, String)> = Vec::new();
    for (k, (kind, inner)) in hf.iter().enumerate() {
        let (root, ct) = if *kind == "header" {
            ("hdr", "header")
        } else {
            ("ftr", "footer")
        };
        let name = format!("word/{kind}1.xml");
        let rid = format!("rIdHf{k}");
        refs += &format!(r#"<w:{kind}Reference w:type="default" r:id="{rid}"/>"#);
        rels_extra += &format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{kind}1.xml"/>"#
        );
        ct_extra += &format!(
            r#"<Override PartName="/{name}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{ct}+xml"/>"#
        );
        extra.push((name, format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} {W}>{inner}</w:{root}>"#)));
    }
    let files: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/></Types>"#.replace("</Types>", &format!("{ct_extra}</Types>"))),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.into()),
        ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/></Relationships>"#.replace("</Relationships>", &format!("{rels_extra}</Relationships>"))),
        ("word/styles.xml", styles),
        ("word/numbering.xml", numbering),
        ("word/settings.xml", format!(r#"<w:settings {W}><w:zoom w:percent="100"/><w:defaultTabStop w:val="720"/><w:compat/></w:settings>"#)),
        ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W}><w:body>{body}<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#)),
    ];
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    // A fixed time: two calls give the same bytes (tests compare a file with a fresh `mini`).
    let o = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    for (n, c) in files
        .iter()
        .map(|(n, c)| (n.to_string(), c))
        .chain(extra.iter().map(|(n, c)| (n.clone(), c)))
    {
        z.start_file(n, o).unwrap();
        z.write_all(c.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

/// `bytes` with parts added to the main document: (name under `word/`, XML, content type,
/// relationship type), each with its override and relationship.
pub fn with_parts(bytes: &[u8], add: &[(&str, &str, &str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let o = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    for (n, c) in parts(bytes) {
        let mut t = String::from_utf8_lossy(&c).into_owned();
        for (k, (name, _, ct, rt)) in add.iter().enumerate() {
            let target = name.trim_start_matches("word/");
            match n.as_str() {
                "[Content_Types].xml" => t = t.replace("</Types>", &format!(r#"<Override PartName="/{name}" ContentType="{ct}"/></Types>"#)),
                "word/_rels/document.xml.rels" => t = t.replace("</Relationships>", &format!(r#"<Relationship Id="rIdAdd{k}" Type="{rt}" Target="{target}"/></Relationships>"#)),
                _ => {}
            }
        }
        z.start_file(n.as_str(), o).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    for (name, xml, _, _) in add {
        z.start_file(*name, o).unwrap();
        z.write_all(xml.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

#[cfg(test)]
mod stable_tests {
    #[test]
    fn mini_is_the_same_bytes_a_second_later() {
        let first = super::mini("<w:p/>");
        std::thread::sleep(std::time::Duration::from_millis(2100));
        assert_eq!(super::mini("<w:p/>"), first);
    }
}
