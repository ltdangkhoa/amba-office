//! The numbering of lists that new blocks bring (`insert_blocks`, `replace_section`,
//! `replace_body`, header and footer text).
//!
//! - A list that is given its first number gets a `w:num` of its own, with a `w:startOverride` on
//!   the definition its look comes from. It never takes a list the document's paragraphs use. In an
//!   edit without tracked changes a `w:num` that says the same is taken again when only the blocks
//!   this step replaces use it, so repeated edits do not pile up lists. One that was unused before
//!   stays alone: undoing an earlier change can bring its paragraphs back.
//! - An item goes on with the list directly before it (an open one of the new blocks, or the item
//!   the blocks are inserted after) when its number is the next one or it has none.
//! - Lists behind the edit keep their numbers, except those that go on from a list items were added
//!   to. Lists that share a definition count on from each other, so where such a list stands behind
//!   the edit the new one gets a copy of the definition.
//! - A document without a definition of the kind, or without that level, gets the nine levels of
//!   the list buttons ([`super::owner_list`]).
//!
//! What was added is declared in [`NewLists`]; the gate accepts exactly that.

use std::collections::{BTreeMap, BTreeSet};

use crate::docx_layout::numbering::Numbering;
use crate::docx_layout::styles::StyleSheet;
use crate::opc::{insert_ordered, EResult};
use crate::verifier::xml::{El, Node};

use super::apply::list_nums;
use super::build::{BlockSpec, ParaSpec};
use super::list_kinds::{numbering_part, NumberKind};
use super::ops::DocScope;
use super::owner_format::para_fmt;
use super::owner_list::{bullet_abstract, create_part, max_id};
use super::styles::Styles;
use super::{attr, child_val, select, Document, NS_W};
use crate::xlsx::style_table::Theme;

/// Where a list definition the batch added comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NewDefinition {
    /// The nine bullet levels of the list buttons.
    Bullets,
    /// The nine levels 1. a. i. of the list buttons.
    Numbers,
    /// A copy of this `w:abstractNum`, without its links to styles.
    CopyOf(String),
}

/// A `w:num` the batch added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNum {
    /// `w:numId`.
    pub id: String,
    /// The `w:abstractNum` it uses.
    pub abstract_id: String,
    /// The `w:num` whose level overrides (`w:lvl`) it repeats.
    pub like: Option<String>,
    /// Level and first number (`w:startOverride`).
    pub start: Option<(u32, u32)>,
}

/// The numbering a batch added to the document: all that may be new in the numbering part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewLists {
    /// The numbering part (empty: nothing was added).
    pub part: String,
    pub nums: Vec<NewNum>,
    /// New `w:abstractNum` ids and where they come from.
    pub definitions: Vec<(String, NewDefinition)>,
}

/// Whether a paragraph spec is a list item.
pub(super) fn is_item(p: &ParaSpec) -> bool {
    p.start.is_some() || p.level.is_some() || p.list.as_ref().is_some_and(|l| *l != false)
}

/// Whether `specs` bring list items, also in table cells.
fn wanted(specs: &[BlockSpec]) -> bool {
    specs.iter().any(|s| match s {
        BlockSpec::Para(p) => is_item(p),
        BlockSpec::Table(t) => t.table.iter().flatten().any(|c| c.get("blocks").is_some()),
        _ => false,
    })
}

/// A numbered list of the new blocks that can go on.
struct Open {
    /// The definition the look of its items comes from (that of their style or neighbours).
    family: Option<String>,
    level: u32,
    id: String,
}

/// The lists of a document while new blocks are built.
pub(crate) struct Lists {
    /// The numbering part's root with what was added so far, and its name.
    root: El,
    part: Option<String>,
    sheet: StyleSheet,
    /// The counters at the place of the edit.
    counts: Numbering,
    /// Definitions whose lists behind the edit would count on from a new one.
    shared: BTreeSet<String>,
    /// Lists that only the replaced blocks use: they may be taken again. None with tracked changes,
    /// where the deleted paragraphs keep them.
    free: BTreeSet<String>,
    headings: BTreeSet<String>,
    copies: BTreeMap<String, String>,
    /// The numbered item directly above the edit (list id, level), until a block is built.
    above: Option<(String, u32)>,
    open: Vec<Open>,
    /// The document's list ids for bullets and numbers.
    bullet: Option<String>,
    number: Option<String>,
    /// The list ids of AMBA's own definitions.
    own_bullet: Option<String>,
    own_number: Option<String>,
    /// What earlier steps of the batch added, and what this one adds.
    earlier: NewLists,
    added: NewLists,
}

