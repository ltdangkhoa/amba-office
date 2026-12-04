//! Diff of `amba_office::xls::convert` + `xlsx::read` against calamine's BIFF reader
//! (TASK-902): values cell by cell, formula text where calamine decodes one, and merges.
//!
//!   cargo run -p amba-office --example xls_diff -- [--show N] <file or dir>...
//!
//! Directories are searched recursively for `.xls`. The report lists per file the cells
//! compared, the formulas compared, the differences by category and the tokens our decoder
//! did not support, then totals with up to `--show` examples per category (default 5).
//! Categories marked "intentional" are documented in `TASK-902.md`. Exit status 1 when any
//! other category is non-empty. `pnpm run xls:diff` runs it.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use amba_office::xlsx::read::{Formulas, Value, Workbook};
use calamine::{open_workbook_from_rs, Data, Reader, Xls};

const INTENTIONAL: &[&str] = &[
    // calamine prints a BIFF8 whole column as `A1:A65536`; we write `A:A`, as Excel does
    // when it upgrades a workbook to the 1,048,576-row grid.
    "formula text: whole row/column",
    // A formula with a token we do not decode keeps its cached value (listed separately).
    "formula kept as value (unsupported token)",
    // calamine 0.26 never prints `$` in 3-D references (it tests the wrong bits).
    "formula text: calamine drops $ in 3-D refs",
    // An empty string cell (LABELSST to ""): calamine drops it, the xlsx keeps `t="s"` "".
    "empty text vs missing",
];

#[derive(Default)]
struct Report {
    cells: usize,
    formulas: usize,
    /// Formulas in the converted workbook (calamine decodes only some of them).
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
        "  unsupported tokens: {}",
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
        .is_some_and(|e| e.eq_ignore_ascii_case("xls"))
        && !path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("~$"))
    {
        out.push(path.to_path_buf());
    }
}

fn diff_bytes(bytes: Vec<u8>) -> Report {
    let mut report = Report::default();
    let mut theirs: Xls<_> = match open_workbook_from_rs(Cursor::new(bytes.clone())) {
        Ok(wb) => wb,
        Err(e) => {
            report.add("calamine cannot open", e.to_string());
            return report;
        }
    };
    let converted = match amba_office::xls::convert(&bytes) {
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
                    Some(f) if *f == theirs => {}
                    Some(f)
                        if normalize(f) == normalize(&theirs)
                            && (theirs.contains("65536") || theirs.contains("IV")) =>
                    {
                        report.add(
                            "formula text: whole row/column",
                            format!("{at}: {f} vs {theirs}"),
                        )
                    }
                    Some(f)
                        if theirs.contains('!')
                            && f.replace('$', "") == theirs.replace('$', "") =>
                    {
                        report.add(
                            "formula text: calamine drops $ in 3-D refs",
                            format!("{at}: {f} vs {theirs}"),
                        )
                    }
                    Some(f) => report.add(
                        "formula text",
                        format!("{at}: ours {f} vs calamine {theirs}"),
                    ),
                    None if kept_as_value.contains_key(&(name.clone(), a1(key))) => report.add(
                        "formula kept as value (unsupported token)",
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
        let mut cal_merges: Vec<(u32, u32, u32, u32)> = theirs
            .merge_cells_by_sheet_name(name)
            .unwrap_or_default()
            .iter()
            .map(|d| (d.start.0, d.start.1, d.end.0, d.end.1))
            .collect();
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

/// `A1:A65536` → `A:A` and `A1:IV1` → `1:1`, to tell whole-row/column spelling from real
/// formula differences.
fn normalize(f: &str) -> String {
    let mut out = String::new();
    let mut rest = f;
    while let Some(i) = rest.find(":") {
        let (head, tail) = rest.split_at(i);
        let start = head
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '$'))
            .map(|p| p + 1)
            .unwrap_or(0);
        let end = tail[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '$'))
            .map(|p| p + 1)
            .unwrap_or(tail.len());
        let (a, b) = (&head[start..], &tail[1..end]);
        let strip = |s: &str, suffix: &str| s.strip_suffix(suffix).map(str::to_string);
        let cols = |s: &str| {
            s.trim_start_matches('$')
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<String>()
        };
        let rows = |s: &str| {
            s.chars()
                .skip_while(|c| *c == '$' || c.is_ascii_alphabetic())
                .collect::<String>()
        };
        let a_row = rows(a);
        let pair =
            if a_row.trim_start_matches('$') == "1" && rows(b).trim_start_matches('$') == "65536" {
                Some(format!(
                    "{}:{}",
                    strip(a, &a_row).unwrap_or_default(),
                    strip(b, &rows(b)).unwrap_or_default()
                ))
            } else if cols(a) == "A" && cols(b) == "IV" {
                Some(format!("{}:{}", a_row, rows(b)))
            } else {
                None
            };
        out.push_str(&head[..start]);
        out.push_str(&pair.unwrap_or_else(|| format!("{a}:{b}")));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out.replace('$', "")
}

fn compare(ours: &Value<'_>, theirs: Option<&Data>) -> Option<&'static str> {
    let Some(theirs) = theirs else {
        return Some(match ours {
            Value::Text("") => "empty text vs missing",
            _ => "missing in calamine",
        });
    };
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0);
    match (ours, theirs) {
        (Value::Empty, Data::String(s)) if s.is_empty() => None,
        (Value::Empty, _) => Some("missing in amba-office"),
        (Value::Number(a), Data::Float(b)) => (!same(*a, *b)).then_some("number"),
        (Value::Number(a), Data::Int(b)) => (!same(*a, *b as f64)).then_some("number"),
        (Value::DateTime(d), Data::DateTime(t)) => {
            (!same(d.serial, t.as_f64())).then_some("date value")
        }
        (Value::DateTime(_), Data::Float(_) | Data::Int(_)) => Some("date detection: ours only"),
        (Value::Number(_), Data::DateTime(_)) => Some("date detection: calamine only"),
        (Value::Text(a), Data::String(b)) => (a != b).then_some("text"),
        (Value::Bool(a), Data::Bool(b)) => (a != b).then_some("bool"),
        (Value::Error(a), Data::Error(b)) => (*a != b.to_string()).then_some("error code"),
        _ => Some("kind"),
    }
}

fn a1((row, col): (u32, u32)) -> String {
    let mut n = col + 1;
    let mut s = Vec::new();
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    format!("{}{}", String::from_utf8(s).unwrap_or_default(), row + 1)
}
