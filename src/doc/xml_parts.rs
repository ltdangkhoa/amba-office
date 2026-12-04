//! The docx package: the document with its section header/footer references, header and
//! footer parts, footnotes, endnotes, comments, settings, styles, numbering and core
//! properties, each part with the relationships of its hyperlinks.

use std::cell::Cell;
use std::fmt::Write as _;
use std::io::Write as _;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::model::{Model, Para};
use super::xml::{core, esc, font_table, numbering, styles, HEAD, REL, W};
use super::xml_body::{body, sect_pr, Part};

const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
                  xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// The header stories of each section, in `PlcfHdd` order after the six separators.
const HDD: [(&str, &str); 6] = [
    ("header", "even"),
    ("header", "default"),
    ("footer", "even"),
    ("footer", "default"),
    ("header", "first"),
    ("footer", "first"),
];

/// One story written to a body string, with its hyperlink targets.
fn story(m: &Model, ids: &Cell<u32>, kind: &'static str, paras: &[Para]) -> (String, Used) {
    let mut w = Part {
        m,
        kind,
        links: Vec::new(),
        ids,
        pics: Vec::new(),
        nest: 0,
    };
    let mut out = String::new();
    body(&mut w, paras, None, &mut out);
    if !out.ends_with("</w:p>") {
        out.push_str("<w:p/>");
    }
    (
        out,
        Used {
            links: w.links,
            pics: w.pics,
        },
    )
}

/// What a part refers to: hyperlink targets and picture files.
#[derive(Default)]
struct Used {
    links: Vec<String>,
    pics: Vec<usize>,
}

impl Used {
    fn extend(&mut self, other: Used) {
        self.links.extend(other.links);
        for p in other.pics {
            if !self.pics.contains(&p) {
                self.pics.push(p);
            }
        }
    }
}

fn link_rels(m: &Model, used: &Used, extra: &str) -> String {
    let mut s = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{extra}"
    );
    m.art.with_media(|media| {
        for &i in &used.pics {
            if let Some(f) = media.get(i) {
                let _ = write!(
                    s,
                    "<Relationship Id=\"rIdP{}\" Type=\"{REL}/image\" Target=\"media/{}\"/>",
                    i + 1,
                    f.name
                );
            }
        }
    });
    let links = &used.links;
    for (i, t) in links.iter().enumerate() {
        let _ = write!(
            s,
            "<Relationship Id=\"rIdL{}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            i + 1,
            esc(t)
        );
    }
    s.push_str("</Relationships>");
    s
}

struct Pkg {
    parts: Vec<(String, String)>,
    types: String,
    rels: String,
    n: usize,
}

impl Pkg {
    /// Adds a part related to the document, with its own link relationships.
    fn add(
        &mut self,
        m: &Model,
        (name, ct, rel): (&str, &str, &str),
        xml: String,
        used: &Used,
    ) -> String {
        self.n += 1;
        let id = format!("rId{}", self.n + 10);
        let _ = write!(
            self.types,
            "<Override PartName=\"/word/{name}\" ContentType=\"{CT}.{ct}+xml\"/>"
        );
        let _ = write!(
            self.rels,
            "<Relationship Id=\"{id}\" Type=\"{REL}/{rel}\" Target=\"{name}\"/>"
        );
        if !used.links.is_empty() || !used.pics.is_empty() {
            self.parts
                .push((format!("word/_rels/{name}.rels"), link_rels(m, used, "")));
        }
        self.parts.push((format!("word/{name}"), xml));
        id
    }
}

/// Note parts: the two separators, then one note per id from 1.
fn notes(m: &Model, ids: &Cell<u32>, kind: &'static str, list: &[Vec<Para>]) -> (String, Used) {
    let tag = &kind[..kind.len() - 1];
    let mut s = format!(
        "{HEAD}<w:{kind} {NS}><w:{tag} w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:{tag}>\
         <w:{tag} w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{tag}>"
    );
    let mut used = Used::default();
    for (i, paras) in list.iter().enumerate() {
        let (b, u) = story(m, ids, kind, paras);
        used.extend(u);
        let _ = write!(s, "<w:{tag} w:id=\"{}\">{b}</w:{tag}>", i + 1);
    }
    let _ = write!(s, "</w:{kind}>");
    (s, used)
}

