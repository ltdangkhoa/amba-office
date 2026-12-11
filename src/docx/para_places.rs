//! Body paragraphs of a Word document in layout order, each with its stable id when the file
//! has one (`w14:paraId`), the body block it sits in and its text. A history of one paragraph
//! across versions of a file finds it by the id first, else by its index.
//!
//! The order is the layout's paragraph index (see [`crate::docx_layout`]): every body
//! paragraph in document order, those inside table cells (nested tables included) and content
//! controls counted, headers, footers, notes and text boxes not. It matches
//! [`super::para_edit::locate_paragraph`].

use super::text::para_text;
use super::Document;
use crate::opc::EResult;
use crate::verifier::xml::{local, El};

const MAX_DEPTH: usize = 24;

/// One body paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyParagraph {
    /// Its `w14:paraId`, when the file has one.
    pub para_id: Option<String>,
    /// 0-based index of the body block that holds it (the body's children except `w:sectPr`,
    /// as [`super::step_diff::body_blocks`] counts them).
    pub block: u32,
    /// The paragraph is itself a body block (not inside a table or a content control).
    pub top_level: bool,
    /// Its text, as [`super::step_diff`] reads it.
    pub text: String,
}

/// The body paragraphs of a document in layout order.
pub fn body_paragraphs(bytes: &[u8]) -> EResult<Vec<BodyParagraph>> {
    let mut doc = Document::open(bytes.to_vec())?;
    let body = doc.body()?;
    let mut out = Vec::new();
    for (block, e) in body.els().filter(|e| e.local() != "sectPr").enumerate() {
        let mut w = Walk {
            block: block as u32,
            out: &mut out,
        };
        if e.local() == "p" {
            w.push(e, true);
        } else {
            w.visit(e, 0);
        }
    }
    Ok(out)
}

/// The `paraId` attribute of a paragraph, whatever its prefix.
pub fn para_id(p: &El) -> Option<String> {
    p.attrs
        .iter()
        .find(|(k, _)| local(k) == "paraId")
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
}

struct Walk<'a> {
    block: u32,
    out: &'a mut Vec<BodyParagraph>,
}

impl Walk<'_> {
    fn push(&mut self, p: &El, top_level: bool) {
        self.out.push(BodyParagraph {
            para_id: para_id(p),
            block: self.block,
            top_level,
            text: para_text(p),
        });
    }

    fn visit(&mut self, e: &El, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match e.local() {
            "p" => self.push(e, false),
            "tbl" => self.table(e, depth + 1),
            "sdt" => {
                if let Some(c) = e.child("sdtContent") {
                    for x in c.els() {
                        self.visit(x, depth + 1);
                    }
                }
            }
            "customXml" | "ins" | "moveTo" => {
                for x in e.els() {
                    self.visit(x, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// Rows through `sdt`/`sdtContent`/`customXml`/`ins`, cells through
    /// `sdt`/`sdtContent`/`customXml`, as the layout reader reads them.
    fn table(&mut self, t: &El, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let mut rows = Vec::new();
        through(
            t,
            0,
            &["sdt", "sdtContent", "customXml", "ins"],
            "tr",
            &mut rows,
        );
        for tr in rows {
            let mut cells = Vec::new();
            through(tr, 0, &["sdt", "sdtContent", "customXml"], "tc", &mut cells);
            for tc in cells {
                for x in tc.els() {
                    self.visit(x, depth);
                }
            }
        }
    }
}

fn through<'e>(e: &'e El, level: usize, wrappers: &[&str], want: &str, out: &mut Vec<&'e El>) {
    for c in e.els() {
        if c.local() == want {
            out.push(c);
        } else if wrappers.contains(&c.local()) && level < 8 {
            through(c, level + 1, wrappers, want, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx::para_edit::locate_paragraph;
    use crate::docx::test_support::mini;

    fn p(id: &str, text: &str) -> String {
        format!(r#"<w:p w14:paraId="{id}"><w:r><w:t>{text}</w:t></w:r></w:p>"#)
    }

    #[test]
    fn paragraphs_come_in_layout_order_with_their_ids_and_blocks() {
        let cell = |t: &str| format!("<w:tc>{}</w:tc>", p("", t));
        let body = format!(
            "{}<w:tbl><w:tr>{}{}</w:tr></w:tbl><w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>{}",
            p("1A2B3C4D", "One"),
            cell("Cell A"),
            cell("Cell B"),
            p("00000005", "In control"),
            "<w:p><w:r><w:t>Last</w:t></w:r></w:p>"
        );
        let bytes = mini(&body);
        let paras = body_paragraphs(&bytes).unwrap();
        let texts: Vec<&str> = paras.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["One", "Cell A", "Cell B", "In control", "Last"]);
        assert_eq!(paras[0].para_id.as_deref(), Some("1A2B3C4D"));
        assert_eq!(paras[1].para_id, None, "an empty id is no id");
        assert_eq!(paras[4].para_id, None);
        let blocks: Vec<(u32, bool)> = paras.iter().map(|x| (x.block, x.top_level)).collect();
        assert_eq!(
            blocks,
            [(0, true), (1, false), (1, false), (2, false), (3, true)]
        );

        let mut doc = Document::open(bytes).unwrap();
        let body = doc.body().unwrap();
        for i in 0..paras.len() as u32 {
            assert!(
                locate_paragraph(body, i).is_some(),
                "paragraph {i} is where the editor finds it"
            );
        }
        assert!(
            locate_paragraph(body, paras.len() as u32).is_none(),
            "the same count as the editor"
        );
    }
}
