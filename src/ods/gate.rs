//! The `.ods` save gate: checks a package written by [`super::save`] before it replaces the
//! original. The OOXML gate has already checked the edit on the xlsx twin; this gate checks
//! the package that carries it:
//!
//! 1. **Package**: `mimetype` is the first entry, stored, and names a spreadsheet; every
//!    entry of the original is still there in the same order, and every one other than
//!    `content.xml`, `settings.xml` and the manifest has the same bytes; only `settings.xml`
//!    may be added, and the manifest then lists it. The rewritten parts are well-formed.
//! 2. **Ledger**: what the converter does not read survives: the counts of notes, drawing
//!    frames and objects, forms, validations, conditional formats, database ranges, named
//!    ranges and expressions in `content.xml` are the same (after a structural edit they may
//!    only fall), and every automatic style of the original is still declared.
//! 3. **Round trip**: the output converted again ([`super::convert`]) shows the edited twin:
//!    the sheets in the same order and visibility; every cell's value, formula and format on
//!    every sheet in scope, both ways; merged cells; column widths and hidden columns; row
//!    heights and hidden rows; frozen panes; defined names.
//!
//! **Scope.** Every sheet is in scope after a row, column or sheet edit, and whenever the
//! caller cannot prove the twin's sheets unchanged ([`verify_save`] never can). In the edit
//! flow ([`crate::edit::edit_ods_bytes`]) a sheet is left out of the round trip only when
//! all of these hold, which make its cells, merges and layout equal by construction:
//! - the batch declared nothing on it (cells, rewritten formulas, objects);
//! - the OOXML gate proved the twin's sheet unchanged: its worksheet part has the original
//!   twin's bytes and the shared strings and formats were only appended to;
//! - in `content.xml` its `table:table` element has the original bytes, everything outside
//!   the tables in scope is byte-identical but for automatic styles and font faces added at
//!   the end of their sections (with names the original does not use), `styles.xml` is
//!   byte-identical (package check), and `settings.xml` gives the sheet the same view;
//! - the first conversion kept every cell (no cut at the converter's cell limit).
//!
//! Such a sheet is not converted again (its rows are skipped); its name, order and
//! visibility are still compared. If the byte proof fails for a sheet left out, the output
//! is converted again in full and the sheet compared cell by cell.
//!
//! [`SaveCheck::changes`] lists what the save changed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;

use super::save::norm;
use super::twin::TwinView;
use super::SPREADSHEET_MIME;
use crate::numfmt::Locale;
use crate::xlsx::read::{Formulas, Sheet, Value, Workbook};
use crate::xlsx::scope::EditScope;
use crate::xlsx::size_patch::find;
use crate::xlsx::style_table::{CellStyle, StyleTable};
use crate::xml_chars::lines;

/// The verdict on an `.ods` save.
#[derive(Debug, Clone, Default)]
pub struct SaveCheck {
    /// `true` when `problems` is empty and the output may be written.
    pub ok: bool,
    /// Blocking findings, at most 20.
    pub problems: Vec<String>,
    /// What the save changed, one line each (parts rewritten or added, cells, steps).
    pub changes: Vec<String>,
    /// Sheets left out of the round trip: the edit did not touch them and their bytes prove
    /// them unchanged (see the module docs).
    pub proven: Vec<String>,
}

impl SaveCheck {
    fn fail(&mut self, why: impl Into<String>) {
        if self.problems.len() < 20 {
            self.problems.push(why.into());
        }
    }

    /// The check with one more problem, finished.
    fn fail_with(&mut self, why: impl Into<String>) -> SaveCheck {
        self.fail(why);
        self.ok = false;
        std::mem::take(self)
    }
}

/// Elements of `content.xml` the converter does not read, counted by the ledger.
const OPAQUE: [&str; 11] = [
    "<office:annotation",
    "<draw:frame",
    "<draw:object",
    "<draw:custom-shape",
    "<office:forms",
    "<table:content-validation ",
    "<calcext:conditional-format ",
    "<table:database-range ",
    "<table:data-pilot-table ",
    "<table:named-range ",
    "<table:named-expression ",
];

