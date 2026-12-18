//! Parts that belong to an edited sheet and carry cell positions: tables, pivot table
//! locations, drawing anchors, comments, threaded comments and their VML shapes
//! (insert/delete rows/cols, insert/delete cells).

use crate::verifier::refs::{self, Axis, RefEdit, REF_ERR};
use crate::verifier::xml::Node;

use super::structure::{axis_of, move_index};
use super::{EResult, Workbook};

impl Workbook {
    /// Tables, drawings, comments, VML shapes and pivot locations of the edited sheet.
    pub(super) fn move_related_parts(&mut self, part: &str, edit: &RefEdit) -> EResult<()> {
        let axis = axis_of(edit);
        for rel in self.rels_of(part)? {
            let target = rel.target.clone();
            match rel.kind.as_str() {
                "table" => {
                    let d = self.doc(&target)?;
                    d.root.walk_mut(&mut |e| {
                        if let Some(v) = e.get("ref").map(String::from) {
                            e.set("ref", &refs::edit_area(&v, edit, true));
                        }
                    });
                    self.touch(&target);
                }
                // A pivot table never grows with appended source rows (it refreshes instead).
                "pivotTable" if matches!(edit, RefEdit::Extend { .. }) => {}
                "pivotTable" => {
                    let d = self.doc(&target)?;
                    if let Some(l) = d.root.child_mut("location") {
                        if let Some(v) = l.get("ref").map(String::from) {
                            l.set("ref", &refs::edit_area(&v, edit, true));
                        }
                    }
                    self.touch(&target);
                }
                // Pictures, shapes and charts follow the shifted cells.
                "drawing" if matches!(edit, RefEdit::ShiftCells { .. }) => {
                    if super::shift_cells::move_anchors(&mut self.doc(&target)?.root, edit)? {
                        self.touch(&target);
                    }
                }
                "vmlDrawing" if matches!(edit, RefEdit::ShiftCells { .. }) => {
                    super::shift_cells::move_note_shapes(&mut self.doc(&target)?.root, edit);
                    self.touch(&target);
                }
                "drawing" => {
                    let d = self.doc(&target)?;
                    let key = if axis == Axis::Row { "row" } else { "col" };
                    for anchor in d.root.els_mut() {
                        let from = anchor
                            .child("from")
                            .and_then(|f| f.child(key))
                            .and_then(|x| x.text().parse::<u32>().ok());
                        for side in ["from", "to"] {
                            let Some(x) = anchor.child_mut(side).and_then(|p| p.child_mut(key))
                            else {
                                continue;
                            };
                            let v: u32 = x.text().parse().unwrap_or(0);
                            let nv = match edit {
                                RefEdit::Insert { at, n, .. } => {
                                    let shift = if side == "from" {
                                        v >= *at
                                    } else {
                                        from.is_some_and(|f| f >= *at) || v >= *at
                                    };
                                    if shift {
                                        v + n
                                    } else {
                                        v
                                    }
                                }
                                RefEdit::Delete { at, .. } => move_index(edit, v).unwrap_or(*at),
                                _ => v,
                            };
                            x.set_text(&nv.to_string());
                        }
                    }
                    self.touch(&target);
                }
                // Threaded comments follow their cell like notes; a thread on a deleted cell
                // goes (all of its replies share its `ref`), and the part with the last one.
                "threadedComment" => {
                    let d = self.doc(&target)?;
                    d.root.children.retain_mut(|n| {
                        let Node::El(e) = n else { return true };
                        let Some(v) = e.get("ref").map(String::from) else {
                            return true;
                        };
                        let nv = refs::edit_area(&v, edit, true);
                        if nv == REF_ERR {
                            return false;
                        }
                        e.set("ref", &nv);
                        true
                    });
                    let left = d.root.els().any(|e| e.local() == "threadedComment");
                    self.touch(&target);
                    if !left {
                        self.remove_rel(part, &rel.id)?;
                        self.remove_part(&target)?;
                    }
                }
                "comments" => {
                    let d = self.doc(&target)?;
                    if let Some(list) = d.root.child_mut("commentList") {
                        list.children.retain_mut(|n| {
                            let Node::El(e) = n else { return true };
                            let Some(v) = e.get("ref").map(String::from) else {
                                return true;
                            };
                            let nv = refs::edit_area(&v, edit, true);
                            if nv == REF_ERR {
                                return false;
                            }
                            e.set("ref", &nv);
                            true
                        });
                    }
                    self.touch(&target);
                }
                "vmlDrawing" => {
                    let d = self.doc(&target)?;
                    let (want, idx) = if axis == Axis::Row {
                        ("Row", [2usize, 6])
                    } else {
                        ("Column", [0usize, 4])
                    };
                    d.root.children.retain_mut(|n| {
                        let Node::El(shape) = n else { return true };
                        let mut keep = true;
                        shape.walk_mut(&mut |e| {
                            if e.local() == want {
                                let v: u32 = e.text().trim().parse().unwrap_or(0);
                                match move_index(edit, v) {
                                    Some(nv) => e.set_text(&nv.to_string()),
                                    None => keep = false,
                                }
                            }
                            if e.local() == "Anchor" {
                                let mut nums: Vec<u32> = e
                                    .text()
                                    .split(',')
                                    .filter_map(|x| x.trim().parse().ok())
                                    .collect();
                                if nums.len() == 8 {
                                    for i in idx {
                                        nums[i] = match edit {
                                            RefEdit::Delete { at, .. } => {
                                                move_index(edit, nums[i]).unwrap_or(*at)
                                            }
                                            _ => move_index(edit, nums[i]).unwrap_or(nums[i]),
                                        };
                                    }
                                    e.set_text(
                                        &nums
                                            .iter()
                                            .map(|x| x.to_string())
                                            .collect::<Vec<_>>()
                                            .join(", "),
                                    );
                                }
                            }
                        });
                        keep
                    });
                    self.touch(&target);
                }
                _ => {}
            }
        }
        Ok(())
    }
}