/// `Dop.copts60` bits ([MS-DOC] 2.7.1) and the `w:compat` flag each one sets, in schema order.
const COPTS60: [(u16, &str); 6] = [
    (1 << 0, "noTabHangInd"),
    (1 << 5, "noColumnBalance"),
    (1 << 7, "suppressTopSpacing"),
    (1 << 2, "suppressSpBfAfterPgBrk"),
    (1 << 11, "swapBordersFacingPages"),
    (1 << 3, "wrapTrailSpaces"),
];

/// The settings part of a Word 97 file: even/odd headers and the default tab stop from the
/// `Dop`, and the compatibility options Word keeps when it opens such a file (mode 11, Word
/// 2003, which splits a page break from its paragraph mark).
pub(super) fn settings(facing_pages: bool, dop: &[u8]) -> String {
    let mut x = format!("{HEAD}<w:settings xmlns:w=\"{W}\">");
    if facing_pages {
        x.push_str("<w:evenAndOddHeaders/>");
    }
    let u16_at = |o: usize| dop.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    if let Some(tab) = u16_at(0x0A).filter(|t| (20..=31680).contains(t)) {
        let _ = write!(x, "<w:defaultTabStop w:val=\"{tab}\"/>");
    }
    x.push_str("<w:compat>");
    let copts = u16_at(0x08).unwrap_or(0);
    for (bit, name) in COPTS60 {
        if copts & bit != 0 {
            let _ = write!(x, "<w:{name}/>");
        }
    }
    x.push_str(
        "<w:splitPgBreakAndParaMark/><w:compatSetting w:name=\"compatibilityMode\" \
         w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"11\"/></w:compat></w:settings>",
    );
    x
}