/// Checks `out`, the `.ods` saved from `original` with the edit `edited_xlsx`/`scope`.
pub fn verify_save(
    original: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    scope: &EditScope,
) -> SaveCheck {
    match TwinView::open(edited_xlsx) {
        Ok(twin) => verify_save_twin(original, &twin, out, scope),
        Err(e) => {
            let mut r = SaveCheck::default();
            r.fail(format!("round trip: cannot read the workbooks: {e}"));
            r
        }
    }
}

/// [`verify_save`] on the parsed twin. The package and ledger checks run beside the
/// round trip's conversion.
pub(crate) fn verify_save_twin(
    original: &[u8],
    twin: &TwinView<'_>,
    out: &[u8],
    scope: &EditScope,
) -> SaveCheck {
    let mut r = SaveCheck::default();
    let structural = !scope.steps.is_empty() || !scope.new_sheets.is_empty() || scope.sheets_moved;
    // Sheets that may be left out of the round trip, if the bytes prove them.
    let candidates: BTreeSet<String> = if structural {
        BTreeSet::new()
    } else {
        twin.unchanged
            .iter()
            .filter(|n| {
                !scope.cells.get(*n).is_some_and(|c| !c.is_empty())
                    && !scope.rewritten.contains_key(*n)
                    && !scope.objects.iter().any(|(s, _)| s == *n)
            })
            .cloned()
            .collect()
    };
    let (pkg, back) = std::thread::scope(|s| {
        let pkg = s.spawn(|| {
            let mut p = SaveCheck::default();
            let proven = match (entries(original), entries(out)) {
                (Ok(a), Ok(b)) => {
                    package(&a, &b, out, structural, &mut p);
                    ledger(&a, &b, structural, &mut p);
                    if structural {
                        charts::check(&a, &b, scope, &mut p);
                    }
                    if candidates.is_empty() {
                        BTreeSet::new()
                    } else {
                        proof::proven(&a, &b, &candidates)
                    }
                }
                (_, Err(e)) | (Err(e), _) => {
                    p.fail(format!("package: {e}"));
                    BTreeSet::new()
                }
            };
            (p, proven)
        });
        let back = s.spawn(|| Back::read(out, &candidates));
        // The twin's side meanwhile: the sheets in scope, their layout, the names.
        let twin_side = TwinSide::read(twin, &candidates);
        let back = back
            .join()
            .unwrap_or_else(|_| Err("the read-back panicked".into()));
        let pkg = pkg.join().unwrap_or_else(|_| {
            let mut p = SaveCheck::default();
            p.fail("package: the check panicked");
            (p, BTreeSet::new())
        });
        (pkg, back.map(|b| (b, twin_side)))
    });
    let (p, proven) = pkg;
    r.problems.extend(p.problems);
    r.changes.extend(p.changes);
    match back {
        Ok((mut back, mut twin_side)) => {
            let mut skipped = candidates.clone();
            if proven != candidates {
                // A sheet left out is not proven by its bytes: read everything again.
                skipped = BTreeSet::new();
                twin_side = TwinSide::read(twin, &skipped);
                match Back::read(out, &skipped) {
                    Ok(b) => back = b,
                    Err(e) => return r.fail_with(format!("round trip: {e}")),
                }
            }
            round_trip(&back, twin, &twin_side, &skipped, &mut r);
            r.proven = skipped.into_iter().collect();
        }
        Err(e) => r.fail(format!("round trip: {e}")),
    }
    let cells: usize = scope.cells.values().map(|s| s.len()).sum();
    if cells > 0 {
        r.changes.push(format!("{cells} cell(s) written"));
    }
    if !scope.steps.is_empty() {
        r.changes.push(format!(
            "{} row, column or sheet step(s)",
            scope.steps.len()
        ));
    }
    r.ok = r.problems.is_empty();
    r
}

type Entries = Vec<(String, Vec<u8>)>;

fn entries(bytes: &[u8]) -> Result<Entries, String> {
    use crate::zip_limits::{self, Limits};
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    zip_limits::check_archive(&mut zip, &Limits::DEFAULT)?;
    let mut inflated = 0;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        let data = zip_limits::read_entry_limited(&mut f, &Limits::DEFAULT, &mut inflated)?;
        out.push((name, data));
    }
    Ok(out)
}

const REWRITTEN: [&str; 3] = ["content.xml", "settings.xml", "META-INF/manifest.xml"];

