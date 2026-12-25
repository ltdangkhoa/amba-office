//! The notes and hyperlinks of a whole sheet at once, for the converters: the result of one
//! [`Workbook::set_comment`] or [`Workbook::set_hyperlink`] for each, in time that grows with
//! their number.

use std::collections::{HashMap, HashSet};

use super::notes::{checked_target, link_element};
use super::notes::{is_note_shape, note_text, shape_cell, shape_xml, LinkTarget};
use super::{cell_name, parse_range, EResult, Workbook};
use crate::opc::RT_PREFIX;
use crate::verifier::package::rels_path;
use crate::verifier::xml::{self, El, Node};

/// A note: row, column, author, text.
type Note = (u32, u32, String, String);
/// A hyperlink: row, column, target, tooltip.
type Link = (u32, u32, LinkTarget, Option<String>);

impl Workbook {
    /// Writes `notes` into worksheet `part`, which has no threads. The last note of a cell
    /// counts.
    pub(crate) fn fill_notes(&mut self, part: &str, notes: &[&Note]) -> EResult<()> {
        let Some(((row, col, author, text), rest)) = notes.split_first() else {
            return Ok(());
        };
        // The first one makes the parts.
        self.set_comment(part, *row, *col, text, author)?;
        if rest.is_empty() {
            return Ok(());
        }
        let gone = || "the sheet has no notes part".to_string();
        let comments = self.comments_part(part)?.ok_or_else(gone)?;
        let vml = self.legacy_vml(part)?.ok_or_else(gone)?;

        let d = self.doc(&comments)?;
        let authors = d.root.child_mut("authors").ok_or_else(gone)?;
        let mut numbers: HashMap<String, usize> = HashMap::new();
        for (i, a) in authors.els().enumerate() {
            numbers.entry(a.text()).or_insert(i);
        }
        let mut count = authors.els().count();
        let mut author_ids = Vec::with_capacity(rest.len());
        for (_, _, author, _) in rest {
            let id = *numbers.entry(author.clone()).or_insert_with(|| {
                authors
                    .children
                    .push(Node::El(El::new("author").with_text(author)));
                count += 1;
                count - 1
            });
            author_ids.push(id.to_string());
        }
        let list = d.root.child_mut("commentList").ok_or_else(gone)?;
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        for (i, n) in list.children.iter().enumerate() {
            if let Node::El(e) = n {
                if let Some(Ok((a, _))) = e.get("ref").map(parse_range) {
                    at.entry((a.row, a.col)).or_insert(i);
                }
            }
        }
        let mut cells = Vec::new();
        for ((row, col, _, text), author) in rest.iter().zip(&author_ids) {
            let mut c = El::new("comment")
                .with_attr("ref", &cell_name(*row, *col))
                .with_attr("authorId", author);
            c.children.push(Node::El(note_text(text)?));
            match at.get(&(*row, *col)) {
                Some(&i) => list.children[i] = Node::El(c),
                None => {
                    at.insert((*row, *col), list.children.len());
                    list.children.push(Node::El(c));
                    cells.push((*row, *col));
                }
            }
        }
        self.touch(&comments);

        let d = self.doc(&vml)?;
        let mut have = HashSet::new();
        let mut id = 1024;
        for shape in d.root.els().filter(|s| s.local() == "shape") {
            let number = shape.get("id").and_then(|s| s.rsplit('s').next());
            id = id.max(number.and_then(|n| n.parse().ok()).unwrap_or(0));
            if is_note_shape(shape) {
                have.extend(shape_cell(shape));
            }
        }
        for (row, col) in cells.into_iter().filter(|c| !have.contains(c)) {
            id += 1;
            let shape = xml::parse(shape_xml(id, row, col).as_bytes())?.root;
            d.root.children.push(Node::El(shape));
        }
        self.touch(&vml);
        Ok(())
    }

    /// Writes `links` into worksheet `part`, which has none. The last link of a cell counts.
    pub(crate) fn fill_links(&mut self, part: &str, links: &[Link]) -> EResult<()> {
        let mut last: HashMap<(u32, u32), usize> = HashMap::new();
        for (i, (row, col, target, _)) in links.iter().enumerate() {
            checked_target(target)?;
            last.insert((*row, *col), i);
        }
        let mut new = links
            .iter()
            .enumerate()
            .filter(|(i, l)| last[&(l.0, l.1)] == *i)
            .map(|(_, l)| l);
        // The first one makes the list.
        let Some((row, col, target, tooltip)) = new.next() else {
            return Ok(());
        };
        self.set_hyperlink(part, *row, *col, target, tooltip.as_deref())?;
        let rest: Vec<&Link> = new.collect();
        if rest.is_empty() {
            return Ok(());
        }
        let urls: Vec<String> = rest
            .iter()
            .filter_map(|l| match &l.2 {
                LinkTarget::Url(u) => Some(crate::xml_chars::address(u).trim().to_string()),
                LinkTarget::Location(_) => None,
            })
            .collect();
        let mut ids = self
            .add_external_rels(part, "hyperlink", &urls)?
            .into_iter();
        let prefix = match urls.is_empty() {
            true => String::new(),
            false => self.r_prefix(part)?,
        };
        let new: Vec<Node> = rest
            .iter()
            .map(|(row, col, target, tooltip)| {
                let rel = match target {
                    LinkTarget::Url(_) => ids.next().map(|id| (format!("{prefix}:id"), id)),
                    LinkTarget::Location(_) => None,
                };
                Node::El(link_element(*row, *col, target, rel, tooltip.as_deref()))
            })
            .collect();
        self.doc(part)?
            .root
            .child_mut("hyperlinks")
            .ok_or("the sheet has no hyperlinks")?
            .children
            .extend(new);
        self.touch(part);
        Ok(())
    }

    /// One external relationship of `part` for each of `urls`; their ids.
    fn add_external_rels(
        &mut self,
        part: &str,
        kind: &str,
        urls: &[String],
    ) -> EResult<Vec<String>> {
        let Some((first, rest)) = urls.split_first() else {
            return Ok(Vec::new());
        };
        let mut out = vec![self.add_external_rel(part, kind, first)?];
        let rels = rels_path(part);
        let d = self.doc(&rels)?;
        let used: HashSet<String> = d
            .root
            .els()
            .filter_map(|r| r.get("Id").map(String::from))
            .collect();
        let free = (d.root.els().count() + 1..)
            .map(|n| format!("rId{n}"))
            .filter(|id| !used.contains(id));
        for (id, url) in free.zip(rest) {
            d.root.children.push(Node::El(
                El::new("Relationship")
                    .with_attr("Id", &id)
                    .with_attr("Type", &format!("{RT_PREFIX}{kind}"))
                    .with_attr("Target", url)
                    .with_attr("TargetMode", "External"),
            ));
            out.push(id);
        }
        self.touch(&rels);
        Ok(out)
    }
}

#[cfg(test)]
#[path = "notes_fill_tests.rs"]
mod tests;