/// The definitions headings are numbered with: no list may count with them.
fn heading_definitions(root: &El, styles: &Styles) -> BTreeSet<String> {
    let heading = |id: &str| styles.heading_level(id).is_some();
    let mut out: BTreeSet<String> = styles
        .list
        .iter()
        .filter(|s| heading(&s.id))
        .filter_map(|s| styles.nums.get(&s.num.as_ref()?.0).cloned())
        .collect();
    for a in root.els().filter(|e| e.local() == "abstractNum") {
        let linked = a
            .els()
            .filter(|l| l.local() == "lvl")
            .any(|l| child_val(l, "pStyle").is_some_and(|s| heading(&s)));
        if linked {
            out.extend(attr(a, "abstractNumId").map(String::from));
        }
    }
    out
}

/// Whether the whole paragraph is deleted as a tracked change.
fn is_deleted(p: &El) -> bool {
    let mark = p.child("pPr").and_then(|x| x.child("rPr"));
    p.local() == "p"
        && mark.is_some_and(|r| r.child("del").is_some() || r.child("moveFrom").is_some())
        && !p
            .els()
            .any(|e| matches!(e.local(), "r" | "ins" | "hyperlink"))
}

/// The list id and level of a paragraph, as the layout counts it: neither a bare section break
/// nor a paragraph whose deletion is tracked counts.
fn num_of(sheet: &mut StyleSheet, p: &El) -> Option<(String, u32)> {
    let bare_section_mark = p.child("pPr").is_some_and(|x| x.child("sectPr").is_some())
        && !p.els().any(|e| e.local() == "r");
    if bare_section_mark || is_deleted(p) {
        return None;
    }
    para_fmt(sheet, p).0.num.filter(|(id, _)| id != "0")
}