/// The docx bytes and the number of tables written.
pub(super) fn package(
    m: &Model,
    title: Option<&str>,
    author: Option<&str>,
) -> Result<(Vec<u8>, usize), String> {
    let ids = Cell::new(1u32);
    let mut pkg = Pkg {
        parts: Vec::new(),
        types: format!(
            "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/word/document.xml\" ContentType=\"{CT}.document.main+xml\"/>\
             <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>"
        ),
        rels: String::new(),
        n: 0,
    };
    pkg.add(
        m,
        ("styles.xml", "styles", "styles"),
        styles(m),
        &Used::default(),
    );
    if let Some(n) = numbering(m) {
        pkg.add(
            m,
            ("numbering.xml", "numbering", "numbering"),
            n,
            &Used::default(),
        );
    }
    let settings = settings(m.facing_pages, &m.dop);
    pkg.add(
        m,
        ("settings.xml", "settings", "settings"),
        settings,
        &Used::default(),
    );

    pkg.add(
        m,
        ("fontTable.xml", "fontTable", "fontTable"),
        font_table(m),
        &Used::default(),
    );

    // Headers and footers, referenced from each section; an empty story inherits.
    let mut sects = Vec::new();
    let (mut nh, mut nf) = (0, 0);
    for (k, sep) in m.sections.iter().enumerate() {
        let mut refs = String::new();
        for (t, (kind, ty)) in HDD.iter().enumerate() {
            let Some(paras) = m.headers.get(6 + 6 * k + t).filter(|p| !p.is_empty()) else {
                continue;
            };
            let (b, used) = story(m, &ids, "headers", paras);
            let (root, name) = if *kind == "header" {
                nh += 1;
                ("hdr", format!("header{nh}.xml"))
            } else {
                nf += 1;
                ("ftr", format!("footer{nf}.xml"))
            };
            let xml = format!("{HEAD}<w:{root} {NS}>{b}</w:{root}>");
            let id = pkg.add(m, (&name, kind, kind), xml, &used);
            let _ = write!(refs, "<w:{kind}Reference w:type=\"{ty}\" r:id=\"{id}\"/>");
        }
        sects.push(sect_pr(sep, &refs));
    }
    if sects.is_empty() {
        sects.push(sect_pr(&Default::default(), ""));
    }

    if !m.footnotes.is_empty() {
        let (x, u) = notes(m, &ids, "footnotes", &m.footnotes);
        pkg.add(m, ("footnotes.xml", "footnotes", "footnotes"), x, &u);
    }
    if !m.endnotes.is_empty() {
        let (x, u) = notes(m, &ids, "endnotes", &m.endnotes);
        pkg.add(m, ("endnotes.xml", "endnotes", "endnotes"), x, &u);
    }
    if !m.comments.is_empty() {
        let mut s = format!("{HEAD}<w:comments {NS}>");
        let mut used = Used::default();
        for (i, (c, paras)) in m.comments.iter().enumerate() {
            let (b, u) = story(m, &ids, "comments", paras);
            used.extend(u);
            let author = if c.author.is_empty() {
                "Unknown"
            } else {
                &c.author
            };
            let _ = write!(
                s,
                "<w:comment w:id=\"{i}\" w:author=\"{}\" w:initials=\"{}\">{b}</w:comment>",
                esc(author),
                esc(&c.initials)
            );
        }
        s.push_str("</w:comments>");
        pkg.add(m, ("comments.xml", "comments", "comments"), s, &used);
    }

    let mut main = Part {
        m,
        kind: "main",
        links: Vec::new(),
        ids: &ids,
        pics: Vec::new(),
        nest: 0,
    };
    let mut b = String::new();
    let tables = body(&mut main, &m.paras, Some(&sects), &mut b);
    let doc = format!(
        "{HEAD}<w:document {NS}><w:body>{b}{}</w:body></w:document>",
        sects.last().cloned().unwrap_or_default()
    );
    pkg.parts.push(("word/document.xml".into(), doc));
    pkg.parts.push((
        "word/_rels/document.xml.rels".into(),
        link_rels(
            m,
            &Used {
                links: main.links,
                pics: main.pics,
            },
            &pkg.rels,
        ),
    ));
    // The picture files, with a default content type per extension.
    m.art.with_media(|media| {
        let mut exts: Vec<&str> = Vec::new();
        for f in media {
            if !exts.contains(&f.ext) {
                exts.push(f.ext);
                let _ = write!(
                    pkg.types,
                    "<Default Extension=\"{}\" ContentType=\"{}\"/>",
                    f.ext, f.mime
                );
            }
        }
    });
    pkg.types.push_str("</Types>");
    let root_rels = format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
         </Relationships>"
    );
    let mut parts = vec![
        ("[Content_Types].xml".to_string(), pkg.types),
        ("_rels/.rels".into(), root_rels),
        ("docProps/core.xml".into(), core(title, author)),
    ];
    parts.extend(pkg.parts);
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in parts {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    }
    m.art.with_media(|media| -> Result<(), String> {
        for f in media {
            zip.start_file(format!("word/media/{}", f.name), opts)
                .map_err(|e| e.to_string())?;
            zip.write_all(&f.data).map_err(|e| e.to_string())?;
        }
        Ok(())
    })?;
    Ok((
        zip.finish().map_err(|e| e.to_string())?.into_inner(),
        tables,
    ))
}

#[cfg(test)]
mod tests {
    use super::settings;

    #[test]
    fn settings_carry_the_dop_tab_stop_and_word_97_compat() {
        let mut dop = vec![0u8; 0x58];
        dop[0x08] = 0x21; // copts60: fNoTabForInd, fNoColumnBalance
        dop[0x0A..0x0C].copy_from_slice(&567u16.to_le_bytes());
        let x = settings(true, &dop);
        assert!(
            x.contains("<w:evenAndOddHeaders/><w:defaultTabStop w:val=\"567\"/>"),
            "{x}"
        );
        assert!(x.contains(
            "<w:compat><w:noTabHangInd/><w:noColumnBalance/><w:splitPgBreakAndParaMark/>"
        ));
        assert!(x.contains("w:name=\"compatibilityMode\""));
        assert!(x.contains("w:val=\"11\"/></w:compat></w:settings>"));
        // A missing Dop still gets the compat block, and no tab stop.
        let x = settings(false, &[]);
        assert!(!x.contains("defaultTabStop") && x.contains("<w:splitPgBreakAndParaMark/>"));
    }
}
