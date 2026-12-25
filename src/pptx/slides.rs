//! Slide structure: add from a layout, duplicate, delete (relationships, content types,
//! `sldIdLst`, sections and parts that become unreachable), move, and speaker notes.

use crate::verifier::package::rels_path;
use crate::verifier::xml::{self, El, Node};

use super::shapes::{self, layout_placeholders, placeholder_from_layout};
use super::text::{set_paragraphs, ParaSpec};
use super::{Deck, EResult, LayoutInfo, SlideInfo, CT_NOTES, CT_SLIDE, NS_A, NS_P};
use crate::opc::{insert_ordered, relative_target, NS_REL};

const AFTER_SLD_ID_LST: &[&str] = &[
    "sldSz",
    "notesSz",
    "smartTags",
    "embeddedFontLst",
    "custShowLst",
    "photoAlbum",
    "custDataLst",
    "kinsoku",
    "defaultTextStyle",
    "modifyVerifier",
    "extLst",
];

fn empty_slide(root_name: &str) -> El {
    let tree = El::new("p:spTree")
        .with_child(
            El::new("p:nvGrpSpPr")
                .with_child(
                    El::new("p:cNvPr")
                        .with_attr("id", "1")
                        .with_attr("name", ""),
                )
                .with_child(El::new("p:cNvGrpSpPr"))
                .with_child(El::new("p:nvPr")),
        )
        .with_child(
            El::new("p:grpSpPr").with_child(
                El::new("a:xfrm")
                    .with_child(El::new("a:off").with_attr("x", "0").with_attr("y", "0"))
                    .with_child(El::new("a:ext").with_attr("cx", "0").with_attr("cy", "0"))
                    .with_child(El::new("a:chOff").with_attr("x", "0").with_attr("y", "0"))
                    .with_child(El::new("a:chExt").with_attr("cx", "0").with_attr("cy", "0")),
            ),
        );
    El::new(root_name)
        .with_attr("xmlns:a", NS_A)
        .with_attr("xmlns:r", NS_REL)
        .with_attr("xmlns:p", NS_P)
        .with_child(El::new("p:cSld").with_child(tree))
        .with_child(El::new("p:clrMapOvr").with_child(El::new("a:masterClrMapping")))
}

impl Deck {
    fn next_slide_id(&mut self) -> EResult<u32> {
        let main = self.main.clone();
        let d = self.doc(&main)?;
        let max = d
            .root
            .child("sldIdLst")
            .map(|l| {
                l.els()
                    .filter_map(|s| s.get("id").and_then(|v| v.parse::<u32>().ok()))
                    .max()
                    .unwrap_or(255)
            })
            .unwrap_or(255);
        let max = max.max(self.max_slide_id);
        if max >= 2_147_483_647 {
            // The highest id is taken (PowerPoint does this on long-lived decks): use the
            // lowest id no slide of this batch ever had.
            let id = (256..2_147_483_647u32)
                .find(|i| !self.seen_slide_ids.contains(i))
                .ok_or("slide ids exhausted")?;
            self.seen_slide_ids.insert(id);
            return Ok(id);
        }
        self.max_slide_id = max + 1;
        self.seen_slide_ids.insert(max + 1);
        Ok(max + 1)
    }