/// Whether two elements of the numbering part say the same, but for the id of a definition.
fn same_but_id(a: &El, b: &El) -> bool {
    let attrs = |e: &El| -> Vec<(String, String)> {
        let id = |k: &str| crate::verifier::xml::local(k) == "abstractNumId";
        e.attrs
            .iter()
            .filter(|(k, _)| !id(k))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    a.name == b.name
        && attrs(a) == attrs(b)
        && a.els().count() == b.els().count()
        && a.els().zip(b.els()).all(|(x, y)| same_but_id(x, y))
}

impl Lists {
    /// The lists at body block `at`, where new blocks replace the blocks up to `end`. None when
    /// `specs` bring no list. `earlier` is what the batch added before.
    pub(super) fn at_blocks(
        doc: &mut Document,
        specs: &[BlockSpec],
        at: usize,
        end: usize,
        earlier: &NewLists,
    ) -> EResult<Option<Lists>> {
        if !wanted(specs) {
            return Ok(None);
        }
        let mut lists = Lists::new(doc, earlier)?;
        let uses = if end > at && !doc.tracked_batch {
            uses(doc)?
        } else {
            BTreeMap::new()
        };
        let sheet = &mut lists.sheet;
        let body = doc.body()?;
        let items: Vec<(usize, bool, String, u32)> = select::paragraphs(body)
            .into_iter()
            .filter_map(|(loc, p)| {
                let (id, level) = num_of(sheet, p)?;
                Some((loc.block, loc.path.is_empty(), id, level))
            })
            .collect();
        let blocks: Vec<&El> = body.els().collect();
        let before = blocks[..at.min(blocks.len())]
            .iter()
            .rposition(|b| !is_deleted(b));
        let mut replaced: BTreeMap<String, usize> = BTreeMap::new();
        for id in blocks.iter().take(end).skip(at).flat_map(|b| num_ids(b)) {
            *replaced.entry(id).or_default() += 1;
        }
        lists.free = replaced
            .into_iter()
            .filter(|(id, n)| uses.get(id) == Some(n))
            .map(|(id, _)| id)
            .collect();
        for (_, _, id, level) in items.iter().filter(|x| x.0 < at) {
            lists.counts.next(id, *level);
        }
        let mut seen = BTreeSet::new();
        for (_, _, id, _) in items.iter().filter(|x| x.0 >= end) {
            let Some(def) = lists.definition(id) else {
                continue;
            };
            if !lists.counts.begins_anew(id) && !seen.contains(&def) {
                lists.shared.insert(def.clone());
            }
            seen.insert(def);
        }
        lists.above = items
            .iter()
            .find(|x| Some(x.0) == before && x.1)
            .map(|x| (x.2.clone(), x.3))
            .filter(|(id, level)| lists.shows(id, *level, false));
        let styles = doc.styles()?.clone();
        lists.choose(doc, &styles, items.iter().map(|x| x.2.as_str()))?;
        Ok(Some(lists))
    }

    /// The lists of a header or footer, whose whole content is new.
    pub(super) fn of_story(
        doc: &mut Document,
        specs: &[BlockSpec],
        earlier: &NewLists,
    ) -> EResult<Option<Lists>> {
        if !wanted(specs) {
            return Ok(None);
        }
        let mut lists = Lists::new(doc, earlier)?;
        let styles = doc.styles()?.clone();
        lists.choose(doc, &styles, std::iter::empty())?;
        Ok(Some(lists))
    }

    fn new(doc: &mut Document, earlier: &NewLists) -> EResult<Lists> {
        let part = numbering_part(doc);
        let root = match &part {
            Some(p) => doc.doc(p)?.root.clone(),
            None => El::new("w:numbering").with_attr("xmlns:w", NS_W),
        };
        let sheet = match styles_part(doc)? {
            Some(p) => Some(doc.doc(&p)?.root.clone()),
            None => None,
        };
        Ok(Lists {
            counts: Numbering::new(Some(&root)),
            root,
            part,
            sheet: StyleSheet::new(sheet.as_ref(), Theme::office().into()),
            shared: BTreeSet::new(),
            free: BTreeSet::new(),
            headings: BTreeSet::new(),
            copies: BTreeMap::new(),
            above: None,
            open: vec![],
            bullet: None,
            number: None,
            own_bullet: None,
            own_number: None,
            earlier: earlier.clone(),
            added: NewLists::default(),
        })
    }

    /// The document's own list ids for items whose style has none: the ones most used, never the
    /// numbering of headings.
    fn choose<'a>(
        &mut self,
        doc: &mut Document,
        styles: &Styles,
        used: impl Iterator<Item = &'a str>,
    ) -> EResult<()> {
        self.bullet = list_nums(doc)?.0;
        self.headings = heading_definitions(&self.root, styles);
        let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
        for id in used {
            *uses.entry(id).or_default() += 1;
        }
        self.number = styles
            .nums
            .iter()
            .filter(|(id, def)| !self.headings.contains(*def) && self.shows(id, 0, false))
            .map(|(id, _)| id)
            // The last maximum wins, so the first defined is asked last.
            .rev()
            .max_by_key(|id| uses.get(id.as_str()).copied().unwrap_or(0))
            .cloned();
        Ok(())
    }

    /// Whether items of list `id` show a bullet or a number at `level`. The levels of a definition
    /// that only names a list style (`w:numStyleLink`) are not read: they count as shown.
    fn shows(&self, id: &str, level: u32, bullet: bool) -> bool {
        let Some(l) = self.counts.level(id, level) else {
            let linked = self
                .definition(id)
                .and_then(|d| self.find("abstractNum", "abstractNumId", &d));
            return linked.is_some_and(|d| d.child("numStyleLink").is_some());
        };
        if bullet {
            l.fmt == "bullet" && (l.picture || !l.text.trim().is_empty())
        } else {
            !matches!(l.fmt.as_str(), "bullet" | "none")
                && l.text.contains(&format!("%{}", level + 1))
        }
    }

    fn definition(&self, id: &str) -> Option<String> {
        self.counts.definition(id).map(String::from)
    }

    fn find(&self, local: &str, key: &str, id: &str) -> Option<&El> {
        self.root
            .els()
            .find(|e| e.local() == local && attr(e, key) == Some(id))
    }

    /// What follows is not directly behind the item above the edit (a table begins).
    pub(super) fn apart(&mut self) {
        self.above = None;
    }

    /// Whether a paragraph whose style has list `id` goes on with an open list of the new blocks.
    pub(super) fn follows(&self, id: &str) -> bool {
        let def = self.definition(id);
        def.is_some() && self.open.iter().any(|o| o.family == def)
    }

    /// The list id of a new item. `base` is the list its style or its neighbours have.
    pub(super) fn item(
        &mut self,
        bullet: bool,
        base: Option<String>,
        level: u32,
        start: Option<u32>,
    ) -> EResult<String> {
        if bullet {
            self.open.retain(|o| o.level <= level);
            let base = base.or_else(|| self.bullet.clone());
            return match base.filter(|id| self.shows(id, level, true)) {
                Some(id) => Ok(id),
                None => self.own(true),
            };
        }
        // An item with a list of its own (`List Number 2`) goes on with lists of that kind only.
        let family = base.as_deref().and_then(|id| self.definition(id));
        let fits = |f: &Option<String>| family.is_none() || *f == family;
        self.open.retain(|o| o.level <= level || !fits(&o.family));
        let open = self
            .open
            .iter()
            .filter(|o| fits(&o.family) && self.shows(&o.id, level, false))
            .max_by_key(|o| o.level)
            .map(|o| (o.id.clone(), o.level, o.family.clone()));
        let above = self
            .above
            .clone()
            .filter(|(id, _)| self.shows(id, level, false));
        let above_fits = above
            .as_ref()
            .is_some_and(|(id, _)| fits(&self.definition(id)));
        let kin = open.as_ref().and_then(|o| o.2.clone());

        let id = match start {
            None => match (open, above.filter(|_| above_fits)) {
                (Some(o), _) => o.0,
                (None, Some(a)) => a.0,
                (None, None) => {
                    let like = self.look(base, level)?;
                    let shared = self
                        .definition(&like)
                        .is_some_and(|d| self.shared.contains(&d));
                    if self.counts.waits(&like) {
                        // It has not begun: a list opens here, whatever number that one has.
                        self.begin(&like, level, 1)?
                    } else if shared {
                        // Its number is the one it would have; those behind keep theirs.
                        let n = self.counts.peek(&like, level);
                        let n = n.and_then(|n| u32::try_from(n).ok()).unwrap_or(1);
                        self.begin(&like, level, n)?
                    } else {
                        like
                    }
                }
            },
            Some(n) => {
                let next = |id: &str| self.counts.peek(id, level) == Some(i64::from(n));
                // The next number, or the first of a list inside an item.
                let goes_on = open
                    .as_ref()
                    .filter(|o| next(&o.0) && (n > 1 || o.1 < level))
                    .map(|o| o.0.clone())
                    .or_else(|| {
                        above
                            .as_ref()
                            .filter(|a| next(&a.0) && (n > 1 || (a.1 < level && above_fits)))
                            .map(|a| a.0.clone())
                    });
                match goes_on {
                    Some(id) => id,
                    None => {
                        let parent = above.filter(|a| a.1 < level && above_fits).map(|a| a.0);
                        let like = match open.map(|o| o.0).or(parent) {
                            Some(id) => id,
                            None => self.look(base, level)?,
                        };
                        self.begin(&like, level, n)?
                    }
                }
            }
        };
        let family = family.or(kin).or_else(|| self.definition(&id));
        self.open.retain(|o| o.level != level || o.family != family);
        self.open.push(Open {
            family,
            level,
            id: id.clone(),
        });
        Ok(id)
    }

    /// The list whose look a new one takes: that of the item's style or neighbours, else the
    /// document's, else AMBA's own.
    fn look(&mut self, base: Option<String>, level: u32) -> EResult<String> {
        let list = base
            .or_else(|| self.number.clone())
            .filter(|id| self.shows(id, level, false));
        match list {
            Some(id) => Ok(id),
            None => self.own(false),
        }
    }

    /// Counts a paragraph that was built.
    pub(super) fn count(&mut self, p: &El) {
        self.above = None;
        if let Some((id, level)) = num_of(&mut self.sheet, p) {
            self.counts.next(&id, level);
            self.free.remove(&id);
        }
    }

    fn add(&mut self, num: NewNum) -> String {
        let mut el = El::new("w:num")
            .with_attr("w:numId", &num.id)
            .with_child(El::new("w:abstractNumId").with_attr("w:val", &num.abstract_id));
        let like = num
            .like
            .as_deref()
            .and_then(|id| self.find("num", "numId", id));
        for o in overrides(like, num.start) {
            el.children.push(Node::El(o));
        }
        insert_ordered(&mut self.root, el, &["numIdMacAtCleanup"]);
        self.counts.define(&self.root);
        let id = num.id.clone();
        self.added.nums.push(num);
        id
    }

    fn next_num(&self) -> String {
        (max_id(&self.root, "num", "numId") + 1).to_string()
    }

    /// A definition of the part that says the same as `want` and that no heading uses.
    fn known_definition(&self, want: &El, fits: impl Fn(&str) -> bool) -> Option<String> {
        self.root
            .els()
            .filter(|e| e.local() == "abstractNum" && same_but_id(e, want))
            .filter_map(|e| attr(e, "abstractNumId"))
            .find(|id| !self.headings.contains(*id) && fits(id))
            .map(String::from)
    }

    /// Whether list `id` redefines whole levels.
    fn has_levels(&self, id: &str) -> bool {
        self.find("num", "numId", id).is_some_and(|n| {
            n.els()
                .any(|o| o.local() == "lvlOverride" && o.child("lvl").is_some())
        })
    }

    /// AMBA's own list of the kind; the document may have it from an earlier edit.
    fn own(&mut self, bullet: bool) -> EResult<String> {
        let known = if bullet {
            &self.own_bullet
        } else {
            &self.own_number
        };
        if let Some(id) = known {
            return Ok(id.clone());
        }
        let new = max_id(&self.root, "abstractNum", "abstractNumId") + 1;
        let (el, from) = if bullet {
            (bullet_abstract(new), NewDefinition::Bullets)
        } else {
            (
                NumberKind::Decimal.abstract_num(new),
                NewDefinition::Numbers,
            )
        };
        let known = self.known_definition(&el, |_| true);
        let list = known.as_ref().and_then(|def| {
            let mut nums = self.root.els().filter(|e| e.local() == "num");
            nums.find_map(|e| {
                let id = attr(e, "numId")?;
                let fits = child_val(e, "abstractNumId").as_deref() == Some(def.as_str());
                (fits && !self.has_levels(id)).then(|| id.to_string())
            })
        });
        let id = match list {
            Some(id) => id,
            None => {
                let def = match known {
                    Some(def) => def,
                    None => {
                        insert_ordered(&mut self.root, el, &["num", "numIdMacAtCleanup"]);
                        self.added.definitions.push((new.to_string(), from));
                        new.to_string()
                    }
                };
                let id = self.next_num();
                self.add(NewNum {
                    id,
                    abstract_id: def,
                    like: None,
                    start: None,
                })
            }
        };
        *(if bullet {
            &mut self.own_bullet
        } else {
            &mut self.own_number
        }) = Some(id.clone());
        Ok(id)
    }

    /// A list of its own that looks like list `like` and begins at `n`.
    fn begin(&mut self, like: &str, level: u32, n: u32) -> EResult<String> {
        let mut def = self
            .definition(like)
            .ok_or_else(|| format!("list {like} has no definition"))?;
        if self.shared.contains(&def) {
            def = match self.copies.get(&def) {
                Some(c) => c.clone(),
                None => self.copy(&def)?,
            };
        }
        // The levels list `like` redefines, declared by the list they come from.
        let like = self.has_levels(like).then(|| {
            let mut nums = self.earlier.nums.iter().chain(&self.added.nums);
            let new = nums.find(|x| x.id == like).and_then(|x| x.like.clone());
            new.unwrap_or_else(|| like.to_string())
        });
        if like.is_none() {
            if let Some(id) = self.free_list(&def, level, n) {
                return Ok(id);
            }
        }
        let id = self.next_num();
        Ok(self.add(NewNum {
            id,
            abstract_id: def,
            like,
            start: Some((level, n)),
        }))
    }

    /// A list of definition `def` that begins at `n` and that may be taken again.
    fn free_list(&self, def: &str, level: u32, n: u32) -> Option<String> {
        let want = overrides(None, Some((level, n)));
        self.root
            .els()
            .filter(|e| e.local() == "num")
            .filter(|e| child_val(e, "abstractNumId").as_deref() == Some(def))
            .filter(|e| {
                let own: Vec<&El> = e.els().filter(|o| o.local() != "abstractNumId").collect();
                own.len() == want.len() && own.iter().zip(&want).all(|(a, b)| same_but_id(a, b))
            })
            .filter_map(|e| attr(e, "numId"))
            .find(|id| self.free.contains(*id))
            .map(String::from)
    }

    /// A copy of definition `def` no list behind the edit counts with.
    fn copy(&mut self, def: &str) -> EResult<String> {
        let new = (max_id(&self.root, "abstractNum", "abstractNumId") + 1).to_string();
        let el = self
            .find("abstractNum", "abstractNumId", def)
            .map(|e| definition_copy(e, &new))
            .ok_or_else(|| format!("list definition {def} is missing"))?;
        let known = self.known_definition(&el, |id| id != def && !self.shared.contains(id));
        let id = match known {
            Some(id) => id,
            None => {
                insert_ordered(&mut self.root, el, &["num", "numIdMacAtCleanup"]);
                // A copy of a definition the batch added comes from where that one came from.
                let mut defs = self
                    .earlier
                    .definitions
                    .iter()
                    .chain(&self.added.definitions);
                let from = defs.find(|d| d.0 == def).map(|d| d.1.clone());
                let from = from.unwrap_or_else(|| NewDefinition::CopyOf(def.to_string()));
                self.added.definitions.push((new.clone(), from));
                new
            }
        };
        self.copies.insert(def.to_string(), id.clone());
        Ok(id)
    }

    /// Writes what was added to the numbering part (created when the file has none) and declares it.
    pub(super) fn write(self, doc: &mut Document, scope: &mut DocScope) -> EResult<()> {
        if self.added.nums.is_empty() {
            return Ok(());
        }
        let part = match self.part {
            Some(p) => p,
            None => {
                let p = create_part(doc)?;
                scope.new_parts.insert(p.clone());
                p
            }
        };
        doc.doc(&part)?.root = self.root;
        doc.touch(&part);
        doc.styles = None;
        scope.lists.part = part;
        scope.lists.nums.extend(self.added.nums);
        scope.lists.definitions.extend(self.added.definitions);
        Ok(())
    }
}

