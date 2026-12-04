//! Step diff of a Word document for the agent history (F-agent-trace S2b): which body blocks
//! one write changed, with the text before and after. Pure: it parses the two byte versions in
//! memory and reads no file. Blocks are the ones activity targets name (`activity::docx`):
//! the body's children except `w:sectPr`, a table being one block. Geometry and formatting are
//! out of scope; a block whose text is unchanged is not listed.

use super::table;
use super::text::para_text;
use super::Document;
use crate::opc::EResult;

/// Largest `old × new` block count the alignment tries; beyond it blocks are paired by position.
const MAX_ALIGN_CELLS: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// A paragraph (or another body element read as text).
    Paragraph,
    /// A table.
    Table,
}

/// The text of one body block (a table: rows on lines, cells joined by ` | `).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockText {
    /// What the block is.
    pub kind: BlockKind,
    /// Its text.
    pub text: String,
}

/// How a block differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockOp {
    /// The same place holds other content.
    Changed,
    /// A block that was not there.
    Added,
    /// A block that is gone.
    Removed,
}

/// One block that differs. `block` is 1-based in the written (new) document; for a removed
/// block (`new` empty) it is the block that now follows the removed one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockChange {
    /// Whether the block changed, was added or was removed (an added or removed block may
    /// have empty text, which `old`/`new` alone cannot tell).
    pub op: BlockOp,
    /// 0-based index of the block in the old document (changed and removed blocks).
    pub old_index: Option<usize>,
    /// Removed blocks: 0-based index in the new document of the unchanged block right before
    /// the removed one, `None` when it was at the start.
    pub anchor: Option<usize>,
    /// 1-based block number in the written document.
    pub block: u32,
    /// What the block is.
    pub kind: BlockKind,
    /// Text before (empty for an added block).
    pub old: String,
    /// Text after (empty for a removed block).
    pub new: String,
}

/// The body blocks of a document with their text.
pub fn body_blocks(bytes: &[u8]) -> EResult<Vec<BlockText>> {
    blocks_of(&mut Document::open(bytes.to_vec())?)
}

/// The body blocks of an open document with their text.
pub fn blocks_of(doc: &mut Document) -> EResult<Vec<BlockText>> {
    let body = doc.body()?;
    Ok(body
        .els()
        .filter(|e| e.local() != "sectPr")
        .map(|e| match e.local() {
            "p" => BlockText {
                kind: BlockKind::Paragraph,
                text: para_text(e),
            },
            "tbl" => BlockText {
                kind: BlockKind::Table,
                text: table::texts(e)
                    .into_iter()
                    .map(|r| r.join(" | "))
                    .collect::<Vec<_>>()
                    .join("\n"),
            },
            _ => BlockText {
                kind: BlockKind::Paragraph,
                text: e.text(),
            },
        })
        .collect())
}

#[derive(Clone, Copy)]
enum Step {
    Same,
    Del(usize),
    Ins(usize),
}

/// Edit script from `old` to `new`: common prefix and suffix first, then a longest common
/// subsequence of the middle (or positional pairing when it is too large to align).
fn script(old: &[BlockText], new: &[BlockText]) -> Vec<Step> {
    let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suf = old[pre..]
        .iter()
        .rev()
        .zip(new[pre..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&old[pre..old.len() - suf], &new[pre..new.len() - suf]);
    let mut out: Vec<Step> = (0..pre).map(|_| Step::Same).collect();
    if a.len().saturating_mul(b.len()) > MAX_ALIGN_CELLS {
        out.extend((0..a.len()).map(|i| Step::Del(pre + i)));
        out.extend((0..b.len()).map(|j| Step::Ins(pre + j)));
    } else {
        let w = b.len() + 1;
        let mut lcs = vec![0u32; (a.len() + 1) * w];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                lcs[i * w + j] = if a[i] == b[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                out.push(Step::Same);
                i += 1;
                j += 1;
            } else if i < a.len() && (j == b.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
                out.push(Step::Del(pre + i));
                i += 1;
            } else {
                out.push(Step::Ins(pre + j));
                j += 1;
            }
        }
    }
    out.extend((0..suf).map(|_| Step::Same));
    out
}

/// The blocks that differ between `old` and `new`, in document order. A run of removed blocks
/// next to a run of added ones is paired position by position (a changed block); the rest are
/// additions (`old` empty) or removals (`new` empty).
pub fn diff_blocks(old: &[BlockText], new: &[BlockText]) -> Vec<BlockChange> {
    let mut changes = vec![];
    let (mut dels, mut inss): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    // 0-based index of the next new block while walking the script.
    let mut next_new = 0usize;
    let mut last_same: Option<usize> = None;
    let flush = |dels: &mut Vec<usize>,
                 inss: &mut Vec<usize>,
                 next_new: usize,
                 last_same: Option<usize>,
                 changes: &mut Vec<BlockChange>| {
        let pairs = dels.len().min(inss.len());
        for k in 0..pairs {
            let (o, n) = (&old[dels[k]], &new[inss[k]]);
            changes.push(BlockChange {
                op: BlockOp::Changed,
                old_index: Some(dels[k]),
                anchor: None,
                block: inss[k] as u32 + 1,
                kind: n.kind,
                old: o.text.clone(),
                new: n.text.clone(),
            });
        }
        for &j in &inss[pairs..] {
            let n = &new[j];
            changes.push(BlockChange {
                op: BlockOp::Added,
                old_index: None,
                anchor: None,
                block: j as u32 + 1,
                kind: n.kind,
                old: String::new(),
                new: n.text.clone(),
            });
        }
        for &i in &dels[pairs..] {
            let o = &old[i];
            let at = (next_new as u32 + 1).min(new.len().max(1) as u32);
            changes.push(BlockChange {
                op: BlockOp::Removed,
                old_index: Some(i),
                anchor: last_same,
                block: at,
                kind: o.kind,
                old: o.text.clone(),
                new: String::new(),
            });
        }
        dels.clear();
        inss.clear();
    };
    for step in script(old, new) {
        match step {
            Step::Same => {
                flush(&mut dels, &mut inss, next_new, last_same, &mut changes);
                last_same = Some(next_new);
                next_new += 1;
            }
            Step::Del(i) => dels.push(i),
            Step::Ins(j) => {
                inss.push(j);
                next_new += 1;
            }
        }
    }
    flush(&mut dels, &mut inss, next_new, last_same, &mut changes);
    changes
}

/// The changed blocks between two versions of a document, old → new.
pub fn docx_step_diff(old: &[u8], new: &[u8]) -> EResult<Vec<BlockChange>> {
    Ok(diff_blocks(&body_blocks(old)?, &body_blocks(new)?))
}

#[cfg(test)]
#[path = "step_diff_tests.rs"]
mod tests;
