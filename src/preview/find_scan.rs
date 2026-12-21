//! The search behind [`Document::sheet_find`](super::Document::sheet_find) and
//! [`Document::workbook_find`](super::Document::workbook_find) (epic X5, P3): the same shown
//! text and the same matches as painting every cell, found faster.
//!
//! - Text from the shared strings table is matched once per string (a bitset of the strings
//!   that match, lowercased once per workbook and kept), not once per cell.
//! - A number in `General` is skipped when the query has a character `General` never shows;
//!   other numbers are formatted once per (style, value) per worker.
//! - Cells a conditional format covers are painted as before (a rule may change the format
//!   or hide the value).
//! - The rows are cut into blocks that worker threads take in turn
//!   ([`std::thread::scope`]); the matches are put back in row-major order and the search
//!   stops early once the first blocks hold enough. Each worker opens the caller's guard
//!   scope, so the deadline and the cancel token stop it within a block.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use super::{guard, Error, FindOptions};
use crate::numfmt::{FormatOptions, NumFormat, Value};
use crate::xlsx::paint::{format_value, paint_cell, text_room_to};
use crate::xlsx::replace::{fold, LookIn};
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{text_width_px, CellValue, ScanCell, SharedStrings, TileCell, ViewSheet};

/// Cells a block holds, about.
const BLOCK_CELLS: u64 = 8_192;
/// Below this many cells one thread searches.
const PARALLEL_CELLS: usize = 32_768;
/// Most worker threads.
pub(super) const MAX_THREADS: usize = 8;
/// Formatted numbers a worker remembers.
const NUM_CACHE: usize = 1 << 16;

/// A match: (row, column).
pub(super) type Hit = (u32, u32);

/// The lowercase of each shared string, for case-insensitive find; built once per workbook.
pub(super) struct LowerStrings {
    text: String,
    ends: Vec<u32>,
}

impl LowerStrings {
    pub(super) fn of(sst: &SharedStrings, threads: usize) -> LowerStrings {
        let n = sst.len();
        let parts = chunks(n, threads);
        let built: Vec<(String, Vec<u32>)> = run_chunks(&parts, |r| {
            let mut text = String::new();
            let mut ends = Vec::with_capacity(r.len());
            for i in r {
                text.push_str(&sst.get(i).unwrap_or("").to_lowercase());
                ends.push(text.len() as u32);
            }
            (text, ends)
        });
        let mut out = LowerStrings {
            text: String::with_capacity(built.iter().map(|b| b.0.len()).sum()),
            ends: Vec::with_capacity(n),
        };
        for (text, ends) in built {
            let base = out.text.len() as u32;
            out.text.push_str(&text);
            out.ends.extend(ends.into_iter().map(|e| e + base));
        }
        out
    }

    fn get(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        self.text.get(start..self.ends[i] as usize).unwrap_or("")
    }

    /// Heap bytes held.
    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.text.capacity() + self.ends.capacity() * 4
    }
}

/// The query, folded as the options ask, and how to test a cell's text against it.
pub(super) struct Matcher {
    query: String,
    case_sensitive: bool,
    whole_cell: bool,
    /// Fold each character to its single-character lowercase ([`fold`]), as replace does,
    /// instead of the Unicode lowercase of the whole text.
    per_char: bool,
    ascii_query: bool,
    /// The query could appear in a number `General` shows.
    general: bool,
}

impl Matcher {
    pub(super) fn new(query: &str, opts: FindOptions, decimal: char) -> Matcher {
        let per_char = opts.for_replace;
        let query = if opts.case_sensitive {
            query.to_string()
        } else if per_char {
            query.chars().map(fold).collect()
        } else {
            query.to_lowercase()
        };
        let general = query
            .chars()
            .all(|c| c.is_ascii_digit() || "-+Ee#.,".contains(c) || c == decimal);
        Matcher {
            ascii_query: query.is_ascii(),
            query,
            case_sensitive: opts.case_sensitive,
            whole_cell: opts.whole_cell,
            per_char,
            general,
        }
    }

    /// `folded` (already folded) matches.
    fn folded(&self, folded: &str) -> bool {
        if self.whole_cell {
            folded == self.query
        } else {
            folded.contains(self.query.as_str())
        }
    }

