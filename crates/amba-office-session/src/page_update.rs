//! The difference between two layouts of a document, so that a viewer gets the pages that an
//! edit changed instead of the whole layout.

use serde::Serialize;

use crate::page_layout::{FragmentInfo, PageInfo, PageLayout};
use crate::LaidDocument;

/// The new layout of a document for a viewer that holds an older one, from
/// [`Session::document_update`](crate::Session::document_update). Serializes to JSON with a
/// `kind`, `full` or `delta`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum PageUpdate {
    /// The whole layout: the one the viewer holds is not known any more, or the paragraphs do
    /// not stand in the order of the pages.
    Full {
        /// The layout.
        layout: PageLayout,
    },
    /// What changed. [`apply`](PageUpdate::apply) puts it together with the old layout.
    #[serde(rename_all = "camelCase")]
    Delta {
        /// Lists of the layout that did not change and are therefore empty in `layout`:
        /// `headings`, `stories`, `breaks`, `sectionEnds`, `tables`, `storyTables`, `revisions`.
        same: Vec<&'static str>,
        /// The layout this is a difference from, as the viewer named it: its version, or its
        /// [`seen`](PageLayout::seen).
        base_version: String,
        /// The pages that changed, ascending. The others look exactly as before and have the same
        /// text lines.
        changed: Vec<u32>,
        /// Pages that look as before, but whose links lead elsewhere
        /// ([`Session::document_page_with_links`](crate::Session::document_page_with_links)): the
        /// ones among those asked for with links.
        relinked: Vec<u32>,
        /// The changed pages, in that order.
        pages: Vec<PageInfo>,
        /// The paragraphs on the changed pages: the body's, then those of the stories.
        fragments: Vec<FragmentInfo>,
        /// The new layout without `pages`, `fragments` and the lists named in `same`.
        layout: PageLayout,
    },
}

/// The fragments of the body and of the stories by page; `None` when they do not stand in the
/// order of the pages, which a difference could not rebuild.
fn by_page(l: &PageLayout) -> Option<[Vec<Vec<&FragmentInfo>>; 2]> {
    let n = l.page_count as usize;
    let mut groups = [vec![Vec::new(); n], vec![Vec::new(); n]];
    let mut last = (0usize, 0u32);
    for f in &l.fragments {
        let g = usize::from(f.paragraph >= l.story_base);
        if (g, f.page) < last || f.page as usize >= n {
            return None;
        }
        last = (g, f.page);
        groups[g][f.page as usize].push(f);
    }
    Some(groups)
}

/// Empties `new` and names it in `same` when it is equal to `old`.
fn keep<T: PartialEq>(
    same: &mut Vec<&'static str>,
    name: &'static str,
    old: &[T],
    new: &mut Vec<T>,
) {
    if old == new.as_slice() {
        same.push(name);
        new.clear();
    }
}

impl PageUpdate {
    /// The update from `old`, which the viewer holds and calls `asked`, to `new`.
    pub(crate) fn between(old: &LaidDocument, new: &LaidDocument, asked: String) -> PageUpdate {
        PageUpdate::of(
            (&PageLayout::of(old), old),
            (PageLayout::of(new), new),
            asked,
        )
    }

    fn of(
        (old, old_laid): (&PageLayout, &LaidDocument),
        (new, new_laid): (PageLayout, &LaidDocument),
        asked: String,
    ) -> PageUpdate {
        let (Some(before), Some(after)) = (by_page(old), by_page(&new)) else {
            return PageUpdate::Full { layout: new };
        };
        let same_page = |i: usize| {
            i < old.page_count as usize
                && old.pages[i] == new.pages[i]
                && old_laid.doc.pages[i].list == new_laid.doc.pages[i].list
                && old_laid.lines.same(&new_laid.lines, i)
                && before[0][i] == after[0][i]
                && before[1][i] == after[1][i]
        };
        let changed: Vec<u32> = (0..new.page_count)
            .filter(|&i| !same_page(i as usize))
            .collect();
        let pages = changed
            .iter()
            .map(|&i| new.pages[i as usize].clone())
            .collect();
        let mut fragments = Vec::new();
        for group in &after {
            for &i in &changed {
                fragments.extend(group[i as usize].iter().map(|f| (*f).clone()));
            }
        }
        let relinked = new_laid.links.carry_over(new_laid, old_laid, &changed);
        let mut layout = new;
        layout.pages = Vec::new();
        layout.fragments = Vec::new();
        let mut same = Vec::new();
        keep(&mut same, "headings", &old.headings, &mut layout.headings);
        keep(&mut same, "stories", &old.stories, &mut layout.stories);
        keep(&mut same, "breaks", &old.breaks, &mut layout.breaks);
        keep(
            &mut same,
            "sectionEnds",
            &old.section_ends,
            &mut layout.section_ends,
        );
        keep(&mut same, "tables", &old.tables, &mut layout.tables);
        keep(
            &mut same,
            "storyTables",
            &old.story_tables,
            &mut layout.story_tables,
        );
        keep(
            &mut same,
            "revisions",
            &old.revisions,
            &mut layout.revisions,
        );
        PageUpdate::Delta {
            same,
            base_version: asked,
            changed,
            relinked,
            pages,
            fragments,
            layout,
        }
    }

    /// The new layout: `old`, which this is an update of, with the changes in place.
    pub fn apply(&self, old: &PageLayout) -> PageLayout {
        let (same, changed, pages, fragments, layout) = match self {
            PageUpdate::Full { layout } => return layout.clone(),
            PageUpdate::Delta {
                same,
                changed,
                pages,
                fragments,
                layout,
                ..
            } => (same, changed, pages, fragments, layout),
        };
        let n = layout.page_count;
        let mut out = layout.clone();
        for name in same {
            match *name {
                "headings" => out.headings = old.headings.clone(),
                "stories" => out.stories = old.stories.clone(),
                "breaks" => out.breaks = old.breaks.clone(),
                "sectionEnds" => out.section_ends = old.section_ends.clone(),
                "tables" => out.tables = old.tables.clone(),
                "storyTables" => out.story_tables = old.story_tables.clone(),
                "revisions" => out.revisions = old.revisions.clone(),
                _ => {}
            }
        }
        let mut new_pages = pages.iter();
        out.pages = (0..n)
            .map(|i| match changed.binary_search(&i) {
                Ok(_) => new_pages
                    .next()
                    .cloned()
                    .unwrap_or_else(|| old.pages[i as usize].clone()),
                Err(_) => old.pages[i as usize].clone(),
            })
            .collect();
        let kept = old
            .fragments
            .iter()
            .filter(|f| f.page < n && changed.binary_search(&f.page).is_err());
        let mut all: Vec<FragmentInfo> = kept.chain(fragments).cloned().collect();
        // Stable: the fragments of a page keep their order, and a page is kept or changed.
        all.sort_by_key(|f| (f.paragraph >= layout.story_base, f.page));
        out.fragments = all;
        out
    }
}
