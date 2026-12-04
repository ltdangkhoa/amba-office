//! Diff of `amba_office::ods::convert` + `xlsx::read` against calamine's ODS reader
//! (TASK-903): values cell by cell, formula text where calamine gives one, and merges.
//!
//!   cargo run -p amba-office --example ods_diff -- [--show N] <file or dir>...
//!
//! Directories are searched recursively for `.ods`. The report lists per file the cells
//! compared, the formulas compared, the differences by category and the formulas our
//! translator kept as values, then totals with up to `--show` examples per category (default
//! 5). Categories marked "intentional" are documented in `TASK-903.md`. Exit status 1 when any
//! other category is non-empty. `pnpm run ods:diff` runs it.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use amba_office::xlsx::read::{Formulas, Value, Workbook};
use calamine::{open_workbook_from_rs, Data, Ods, Reader};
use chrono::NaiveDateTime;

const INTENTIONAL: &[&str] = &[
    // A formula our translator does not cover keeps its cached value (listed separately).
    "formula kept as value (unsupported)",
    // An empty string cell: calamine drops it, the xlsx keeps `t="s"` "".
    "empty text vs missing",
];

#[derive(Default)]
struct Report {
    cells: usize,
    formulas: usize,
    ours: usize,
    merges: usize,
    by_category: BTreeMap<String, Vec<String>>,
    unsupported: BTreeMap<String, usize>,
}

impl Report {
    fn add(&mut self, category: &str, example: String) {
        self.by_category
            .entry(category.to_string())
            .or_default()
            .push(example);
    }
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut show = 5usize;
    let mut files = Vec::new();
    while let Some(a) = args.next() {
        if a == "--show" {
            show = args.next().and_then(|n| n.parse().ok()).unwrap_or(show);
        } else {
            collect(Path::new(&a), &mut files);
        }
    }
    files.sort();
    files.dedup_by(|a, b| {
        a.file_name() == b.file_name()
            && std::fs::metadata(&*a).map(|m| m.len()).ok()
                == std::fs::metadata(&*b).map(|m| m.len()).ok()
    });

    let mut total = Report::default();
    for f in &files {
        let report = match std::fs::read(f) {
            Ok(b) => diff_bytes(b),
            Err(e) => {
                let mut r = Report::default();
                r.add("unreadable file", e.to_string());
                r
            }
        };
        let summary: Vec<String> = report
            .by_category
            .iter()
            .map(|(k, v)| format!("{k}: {}", v.len()))
            .collect();
        let label = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        println!(
            "{label}  cells {}  formulas {}/{}  merges {}  {}",
            report.cells,
            report.formulas,
            report.ours,
            report.merges,
            if summary.is_empty() {
                "same".to_string()
            } else {
                summary.join(", ")
            }
        );
        total.cells += report.cells;
        total.formulas += report.formulas;
        total.ours += report.ours;
        total.merges += report.merges;
        for (k, n) in report.unsupported {
            *total.unsupported.entry(k).or_default() += n;
        }
        for (k, v) in report.by_category {
            total
                .by_category
                .entry(k)
                .or_default()
                .extend(v.into_iter().map(|e| format!("{label} {e}")));
        }
    }

    println!(
        "\n{} files, {} cells, {} of {} formulas, {} merges compared",
        files.len(),
        total.cells,
        total.formulas,
        total.ours,
        total.merges
    );
    let tokens: Vec<String> = total
        .unsupported
        .iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect();
    println!(
        "  unsupported formulas: {}",
        if tokens.is_empty() {
            "none".to_string()
        } else {
            tokens.join(", ")
        }
    );
    let mut unexpected = false;
    for (k, v) in &total.by_category {
        let intentional = INTENTIONAL.contains(&k.as_str());
        unexpected |= !intentional;
        println!(
            "  {k}{}: {}",
            if intentional { " (intentional)" } else { "" },
            v.len()
        );
        for e in v.iter().take(show) {
            println!("      {e}");
        }
    }
    if total.by_category.is_empty() {
        println!("  no differences");
    }
    std::process::exit(i32::from(unexpected));
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for e in entries.flatten() {
            collect(&e.path(), out);
        }
    } else if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ods"))
        && !path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(".~lock"))
    {
        out.push(path.to_path_buf());
    }
}

