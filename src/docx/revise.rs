//! Tracked changes (`document_edit { track_changes: true }`): insertions and deletions as
//! `w:ins` / `w:del`, inserted/deleted paragraph marks and table rows, paragraph property
//! changes (`w:pPrChange`), run property changes (`w:rPrChange`), section property changes
//! (`w:sectPrChange`), all authored by one author with one date. "Accept all" in Word
//! (and `crate::verifier::revisions::accept_all`) gives exactly the untracked result; the
//! verification gate checks that.

use crate::verifier::xml::{El, Node};

use super::attr;

#[derive(Clone, Debug)]
pub struct Rev {
    pub author: String,
    pub date: String,
    next: u64,
}

/// Run content that is text the deletion must keep as `w:delText` / `w:delInstrText`.
fn to_deleted(mut run: El) -> El {
    for c in run.els_mut() {
        match c.local() {
            "t" => c.name = "w:delText".into(),
            "instrText" => c.name = "w:delInstrText".into(),
            _ => {}
        }
    }
    run
}

impl Rev {
    pub fn new(author: &str, date: &str, first_id: u64) -> Self {
        Self {
            author: author.to_string(),
            date: date.to_string(),
            next: first_id,
        }
    }

    /// An empty revision element (`w:ins`, `w:del`, `w:pPrChange`, …) with id, author, date.
    pub fn mark(&mut self, name: &str) -> El {
        let id = self.next;
        self.next += 1;
        El::new(name)
            .with_attr("w:id", &id.to_string())
            .with_attr("w:author", &self.author)
            .with_attr("w:date", &self.date)
    }

    /// `w:ins` around new runs.
    pub fn ins(&mut self, runs: Vec<El>) -> El {
        let mut e = self.mark("w:ins");
        e.children = runs.into_iter().map(Node::El).collect();
        e
    }

    /// `w:del` around existing runs (their text becomes `w:delText`).
    pub fn del(&mut self, runs: Vec<El>) -> El {
        let mut e = self.mark("w:del");
        e.children = runs.into_iter().map(|r| Node::El(to_deleted(r))).collect();
        e
    }

    /// Marks a paragraph mark as inserted (`kind` = "w:ins") or deleted ("w:del").
    pub fn mark_paragraph(&mut self, p: &mut El, kind: &str) {
        let m = self.mark(kind);
        let ppr = ensure_ppr(p);
        if ppr.child("rPr").is_none() {
            let pos = ppr
                .children
                .iter()
                .position(
                    |n| matches!(n, Node::El(e) if matches!(e.local(), "sectPr" | "pPrChange")),
                )
                .unwrap_or(ppr.children.len());
            ppr.children.insert(pos, Node::El(El::new("w:rPr")));
        }
        let rpr = ppr.child_mut("rPr").expect("rPr");
        rpr.children
            .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del")));
        rpr.children.insert(0, Node::El(m));
    }