    /// The text `shown` matches; `buf` is scratch space.
    pub(super) fn hit(&self, shown: &str, buf: &mut String) -> bool {
        if self.case_sensitive {
            return self.folded(shown);
        }
        if shown.is_ascii() {
            // The lowercase of ASCII text is ASCII (both foldings): it holds no other query.
            if !self.ascii_query {
                return false;
            }
            buf.clear();
            buf.push_str(shown);
            buf.make_ascii_lowercase();
            return self.folded(buf);
        }
        if self.per_char {
            buf.clear();
            buf.extend(shown.chars().map(fold));
            return self.folded(buf);
        }
        self.folded(&shown.to_lowercase())
    }
}

/// One bit per shared string: the string matches.
pub(super) fn string_hits(
    sst: &SharedStrings,
    lower: Option<&LowerStrings>,
    m: &Matcher,
    threads: usize,
) -> Vec<u64> {
    let words = sst.len().div_ceil(64);
    let parts = chunks(words, threads);
    let built: Vec<Vec<u64>> = run_chunks(&parts, |r| {
        let mut buf = String::new();
        r.map(|w| {
            let mut bits = 0u64;
            for b in 0..64 {
                let i = w * 64 + b;
                if i >= sst.len() {
                    break;
                }
                let hit = match lower {
                    Some(l) => m.folded(l.get(i)),
                    None => m.hit(sst.get(i).unwrap_or(""), &mut buf),
                };
                bits |= u64::from(hit) << b;
            }
            bits
        })
        .collect()
    });
    built.concat()
}

/// What the search knows per cell style.
#[derive(Clone, Copy)]
struct StyleInfo {
    general: bool,
    text_as_is: bool,
}

/// Bit `i` of a [`string_hits`] bitset.
fn bit(bits: &[u64], i: u32) -> bool {
    bits.get(i as usize / 64)
        .is_some_and(|b| b >> (i % 64) & 1 == 1)
}

/// Everything a worker reads.
pub(super) struct Search<'a> {
    pub view: &'a ViewSheet,
    pub table: &'a StyleTable,
    pub matcher: &'a Matcher,
    /// [`string_hits`] of the sheet's shared strings; `None`: match each cell's text.
    pub strings: Option<&'a [u64]>,
    pub threads: usize,
    /// [`FindOptions::look_in`].
    pub look_in: LookIn,
    /// [`FindOptions::for_replace`].
    pub for_replace: bool,
}

struct Ctx<'a> {
    s: &'a Search<'a>,
    infos: Vec<StyleInfo>,
    opts: FormatOptions,
    has_cf: bool,
    /// Last column of the merged range each merge's first cell starts (first merge wins).
    merges: HashMap<(u32, u32), u32>,
}

/// A worker's scratch space.
#[derive(Default)]
struct Worker {
    buf: String,
    /// (style, number bits) → (formatted text, its width in pixels once measured), for
    /// formats other than `General`.
    nums: HashMap<(u32, u64), (String, OnceCell<f64>)>,
    /// Width in pixels of each ASCII character, per style (NaN: not measured yet).
    widths: HashMap<u32, Box<[f64; 128]>>,
    /// The text of the number being tested.
    num: String,
    /// `=` and the formula of the cell being tested.
    formula: String,
    /// (style, number bits) → the text the cell editor shows ([`FindOptions::for_replace`]
    /// with [`LookIn::Formulas`]).
    edits: HashMap<(u32, u64), String>,
}