/// The level overrides of a new `w:num`: the levels list `like` redefines, and the first number.
pub(crate) fn overrides(like: Option<&El>, start: Option<(u32, u32)>) -> Vec<El> {
    let mut out: BTreeMap<u32, El> = BTreeMap::new();
    for o in like
        .into_iter()
        .flat_map(|n| n.els())
        .filter(|e| e.local() == "lvlOverride")
    {
        let level = attr(o, "ilvl").and_then(|v| v.parse::<u32>().ok());
        if let (Some(level), Some(lvl)) = (level, o.child("lvl")) {
            let el = El::new("w:lvlOverride").with_attr("w:ilvl", &level.to_string());
            out.insert(level, el.with_child(lvl.clone()));
        }
    }
    if let Some((level, n)) = start {
        let el = out
            .entry(level)
            .or_insert_with(|| El::new("w:lvlOverride").with_attr("w:ilvl", &level.to_string()));
        let first = El::new("w:startOverride").with_attr("w:val", &n.to_string());
        el.children.insert(0, Node::El(first));
    }
    out.into_values().collect()
}

/// A copy of the list definition `e` with id `id`: its levels, without its links to styles and
/// the ids that must be unique.
pub(crate) fn definition_copy(e: &El, id: &str) -> El {
    let mut c = e.clone();
    for (k, v) in &mut c.attrs {
        if crate::verifier::xml::local(k) == "abstractNumId" {
            *v = id.to_string();
        }
    }
    let drop = |e: &mut El, names: &[&str]| {
        e.children
            .retain(|n| !matches!(n, Node::El(x) if names.contains(&x.local())));
    };
    drop(&mut c, &["nsid", "tmpl", "name", "styleLink"]);
    for l in c.els_mut().filter(|l| l.local() == "lvl") {
        drop(l, &["pStyle"]);
    }
    c
}