    /// Registers `part` as a slide at 0-based `pos` (clamped). Returns the new slide id.
    fn register_slide(&mut self, part: &str, pos: usize) -> EResult<u32> {
        let main = self.main.clone();
        self.add_content_type(part, CT_SLIDE)?;
        let rid = self.add_rel(&main, "slide", &relative_target(&main, part))?;
        let id = self.next_slide_id()?;
        let r = self.r_prefix(&main)?;
        let d = self.doc(&main)?;
        if d.root.child("sldIdLst").is_none() {
            insert_ordered(&mut d.root, El::new("p:sldIdLst"), AFTER_SLD_ID_LST);
        }
        let list = d.root.child_mut("sldIdLst").expect("sldIdLst");
        let el = El::new("p:sldId")
            .with_attr("id", &id.to_string())
            .with_attr(&format!("{r}:id"), &rid);
        let idx: Vec<usize> = list
            .children
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::El(_)))
            .map(|(i, _)| i)
            .collect();
        let at = idx.get(pos).copied().unwrap_or(list.children.len());
        list.children.insert(at, Node::El(el));
        self.touch(&main);
        self.section_insert(id, pos)?;
        Ok(id)
    }

    /// New slide from `layout` at 0-based `pos`. Its placeholders inherit everything from
    /// the layout; the ones still empty at save are dropped.
    pub fn add_slide(&mut self, layout: &LayoutInfo, pos: usize) -> EResult<SlideInfo> {
        let (_, part) = self.next_part("ppt/slides/slide", ".xml");
        let lroot = self.doc(&layout.part)?.root.clone();
        let mut root = empty_slide("p:sld");
        {
            let tree = shapes::sp_tree_mut(&mut root)?;
            for (id, ph) in (2..).zip(layout_placeholders(&lroot)) {
                tree.children
                    .push(Node::El(placeholder_from_layout(&ph, id)));
            }
        }
        self.put_new(&part, root);
        self.add_rel(&part, "slideLayout", &relative_target(&part, &layout.part))?;
        let id = self.register_slide(&part, pos)?;
        self.created.insert(part.clone());
        self.slide_by_id(id)
    }

    /// Copy of slide `src` at 0-based `pos`: charts (with their embedded workbooks) and
    /// notes are copied so later edits do not reach the original; media are shared.
    pub fn duplicate_slide(&mut self, src: &SlideInfo, pos: usize) -> EResult<SlideInfo> {
        let (_, part) = self.next_part("ppt/slides/slide", ".xml");
        let doc = self.doc(&src.part)?.clone();
        self.put_doc(&part, doc);
        let rels = self.rels_of(&src.part)?;
        let rel_doc = if self.has_part(&rels_path(&src.part)) {
            Some(self.doc(&rels_path(&src.part))?.clone())
        } else {
            None
        };
        let new_id = self.register_slide(&part, pos)?;
        if let Some(mut rd) = rel_doc {
            let mut notes_src = None;
            for r in rd.root.els_mut() {
                let id = r.get("Id").unwrap_or("").to_string();
                let Some(rel) = rels.iter().find(|x| x.id == id) else {
                    continue;
                };
                if rel.external {
                    continue;
                }
                match rel.kind.as_str() {
                    "chart" => {
                        let copy = self.copy_chart(&rel.target)?;
                        r.set("Target", &relative_target(&part, &copy));
                    }
                    "notesSlide" => notes_src = Some((id, rel.target.clone())),
                    _ => r.set("Target", &relative_target(&part, &rel.target)),
                }
            }
            rd.root.children.retain(|n| {
                !matches!(n, Node::El(e) if e.get("Type").is_some_and(|t| t.ends_with("/comments")))
            });
            if let Some((nid, _)) = &notes_src {
                rd.root
                    .children
                    .retain(|n| !matches!(n, Node::El(e) if e.get("Id") == Some(nid.as_str())));
            }
            self.put_doc(&rels_path(&part), rd);
            if let Some((_, notes)) = notes_src {
                self.copy_notes(&notes, &part)?;
            }
        }
        self.slide_by_id(new_id)
    }

    /// Copy of a chart part with its own relationships; the embedded workbook (and chart
    /// style/colour parts) are copied too. Returns the new chart part.
    pub(crate) fn copy_chart(&mut self, chart: &str) -> EResult<String> {
        let (_, new) = self.next_part("ppt/charts/chart", ".xml");
        let bytes = self.read_raw(chart)?;
        self.put_doc(&new, xml::parse(&bytes)?);
        self.add_content_type(&new, super::CT_CHART)?;
        let rp = rels_path(chart);
        if self.has_part(&rp) {
            let mut rd = self.doc(&rp)?.clone();
            for r in rd.root.els_mut() {
                if r.get("TargetMode") == Some("External") {
                    continue;
                }
                let target =
                    crate::verifier::package::resolve_target(chart, r.get("Target").unwrap_or(""));
                let (dir, file) = target.rsplit_once('/').unwrap_or(("", &target));
                let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
                let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
                let (_, copy) = self.next_part(&format!("{dir}/{stem}"), &format!(".{ext}"));
                let raw = self.read_raw(&target)?;
                self.put_raw(&copy, raw);
                if let Some(ct) = self.content_type_of(&target)? {
                    let is_default = self.content_type_of(&copy)?.as_deref() == Some(ct.as_str());
                    if !is_default {
                        self.add_content_type(&copy, &ct)?;
                    }
                }
                r.set("Target", &relative_target(&new, &copy));
            }
            self.put_doc(&rels_path(&new), rd);
        }
        Ok(new)
    }

    fn copy_notes(&mut self, notes: &str, slide_part: &str) -> EResult<()> {
        let (_, new) = self.next_part("ppt/notesSlides/notesSlide", ".xml");
        let bytes = self.read_raw(notes)?;
        self.put_doc(&new, xml::parse(&bytes)?);
        self.add_content_type(&new, CT_NOTES)?;
        for r in self.rels_of(notes)? {
            if r.external {
                continue;
            }
            let kind = if r.kind == "slide" {
                slide_part.to_string()
            } else {
                r.target.clone()
            };
            self.add_rel(&new, &r.kind, &relative_target(&new, &kind))?;
        }
        self.add_rel(slide_part, "notesSlide", &relative_target(slide_part, &new))?;
        Ok(())
    }

    /// Removes slide `s` and every part only it reached (notes, charts, embeddings, media
    /// no other slide uses). Refused when another slide or a custom show links to it.
    pub fn delete_slide(&mut self, s: &SlideInfo) -> EResult<Vec<String>> {
        let main = self.main.clone();
        for other in self.slides()? {
            if other.id == s.id {
                continue;
            }
            if self
                .rels_of(&other.part)?
                .iter()
                .any(|r| r.kind == "slide" && r.target == s.part)
            {
                return Err(format!(
                    "slide {} cannot be deleted: slide {} links to it (remove that link first)",
                    s.number, other.number
                ));
            }
        }
        let r = self.r_prefix(&main)?;
        let d = self.doc(&main)?;
        let in_show = d.root.child("custShowLst").is_some_and(|l| {
            l.find_all("sld")
                .iter()
                .any(|e| e.get(&format!("{r}:id")) == Some(s.rid.as_str()))
        });
        if in_show {
            return Err(format!(
                "slide {} is part of a custom slide show; remove it there first",
                s.number
            ));
        }
        let before = self.reachable()?;
        let d = self.doc(&main)?;
        if let Some(list) = d.root.child_mut("sldIdLst") {
            list.children.retain(
                |n| !matches!(n, Node::El(e) if e.get("id") == Some(s.id.to_string().as_str())),
            );
        }
        self.touch(&main);
        self.remove_rel(&main, &s.rid)?;
        self.section_remove(s.id)?;
        let after = self.reachable()?;
        let mut removed = vec![];
        for p in before.difference(&after) {
            self.remove_part(p)?;
            removed.push(p.clone());
        }
        self.created.remove(&s.part);
        Ok(removed)
    }

    /// Removes several slides at once (a template's sample slides): links among them do not
    /// block it, a link from a slide that stays does. Returns the parts removed.
    pub fn delete_slides(&mut self, gone: &[SlideInfo]) -> EResult<Vec<String>> {
        let ids: std::collections::BTreeSet<u32> = gone.iter().map(|s| s.id).collect();
        for other in self.slides()?.into_iter().filter(|o| !ids.contains(&o.id)) {
            if let Some(hit) = gone.iter().find(|g| {
                self.rels_of(&other.part)
                    .map(|r| r.iter().any(|r| r.kind == "slide" && r.target == g.part))
                    .unwrap_or(false)
            }) {
                return Err(format!(
                    "slide {} cannot be removed: slide {} links to it",
                    hit.number, other.number
                ));
            }
        }
        let main = self.main.clone();
        let r = self.r_prefix(&main)?;
        let d = self.doc(&main)?;
        if let Some(l) = d.root.child_mut("custShowLst") {
            // Custom shows made only of removed slides go with them; a mixed one is refused.
            let rids: Vec<&str> = gone.iter().map(|s| s.rid.as_str()).collect();
            for show in l.els() {
                let refs: Vec<&str> = show
                    .find_all("sld")
                    .iter()
                    .filter_map(|e| e.get(&format!("{r}:id")))
                    .collect();
                if refs.iter().any(|x| rids.contains(x)) && !refs.iter().all(|x| rids.contains(x)) {
                    return Err(
                        "a custom slide show mixes kept and removed slides; remove it there first"
                            .into(),
                    );
                }
            }
            l.children.retain(|n| {
                !matches!(n, Node::El(show) if show.find_all("sld").iter().filter_map(|e| e.get(&format!("{r}:id"))).any(|x| rids.contains(&x)))
            });
        }
        let before = self.reachable()?;
        let d = self.doc(&main)?;
        if let Some(list) = d.root.child_mut("sldIdLst") {
            list.children.retain(|n| {
                !matches!(n, Node::El(e) if e.get("id").and_then(|v| v.parse::<u32>().ok()).is_some_and(|id| ids.contains(&id)))
            });
        }
        self.touch(&main);
        for s in gone {
            self.remove_rel(&main, &s.rid)?;
            self.section_remove(s.id)?;
            self.created.remove(&s.part);
        }
        let after = self.reachable()?;
        let mut removed = vec![];
        for p in before.difference(&after) {
            self.remove_part(p)?;
            removed.push(p.clone());
        }
        Ok(removed)
    }

    /// Moves slide `s` to 0-based position `to` (clamped).
    pub fn move_slide(&mut self, s: &SlideInfo, to: usize) -> EResult<()> {
        let main = self.main.clone();
        let d = self.doc(&main)?;
        let list = d
            .root
            .child_mut("sldIdLst")
            .ok_or("the deck has no slides")?;
        let id = s.id.to_string();
        let pos = list
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.get("id") == Some(id.as_str())))
            .ok_or("slide not in sldIdLst")?;
        let node = list.children.remove(pos);
        let idx: Vec<usize> = list
            .children
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::El(_)))
            .map(|(i, _)| i)
            .collect();
        let at = idx.get(to).copied().unwrap_or(list.children.len());
        list.children.insert(at, node);
        self.touch(&main);
        self.section_remove(s.id)?;
        self.section_insert(s.id, to)?;
        Ok(())
    }

    /// Speaker notes of a slide (body placeholder of its notes slide), created from the
    /// notes master when the slide has none.
    pub fn set_notes(&mut self, s: &SlideInfo, paras: &[ParaSpec]) -> EResult<String> {
        self.with_notes_body(s, |tx| set_paragraphs(tx, paras))
    }

    /// [`Self::set_notes`] with the whole text as a notes pane shows it: paragraphs and line
    /// breaks are lines. Only what `text` changes is written; the rest keeps its formats, links
    /// and fields.
    pub fn type_notes(&mut self, s: &SlideInfo, text: &str) -> EResult<String> {
        // Before the text is compared: a character that is left out changes nothing around it.
        let text = super::para_edit::typed_text(text);
        self.with_notes_body(s, |tx| super::notes_edit::write_text(tx, &text))
    }

    /// `write` on the text body of the slide's notes, made when there is none.
    fn with_notes_body(&mut self, s: &SlideInfo, write: impl FnOnce(&mut El)) -> EResult<String> {
        let notes = match self.rel_target(&s.part, "notesSlide")? {
            Some(n) => n,
            None => self.new_notes(&s.part)?,
        };
        let d = self.doc(&notes)?;
        let id = shapes::next_id(&d.root).to_string();
        let tree = shapes::sp_tree_mut(&mut d.root)?;
        let is_body =
            |e: &El| e.local() == "sp" && shapes::placeholder(e).is_some_and(|(t, _)| t == "body");
        // A notes page without a notes placeholder (some converted decks) gets one, as
        // PowerPoint adds it when you first type notes there; it inherits the master's box.
        if !tree.els().any(is_body) {
            tree.children.push(Node::El(notes_ph(
                &id,
                "Notes Placeholder",
                "body",
                Some("1"),
            )));
        }
        let body = tree.els_mut().find(|e| is_body(e)).expect("added above");
        if body.child("txBody").is_none() {
            body.children.push(Node::El(
                El::new("p:txBody")
                    .with_child(El::new("a:bodyPr"))
                    .with_child(El::new("a:lstStyle"))
                    .with_child(El::new("a:p")),
            ));
        }
        write(body.child_mut("txBody").expect("txBody"));
        self.touch(&notes);
        Ok(notes)
    }

    fn new_notes(&mut self, slide_part: &str) -> EResult<String> {
        let main = self.main.clone();
        let master = self
            .rel_target(&main, "notesMaster")?
            .ok_or("this deck has no notes master, so speaker notes cannot be added")?;
        let (_, part) = self.next_part("ppt/notesSlides/notesSlide", ".xml");
        let mut root = empty_slide("p:notes");
        {
            let tree = shapes::sp_tree_mut(&mut root)?;
            tree.children.push(Node::El(notes_ph(
                "2",
                "Slide Image Placeholder 1",
                "sldImg",
                None,
            )));
            tree.children.push(Node::El(notes_ph(
                "3",
                "Notes Placeholder 2",
                "body",
                Some("1"),
            )));
        }
        self.put_new(&part, root);
        self.add_content_type(&part, CT_NOTES)?;
        self.add_rel(&part, "notesMaster", &relative_target(&part, &master))?;
        self.add_rel(&part, "slide", &relative_target(&part, slide_part))?;
        self.add_rel(
            slide_part,
            "notesSlide",
            &relative_target(slide_part, &part),
        )?;
        Ok(part)
    }

    /// PowerPoint 2010 sections (`p14:sectionLst` in the presentation's extLst).
    fn sections_mut(&mut self) -> EResult<Option<&mut El>> {
        let main = self.main.clone();
        let d = self.doc(&main)?;
        let Some(ext) = d.root.child_mut("extLst") else {
            return Ok(None);
        };
        Ok(ext
            .els_mut()
            .filter_map(|e| e.els_mut().find(|c| c.local() == "sectionLst"))
            .next())
    }

    fn section_remove(&mut self, id: u32) -> EResult<()> {
        let sid = id.to_string();
        let main = self.main.clone();
        let mut hit = false;
        if let Some(list) = self.sections_mut()? {
            list.walk_mut(&mut |e| {
                if e.local() == "sldIdLst" {
                    let n = e.children.len();
                    e.children
                        .retain(|c| !matches!(c, Node::El(x) if x.get("id") == Some(sid.as_str())));
                    hit |= n != e.children.len();
                }
            });
        }
        if hit {
            self.touch(&main);
        }
        Ok(())
    }

    /// Puts slide `id` (now at 0-based `pos`) into the section of the slide before it.
    fn section_insert(&mut self, id: u32, pos: usize) -> EResult<()> {
        let order: Vec<u32> = self.slides()?.iter().map(|s| s.id).collect();
        let prev: Option<String> = pos
            .checked_sub(1)
            .and_then(|p| order.get(p))
            .map(|v| v.to_string());
        let main = self.main.clone();
        let Some(list) = self.sections_mut()? else {
            return Ok(());
        };
        let mut sections: Vec<&mut El> =
            list.els_mut().filter(|e| e.local() == "section").collect();
        if sections.is_empty() {
            return Ok(());
        }
        let prefix = sections[0]
            .name
            .split(':')
            .next()
            .unwrap_or("p14")
            .to_string();
        let new = El::new(&format!("{prefix}:sldId")).with_attr("id", &id.to_string());
        let target = prev
            .as_ref()
            .and_then(|p| {
                sections.iter().position(|s| {
                    s.child("sldIdLst")
                        .is_some_and(|l| l.els().any(|e| e.get("id") == Some(p.as_str())))
                })
            })
            .unwrap_or(0);
        let sec = &mut sections[target];
        if sec.child("sldIdLst").is_none() {
            sec.children
                .insert(0, Node::El(El::new(&format!("{prefix}:sldIdLst"))));
        }
        let l = sec.child_mut("sldIdLst").expect("sldIdLst");
        let at = match &prev {
            Some(p) => l
                .children
                .iter()
                .position(|n| matches!(n, Node::El(e) if e.get("id") == Some(p.as_str())))
                .map(|i| i + 1)
                .unwrap_or(0),
            None => 0,
        };
        l.children.insert(at, Node::El(new));
        self.touch(&main);
        Ok(())
    }
}

/// A notes page placeholder of type `ty` (a body placeholder with an empty text body).
fn notes_ph(id: &str, name: &str, ty: &str, idx: Option<&str>) -> El {
    let mut ph = El::new("p:ph").with_attr("type", ty);
    if let Some(i) = idx {
        ph.set("idx", i);
    }
    let mut sp = El::new("p:sp")
        .with_child(
            El::new("p:nvSpPr")
                .with_child(
                    El::new("p:cNvPr")
                        .with_attr("id", id)
                        .with_attr("name", name),
                )
                .with_child(
                    El::new("p:cNvSpPr").with_child(El::new("a:spLocks").with_attr("noGrp", "1")),
                )
                .with_child(El::new("p:nvPr").with_child(ph)),
        )
        .with_child(El::new("p:spPr"));
    if ty == "body" {
        sp.children.push(Node::El(
            El::new("p:txBody")
                .with_child(El::new("a:bodyPr"))
                .with_child(El::new("a:lstStyle"))
                .with_child(El::new("a:p")),
        ));
    }
    sp
}