impl Ctx<'_> {
    fn new<'a>(s: &'a Search<'a>) -> Ctx<'a> {
        let infos = (0..s.table.styles.len())
            .map(|i| {
                let f = s.table.num_format(i as u32);
                StyleInfo {
                    general: f.is_general(),
                    text_as_is: f.shows_text_as_is(),
                }
            })
            .collect();
        let mut merges = HashMap::new();
        for m in s.view.merges() {
            merges
                .entry((m.first_row, m.first_col))
                .or_insert(m.last_col);
        }
        Ctx {
            s,
            infos,
            opts: s.table.format_options(),
            has_cf: !s.view.conditional_formats().is_empty(),
            merges,
        }
    }

    fn room(&self, c: &ScanCell<'_>) -> Option<f64> {
        let last = self.merges.get(&(c.row, c.col)).copied().unwrap_or(c.col);
        text_room_to(self.s.table, self.s.view, c.style, c.col, last)
    }

    /// The text a painted cell shows when no conditional format covers it.
    fn own_text(&self, c: &ScanCell<'_>) -> String {
        let table = self.s.table;
        let font = &table.style(c.style).font;
        let room = OnceCell::new();
        let fits = |s: &str| match *room.get_or_init(|| self.room(c)) {
            Some(px) => text_width_px(s, font) <= px,
            None => true,
        };
        table
            .format_cell_fit(c.style, format_value(c.value), &fits)
            .text
    }

    /// Whether `c` matches, as [`FindOptions`] asks: with values, the same answer as painting
    /// it and testing the shown text.
    fn hit(&self, w: &mut Worker, c: &ScanCell<'_>) -> bool {
        let s = self.s;
        if c.has_formula() {
            match s.look_in {
                LookIn::Formulas => return self.formula_hit(w, c),
                LookIn::Values if s.for_replace => return false,
                LookIn::Values => {}
                // Refused with `for_replace` before the search starts. The shown text first:
                // it needs no formula text when it matches.
                LookIn::Both => return self.shown_hit(w, c) || self.formula_hit(w, c),
            }
        }
        if !s.for_replace {
            return self.shown_hit(w, c);
        }
        // The stored input, as replace reads it.
        let m = s.matcher;
        match c.value {
            CellValue::Empty | CellValue::Error(_) => false,
            CellValue::Bool(b) => m.hit(if b { "TRUE" } else { "FALSE" }, &mut w.buf),
            CellValue::Text(t) => match (s.strings, c.sst) {
                (Some(bits), Some(i)) => bit(bits, i),
                _ => m.hit(t, &mut w.buf),
            },
            CellValue::Number(n) if s.look_in == LookIn::Formulas => {
                let Worker { buf, edits, .. } = w;
                let key = (c.style, n.to_bits());
                if !edits.contains_key(&key) {
                    let text = s
                        .table
                        .edit_text(c.style, n)
                        .unwrap_or_else(|| format!("{n}"));
                    if edits.len() >= NUM_CACHE {
                        edits.clear();
                    }
                    edits.insert(key, text);
                }
                m.hit(&edits[&key], buf)
            }
            CellValue::Number(_) => self.shown_hit(w, c),
        }
    }

    /// A formula cell matches on `=` and its formula.
    fn formula_hit(&self, w: &mut Worker, c: &ScanCell<'_>) -> bool {
        let Some(f) = self.s.view.scan_formula(c) else {
            return false;
        };
        let Worker { buf, formula, .. } = w;
        formula.clear();
        formula.push('=');
        formula.push_str(&f);
        self.s.matcher.hit(formula, buf)
    }

    /// Whether the text `c` shows matches: the same answer as painting it and testing it.
    fn shown_hit(&self, w: &mut Worker, c: &ScanCell<'_>) -> bool {
        let m = self.s.matcher;
        if c.value == CellValue::Empty {
            return false;
        }
        if self.has_cf
            && self
                .s
                .view
                .conditional_formats()
                .iter()
                .any(|f| f.contains(c.row + 1, c.col + 1))
        {
            let cell = TileCell {
                row: c.row,
                col: c.col,
                style: c.style,
                value: c.value,
                formula: None,
            };
            return paint_cell(self.s.table, self.s.view, &cell)
                .formatted
                .is_some_and(|f| m.hit(&f.text, &mut w.buf));
        }
        let Some(info) = self.infos.get(c.style as usize).or(self.infos.first()) else {
            return m.hit(&self.own_text(c), &mut w.buf);
        };
        match c.value {
            CellValue::Empty => false,
            CellValue::Bool(b) => m.hit(if b { "TRUE" } else { "FALSE" }, &mut w.buf),
            CellValue::Error(e) => m.hit(e, &mut w.buf),
            CellValue::Text(t) if info.text_as_is => match (self.s.strings, c.sst) {
                (Some(bits), Some(i)) => bit(bits, i),
                _ => m.hit(t, &mut w.buf),
            },
            CellValue::Text(_) => m.hit(&self.own_text(c), &mut w.buf),
            CellValue::Number(n) if !n.is_finite() => m.hit(&self.own_text(c), &mut w.buf),
            CellValue::Number(_) if info.general && !m.general => false,
            CellValue::Number(n) => {
                let general = info.general;
                let Worker {
                    buf,
                    nums,
                    widths,
                    num,
                    ..
                } = w;
                let fresh = OnceCell::new();
                let (text, width) = if general {
                    num.clear();
                    NumFormat::general_text_into(n, &self.opts, num);
                    (&*num, &fresh)
                } else {
                    let key = (c.style, n.to_bits());
                    if !nums.contains_key(&key) {
                        let text = self
                            .s
                            .table
                            .num_format(c.style)
                            .format(Value::Number(n), &self.opts)
                            .text;
                        if nums.len() >= NUM_CACHE {
                            nums.clear();
                        }
                        nums.insert(key, (text, OnceCell::new()));
                    }
                    let (text, width) = &nums[&key];
                    (text, width)
                };
                let fits = match self.room(c) {
                    None => true,
                    Some(px) => *width.get_or_init(|| self.width(widths, c.style, text)) <= px,
                };
                if fits {
                    m.hit(text, buf)
                } else {
                    m.hit(&self.own_text(c), buf)
                }
            }
        }
    }

    /// [`text_width_px`] of `text` in the font of style `style`: the sum of each character's
    /// width, which a worker keeps per style for ASCII characters.
    fn width(&self, widths: &mut HashMap<u32, Box<[f64; 128]>>, style: u32, text: &str) -> f64 {
        let font = &self.s.table.style(style).font;
        if !text.is_ascii() {
            return text_width_px(text, font);
        }
        let table = widths
            .entry(style)
            .or_insert_with(|| Box::new([f64::NAN; 128]));
        text.bytes()
            .map(|b| {
                let w = &mut table[usize::from(b)];
                if w.is_nan() {
                    let mut one = [0u8; 4];
                    *w = text_width_px(char::from(b).encode_utf8(&mut one), font);
                }
                *w
            })
            .sum()
    }

    /// Up to `cap` matches in `rows` from cell `from` on (row-major).
    fn sheet_block(
        &self,
        w: &mut Worker,
        rows: Range<u32>,
        from: Hit,
        cap: usize,
    ) -> Result<Vec<Hit>, Error> {
        let mut out = Vec::new();
        for (i, c) in self.s.view.scan_values(rows, 0..u32::MAX).enumerate() {
            if guard::expired_every(i, 1024) {
                return Err(Error::Timeout);
            }
            if (c.row, c.col) < from {
                continue;
            }
            if self.hit(w, &c) {
                out.push((c.row, c.col));
                if out.len() >= cap {
                    break;
                }
            }
        }
        Ok(out)
    }
}

