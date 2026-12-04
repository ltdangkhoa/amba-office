//! Applies a `presentation_edit` op batch to a [`Deck`], recording the declared scope.

use std::collections::BTreeSet;

use crate::verifier::xml::{El, Node};

use super::chart::SeriesIn;
use super::dup_shape::{copy_shape, duplicate, DEFAULT_OFFSET};
use super::media::{self, fit, pixel_size};
use super::ops::{DeckScope, Geom, Limit, Op, SlideStep};
use super::shapes::{self, at_mut, find, next_id, placeholder, sp_tree, sp_tree_mut, ShapeSel};
use super::table::{self, cell_str};
use super::text::{bodies_mut, replace_in_body, set_paragraphs, ParaSpec};
use super::xfrm;
use super::{Deck, EResult, SlideInfo};

/// Inputs an op batch can refer to: images read by the file flow (key = the path as the
/// caller gave it, or its absolute form).
#[derive(Default)]
pub struct Inputs<'a> {
    /// Image files the ops may use: (path as given, bytes).
    pub media: &'a [(String, Vec<u8>)],
    /// The caller's declared scope; `None` allows every slide and structural op.
    pub limit: Option<&'a Limit>,
}

fn image<'a>(inputs: &'a Inputs, key: &str) -> EResult<&'a [u8]> {
    let norm = key.trim_start_matches("./").replace('\\', "/");
    inputs
        .media
        .iter()
        .find(|(k, _)| *k == norm)
        .or_else(|| inputs.media.iter().find(|(k, _)| k.ends_with(&format!("/{norm}"))))
        .map(|(_, b)| b.as_slice())
        .ok_or_else(|| format!("image '{key}' is not listed in 'media' (list every image file the ops use in the top-level 'media' argument)"))
}

fn ph_type_matches(want: &str, have: &str) -> bool {
    let (w, h) = (want.to_ascii_lowercase(), have.to_ascii_lowercase());
    w == h
        || (w == "title" && h == "ctrtitle")
        || (w == "body" && h == "obj")
        || (w == "content" && (h == "body" || h == "obj"))
}

/// Placeholder by key (`title`, `body`, `subTitle`, `idx:N`); several matches pick the
/// lowest idx (the first content area of a two-content layout).
fn ph_path(root: &El, key: &str) -> EResult<Option<(Vec<usize>, u32)>> {
    let tree = sp_tree(root)?;
    // `idx:N`, or `type#idx` as presentation_inspect / the eval name placeholders.
    let (key, idx_key) = match (key.strip_prefix("idx:"), key.split_once('#')) {
        (Some(v), _) => ("", v.trim().parse::<u32>().ok()),
        (None, Some((t, i))) => (t, i.trim().parse::<u32>().ok()),
        _ => (key, None),
    };
    let mut best: Option<(u32, usize, u32)> = None;
    for (i, n) in tree.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        let Some((t, idx)) = placeholder(e) else {
            continue;
        };
        let hit = match idx_key {
            Some(want) => idx == want && (key.is_empty() || ph_type_matches(key, &t)),
            None => ph_type_matches(key, &t),
        };
        if hit && best.is_none_or(|b| idx < b.0) {
            best = Some((idx, i, shapes::shape_id(e).unwrap_or(0)));
        }
    }
    Ok(best.map(|(_, i, id)| (vec![i], id)))
}

fn ensure_body(e: &mut El) -> EResult<&mut El> {
    if e.local() != "sp" {
        return Err("this shape has no text (tables: set_table; charts: set_chart_data)".into());
    }
    if e.child("txBody").is_none() {
        e.children.push(Node::El(
            El::new("p:txBody")
                .with_child(El::new("a:bodyPr"))
                .with_child(El::new("a:lstStyle"))
                .with_child(El::new("a:p")),
        ));
    }
    Ok(e.child_mut("txBody").expect("txBody"))
}