/// `of:=SUM([.A1:.B3])` and `SUM(A1:B3)` both become `SUM(A1:B3)`: sheet separators, brackets,
/// anchors and argument separators are spelled differently in the two.
fn normalize(f: &str) -> String {
    f.trim_start_matches("of:=")
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | '.' | '!' | '$' | '\'' | ' '))
        .map(|c| {
            if c == ';' {
                ','
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect()
}

fn diff_bytes(bytes: Vec<u8>) -> Report {
    let mut report = Report::default();
    let mut theirs: Ods<_> = match open_workbook_from_rs(Cursor::new(bytes.clone())) {
        Ok(wb) => wb,
        Err(e) => {
            report.add("calamine cannot open", e.to_string());
            return report;
        }
    };
    let converted = match amba_office::ods::convert(&bytes) {
        Ok(c) => c,
        Err(e) => {
            report.add("amba-office refuses", e.to_string());
            return report;
        }
    };
    let mut kept_as_value: HashMap<(String, String), String> = HashMap::new();
    for u in &converted.report.unsupported {
        *report.unsupported.entry(u.token.clone()).or_default() += 1;
        kept_as_value.insert((u.sheet.clone(), u.cell.clone()), u.token.clone());
    }
    let ours = match Workbook::from_bytes(converted.xlsx) {
        Ok(wb) => wb,
        Err(e) => {
            report.add("converted xlsx does not open", e);
            return report;
        }
    };
    if ours.sheet_names() != theirs.sheet_names() {
        report.add(
            "sheet names",
            format!("{:?} vs {:?}", ours.sheet_names(), theirs.sheet_names()),
        );
    }
    let spans = content_spans(&bytes);
    for (index, name) in ours.sheet_names().iter().enumerate() {
        let sheet = match ours.sheet_at(index, Formulas::Cached) {
            Ok(s) => s,
            Err(e) => {
                report.add("converted sheet does not read", format!("{name}: {e}"));
                continue;
            }
        };
        let Ok(range) = theirs.worksheet_range(name) else {
            continue;
        };
        let (r0, c0) = range.start().unwrap_or((0, 0));
        let mut cal: HashMap<(u32, u32), &Data> = HashMap::new();
        for (r, c, d) in range.used_cells() {
            cal.insert((r0 + r as u32, c0 + c as u32), d);
        }
        let mut formulas: HashMap<(u32, u32), String> = HashMap::new();
        if let Ok(f) = theirs.worksheet_formula(name) {
            let (fr, fc) = f.start().unwrap_or((0, 0));
            for (r, c, text) in f.used_cells() {
                if !text.is_empty() {
                    formulas.insert((fr + r as u32, fc + c as u32), text.clone());
                }
            }
        }
        for cell in sheet.cells() {
            let key = (cell.row, cell.col);
            let at = format!("{name}!{}", a1(key));
            report.ours += usize::from(cell.formula.is_some());
            if let Some(theirs) = formulas.remove(&key) {
                report.formulas += 1;
                match &cell.formula {
                    Some(f) if normalize(f) == normalize(&theirs) => {}
                    Some(f) => report.add(
                        "formula text",
                        format!("{at}: ours {f} vs calamine {theirs}"),
                    ),
                    None if kept_as_value.contains_key(&(name.clone(), a1(key))) => report.add(
                        "formula kept as value (unsupported)",
                        format!("{at}: {theirs}"),
                    ),
                    None => report.add("formula missing", format!("{at}: calamine {theirs}")),
                }
            }
            let theirs = cal.remove(&key);
            if cell.value == Value::Empty && theirs.is_none() {
                continue;
            }
            report.cells += 1;
            if let Some(category) = compare(&cell.value, theirs) {
                report.add(
                    category,
                    format!("{at}: ours {:?} vs calamine {theirs:?}", cell.value),
                );
            }
        }
        for (key, d) in cal {
            report.cells += 1;
            report.add(
                "missing in amba-office",
                format!("{name}!{}: calamine {d:?}", a1(key)),
            );
        }
        for (key, f) in formulas {
            report.formulas += 1;
            report.add(
                "formula missing",
                format!("{name}!{}: calamine {f}", a1(key)),
            );
        }
        // calamine's ODS reader has no merged cells: the spans are counted from content.xml.
        let mut cal_merges: Vec<(u32, u32, u32, u32)> =
            spans.get(name).cloned().unwrap_or_default();
        let mut our_merges: Vec<(u32, u32, u32, u32)> = sheet
            .merges()
            .iter()
            .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
            .collect();
        cal_merges.sort();
        our_merges.sort();
        report.merges += cal_merges.len().max(our_merges.len());
        if cal_merges != our_merges {
            report.add(
                "merges",
                format!(
                    "{name}: ours {} vs calamine {}",
                    our_merges.len(),
                    cal_merges.len()
                ),
            );
        }
    }
    report
}

fn compare(ours: &Value<'_>, theirs: Option<&Data>) -> Option<&'static str> {
    let Some(theirs) = theirs else {
        return Some(match ours {
            Value::Text("") => "empty text vs missing",
            _ => "missing in calamine",
        });
    };
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
    match (ours, theirs) {
        (Value::Empty, Data::String(s)) if s.is_empty() => None,
        (Value::Empty, _) => Some("missing in amba-office"),
        (Value::Number(a), Data::Float(b)) => (!same(*a, *b)).then_some("number"),
        (Value::Number(a), Data::Int(b)) => (!same(*a, *b as f64)).then_some("number"),
        (Value::DateTime(d), Data::DateTimeIso(s)) => {
            let ours = d.to_naive()?;
            let parsed = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .or_else(|| {
                    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                        .ok()
                        .and_then(|d| d.and_hms_opt(0, 0, 0))
                });
            (parsed != Some(ours)).then_some("date value")
        }
        (Value::DateTime(d), Data::DurationIso(s)) => duration_days(s)
            .is_none_or(|t| !same(d.serial, t))
            .then_some("time value"),
        (Value::DateTime(d), Data::DateTime(t)) => {
            (!same(d.serial, t.as_f64())).then_some("date value")
        }
        (Value::Text(a), Data::String(b)) => (a != b).then_some("text"),
        (Value::Bool(a), Data::Bool(b)) => (a != b).then_some("bool"),
        (Value::Error(a), Data::Error(b)) => (*a != b.to_string()).then_some("error code"),
        // calamine reads an error result as its text.
        (Value::Error(a), Data::String(b)) => (a != b).then_some("error code"),
        _ => Some("kind"),
    }
}

/// The spanned cells of every sheet as (first row, first col, last row, last col), read from
/// `content.xml` without the converter.
fn content_spans(bytes: &[u8]) -> HashMap<String, Vec<(u32, u32, u32, u32)>> {
    use quick_xml::events::Event;
    let mut out: HashMap<String, Vec<(u32, u32, u32, u32)>> = HashMap::new();
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return out;
    };
    let Ok(file) = zip.by_name("content.xml") else {
        return out;
    };
    let mut reader = quick_xml::Reader::from_reader(std::io::BufReader::new(file));
    let (mut sheet, mut row, mut col, mut row_repeat) = (String::new(), 0u32, 0u32, 1u32);
    let mut buf = Vec::new();
    while let Ok(event) = reader.read_event_into(&mut buf) {
        let (e, empty) = match &event {
            Event::Start(e) => (Some(e), false),
            Event::Empty(e) => (Some(e), true),
            Event::End(e) => {
                if e.name().as_ref().as_bytes() == b"table:table-row" {
                    row += row_repeat;
                }
                (None, false)
            }
            Event::Eof => break,
            _ => (None, false),
        };
        if let Some(e) = e {
            let attr = |name: &str| {
                e.attributes()
                    .flatten()
                    .find(|a| a.key.as_ref().as_bytes() == name.as_bytes())
                    .and_then(|a| {
                        quick_xml::escape::unescape(&a.value)
                            .ok()
                            .map(|v| v.into_owned())
                    })
            };
            let num = |name: &str| attr(name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
            match e.name().as_ref().as_bytes() {
                b"table:table" => {
                    sheet = attr("table:name").unwrap_or_default();
                    row = 0;
                }
                b"table:table-row" => {
                    col = 0;
                    row_repeat = num("table:number-rows-repeated");
                    if empty {
                        row += row_repeat;
                    }
                }
                b"table:table-cell" | b"table:covered-table-cell" => {
                    let (cs, rs) = (
                        num("table:number-columns-spanned"),
                        num("table:number-rows-spanned"),
                    );
                    if e.name().as_ref().as_bytes() == b"table:table-cell" && (cs > 1 || rs > 1) {
                        out.entry(sheet.clone()).or_default().push((
                            row,
                            col,
                            row + rs - 1,
                            col + cs - 1,
                        ));
                    }
                    col += num("table:number-columns-repeated");
                }
                _ => {}
            }
        }
        buf.clear();
    }
    out
}

/// `PT12H30M00S` as days.
fn duration_days(value: &str) -> Option<f64> {
    let rest = value.strip_prefix('P')?;
    let (date, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut days = if date.is_empty() {
        0.0
    } else {
        date.strip_suffix('D')?.parse::<f64>().ok()?
    };
    let mut num = String::new();
    for c in time.chars() {
        match c {
            'H' => days += num.parse::<f64>().ok()? / 24.0,
            'M' => days += num.parse::<f64>().ok()? / 1440.0,
            'S' => days += num.parse::<f64>().ok()? / 86_400.0,
            c => {
                num.push(c);
                continue;
            }
        }
        num.clear();
    }
    Some(days)
}

fn a1((row, col): (u32, u32)) -> String {
    let mut n = col + 1;
    let mut s = Vec::new();
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    format!("{}{}", String::from_utf8_lossy(&s), row + 1)
}