/// What [`run`] searches: rows of cells cut into blocks, each searched by a worker.
pub(super) trait Source: Sync {
    /// A worker's scratch space.
    type Worker: Default;
    /// The first and last row holding cells, if any.
    fn span(&self) -> Option<(u32, u32)>;
    /// Cells held (about), to size the blocks and decide on threads.
    fn cells(&self) -> usize;
    /// Up to `cap` matches in `rows` from cell `from` on (row-major).
    fn block(
        &self,
        w: &mut Self::Worker,
        rows: Range<u32>,
        from: Hit,
        cap: usize,
    ) -> Result<Vec<Hit>, Error>;
}

impl Source for Ctx<'_> {
    type Worker = Worker;

    fn span(&self) -> Option<(u32, u32)> {
        self.s.view.cell_rows()
    }

    fn cells(&self) -> usize {
        self.s.view.held_cell_count()
    }

    fn block(
        &self,
        w: &mut Worker,
        rows: Range<u32>,
        from: Hit,
        cap: usize,
    ) -> Result<Vec<Hit>, Error> {
        self.sheet_block(w, rows, from, cap)
    }
}

/// The first `limit` matches from cell `from` on, row-major, and the next match after them
/// (where a later page starts), if any.
pub(super) fn search(
    s: &Search<'_>,
    from: Hit,
    limit: usize,
) -> Result<(Vec<Hit>, Option<Hit>), Error> {
    run(&Ctx::new(s), s.threads, from, limit)
}