/// Finds a shape by selector, or the n-th (1-based) top-level shape of `kind`.
fn locate(root: &El, sel: &ShapeSel, nth: Option<usize>, kind: &str) -> EResult<shapes::Found> {
    if !sel.is_empty() {
        return find(root, sel);
    }
    let tree = sp_tree(root)?;
    let hits: Vec<(usize, u32)> = tree
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match n {
            Node::El(e) if shapes::SHAPE_KINDS.contains(&e.local()) && shapes::kind(e) == kind => {
                Some((i, shapes::shape_id(e).unwrap_or(0)))
            }
            _ => None,
        })
        .collect();
    let pick = match (nth, hits.len()) {
        (Some(n), len) if n >= 1 && n <= len => hits[n - 1],
        (Some(n), len) => return Err(format!("{kind} {n} does not exist (the slide has {len})")),
        (None, 1) => hits[0],
        (None, 0) => return Err(format!("the slide has no {kind}")),
        (None, len) => {
            return Err(format!(
                "the slide has {len} {kind}s (ids {}); give '{kind}': n or shape_id",
                hits.iter()
                    .map(|h| h.1.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    };
    Ok(shapes::Found {
        path: vec![pick.0],
        top_id: pick.1,
        id: pick.1,
    })
}

struct Run<'a, 'b> {
    deck: &'a mut Deck,
    scope: DeckScope,
    inputs: &'a Inputs<'b>,
    allowed: Option<BTreeSet<u32>>,
}

impl Run<'_, '_> {
    fn slide(&mut self, n: usize) -> EResult<SlideInfo> {
        let s = self.deck.slide(n)?;
        if let Some(a) = &self.allowed {
            if !a.contains(&s.id) && !self.scope.new_slides.contains(&s.id) {
                return Err(format!(
                    "slide {n} is outside the declared scope (scope.slides)"
                ));
            }
        }
        Ok(s)
    }

    /// Runs `f` on one shape of a slide and declares it.
    fn on_shape<T>(
        &mut self,
        s: &SlideInfo,
        found: &shapes::Found,
        f: impl FnOnce(&mut El) -> EResult<T>,
    ) -> EResult<T> {
        let d = self.deck.doc(&s.part)?;
        let tree = sp_tree_mut(&mut d.root)?;
        let el = at_mut(tree, &found.path).ok_or("shape vanished")?;
        let r = f(el)?;
        self.deck.touch(&s.part);
        self.scope.shape(s.id, found.top_id);
        Ok(r)
    }

    fn fill_placeholder(&mut self, s: &SlideInfo, key: &str, text: &[ParaSpec]) -> EResult<()> {
        let root = self.deck.doc(&s.part)?.root.clone();
        let (path, id) =
            ph_path(&root, key)?.ok_or_else(|| format!("the layout has no '{key}' placeholder"))?;
        let found = shapes::Found {
            path,
            top_id: id,
            id,
        };
        self.on_shape(s, &found, |e| {
            set_paragraphs(ensure_body(e)?, text);
            Ok(())
        })
    }

    /// Frame for a new table/chart/picture; an empty placeholder named by
    /// `in_placeholder` gives its frame and is removed.
    fn frame(
        &mut self,
        s: &SlideInfo,
        geom: &Geom,
        in_ph: Option<&str>,
    ) -> EResult<(i64, i64, i64, i64)> {
        let mut g = None;
        if let Some(key) = in_ph {
            let root = self.deck.doc(&s.part)?.root.clone();
            let (path, id) = ph_path(&root, key)?
                .ok_or_else(|| format!("the slide has no '{key}' placeholder"))?;
            let el = shapes::at(sp_tree(&root)?, &path)
                .expect("placeholder")
                .clone();
            let (t, idx) = placeholder(&el).unwrap_or_default();
            g = match shapes::xfrm(&el) {
                Some(x) => Some(x),
                None => shapes::placeholder_geometry(self.deck, &s.part, &t, idx)?,
            };
            let empty = el.find_all("t").iter().all(|t| t.text().is_empty()) && el.local() == "sp";
            if empty {
                let d = self.deck.doc(&s.part)?;
                sp_tree_mut(&mut d.root)?.children.remove(path[0]);
                self.deck.touch(&s.part);
                self.scope.shape(s.id, id);
            }
        }
        if g.is_none() && !geom.centered {
            g = shapes::placeholder_geometry(self.deck, &s.part, "body", 1)?;
        }
        let (sx, sy) = self.deck.slide_size()?;
        let default = if geom.centered {
            (sx / 10, sy / 10, sx * 8 / 10, sy * 8 / 10)
        } else {
            (sx / 20, sy / 5, sx * 9 / 10, sy * 7 / 10)
        };
        let (x, y, cx, cy) = g.unwrap_or(default);
        Ok((
            geom.x.unwrap_or(x),
            geom.y.unwrap_or(y),
            geom.cx.unwrap_or(cx),
            geom.cy.unwrap_or(cy),
        ))
    }

    fn add_shape(&mut self, s: &SlideInfo, el: impl FnOnce(u32) -> EResult<El>) -> EResult<u32> {
        let d = self.deck.doc(&s.part)?;
        let id = next_id(&d.root);
        let e = el(id)?;
        let d = self.deck.doc(&s.part)?;
        sp_tree_mut(&mut d.root)?.children.push(Node::El(e));
        self.deck.touch(&s.part);
        self.scope.shape(s.id, id);
        Ok(id)
    }

    /// Drops slide relationships no element refers to any more and the parts that became
    /// unreachable through them (`before` = reachable set before the change).
    fn prune(&mut self, part: &str, before: &BTreeSet<String>) -> EResult<()> {
        let r = self.deck.r_prefix(part)?;
        let mut used = vec![];
        media::referenced_rids(&self.deck.doc(part)?.root, &r, &mut used);
        for rel in self.deck.rels_of(part)? {
            if matches!(
                rel.kind.as_str(),
                "image" | "chart" | "hyperlink" | "media" | "video" | "audio"
            ) && !used.contains(&rel.id)
            {
                self.deck.remove_rel(part, &rel.id)?;
            }
        }
        let after = self.deck.reachable()?;
        for p in before.difference(&after) {
            self.deck.remove_part(p)?;
        }
        Ok(())
    }

    fn position(&mut self, p: Option<usize>, default_end: bool, after: usize) -> EResult<usize> {
        let n = self.deck.slides()?.len();
        Ok(match p {
            Some(0) => return Err("positions are 1-based".into()),
            Some(p) => (p - 1).min(n),
            None if default_end => n,
            None => after.min(n),
        })
    }

    fn apply(&mut self, op: &Op) -> EResult<String> {
        if op.is_structural() {
            if let Some(l) = self.inputs.limit {
                if l.structure != Some(true) {
                    return Err("adding, removing or reordering slides is outside the declared scope (scope.structure)".into());
                }
            }
        }
        match op {
            Op::SetText {
                slide,
                shape,
                text,
                paragraphs,
            } => {
                let s = self.slide(*slide)?;
                let paras = match (paragraphs, text) {
                    (Some(p), _) => p.clone(),
                    (None, Some(t)) => t.paras(),
                    (None, None) => return Err("give 'text' or 'paragraphs'".into()),
                };
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                self.on_shape(&s, &found, |e| {
                    set_paragraphs(ensure_body(e)?, &paras);
                    Ok(())
                })?;
                Ok(format!(
                    "slide {slide}: text of {} set ({} paragraph(s))",
                    shape.describe(),
                    paras.len()
                ))
            }
            Op::ReplaceText {
                slide,
                shape,
                find: needle,
                replace,
                all,
                include_notes,
            } => {
                if needle.is_empty() {
                    return Err("'find' is empty".into());
                }
                let targets: Vec<SlideInfo> = match slide {
                    Some(n) => vec![self.slide(*n)?],
                    None => self
                        .deck
                        .slides()?
                        .into_iter()
                        .filter(|s| {
                            self.allowed.as_ref().is_none_or(|a| {
                                a.contains(&s.id) || self.scope.new_slides.contains(&s.id)
                            })
                        })
                        .collect(),
                };
                let mut total = 0;
                for s in targets {
                    let d = self.deck.doc(&s.part)?;
                    let tree = sp_tree_mut(&mut d.root)?;
                    let sel_ids: Option<BTreeSet<u32>> = if shape.is_empty() {
                        None
                    } else {
                        let root_tree = tree.clone();
                        let wrapper =
                            El::new("p:sld").with_child(El::new("p:cSld").with_child(root_tree));
                        Some([find(&wrapper, shape)?.top_id].into())
                    };
                    let mut touched = vec![];
                    for n in tree.children.iter_mut() {
                        let Node::El(e) = n else { continue };
                        if !shapes::SHAPE_KINDS.contains(&e.local()) {
                            continue;
                        }
                        let id = shapes::shape_id(e).unwrap_or(0);
                        if sel_ids.as_ref().is_some_and(|s| !s.contains(&id)) {
                            continue;
                        }
                        let mut bodies = vec![];
                        bodies_mut(e, &mut bodies);
                        let mut c = 0;
                        for b in bodies {
                            c += replace_in_body(b, needle, replace, *all);
                            if c > 0 && !*all {
                                break;
                            }
                        }
                        if c > 0 {
                            touched.push(id);
                            total += c;
                        }
                        if total > 0 && !*all {
                            break;
                        }
                    }
                    if !touched.is_empty() {
                        self.deck.touch(&s.part);
                        for id in touched {
                            self.scope.shape(s.id, id);
                        }
                    }
                    if *include_notes && (total == 0 || *all) {
                        if let Some(notes) = self.deck.rel_target(&s.part, "notesSlide")? {
                            let d = self.deck.doc(&notes)?;
                            let mut bodies = vec![];
                            bodies_mut(&mut d.root, &mut bodies);
                            let c: usize = bodies
                                .into_iter()
                                .map(|b| replace_in_body(b, needle, replace, *all))
                                .sum();
                            if c > 0 {
                                total += c;
                                self.deck.touch(&notes);
                                self.scope.notes.insert(s.id);
                            }
                        }
                    }
                    if total > 0 && !*all {
                        break;
                    }
                }
                if total == 0 {
                    return Err(format!("text '{needle}' not found"));
                }
                Ok(format!("replaced '{needle}' {total} time(s)"))
            }
            Op::SetNotes { slide, text } => {
                let s = self.slide(*slide)?;
                self.deck.set_notes(&s, &text.paras())?;
                self.scope.notes.insert(s.id);
                Ok(format!("slide {slide}: notes set"))
            }
            Op::AddSlide {
                layout,
                master,
                position,
                title,
                subtitle,
                body,
                placeholders,
                notes,
            } => {
                let l = self.deck.layout(layout, *master)?;
                let at = self.position(*position, true, 0)?;
                let s = self.deck.add_slide(&l, at)?;
                self.scope.steps.push(SlideStep::Insert { id: s.id, at });
                self.scope.new_slides.insert(s.id);
                if let Some(t) = title {
                    self.fill_placeholder(&s, "title", &[ParaSpec::Text(t.clone())])?;
                }
                if let Some(t) = subtitle {
                    self.fill_placeholder(&s, "subTitle", &[ParaSpec::Text(t.clone())])?;
                }
                if let Some(b) = body {
                    self.fill_placeholder(&s, "body", &b.paras())?;
                }
                for (k, v) in placeholders {
                    self.fill_placeholder(&s, k, &v.paras())?;
                }
                if let Some(n) = notes {
                    self.deck.set_notes(&s, &n.paras())?;
                    self.scope.notes.insert(s.id);
                }
                Ok(format!(
                    "added slide {} from layout '{}' (master {})",
                    s.number, l.name, l.master
                ))
            }
            Op::DuplicateSlide { slide, position } => {
                let src = self.slide(*slide)?;
                let at = self.position(*position, false, *slide)?;
                let s = self.deck.duplicate_slide(&src, at)?;
                self.scope.steps.push(SlideStep::Insert { id: s.id, at });
                self.scope.new_slides.insert(s.id);
                Ok(format!("duplicated slide {slide} as slide {}", s.number))
            }
            Op::DeleteSlide { slide } => {
                let s = self.slide(*slide)?;
                let removed = self.deck.delete_slide(&s)?;
                self.scope.steps.push(SlideStep::Delete { id: s.id });
                Ok(format!(
                    "deleted slide {slide} ({} part(s) removed)",
                    removed.len()
                ))
            }
            Op::MoveSlide { slide, to } => {
                let s = self.slide(*slide)?;
                let at = self
                    .position(Some(*to), true, 0)?
                    .min(self.deck.slides()?.len() - 1);
                self.deck.move_slide(&s, at)?;
                self.scope.steps.push(SlideStep::Move { id: s.id, to: at });
                Ok(format!("moved slide {slide} to position {}", at + 1))
            }
            Op::DeleteShape { slide, shape } => {
                let s = self.slide(*slide)?;
                let before = self.deck.reachable()?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                let d = self.deck.doc(&s.part)?;
                let tree = sp_tree_mut(&mut d.root)?;
                let (last, parent) = found.path.split_last().expect("path");
                at_mut(tree, parent)
                    .ok_or("shape vanished")?
                    .children
                    .remove(*last);
                self.deck.touch(&s.part);
                self.scope.shape(s.id, found.top_id);
                self.prune(&s.part, &before)?;
                Ok(format!("slide {slide}: deleted {}", shape.describe()))
            }
            Op::DuplicateShape {
                slide,
                shape,
                dx,
                dy,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                let off = (dx.unwrap_or(DEFAULT_OFFSET), dy.unwrap_or(DEFAULT_OFFSET));
                let copy = duplicate(self.deck, &s, &found, off)?;
                self.scope.shape(s.id, copy.id);
                self.scope.charts.extend(copy.chart);
                Ok(format!(
                    "slide {slide}: duplicated {} (shape {})",
                    shape.describe(),
                    copy.id
                ))
            }
            Op::PasteShapes {
                slide,
                from_slide,
                shape_ids,
                dx,
                dy,
            } => {
                if shape_ids.is_empty() {
                    return Err("nothing to paste".into());
                }
                let dst = self.slide(*slide)?;
                let src = self.slide(from_slide.unwrap_or(*slide))?;
                let default = if src.part == dst.part {
                    DEFAULT_OFFSET
                } else {
                    0
                };
                let off = (dx.unwrap_or(default), dy.unwrap_or(default));
                for &id in shape_ids {
                    let root = self.deck.doc(&src.part)?.root.clone();
                    let sel = ShapeSel {
                        shape_id: Some(id),
                        ..Default::default()
                    };
                    let found = find(&root, &sel)?;
                    let copy = copy_shape(self.deck, &src, &found, &dst, off)?;
                    self.scope.shape(dst.id, copy.id);
                    self.scope.charts.extend(copy.chart);
                }
                Ok(format!(
                    "slide {slide}: pasted {} shape(s)",
                    shape_ids.len()
                ))
            }
            Op::SetShapeOrder { slide, shape, to } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                super::z_order::reorder(self.deck, &s, &found, *to)?;
                self.scope.shape(s.id, found.top_id);
                Ok(format!(
                    "slide {slide}: moved {} ({to:?})",
                    shape.describe()
                ))
            }
            Op::SetShapeXfrm {
                slide,
                shape,
                x,
                y,
                cx,
                cy,
                rot,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                let el = shapes::at(sp_tree(&root)?, &found.path).ok_or("shape vanished")?;
                if !xfrm::can_place(el) {
                    return Err(format!("{} cannot be moved or resized", shape.describe()));
                }
                let cur = match xfrm::own_frame(el) {
                    Some((g, _)) => Some(g),
                    None => match placeholder(el) {
                        Some((t, i)) => shapes::placeholder_geometry(self.deck, &s.part, &t, i)?,
                        None => None,
                    },
                };
                let pick = |v: &Option<i64>, f: fn(&(i64, i64, i64, i64)) -> i64, n: &str| {
                    v.or(cur.as_ref().map(f)).ok_or_else(|| {
                        format!("{} has no frame of its own: give {n}", shape.describe())
                    })
                };
                let frame = (
                    pick(x, |g| g.0, "x")?,
                    pick(y, |g| g.1, "y")?,
                    pick(cx, |g| g.2, "cx")?,
                    pick(cy, |g| g.3, "cy")?,
                );
                let rot = *rot;
                self.on_shape(&s, &found, |e| xfrm::set_xfrm(e, frame, rot))?;
                Ok(format!("slide {slide}: {} placed", shape.describe()))
            }
            Op::ChangeLayout {
                slide,
                layout,
                master,
            } => {
                let s = self.slide(*slide)?;
                let l = self.deck.layout(layout, *master)?;
                let touched = self.deck.change_layout(&s, &l)?;
                for id in touched {
                    self.scope.shape(s.id, id);
                }
                self.scope.layouts.insert(s.id);
                Ok(format!("slide {slide}: layout changed to '{}'", l.name))
            }
            Op::SetTable {
                slide,
                shape,
                table: nth,
                rows,
                start_row,
                start_col,
                copy_row,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let (sr, sc) = (
                    start_row.checked_sub(1).ok_or("start_row is 1-based")?,
                    start_col.checked_sub(1).ok_or("start_col is 1-based")?,
                );
                let added = self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    let n = table::fill(t, sr, sc, rows, copy_row.map(|r| r.saturating_sub(1)))?;
                    table::fit_frame(e);
                    Ok(n)
                })?;
                Ok(format!(
                    "slide {slide}: table filled ({} row(s), {added} added)",
                    rows.len()
                ))
            }
            Op::AddTableRows {
                slide,
                shape,
                table: nth,
                rows,
                after,
                copy_row,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    table::insert_rows(
                        t,
                        after.map(|a| a.saturating_sub(1)),
                        rows,
                        copy_row.map(|r| r.saturating_sub(1)),
                    )?;
                    table::fit_frame(e);
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {} table row(s) added", rows.len()))
            }
            Op::DeleteTableRows {
                slide,
                shape,
                table: nth,
                from,
                count,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let from0 = from.checked_sub(1).ok_or("'from' is 1-based")?;
                self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    table::delete_rows(t, from0, *count)?;
                    table::fit_frame(e);
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {count} table row(s) deleted"))
            }
            Op::AddTable {
                slide,
                rows,
                geom,
                in_placeholder,
                style_id,
            } => {
                let s = self.slide(*slide)?;
                let mut g = self.frame(&s, geom, in_placeholder.as_deref())?;
                if geom.centered && in_placeholder.is_none() && geom.cy.is_none() {
                    // A table is as tall as its rows (0.4 in each), centred on the slide.
                    let (_, sy) = self.deck.slide_size()?;
                    g.3 = (rows.len() as i64 * 365_760).min(g.3);
                    g.1 = geom.y.unwrap_or((sy - g.3) / 2);
                }
                let style = match style_id {
                    Some(st) => st.clone(),
                    None => self.default_table_style()?,
                };
                let id = self.add_shape(&s, |id| table::new_frame(id, g, rows, &style))?;
                Ok(format!(
                    "slide {slide}: added a {}-row table (shape {id})",
                    rows.len()
                ))
            }
            Op::SetDataLabels {
                slide,
                shape,
                chart: nth,
                labels,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "chart")?;
                let frame = shapes::at(sp_tree(&root)?, &found.path)
                    .expect("chart")
                    .clone();
                let part = self.deck.set_chart_labels(&s.part, &frame, labels)?;
                self.scope.charts.insert(part);
                self.scope.shape(s.id, found.top_id);
                Ok(format!("slide {slide}: data labels set"))
            }
            Op::SetChartData {
                slide,
                shape,
                chart: nth,
                categories,
                series,
                remove_other_series,
                title,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "chart")?;
                let frame = shapes::at(sp_tree(&root)?, &found.path)
                    .expect("chart")
                    .clone();
                let cats: Option<Vec<String>> = categories
                    .as_ref()
                    .map(|c| c.iter().map(cell_str).collect());
                let (part, emb) = self.deck.set_chart_data(
                    &s.part,
                    &frame,
                    cats.as_deref(),
                    series,
                    *remove_other_series,
                    title.as_deref(),
                )?;
                self.scope.charts.insert(part);
                self.scope.shape(s.id, found.top_id);
                Ok(format!(
                    "slide {slide}: chart data set ({} series){}",
                    series.len(),
                    if emb.is_some() {
                        ", embedded workbook updated"
                    } else {
                        ""
                    }
                ))
            }
            Op::AddChart {
                slide,
                kind,
                title,
                categories,
                series,
                geom,
                in_placeholder,
            } => {
                let s = self.slide(*slide)?;
                let g = self.frame(&s, geom, in_placeholder.as_deref())?;
                let cats: Vec<String> = categories.iter().map(cell_str).collect();
                let series: Vec<SeriesIn> = series.clone();
                let (part, rid) =
                    self.deck
                        .new_chart(&s.part, kind, title.as_deref(), &cats, &series)?;
                let r = self.deck.r_prefix(&s.part)?;
                let id = self.add_shape(&s, |id| Ok(super::chart_new::frame(id, &rid, &r, g)))?;
                self.scope.charts.insert(part);
                Ok(format!("slide {slide}: added a {kind} chart (shape {id})"))
            }
            Op::SetPicture {
                slide,
                shape,
                image: key,
                fit: fit_in,
            } => {
                let s = self.slide(*slide)?;
                let bytes = image(self.inputs, key)?.to_vec();
                let before = self.deck.reachable()?;
                let (mpart, _) = self.deck.media_part(&bytes)?;
                let rid = self.deck.image_rel(&s.part, &mpart)?;
                let r = self.deck.r_prefix(&s.part)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = find(&root, shape)?;
                let frame = match shapes::at(sp_tree(&root)?, &found.path) {
                    Some(e) if *fit_in => match (shapes::xfrm(e), placeholder(e)) {
                        (Some(g), _) => Some(g),
                        (None, Some((t, i))) => {
                            shapes::placeholder_geometry(self.deck, &s.part, &t, i)?
                        }
                        _ => None,
                    },
                    _ => None,
                };
                self.on_shape(&s, &found, |e| {
                    media::set_image(e, &r, &rid)?;
                    if let Some(g) = frame {
                        media::place_fitted(e, fit(pixel_size(&bytes), g));
                    }
                    Ok(())
                })?;
                self.prune(&s.part, &before)?;
                Ok(format!(
                    "slide {slide}: picture of {} set",
                    shape.describe()
                ))
            }
            Op::AddPicture {
                slide,
                image: key,
                geom,
                in_placeholder,
                name,
                description,
            } => {
                let s = self.slide(*slide)?;
                let bytes = image(self.inputs, key)?.to_vec();
                let g = self.frame(&s, geom, in_placeholder.as_deref())?;
                let g = if geom.cx.is_some() && geom.cy.is_some() {
                    g
                } else {
                    fit(pixel_size(&bytes), g)
                };
                let (mpart, _) = self.deck.media_part(&bytes)?;
                let rid = self.deck.image_rel(&s.part, &mpart)?;
                let r = self.deck.r_prefix(&s.part)?;
                let file = key.rsplit('/').next().unwrap_or(key).to_string();
                let id = self.add_shape(&s, |id| {
                    Ok(media::picture(
                        id,
                        name.as_deref().unwrap_or(&format!("Picture {}", id - 1)),
                        description.as_deref().unwrap_or(&file),
                        &r,
                        &rid,
                        g,
                    ))
                })?;
                Ok(format!("slide {slide}: added picture {file} (shape {id})"))
            }
        }
    }

    fn default_table_style(&mut self) -> EResult<String> {
        let main = self.deck.main.clone();
        if let Some(ts) = self.deck.rel_target(&main, "tableStyles")? {
            if let Some(def) = self.deck.doc(&ts)?.root.get("def") {
                return Ok(def.to_string());
            }
        }
        Ok(table::DEFAULT_TABLE_STYLE.into())
    }
}

/// Applies `ops` in order; the first failure aborts the batch (nothing is written).
pub fn apply_ops(
    deck: &mut Deck,
    ops: &[Op],
    inputs: &Inputs,
) -> EResult<(DeckScope, Vec<String>)> {
    let allowed = match inputs.limit.and_then(|l| l.slides.as_ref()) {
        Some(nums) => {
            let mut ids = BTreeSet::new();
            for n in nums {
                ids.insert(deck.slide(*n).map_err(|e| format!("scope.slides: {e}"))?.id);
            }
            Some(ids)
        }
        None => None,
    };
    let mut run = Run {
        deck,
        scope: DeckScope::default(),
        inputs,
        allowed,
    };
    let mut applied = vec![];
    for (i, op) in ops.iter().enumerate() {
        let msg = run
            .apply(op)
            .map_err(|e| format!("ops[{i}] ({}): {e}", op.name()))?;
        applied.push(msg);
    }
    Ok((run.scope, applied))
}
