//! Find in a sheet, a page at a time and cancellable. The engine's fast find ([`ViewFinder`]:
//! shared strings matched once, row blocks on worker threads, the cancel token checked within
//! milliseconds) searches the workbook the grid shows, so the file is not read a second time.
//!
//! A cell matches on its shown text (number formats in the viewer's locale) or on `=` and its
//! formula, in one scan ([`LookIn::Both`]), row-major, each cell once, case-insensitively.
//!
//! - Every page names its search; [`Finds::cancel`] trips that search's token, so a new query or
//!   a closed find bar stops the running search and the pages after it.
//! - Delimited files, and a file or sheet the fast find refuses, get the full scan ([`scan`]),
//!   answered as one page.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use amba_office::numfmt::Locale;
use amba_office::preview::{
    Cancel, Error as PreviewError, FindOptions, FindPage, Limits, LookIn, ViewFinder,
};
use amba_office::xlsx::paint::paint_cell;

use crate::reads::go_on;
use crate::sheet::{kind_of, unreadable, Kind};
use crate::view_cache::ViewCache;
use crate::{SessionError, SheetRef};

/// Searches whose cancel tokens are remembered (a cancel may arrive before its first page).
const KEPT_SEARCHES: usize = 16;

/// A question to [`Session::find`](crate::Session::find).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct FindAsk<'a> {
    /// The text to find, in any case. Spaces around it are ignored.
    pub query: &'a str,
    /// How numbers and dates are shown.
    pub locale: Locale,
    /// The first cell to look at: row and column, from 0.
    pub from: (u32, u32),
    /// At most this many cells, then [`FindMatches::next`]. `None` answers the whole sheet at
    /// once.
    pub limit: Option<usize>,
    /// The name of the search, for [`Session::cancel_find`](crate::Session::cancel_find).
    pub search_id: Option<&'a str>,
}

impl<'a> FindAsk<'a> {
    /// All cells with `query`, from the start of the sheet.
    pub fn new(query: &'a str, locale: Locale) -> FindAsk<'a> {
        FindAsk {
            query,
            locale,
            from: (0, 0),
            limit: None,
            search_id: None,
        }
    }

    /// One page: at most `limit` cells from the cell `from` on.
    pub fn page(mut self, from: (u32, u32), limit: usize) -> Self {
        self.from = from;
        self.limit = Some(limit);
        self
    }

    /// As part of the search `id`, which can be cancelled.
    pub fn in_search(mut self, id: &'a str) -> Self {
        self.search_id = Some(id);
        self
    }
}

/// The matches of a [`FindAsk`]. Serializes to the JSON that `amba-office-render` reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FindMatches {
    /// `[row, col, row, col, …]`, from 0, row by row.
    pub cells: Vec<u32>,
    /// The next match after the page (`[row, col]`): ask from there for the next page.
    pub next: Option<[u32; 2]>,
    /// More cells matched than [`Limits::find_matches`](crate::Limits::find_matches).
    pub truncated: bool,
}

/// A page of `(row, col)` matches and the next match after it.
type Page = (Vec<(u32, u32)>, Option<(u32, u32)>);