fn package(a: &Entries, b: &Entries, out: &[u8], structural: bool, r: &mut SaveCheck) {
    // mimetype: first, stored, a spreadsheet.
    match zip::ZipArchive::new(std::io::Cursor::new(out)) {
        Ok(mut z) => match z.by_index_raw(0) {
            Ok(f)
                if f.name().is_ok_and(|n| n == "mimetype")
                    && f.compression() == zip::CompressionMethod::Stored => {}
            _ => r.fail("package: mimetype is not the first entry, stored"),
        },
        Err(e) => r.fail(format!("package: {e}")),
    }
    match b.first() {
        Some((n, m)) if n == "mimetype" && m == SPREADSHEET_MIME.as_bytes() => {}
        _ => r.fail("package: mimetype does not name a spreadsheet"),
    }
    let names_b: Vec<&str> = b.iter().map(|e| e.0.as_str()).collect();
    let mut last = 0usize;
    for (name, bytes) in a {
        match names_b.iter().position(|n| n == name) {
            Some(i) => {
                if name != "mimetype" && i < last {
                    r.fail(format!("package: {name} moved"));
                }
                last = last.max(i);
                let same = &b[i].1 == bytes;
                if !same {
                    // A chart object's ranges move with row, column and sheet edits (its
                    // content is checked by `charts::check`).
                    let chart = structural && super::save::charts::is_object_content(name);
                    if REWRITTEN.contains(&name.as_str()) || chart {
                        r.changes.push(format!("rewrote {name}"));
                        if chart {
                            if let Err(e) =
                                crate::verifier::wellformed::check_edited(&b[i].1, Some(bytes))
                            {
                                r.fail(format!("package: ill-formed XML in {name}: {e}"));
                            }
                        }
                    } else {
                        r.fail(format!("package: {name} changed"));
                    }
                }
            }
            None => r.fail(format!("package: {name} went missing")),
        }
    }
    for (name, _) in b.iter().filter(|(n, _)| !a.iter().any(|(m, _)| m == n)) {
        if name == "settings.xml" {
            r.changes.push(format!("added {name}"));
        } else {
            r.fail(format!("package: {name} was added"));
        }
    }
    for name in REWRITTEN {
        if let Some((_, bytes)) = b.iter().find(|(n, _)| n == name) {
            let before = a.iter().find(|(n, _)| n == name).map(|e| &e.1[..]);
            if let Err(e) = crate::verifier::wellformed::check_edited(bytes, before) {
                r.fail(format!("package: ill-formed XML in {name}: {e}"));
            }
        }
    }
    let manifest = b
        .iter()
        .find(|(n, _)| n == "META-INF/manifest.xml")
        .map(|(_, m)| String::from_utf8_lossy(m).into_owned());
    if let Some(m) = manifest {
        for (name, _) in b.iter().filter(|(n, _)| !a.iter().any(|(m, _)| m == n)) {
            if !m.contains(&format!("manifest:full-path=\"{name}\"")) {
                r.fail(format!("package: the manifest does not list {name}"));
            }
        }
    }
}

/// How many times each of [`OPAQUE`] starts an element of `xml`, in one pass.
fn counts(xml: &[u8]) -> [usize; OPAQUE.len()] {
    let mut out = [0; OPAQUE.len()];
    let mut i = 0;
    while let Some(j) = xml[i..].iter().position(|&b| b == b'<') {
        let at = &xml[i + j..];
        for (k, needle) in OPAQUE.iter().enumerate() {
            if at.starts_with(needle.as_bytes()) {
                out[k] += 1;
                break;
            }
        }
        i += j + 1;
    }
    out
}

/// The section `<section ...>...</section>` of `xml`, start tag included.
fn section<'x>(xml: &'x [u8], section: &str) -> Option<&'x [u8]> {
    let start = find(xml, format!("<{section}").as_bytes(), 0)?;
    let end = find(xml, format!("</{section}>").as_bytes(), start).unwrap_or(xml.len());
    Some(&xml[start..end])
}

