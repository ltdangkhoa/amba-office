//! Sections and their headers/footers. A section's properties are the `w:sectPr` of its
//! last paragraph (or the body's final one); its header/footer references point at
//! `word/header*.xml` / `word/footer*.xml`. Editing a referenced part replaces its content;
//! a missing one is created and referenced from that section.

use crate::verifier::xml::{El, Node};

use super::revise::Rev;
use super::{attr, Document, CT_FOOTER, CT_HEADER, NS_W};
use crate::opc::{relative_target, EResult, NS_REL};

#[derive(Clone, Debug)]
pub struct HfRef {
    /// `header` | `footer`.
    pub kind: String,
    /// `default` | `first` | `even`.
    pub ty: String,
    pub rid: String,
    pub part: String,
}

#[derive(Clone, Debug)]
pub struct Section {
    /// 1-based, in document order.
    pub number: usize,
    /// Body block holding the `w:sectPr` (a paragraph, or the final `w:sectPr` itself).
    pub block: usize,
    pub is_final: bool,
    pub refs: Vec<HfRef>,
    pub title_page: bool,
}

fn refs_of(sect: &El, rels: &[crate::opc::Rel]) -> Vec<HfRef> {
    sect.els()
        .filter(|e| matches!(e.local(), "headerReference" | "footerReference"))
        .map(|e| {
            let rid = crate::opc::rid_attr(e).unwrap_or_default();
            HfRef {
                kind: e.local().trim_end_matches("Reference").to_string(),
                ty: attr(e, "type").unwrap_or("default").to_string(),
                part: rels
                    .iter()
                    .find(|r| r.id == rid)
                    .map(|r| r.target.clone())
                    .unwrap_or_default(),
                rid,
            }
        })
        .collect()
}

pub fn sections(doc: &mut Document) -> EResult<Vec<Section>> {
    let main = doc.main.clone();
    let rels = doc.rels_of(&main)?;
    let body = doc.body()?;
    let n = body.els().count();
    let mut out = vec![];
    for (bi, b) in body.els().enumerate() {
        let sect = if b.local() == "p" {
            b.child("pPr").and_then(|p| p.child("sectPr"))
        } else if b.local() == "sectPr" && bi == n - 1 {
            Some(b)
        } else {
            None
        };
        if let Some(s) = sect {
            out.push(Section {
                number: out.len() + 1,
                block: bi,
                is_final: b.local() == "sectPr",
                refs: refs_of(s, &rels),
                title_page: s.child("titlePg").is_some(),
            });
        }
    }
    Ok(out)
}

fn sect_mut(b: &mut El) -> EResult<&mut El> {
    if b.local() == "sectPr" {
        return Ok(b);
    }
    b.child_mut("pPr")
        .and_then(|p| p.child_mut("sectPr"))
        .ok_or_else(|| "section properties missing".to_string())
}

/// Turns `w:titlePg` of the section whose properties sit in body block `block` on or off.
/// Returns whether anything changed.
pub(super) fn set_title_pg(doc: &mut Document, block: usize, on: bool) -> EResult<bool> {
    let b = doc.block_mut(block)?;
    let s = sect_mut(b)?;
    let has = s.child("titlePg").is_some();
    if on == has {
        return Ok(false);
    }
    if on {
        crate::opc::insert_ordered(
            s,
            El::new("w:titlePg"),
            &[
                "textDirection",
                "bidi",
                "rtlGutter",
                "docGrid",
                "printerSettings",
                "sectPrChange",
            ],
        );
    } else {
        s.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "titlePg"));
    }
    Ok(true)
}

/// What `write` did: the part, whether it was created, whether the first-page switch was set.
pub struct Written {
    pub part: String,
    pub created: bool,
    pub title_page: bool,
    pub section_block: Option<usize>,
}