/// Takes the added lists no paragraph uses out again (a later step of the batch removed them).
pub(super) fn drop_unused(doc: &mut Document, scope: &mut DocScope) -> EResult<()> {
    if scope.lists.nums.is_empty() {
        return Ok(());
    }
    let mut parts = vec![doc.main.clone()];
    parts.extend(doc.story_parts()?.into_iter().map(|(_, p)| p));
    let mut used = BTreeSet::new();
    for p in parts {
        if doc.has_part(&p) {
            used.extend(used_nums(&doc.doc(&p)?.root));
        }
    }
    let lists = &mut scope.lists;
    let unused: Vec<String> = lists
        .nums
        .iter()
        .filter(|n| !used.contains(&n.id))
        .map(|n| n.id.clone())
        .collect();
    if unused.is_empty() {
        return Ok(());
    }
    lists.nums.retain(|n| !unused.contains(&n.id));
    let nums = &lists.nums;
    let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut lists.definitions)
        .into_iter()
        .partition(|(id, _)| nums.iter().any(|n| n.abstract_id == *id));
    lists.definitions = kept;
    let root = &mut doc.doc(&lists.part)?.root;
    root.children.retain(|n| {
        let Node::El(e) = n else { return true };
        let id = |key: &str| attr(e, key).unwrap_or_default().to_string();
        match e.local() {
            "num" => !unused.contains(&id("numId")),
            "abstractNum" => !gone.iter().any(|(g, _)| *g == id("abstractNumId")),
            _ => true,
        }
    });
    doc.styles = None;
    Ok(())
}

