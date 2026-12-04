//! Comments and hyperlinks under a cut and paste (see [`super`]): anchored in the cut, they
//! follow the cells; anchored on the pasted-over cells, they are removed.

use crate::verifier::refs::move_objects::{Move, Rect};
use crate::verifier::xml::{El, Node};

use super::super::notes::LinkTarget;
use super::super::{EResult, Workbook};

/// The note or comment parts of worksheet `part`.
fn is_comments(kind: &str) -> bool {
    matches!(kind, "comments" | "threadedComment")
}

fn ref_rect(e: &El) -> Option<Rect> {
    e.get("ref").and_then(Rect::parse)
}

fn vml_cell(cd: &El) -> Option<(u32, u32)> {
    let num = |k: &str| {
        cd.child(k)
            .and_then(|e| e.text().trim().parse::<u32>().ok())
    };
    Some((num("Row")?, num("Column")?))
}

/// Moves a VML note shape's cell and its anchor box by (`drow`, `dcol`).
fn shift_vml(cd: &mut El, to: Rect, drow: i64, dcol: i64) {
    if let Some(e) = cd.child_mut("Row") {
        e.set_text(&to.r0.to_string());
    }
    if let Some(e) = cd.child_mut("Column") {
        e.set_text(&to.c0.to_string());
    }
    if let Some(a) = cd.child_mut("Anchor") {
        let mut nums: Vec<i64> = a
            .text()
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        if nums.len() == 8 {
            for (i, d) in [(0, dcol), (2, drow), (4, dcol), (6, drow)] {
                nums[i] = (nums[i] + d).max(0);
            }
            a.set_text(
                &nums
                    .iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }
}

impl Workbook {
    /// Whether a note or threaded comment of `part` is anchored inside the cut.
    pub(super) fn cut_has_notes(&mut self, part: &str, mv: &Move<'_>) -> EResult<bool> {
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|r| is_comments(&r.kind) && !r.external)
        {
            let mut hit = false;
            self.doc(&rel.target)?.root.walk(&mut |e| {
                if matches!(e.local(), "comment" | "threadedComment")
                    && ref_rect(e).is_some_and(|r| r.inside(&mv.src))
                {
                    hit = true;
                }
            });
            if hit {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Removes the notes and links of the pasted-over cells, then moves those of the cut.
    pub(super) fn move_notes(
        &mut self,
        src_part: &str,
        dest_part: &str,
        mv: &Move<'_>,
    ) -> EResult<()> {
        let gone = |e: &El| ref_rect(e).is_some_and(|r| mv.place(mv.to_sheet, r) == Some(None));
        // Pasted over: legacy notes (with their shape), threaded comments, hyperlinks.
        let mut notes = Vec::new();
        let mut links = Vec::new();
        for rel in self
            .rels_of(dest_part)?
            .into_iter()
            .filter(|r| is_comments(&r.kind) && !r.external)
        {
            let d = self.doc(&rel.target)?;
            if rel.kind == "comments" {
                d.root.walk(&mut |e| {
                    if e.local() == "comment" && gone(e) {
                        notes.extend(ref_rect(e));
                    }
                });
            } else {
                let before = d.root.children.len();
                d.root.children.retain(
                    |n| !matches!(n, Node::El(e) if e.local() == "threadedComment" && gone(e)),
                );
                if d.root.children.len() != before {
                    self.touch(&rel.target);
                }
            }
        }
        if let Some(h) = self.doc(dest_part)?.root.child("hyperlinks") {
            links.extend(h.els().filter(|e| gone(e)).filter_map(ref_rect));
        }
        for r in notes {
            self.delete_comment(dest_part, r.r0, r.c0)?;
        }
        for r in links {
            self.delete_hyperlink(dest_part, r.r0, r.c0)?;
        }
        if mv.same_sheet() {
            self.shift_notes(src_part, mv)
        } else {
            self.carry_links(src_part, dest_part, mv)
        }
    }

    /// Same sheet: the notes, comments and links anchored in the cut follow it.
    fn shift_notes(&mut self, part: &str, mv: &Move<'_>) -> EResult<()> {
        let to = |r: Rect| match mv.place(mv.sheet, r) {
            Some(Some(n)) if r.inside(&mv.src) => Some(n),
            _ => None,
        };
        let shift_refs = |root: &mut El, names: &[&str]| {
            let mut any = false;
            root.walk_mut(&mut |e| {
                if names.contains(&e.local()) {
                    if let Some(n) = ref_rect(e).and_then(to) {
                        e.set("ref", &n.a1());
                        any = true;
                    }
                }
            });
            any
        };
        if shift_refs(&mut self.doc(part)?.root, &["hyperlink"]) {
            self.touch(part);
        }
        for rel in self.rels_of(part)?.into_iter().filter(|r| !r.external) {
            let d = self.doc(&rel.target)?;
            let any = match rel.kind.as_str() {
                k if is_comments(k) => shift_refs(&mut d.root, &["comment", "threadedComment"]),
                "vmlDrawing" => {
                    let mut any = false;
                    for shape in d.root.els_mut() {
                        let Some(cd) = shape.child_mut("ClientData") else {
                            continue;
                        };
                        if cd.get("ObjectType") != Some("Note") {
                            continue;
                        }
                        let Some(n) = vml_cell(cd).and_then(|(r, c)| {
                            to(Rect {
                                r0: r,
                                c0: c,
                                r1: r,
                                c1: c,
                            })
                        }) else {
                            continue;
                        };
                        shift_vml(cd, n, mv.drow, mv.dcol);
                        any = true;
                    }
                    any
                }
                _ => false,
            };
            if any {
                self.touch(&rel.target);
            }
        }
        Ok(())
    }

    /// Another sheet: the links anchored in the cut are re-created there (notes are refused
    /// before, see [`Workbook::plan_cut`]).
    fn carry_links(&mut self, src_part: &str, dest_part: &str, mv: &Move<'_>) -> EResult<()> {
        let links = self.read_notes(src_part)?.links;
        for l in links {
            let r = Rect {
                r0: l.row,
                c0: l.col,
                r1: l.last_row,
                c1: l.last_col,
            };
            if !r.inside(&mv.src) {
                continue;
            }
            let target = match (l.url, l.location) {
                (Some(u), _) => LinkTarget::Url(u),
                (None, Some(loc)) => LinkTarget::Location(loc),
                _ => continue,
            };
            self.delete_hyperlink(src_part, l.row, l.col)?;
            let n = r.shift(mv.drow, mv.dcol);
            self.set_hyperlink(dest_part, n.r0, n.c0, &target, l.tooltip.as_deref())?;
        }
        Ok(())
    }
}