    /// Marks a table row as inserted or deleted (`w:trPr/w:ins|w:del`).
    pub fn mark_row(&mut self, tr: &mut El, kind: &str) {
        let m = self.mark(kind);
        if tr.child("trPr").is_none() {
            let pos = tr
                .children
                .iter()
                .position(|n| matches!(n, Node::El(e) if e.local() == "tc"))
                .unwrap_or(0);
            let pos = tr.children[..pos]
                .iter()
                .rposition(|n| matches!(n, Node::El(e) if e.local() == "tblPrEx"))
                .map(|i| i + 1)
                .unwrap_or(pos);
            tr.children.insert(pos, Node::El(El::new("w:trPr")));
        }
        let trpr = tr.child_mut("trPr").expect("trPr");
        trpr.children
            .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del")));
        let pos = trpr
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() == "trPrChange"))
            .unwrap_or(trpr.children.len());
        trpr.children.insert(pos, Node::El(m));
    }

    /// Records the paragraph properties before a change (`w:pPrChange` with the old pPr).
    pub fn record_ppr_change(&mut self, p: &El, new_p: &mut El) {
        let mut old = p.child("pPr").cloned().unwrap_or_else(|| El::new("w:pPr"));
        old.children.retain(
            |n| !matches!(n, Node::El(e) if matches!(e.local(), "rPr" | "sectPr" | "pPrChange")),
        );
        old.attrs.clear();
        let mut ch = self.mark("w:pPrChange");
        ch.children.push(Node::El(old));
        let ppr = ensure_ppr(new_p);
        ppr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "pPrChange"));
        ppr.children.push(Node::El(ch));
    }

    /// Records run properties before a change (`w:rPrChange` with the old `w:rPr`, last
    /// child of `rpr`); a paragraph mark's revision marks are not formatting and stay out.
    pub fn record_rpr_change(&mut self, old: &El, rpr: &mut El) {
        let mut prev = El::new("w:rPr");
        prev.children = old
            .children
            .iter()
            .filter(|n| {
                matches!(n, Node::El(e) if !matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"))
            })
            .cloned()
            .collect();
        let mut ch = self.mark("w:rPrChange");
        ch.children.push(Node::El(prev));
        rpr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "rPrChange"));
        rpr.children.push(Node::El(ch));
    }

    /// Every run of a block (paragraph, table, content control) deleted in place: runs are
    /// wrapped in `w:del`, paragraph marks and table rows marked deleted.
    pub fn delete_block(&mut self, e: &mut El) {
        match e.local() {
            "p" => {
                self.delete_runs(e);
                self.mark_paragraph(e, "w:del");
            }
            "tr" => {
                self.mark_row(e, "w:del");
                for c in e.els_mut() {
                    self.delete_block(c);
                }
            }
            "tbl" | "tc" | "sdt" | "sdtContent" => {
                for c in e.els_mut() {
                    self.delete_block(c);
                }
            }
            _ => {}
        }
    }

    /// Wraps every run of `e` (recursing into hyperlinks, inline controls, simple fields,
    /// insertions) in `w:del`, consecutive runs together.
    pub fn delete_runs(&mut self, e: &mut El) {
        let mut out: Vec<Node> = Vec::with_capacity(e.children.len());
        let mut pending: Vec<El> = vec![];
        for n in std::mem::take(&mut e.children) {
            match n {
                Node::El(c) if c.local() == "r" => pending.push(c),
                // Text this batch inserted itself is simply taken out again.
                Node::El(c)
                    if c.local() == "ins"
                        && attr(&c, "author") == Some(self.author.as_str())
                        && attr(&c, "date") == Some(self.date.as_str()) => {}
                Node::El(mut c) => {
                    if !pending.is_empty() {
                        out.push(Node::El(self.del(std::mem::take(&mut pending))));
                    }
                    if matches!(
                        c.local(),
                        "hyperlink" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" | "ins"
                    ) {
                        self.delete_runs(&mut c);
                    }
                    out.push(Node::El(c));
                }
                other => {
                    if pending.is_empty() {
                        out.push(other);
                    }
                }
            }
        }
        if !pending.is_empty() {
            out.push(Node::El(self.del(pending)));
        }
        e.children = out;
    }

    /// Wraps every run of a new block in `w:ins` and marks its paragraphs (and rows) inserted.
    pub fn insert_block(&mut self, e: &mut El) {
        match e.local() {
            "p" => {
                let mut out: Vec<Node> = vec![];
                let mut pending: Vec<El> = vec![];
                for n in std::mem::take(&mut e.children) {
                    match n {
                        Node::El(c) if c.local() == "r" => pending.push(c),
                        other => {
                            if !pending.is_empty() {
                                out.push(Node::El(self.ins(std::mem::take(&mut pending))));
                            }
                            out.push(other);
                        }
                    }
                }
                if !pending.is_empty() {
                    out.push(Node::El(self.ins(pending)));
                }
                e.children = out;
                self.mark_paragraph(e, "w:ins");
            }
            "tr" => {
                self.mark_row(e, "w:ins");
                for c in e.els_mut() {
                    self.insert_block(c);
                }
            }
            "tbl" | "tc" | "sdt" | "sdtContent" => {
                for c in e.els_mut() {
                    self.insert_block(c);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn ensure_ppr(p: &mut El) -> &mut El {
    if p.child("pPr").is_none() {
        p.children.insert(0, Node::El(El::new("w:pPr")));
    }
    p.child_mut("pPr").expect("pPr")
}

/// True when the element carries a revision by someone (used to report existing revisions).
pub fn is_revision(e: &El) -> bool {
    matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo") && attr(e, "author").is_some()
}