/// Writes the header or footer (`kind`) of type `ty` of a section (default: the last) with
/// `content` (paragraphs). An existing part's content is replaced; otherwise a part is
/// created and referenced.
pub fn write(
    doc: &mut Document,
    kind: &str,
    ty: &str,
    section: Option<usize>,
    content: Vec<El>,
    mut rev: Option<&mut Rev>,
) -> EResult<Written> {
    if !matches!(kind, "header" | "footer") {
        return Err("kind must be header or footer".into());
    }
    if !matches!(ty, "default" | "first" | "even") {
        return Err(format!("type '{ty}' must be default, first or even"));
    }
    let secs = sections(doc)?;
    if secs.is_empty() {
        return Err("the document has no section properties".into());
    }
    let sec = match section {
        Some(n) => secs.get(n.wrapping_sub(1)).cloned().ok_or_else(|| {
            format!(
                "section {n} does not exist (the document has {} sections)",
                secs.len()
            )
        })?,
        None => secs.last().cloned().expect("section"),
    };
    if let Some(r) = sec
        .refs
        .iter()
        .find(|r| r.kind == kind && r.ty == ty && !r.part.is_empty())
    {
        let part = r.part.clone();
        let d = doc.doc(&part)?;
        let old: Vec<usize> = d
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::El(e) if matches!(e.local(), "p" | "tbl" | "sdt")))
            .map(|(i, _)| i)
            .collect();
        let at = old.first().copied().unwrap_or(d.root.children.len());
        match rev.as_deref_mut() {
            Some(rv) => {
                for &i in &old {
                    if let Node::El(e) = &mut d.root.children[i] {
                        rv.delete_block(e);
                    }
                }
                let end = old.last().map(|i| i + 1).unwrap_or(at);
                for (k, mut p) in content.into_iter().enumerate() {
                    rv.insert_block(&mut p);
                    d.root.children.insert(end + k, Node::El(p));
                }
            }
            None => {
                for &i in old.iter().rev() {
                    d.root.children.remove(i);
                }
                for (k, p) in content.into_iter().enumerate() {
                    d.root.children.insert(at + k, Node::El(p));
                }
            }
        }
        doc.touch(&part);
        return Ok(Written {
            part,
            created: false,
            title_page: false,
            section_block: None,
        });
    }
    if ty == "even" {
        let main = doc.main.clone();
        let settings = doc
            .rels_of(&main)?
            .into_iter()
            .find(|r| r.kind == "settings")
            .map(|r| r.target);
        let on = match settings.filter(|s| doc.has_part(s)) {
            Some(s) => doc.doc(&s)?.root.child("evenAndOddHeaders").is_some(),
            None => false,
        };
        if !on {
            return Err("even-page headers/footers need 'different odd and even pages' in Word's settings; this document has it off".into());
        }
    }
    let (_, part) = doc.next_part(&format!("word/{kind}"), ".xml");
    let root_name = if kind == "header" { "w:hdr" } else { "w:ftr" };
    let mut root = El::new(root_name)
        .with_attr("xmlns:w", NS_W)
        .with_attr("xmlns:r", NS_REL);
    for mut p in content {
        if let Some(rv) = rev.as_deref_mut() {
            rv.insert_block(&mut p);
        }
        root.children.push(Node::El(p));
    }
    if root.els().next().is_none() {
        root.children.push(Node::El(El::new("w:p")));
    }
    doc.put_new(&part, root);
    doc.add_content_type(
        &part,
        if kind == "header" {
            CT_HEADER
        } else {
            CT_FOOTER
        },
    )?;
    let main = doc.main.clone();
    let rid = doc.add_rel(&main, kind, &relative_target(&main, &part))?;
    let rp = doc.r_prefix(&main)?;
    let reference = El::new(&format!("w:{kind}Reference"))
        .with_attr("w:type", ty)
        .with_attr(&format!("{rp}:id"), &rid);
    let block = doc.block_mut(sec.block)?;
    let s = sect_mut(block)?;
    s.children.retain(|n| !matches!(n, Node::El(e) if e.local() == format!("{kind}Reference") && attr(e, "type").unwrap_or("default") == ty));
    // Header references first, then footer references, then the other properties.
    let pos = s
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if !(e.local() == "headerReference" || (kind == "footer" && e.local() == "footerReference"))))
        .unwrap_or(s.children.len());
    s.children.insert(pos, Node::El(reference));
    let mut title_page = false;
    if ty == "first" && s.child("titlePg").is_none() {
        crate::opc::insert_ordered(
            s,
            El::new("w:titlePg"),
            &[
                "textDirection",
                "bidi",
                "rtlGutter",
                "docGrid",
                "printerSettings",
                "sectPrChange",
            ],
        );
        title_page = true;
    }
    Ok(Written {
        part,
        created: true,
        title_page,
        section_block: Some(sec.block),
    })
}