/// The `style:name`s of a section of `content.xml`.
fn style_names(xml: &[u8], name: &str) -> BTreeSet<String> {
    let Some(body) = section(xml, name) else {
        return BTreeSet::new();
    };
    String::from_utf8_lossy(body)
        .split("style:name=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .map(str::to_string)
        .collect()
}

fn content(e: &Entries) -> Option<&[u8]> {
    e.iter()
        .find(|(n, _)| n == "content.xml")
        .map(|(_, c)| c.as_slice())
}

fn ledger(a: &Entries, b: &Entries, structural: bool, r: &mut SaveCheck) {
    let (Some(x), Some(y)) = (content(a), content(b)) else {
        return r.fail("ledger: content.xml is missing");
    };
    let (cx, cy) = (counts(x), counts(y));
    for (k, needle) in OPAQUE.iter().enumerate() {
        let (n, m) = (cx[k], cy[k]);
        let named = needle.contains("named-");
        let ok = if structural { m <= n || named } else { m == n };
        if !ok {
            r.fail(format!(
                "ledger: {} {} element(s) before, {m} after",
                n,
                needle.trim_start_matches('<').trim()
            ));
        }
    }
    let names = |c: &[usize; OPAQUE.len()]| c[OPAQUE.len() - 2] + c[OPAQUE.len() - 1];
    if names(&cy) != names(&cx) && !structural {
        r.fail("ledger: named ranges or expressions changed");
    }
    let (sa, sb) = (
        style_names(x, "office:automatic-styles"),
        style_names(y, "office:automatic-styles"),
    );
    if let Some(gone) = sa.difference(&sb).next() {
        r.fail(format!("ledger: automatic style {gone} went missing"));
    }
}

/// Column widths and hidden columns, row heights and hidden rows, and the frozen pane of a
/// worksheet part.
#[derive(Debug, Default, PartialEq)]
struct Layout {
    cols: BTreeMap<u32, (String, bool)>,
    rows: BTreeMap<u32, (String, bool, bool)>,
    pane: Option<(String, String)>,
}

fn part(xlsx: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).ok()?;
    let mut out = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

fn layout(xml: &[u8]) -> Layout {
    use quick_xml::events::Event;
    let mut out = Layout::default();
    let mut reader = quick_xml::Reader::from_reader(xml);
    let get = |e: &quick_xml::events::BytesStart<'_>, k: &[u8]| {
        e.attributes()
            .flatten()
            .find(|a| a.key.as_ref().as_bytes() == k)
            .map(|a| a.value.to_string())
    };
    let yes = |v: Option<String>| matches!(v.as_deref(), Some("1" | "true"));
    let width = |v: Option<String>| {
        v.and_then(|w| w.parse::<f64>().ok())
            .map(|w| format!("{:.2}", w))
            .unwrap_or_default()
    };
    while let Ok(ev) = reader.read_event() {
        match ev {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref().as_bytes() {
                b"col" => {
                    let n = |k: &[u8]| get(&e, k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                    let (lo, hi) = (n(b"min"), n(b"max").min(16_384));
                    for c in lo..=hi {
                        out.cols
                            .insert(c, (width(get(&e, b"width")), yes(get(&e, b"hidden"))));
                    }
                }
                b"row" => {
                    let ht = get(&e, b"ht");
                    let hidden = yes(get(&e, b"hidden"));
                    if ht.is_some() || hidden {
                        if let Some(r) = get(&e, b"r").and_then(|v| v.parse::<u32>().ok()) {
                            // A fixed height means nothing without a height.
                            let custom = ht.is_some() && yes(get(&e, b"customHeight"));
                            out.rows.insert(r, (width(ht), custom, hidden));
                        }
                    }
                }
                b"pane" if get(&e, b"state").as_deref() == Some("frozen") => {
                    out.pane = Some((
                        get(&e, b"xSplit").unwrap_or_default(),
                        get(&e, b"ySplit").unwrap_or_default(),
                    ));
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    // A column at the default width and visible says nothing.
    out.cols.retain(|_, v| v.1 || !v.0.is_empty());
    out
}

/// The defined names of a workbook part.
fn names(xlsx: &[u8]) -> BTreeMap<String, String> {
    let Some(xml) = part(xlsx, "xl/workbook.xml") else {
        return BTreeMap::new();
    };
    let Ok(root) = super::dom::parse(&xml) else {
        return BTreeMap::new();
    };
    root.child("definedNames")
        .map(|d| {
            d.elements()
                .map(|e| {
                    let scope = e.attr("localSheetId").unwrap_or_default();
                    (
                        format!("{scope}!{}", e.attr("name").unwrap_or_default()),
                        e.text(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The output read back: converted again (without the sheets left out), the sheets in
/// scope parsed, their layout read.
struct Back {
    bytes: Vec<u8>,
    wb: Workbook,
    styles: StyleTable,
    sheets: BTreeMap<String, Sheet>,
    layouts: BTreeMap<String, Option<Layout>>,
}

impl Back {
    fn read(out: &[u8], skip: &BTreeSet<String>) -> Result<Back, String> {
        let bytes = super::convert_skipping(out, skip)
            .map_err(|e| e.to_string())?
            .xlsx;
        let wb = Workbook::from_bytes(bytes.clone())
            .map_err(|e| format!("cannot read the workbooks: {e}"))?;
        let styles = StyleTable::from_xlsx(&bytes, Locale::EnUs)
            .map_err(|e| format!("cannot read the styles: {e}"))?;
        // The layouts on another thread while the sheets parse.
        let (sheets, layouts) = std::thread::scope(|s| {
            let layouts = s.spawn(|| {
                wb.sheets()
                    .iter()
                    .filter(|e| !skip.contains(&e.name))
                    .map(|e| {
                        let l = e
                            .part
                            .as_deref()
                            .and_then(|p| part(&bytes, p))
                            .map(|x| layout(&x));
                        (e.name.clone(), l)
                    })
                    .collect::<BTreeMap<_, _>>()
            });
            let mut sheets = BTreeMap::new();
            for (i, e) in wb.sheets().iter().enumerate() {
                if skip.contains(&e.name) {
                    continue;
                }
                if let Ok(sh) = wb.sheet_at(i, Formulas::Cached) {
                    sheets.insert(e.name.clone(), sh);
                }
            }
            (sheets, layouts.join().unwrap_or_default())
        });
        Ok(Back {
            bytes,
            wb,
            styles,
            sheets,
            layouts,
        })
    }
}

/// The twin's layouts of the sheets in scope and its defined names.
struct TwinSide {
    layouts: BTreeMap<String, Option<Layout>>,
    names: BTreeMap<String, String>,
}

impl TwinSide {
    fn read(twin: &TwinView<'_>, skip: &BTreeSet<String>) -> TwinSide {
        let mut layouts = BTreeMap::new();
        for e in twin.wb.sheets() {
            if skip.contains(&e.name) {
                continue;
            }
            // Parsed here, beside the read-back, when the save has not yet.
            let _ = twin.sheet(&e.name);
            let l = e
                .part
                .as_deref()
                .and_then(|p| part(twin.bytes, p))
                .map(|x| layout(&x));
            layouts.insert(e.name.clone(), l);
        }
        TwinSide {
            layouts,
            names: names(twin.bytes),
        }
    }
}

/// The save's value equality on borrowed values: two values a reader shows the same (a date and its
/// serial are one number, empty text is empty, characters the file cannot hold do not count).
fn same_value(a: &Value<'_>, b: &Value<'_>) -> bool {
    let num = |v: &Value<'_>| match v {
        Value::Number(n) => Some(*n),
        Value::DateTime(d) => Some(d.serial),
        _ => None,
    };
    match (num(a), num(b)) {
        (Some(x), Some(y)) => x == y,
        (Some(_), None) | (None, Some(_)) => false,
        (None, None) => match (a, b) {
            (Value::Text(t), Value::Empty) | (Value::Empty, Value::Text(t)) => lines(t).is_empty(),
            (Value::Text(x), Value::Text(y)) => lines(x) == lines(y),
            (Value::Error(x), Value::Error(y)) => x == y,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Empty, Value::Empty) => true,
            _ => false,
        },
    }
}

fn round_trip(
    back: &Back,
    twin: &TwinView<'_>,
    twin_side: &TwinSide,
    skipped: &BTreeSet<String>,
    r: &mut SaveCheck,
) {
    let (sb, st) = (&back.styles, &twin.styles);
    if back.wb.sheet_names() != twin.wb.sheet_names() {
        return r.fail("round trip: the sheets differ in name or order");
    }
    // Normalized formats, once per index.
    let normed =
        |t: &StyleTable| -> Vec<CellStyle> { t.styles.iter().cloned().map(norm).collect() };
    let (nb, nt) = (normed(sb), normed(st));
    let style = |n: &'_ [CellStyle], i: u32| -> CellStyle {
        n.get(i as usize).cloned().unwrap_or_default()
    };
    let default_a = style(&nt, 0);
    let default_b = style(&nb, 0);
    // Equality of a twin format and a read-back format, memoized.
    let mut same_style: HashMap<(u32, u32), bool> = HashMap::new();
    let mut same = |i: u32, j: u32| -> bool {
        *same_style
            .entry((i, j))
            .or_insert_with(|| style(&nt, i) == style(&nb, j))
    };
    for (i, name) in twin.wb.sheet_names().iter().enumerate() {
        let (ea, eb) = (&twin.wb.sheets()[i], &back.wb.sheets()[i]);
        if ea.state != eb.state {
            r.fail(format!("round trip: {name} is shown or hidden differently"));
        }
        if skipped.contains(name) {
            continue;
        }
        let (Ok(a), Some(b)) = (twin.sheet(name), back.sheets.get(name)) else {
            r.fail(format!("round trip: sheet {name} is missing"));
            continue;
        };
        // Both ways at once: every twin cell against the read-back, and on another thread
        // every read-back cell the twin does not have.
        let (forward, extra) = std::thread::scope(|s| {
            let extra = s.spawn(|| {
                b.cells()
                    .filter(|d| a.cell(d.row, d.col).is_none())
                    .find(|d| {
                        !same_value(&d.value, &Value::Empty)
                            || d.formula.is_some()
                            || style(&nb, d.style) != default_a
                    })
                    .map(|d| super::a1(d.row, d.col))
            });
            let mut found = Vec::new();
            for c in a.cells() {
                if found.len() > 20 {
                    break;
                }
                let at = || super::a1(c.row, c.col);
                let Some(d) = b.cell(c.row, c.col) else {
                    if !same_value(&c.value, &Value::Empty)
                        || c.formula.is_some()
                        || style(&nt, c.style) != default_b
                    {
                        found.push(format!("round trip: {name}!{} is missing", at()));
                    }
                    continue;
                };
                let formula_ok = match (&c.formula, &d.formula) {
                    (None, None) => true,
                    (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
                    _ => false,
                };
                if !formula_ok {
                    found.push(format!(
                        "round trip: the formula of {name}!{} differs",
                        at()
                    ));
                } else if !same_value(&c.value, &d.value) {
                    found.push(format!("round trip: the value of {name}!{} differs", at()));
                } else if !same(c.style, d.style) {
                    found.push(format!("round trip: the format of {name}!{} differs", at()));
                }
            }
            (found, extra.join().unwrap_or(None))
        });
        for p in forward {
            r.fail(p);
        }
        if let Some(at) = extra {
            r.fail(format!("round trip: {name}!{at} is not in the edit"));
        }
        let ma: BTreeSet<_> = a
            .merges()
            .iter()
            .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
            .collect();
        let mb: BTreeSet<_> = b
            .merges()
            .iter()
            .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
            .collect();
        if ma != mb {
            r.fail(format!("round trip: merged cells of {name} differ"));
        }
        let la = twin_side.layouts.get(name).and_then(Option::as_ref);
        let lb = back.layouts.get(name).and_then(Option::as_ref);
        match (la, lb) {
            (Some(x), Some(y)) => {
                if x.cols != y.cols {
                    r.fail(format!("round trip: column widths of {name} differ"));
                }
                if x.rows != y.rows {
                    r.fail(format!(
                        "round trip: row heights or hidden rows of {name} differ"
                    ));
                }
                if x.pane != y.pane {
                    r.fail(format!("round trip: the frozen pane of {name} differs"));
                }
            }
            _ => r.fail(format!("round trip: the worksheet of {name} is missing")),
        }
    }
    if twin_side.names != names(&back.bytes) {
        r.fail("round trip: defined names differ");
    }
}

#[path = "gate_proof.rs"]
mod proof;

#[path = "gate_charts.rs"]
mod charts;
