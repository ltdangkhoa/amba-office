//! Formats inside the text of a cell (rich text). A write gives a cell a plain text; with
//! [`KeptRuns`] it takes the string of the file that the text comes from, as it is or with some of
//! its characters changed, and the formats of the others stay.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::verifier::xml::{self, El, Node};

use super::cells::SST;
use super::{EResult, Workbook};

/// Where the text of a written cell comes from: an entry of the shared strings of the file that is
/// written. It counts only if the entry has formats and gives the text; else the text is written plain.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeptRuns {
    /// The index in the shared strings table.
    pub string: u32,
    /// The changes of its text: from this character to that one (not included), and what stands
    /// there instead. In order and apart from each other. None: the entry as it is.
    #[serde(default)]
    pub edits: Vec<(usize, usize, String)>,
}

impl KeptRuns {
    /// The entry `string` as it is.
    pub fn whole(string: u32) -> KeptRuns {
        KeptRuns {
            string,
            edits: Vec::new(),
        }
    }

    /// `old`, the text of the entry `string`, edited to `new`: one change, from the first character
    /// that differs to the last one. `None` when nothing of `old` is left.
    pub fn edited(string: u32, old: &str, new: &str) -> Option<KeptRuns> {
        let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
        let most = a.len().min(b.len());
        let head = (0..most).take_while(|&i| a[i] == b[i]).count();
        let tail = (0..most - head)
            .take_while(|&i| a[a.len() - 1 - i] == b[b.len() - 1 - i])
            .count();
        if head + tail == 0 {
            return None;
        }
        let mut kept = KeptRuns::whole(string);
        if head + tail < a.len().max(b.len()) {
            let text = b[head..b.len() - tail].iter().collect();
            kept.edits.push((head, a.len() - tail, text));
        }
        Some(kept)
    }
}

/// The text of a string item without its phonetic marks (`rPh`).
fn item_text(si: &El) -> String {
    let mut out = String::new();
    for c in si.els() {
        match c.local() {
            "t" => out.push_str(&c.text()),
            "r" => out.push_str(&c.child("t").map(El::text).unwrap_or_default()),
            _ => {}
        }
    }
    out
}

/// A string item with more than its text.
fn is_rich(si: &El) -> bool {
    si.els().count() != 1 || si.child("t").is_none()
}

/// Whether the blanks of `text` need `xml:space="preserve"`.
pub(super) fn keeps_space(text: &str) -> bool {
    text.starts_with(char::is_whitespace)
        || text.ends_with(char::is_whitespace)
        || text.contains('\n')
}

fn set_text(t: &mut El, text: &str) {
    t.set_text(text);
    if keeps_space(text) {
        t.set("xml:space", "preserve");
    }
}

/// `si` with `edits` made in its runs. A new text takes the format of the first character it stands
/// for, one put in that of the character before it, as typing in a spreadsheet does. Phonetic marks
/// go: they say how the old characters are read. `None` for edits outside the text, and when no
/// formatted run is left.
fn edited_item(si: &El, edits: &[(usize, usize, String)]) -> Option<El> {
    // Each character with the child of `si` it stands in.
    let mut text: Vec<(char, usize)> = Vec::new();
    for (i, n) in si.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        let own = match e.local() {
            "r" => e.child("t").map(El::text),
            "t" => Some(e.text()),
            _ => None,
        };
        text.extend(own.unwrap_or_default().chars().map(|c| (c, i)));
    }
    let mut end = text.len();
    for (from, to, new) in edits.iter().rev() {
        if from > to || *to > end {
            return None;
        }
        end = *from;
        let at = if from < to {
            *from
        } else {
            from.saturating_sub(1)
        };
        let run = text.get(at)?.1;
        text.splice(*from..*to, new.chars().map(|c| (c, run)));
    }
    let mut out = si.clone();
    out.children.clear();
    for (i, n) in si.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        let own: String = text.iter().filter(|c| c.1 == i).map(|c| c.0).collect();
        let mut e = e.clone();
        match e.local() {
            "rPh" | "phoneticPr" => continue,
            "r" | "t" if own.is_empty() => continue,
            "r" => set_text(e.child_mut("t")?, &own),
            "t" => set_text(&mut e, &own),
            _ => {}
        }
        out.children.push(Node::El(e));
    }
    is_rich(&out).then_some(out)
}

/// An item as it is written, to tell equal ones.
fn item_xml(si: &El) -> String {
    let mut out = String::new();
    xml::write_el(si, &mut out);
    out
}

impl Workbook {
    /// The shared string that each cell of a write keeps the formats of; `None` where its text is to
    /// be written plain. An entry is added only for a changed text that no entry has yet.
    pub(super) fn kept_strings(
        &mut self,
        cells: &[(Option<&KeptRuns>, &str)],
    ) -> EResult<Vec<Option<usize>>> {
        let mut out = vec![None; cells.len()];
        if cells.iter().all(|c| c.0.is_none()) || !self.has_part(SST) {
            return Ok(out);
        }
        let root = &self.doc(SST)?.root;
        let items: Vec<&El> = root.els().collect();
        // Entries with formats as they are written, for the equal ones; filled when first needed.
        let mut rich: HashMap<String, usize> = HashMap::new();
        let mut made: HashMap<&KeptRuns, Option<(usize, String)>> = HashMap::new();
        let mut added: Vec<El> = Vec::new();
        for (at, (kept, text)) in out.iter_mut().zip(cells) {
            let Some(kept) = *kept else { continue };
            let Some(si) = items.get(kept.string as usize).filter(|si| is_rich(si)) else {
                continue;
            };
            if kept.edits.is_empty() {
                *at = (item_text(si) == *text).then_some(kept.string as usize);
                continue;
            }
            let item = made.entry(kept).or_insert_with(|| {
                edited_item(si, &kept.edits).map(|new| {
                    if rich.is_empty() {
                        for (i, si) in items.iter().enumerate().filter(|(_, si)| is_rich(si)) {
                            rich.entry(item_xml(si)).or_insert(i);
                        }
                    }
                    let holds = item_text(&new);
                    let next = items.len() + added.len();
                    let i = *rich.entry(item_xml(&new)).or_insert(next);
                    if i == next {
                        added.push(new);
                    }
                    (i, holds)
                })
            });
            if let Some((i, holds)) = item {
                *at = (holds == text).then_some(*i);
            }
        }
        for si in added {
            self.push_string(si)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "kept_runs_tests.rs"]
mod tests;