/// The name of the styles part.
fn styles_part(doc: &mut Document) -> EResult<Option<String>> {
    let main = doc.main.clone();
    let rels = doc.rels_of(&main)?;
    let styles = rels
        .into_iter()
        .find(|r| r.kind == "styles" && !r.external)
        .map(|r| r.target);
    Ok(styles.filter(|p| doc.has_part(p)))
}

/// How many places of the document name each list: paragraphs of all its parts, and styles.
fn uses(doc: &mut Document) -> EResult<BTreeMap<String, usize>> {
    let mut parts = vec![doc.main.clone()];
    parts.extend(doc.story_parts()?.into_iter().map(|(_, p)| p));
    parts.extend(styles_part(doc)?);
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    for p in parts {
        if doc.has_part(&p) {
            for id in num_ids(&doc.doc(&p)?.root) {
                *out.entry(id).or_default() += 1;
            }
        }
    }
    Ok(out)
}

/// The list ids under `root`, one for each place that names one.
fn num_ids(root: &El) -> Vec<String> {
    root.find_all("numId")
        .into_iter()
        .filter_map(|e| attr(e, "val").map(String::from))
        .collect()
}

/// The list ids the paragraphs under `root` name.
pub(crate) fn used_nums(root: &El) -> BTreeSet<String> {
    num_ids(root).into_iter().collect()
}

#[cfg(test)]
#[path = "new_lists_tests.rs"]
mod tests;