/// The kept finder and the searches' tokens.
#[derive(Default)]
pub(crate) struct Finds {
    finder: Mutex<ViewFinder>,
    searches: Mutex<Vec<(String, Cancel)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Finds {
    /// The token of search `id`, made now when new.
    fn token(&self, id: &str) -> Cancel {
        let mut list = lock(&self.searches);
        if let Some((_, c)) = list.iter().find(|(i, _)| i == id) {
            return c.clone();
        }
        let c = Cancel::new();
        list.insert(0, (id.to_string(), c.clone()));
        list.truncate(KEPT_SEARCHES);
        c
    }

    pub(crate) fn cancel(&self, id: &str, release: bool) {
        if !id.is_empty() {
            self.token(id).cancel();
        }
        if release {
            *lock(&self.finder) = ViewFinder::default();
        }
    }

    /// The token that ends the search `ask` belongs to.
    pub(crate) fn token_of(&self, ask: &FindAsk<'_>) -> Cancel {
        ask.search_id.map_or_else(Cancel::new, |id| self.token(id))
    }

    /// The answer to `ask`, with at most `max` cells. `limits` has the search's token.
    pub(crate) fn find(
        &self,
        views: &ViewCache,
        path: &Path,
        sheet: SheetRef<'_>,
        ask: &FindAsk<'_>,
        max: usize,
        limits: &Limits,
    ) -> Result<FindMatches, SessionError> {
        let kind = kind_of(path, "Find is")?;
        let limit = ask.limit.unwrap_or(max).min(max);
        let query = ask.query.trim();
        let fast = if query.is_empty() || limit == 0 || kind == Kind::Csv {
            None
        } else {
            self.fast_page(
                views,
                path,
                sheet,
                &FindAsk { query, ..*ask },
                limit,
                limits,
            )?
        };
        Ok(match fast {
            Some((cells, next)) => FindMatches {
                cells: flat(cells),
                // Asked for the whole sheet, a next match means that not all of it is listed.
                truncated: ask.limit.is_none() && next.is_some(),
                next: ask.limit.and(next).map(|(r, c)| [r, c]),
            },
            None => {
                let (cells, truncated) = scan(views, path, kind, sheet, query, ask.locale, max)?;
                FindMatches {
                    cells: flat(cells.into_iter().filter(|&c| c >= ask.from)),
                    next: None,
                    truncated,
                }
            }
        })
    }

    /// The fast find's page; `Ok(None)` when it cannot search this file or sheet.
    fn fast_page(
        &self,
        views: &ViewCache,
        path: &Path,
        sheet: SheetRef<'_>,
        ask: &FindAsk<'_>,
        limit: usize,
        limits: &Limits,
    ) -> Result<Option<Page>, SessionError> {
        // A search that was given up is not one the fast find cannot do.
        let refused = || go_on().map(|()| None);
        let Ok(wb) = views.get(path) else {
            return refused();
        };
        let Ok(index) = sheet.index_in(&wb) else {
            return refused();
        };
        let (Ok(sheet), Ok(table)) = (wb.sheet_at(index), wb.style_table(ask.locale)) else {
            return refused();
        };
        let mut finder = lock(&self.finder);
        go_on()?;
        let opts = FindOptions::default().with_look_in(LookIn::Both);
        match finder.sheet_find_page(&sheet, &table, ask.query, opts, ask.from, limit, limits) {
            Ok(FindPage { cells, next, .. }) => Ok(Some((cells, next))),
            Err(PreviewError::Cancelled) => Err(SessionError::Cancelled),
            Err(_) => refused(),
        }
    }
}

fn flat(cells: impl IntoIterator<Item = (u32, u32)>) -> Vec<u32> {
    cells.into_iter().flat_map(|(r, c)| [r, c]).collect()
}

struct Matches {
    query: String,
    cells: Vec<(u32, u32)>,
    truncated: bool,
    max: usize,
}

impl Matches {
    fn new(query: &str, max: usize) -> Self {
        Self {
            query: query.trim().to_lowercase(),
            cells: Vec::new(),
            truncated: false,
            max,
        }
    }

    /// Records (row, col) when one of `texts` contains the query; false once full.
    fn test<'a>(&mut self, row: u32, col: u32, texts: impl IntoIterator<Item = &'a str>) -> bool {
        if texts
            .into_iter()
            .any(|t| t.to_lowercase().contains(&self.query))
        {
            if self.cells.len() >= self.max {
                self.truncated = true;
                return false;
            }
            self.cells.push((row, col));
        }
        true
    }
}

/// The full scan: every match of the sheet, at most `max`, and whether there were more.
fn scan(
    views: &ViewCache,
    path: &Path,
    kind: Kind,
    sheet: SheetRef<'_>,
    query: &str,
    locale: Locale,
    max: usize,
) -> Result<(Vec<(u32, u32)>, bool), SessionError> {
    let mut m = Matches::new(query, max);
    if m.query.is_empty() {
        return Ok((m.cells, false));
    }
    if kind == Kind::Csv {
        let view = views.get_csv(path)?;
        'rows: for (row, rec) in view.rows(0..u32::MAX) {
            if row.is_multiple_of(1024) {
                go_on()?;
            }
            for (col, text) in rec.iter().enumerate() {
                if !text.is_empty() && !m.test(row, col as u32, [text.as_str()]) {
                    break 'rows;
                }
            }
        }
        return Ok((m.cells, m.truncated));
    }
    let wb = views.get(path)?;
    let sheet = wb.sheet_at(sheet.index_in(&wb)?).map_err(unreadable)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    for (n, cell) in sheet.cells_in(0..u32::MAX, 0..u32::MAX).enumerate() {
        if n.is_multiple_of(1024) {
            go_on()?;
        }
        if cell.value.is_empty() && cell.formula.is_none() {
            continue;
        }
        let painted = paint_cell(&table, &sheet, &cell);
        let text = painted.formatted.as_ref().map_or("", |f| f.text.as_str());
        let formula = cell.formula.as_deref().map(|f| {
            if f.starts_with('=') {
                f.to_string()
            } else {
                format!("={f}")
            }
        });
        let texts = std::iter::once(text).chain(formula.as_deref());
        if !m.test(cell.row, cell.col, texts) {
            break;
        }
    }
    Ok((m.cells, m.truncated))
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