/// [`search`] over any [`Source`]: the first `limit` matches from `from` on and the next one.
pub(super) fn run<S: Source>(
    src: &S,
    threads: usize,
    from: Hit,
    limit: usize,
) -> Result<(Vec<Hit>, Option<Hit>), Error> {
    let want = limit.saturating_add(1);
    let blocks = blocks(src, from.0);
    let threads = if src.cells() < PARALLEL_CELLS {
        1
    } else {
        threads.clamp(1, MAX_THREADS).min(blocks.len().max(1))
    };
    let mut hits: Vec<Hit> = Vec::new();
    if threads == 1 {
        let mut w = S::Worker::default();
        for rows in blocks {
            let got = src.block(&mut w, rows, from, want - hits.len())?;
            hits.extend(got);
            if hits.len() >= want {
                break;
            }
        }
    } else {
        hits = parallel(src, &blocks, from, want, threads)?;
    }
    let next = (hits.len() > limit).then(|| hits[limit]);
    hits.truncate(limit);
    Ok((hits, next))
}

/// [`search`] over `blocks` on `threads` workers; the first `want` matches in order.
fn parallel<S: Source>(
    ctx: &S,
    blocks: &[Range<u32>],
    from: Hit,
    want: usize,
    threads: usize,
) -> Result<Vec<Hit>, Error> {
    let scope = guard::current();
    let next = AtomicUsize::new(0);
    // No block past this one is needed: the blocks up to it hold `want` matches.
    let stop_at = AtomicUsize::new(usize::MAX);
    let failed = AtomicBool::new(false);
    let found: Mutex<Vec<Option<Vec<Hit>>>> = Mutex::new(vec![None; blocks.len()]);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let _guard = scope
                    .clone()
                    .map(|(d, c, depth)| guard::Scope::enter(d, c, depth));
                let mut w = S::Worker::default();
                loop {
                    let b = next.fetch_add(1, Ordering::Relaxed);
                    if b >= blocks.len()
                        || b > stop_at.load(Ordering::Relaxed)
                        || failed.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    match ctx.block(&mut w, blocks[b].clone(), from, want) {
                        Err(_) => {
                            failed.store(true, Ordering::Relaxed);
                            break;
                        }
                        Ok(got) => {
                            let mut found = found.lock().unwrap_or_else(|e| e.into_inner());
                            found[b] = Some(got);
                            let mut total = 0;
                            for (i, f) in found.iter().enumerate() {
                                let Some(f) = f else { break };
                                total += f.len();
                                if total >= want {
                                    stop_at.fetch_min(i, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    if failed.load(Ordering::Relaxed) || guard::expired() {
        return Err(Error::Timeout);
    }
    let found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    let mut hits = Vec::new();
    for f in found {
        // Blocks past the stop are not searched: the ones before them are enough.
        let Some(f) = f else { break };
        hits.extend(f);
        if hits.len() >= want {
            break;
        }
    }
    hits.truncate(want);
    Ok(hits)
}

/// Row ranges from row `from` to the sheet's last cell, about [`BLOCK_CELLS`] cells each.
fn blocks<S: Source>(src: &S, from: u32) -> Vec<Range<u32>> {
    let Some((first, last)) = src.span() else {
        return Vec::new();
    };
    let first = first.max(from);
    if first > last {
        return Vec::new();
    }
    let span = u64::from(last - first) + 1;
    let cells = src.cells().max(1) as u64;
    let per = (BLOCK_CELLS * span / cells).clamp(1, u64::from(u32::MAX)) as u32;
    let mut out = Vec::new();
    let mut r = first;
    loop {
        let end = r.saturating_add(per);
        if end > last {
            out.push(r..last.saturating_add(1));
            break;
        }
        out.push(r..end);
        r = end;
    }
    out
}

/// Worker threads to use: the machine's cores up to [`MAX_THREADS`]; one on wasm.
pub(super) fn default_threads() -> usize {
    if cfg!(target_arch = "wasm32") {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_THREADS)
}

/// `0..n` cut into about `parts` ranges.
fn chunks(n: usize, parts: usize) -> Vec<Range<usize>> {
    let parts = parts.max(1);
    let per = n.div_ceil(parts).max(1);
    (0..n).step_by(per).map(|s| s..(s + per).min(n)).collect()
}

/// `f` over each range, on threads when there is more than one, results in order.
fn run_chunks<T: Send>(parts: &[Range<usize>], f: impl Fn(Range<usize>) -> T + Sync) -> Vec<T> {
    if parts.len() <= 1 {
        return parts.iter().map(|r| f(r.clone())).collect();
    }
    std::thread::scope(|sc| {
        let handles: Vec<_> = parts
            .iter()
            .map(|r| {
                let f = &f;
                let r = r.clone();
                sc.spawn(move || f(r))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}
