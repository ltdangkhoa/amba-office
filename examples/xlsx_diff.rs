//! Cell-by-cell diff of the values reader `amba_office::xlsx::read` against calamine
//! (TASK-901), before an app call site moves from calamine to the reader.
//!
//!   cargo run -p amba-office --example xlsx_diff -- [--show N] <file or dir>...
//!
//! Directories are searched recursively for `.xlsx` / `.xlsm`; two generated edge-case books
//! (1900 and 1904 date systems, see `edge_book`) are always added. Every sheet of every book is
//! read with both readers and each cell that holds a value in either is compared. The report
//! lists per file the cells compared and the differences by category, then totals and up to
//! `--show` examples per category (default 5). `pnpm run xlsx:diff` runs it on the QA
//! fixtures and the repository's test workbooks.
//!
//! Categories marked "intentional" are documented behaviour of the reader, not bugs. Exit
//! status 1 when any other category is non-empty.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use amba_office::verifier::package::Package;
use amba_office::xlsx::read::{Formulas, Source, Value, Workbook};
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook as Writer};

/// Relative tolerance for numbers (calamine and Rust parse the same text, so 0 is expected).
const TOLERANCE: f64 = 1e-12;

/// Categories that are intended differences (see `TASK-901.md`).
const INTENTIONAL: &[&str] = &[
    "uncached formula",
    "calamine cannot read the sheet",
    "_xHHHH_ escape decoded",
];

#[derive(Default)]
struct Report {
    cells: usize,
    /// Cells compared per value kind (ours), to show what the corpus covers.
    kinds: BTreeMap<&'static str, usize>,
    by_category: BTreeMap<String, Vec<String>>,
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

    let mut total = Report::default();
    let edge = [false, true].map(|date1904| {
        (
            format!("<edge cases, date1904={date1904}>"),
            edge_book(date1904),
        )
    });
    let books = files
        .iter()
        .map(|f| {
            (
                f.display().to_string(),
                std::fs::read(f).map_err(|e| e.to_string()),
            )
        })
        .chain(edge.into_iter().map(|(n, b)| (n, Ok(b))));
    let count = files.len() + 2;
    for (label, bytes) in books {
        let report = match bytes {
            Ok(b) => diff_bytes(b),
            Err(e) => {
                let mut r = Report::default();
                r.add("unreadable file", e);
                r
            }
        };
        let summary: Vec<String> = report
            .by_category
            .iter()
            .map(|(k, v)| format!("{k}: {}", v.len()))
            .collect();
        println!(
            "{label}  cells {}  {}",
            report.cells,
            if summary.is_empty() {
                "same".to_string()
            } else {
                summary.join(", ")
            }
        );
        total.cells += report.cells;
        for (k, n) in report.kinds {
            *total.kinds.entry(k).or_default() += n;
        }
        for (k, v) in report.by_category {
            let name = label.rsplit('/').next().unwrap_or(&label);
            total
                .by_category
                .entry(k)
                .or_default()
                .extend(v.into_iter().map(|e| format!("{name} {e}")));
        }
    }

    println!("\n{} files, {} cells compared", count, total.cells);
    let kinds: Vec<String> = total
        .kinds
        .iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect();
    println!("  by kind (ours): {}", kinds.join(", "));
    let mut unexpected = false;
    for (k, v) in &total.by_category {
        let intentional = INTENTIONAL.contains(&k.as_str());
        unexpected |= !intentional;
        let tag = if intentional { " (intentional)" } else { "" };
        println!("  {k}{tag}: {}", v.len());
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
    } else if matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("xlsx" | "xlsm")
    ) && !path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("~$"))
    {
        out.push(path.to_path_buf());
    }
}

fn diff_bytes(bytes: Vec<u8>) -> Report {
    let mut report = Report::default();
    let mut theirs: Xlsx<_> = match open_workbook_from_rs(Cursor::new(bytes.clone())) {
        Ok(wb) => wb,
        Err(e) => {
            report.add("calamine cannot open", e.to_string());
            return report;
        }
    };
    let ours = match Workbook::from_bytes(bytes) {
        Ok(wb) => wb,
        Err(e) => {
            report.add("amba-office cannot open", e);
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
                report.add("amba-office cannot read the sheet", format!("{name}: {e}"));
                continue;
            }
        };
        let range = match theirs.worksheet_range(name) {
            Ok(r) => r,
            Err(e) => {
                report.add("calamine cannot read the sheet", format!("{name}: {e}"));
                continue;
            }
        };
        let (r0, c0) = range.start().unwrap_or((0, 0));
        let mut cal: HashMap<(u32, u32), &Data> = HashMap::new();
        for (r, c, d) in range.used_cells() {
            cal.insert((r0 + r as u32, c0 + c as u32), d);
        }
        for cell in sheet.cells() {
            let key = (cell.row, cell.col);
            let theirs = cal.remove(&key);
            if cell.value == Value::Empty && theirs.is_none() {
                continue;
            }
            report.cells += 1;
            *report.kinds.entry(kind(&cell.value)).or_default() += 1;
            let at = format!("{name}!{}", a1(key));
            if let Some(category) = compare(&cell.value, cell.source, theirs) {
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
    }
    report
}

/// The category of a difference, or `None` when both readers agree.
fn compare(ours: &Value<'_>, source: Source, theirs: Option<&Data>) -> Option<&'static str> {
    let Some(theirs) = theirs else {
        return Some(match ours {
            Value::Text("") => "empty text vs missing",
            _ => "missing in calamine",
        });
    };
    let same_number = |a: f64, b: f64| (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0);
    match (ours, theirs) {
        (Value::Empty, _) if source == Source::Uncached => Some("uncached formula"),
        (Value::Empty, _) => Some("missing in amba-office"),
        (Value::Number(a), Data::Float(b)) => (!same_number(*a, *b)).then_some("number"),
        (Value::Number(a), Data::Int(b)) => (!same_number(*a, *b as f64)).then_some("number"),
        (Value::DateTime(d), Data::DateTime(t)) => {
            (!same_number(d.serial, t.as_f64())).then_some("date value")
        }
        (Value::DateTime(_), Data::Float(_) | Data::Int(_)) => Some("date detection: ours only"),
        (Value::Number(_), Data::DateTime(_)) => Some("date detection: calamine only"),
        (Value::Text(a), Data::String(b) | Data::DateTimeIso(b) | Data::DurationIso(b)) => (a != b)
            .then_some(if *a == unescape(b) {
                "_xHHHH_ escape decoded"
            } else if a.trim() == b.trim() {
                "text whitespace"
            } else {
                "text"
            }),
        (Value::Bool(a), Data::Bool(b)) => (a != b).then_some("bool"),
        (Value::Error(a), Data::Error(b)) => (*a != b.to_string()).then_some("error code"),
        _ => Some("kind"),
    }
}

/// Cells the generated corpora rarely hold: booleans, every error literal, rich text with
/// phonetic runs, inline strings, shared formulas, ISO dates, durations, empty formula
/// strings, in the 1900 or the 1904 date system.
fn edge_book(date1904: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    for (c, code) in ["yyyy-mm-dd", "[h]:mm", "h:mm:ss", "#,##0.00"]
        .iter()
        .enumerate()
    {
        let f = Format::new().set_num_format(*code);
        ws.write_number_with_format(0, c as u16, 1.0, &f)
            .expect("format");
    }
    ws.write_string(1, 0, "x").expect("string");
    let mut p = Package::open(wb.save_to_buffer().expect("book")).expect("package");
    let errors = [
        "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
    ];
    let mut rows =
        String::from(r#"<row r="1"><c r="A1" t="b"><v>1</v></c><c r="B1" t="b"><v>0</v></c>"#);
    for (i, e) in errors.iter().enumerate() {
        let col = (b'C' + i as u8) as char;
        rows.push_str(&format!(r#"<c r="{col}1" t="e"><v>{e}</v></c>"#));
    }
    rows.push_str(concat!(
        r#"</row><row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" t="s"><v>1</v></c>"#,
        r#"<c r="C2" t="inlineStr"><is><r><t>Đơn </t></r><r><rPr><i/></rPr><t>giá</t></r></is></c>"#,
        r#"<c r="D2" t="inlineStr"><is><t xml:space="preserve"> lề </t></is></c>"#,
        r#"<c r="E2" t="str"><f>""</f><v></v></c><c r="F2" t="d"><v>2024-02-29T00:00:00</v></c></row>"#,
        r#"<row r="3"><c r="A3" s="1"><v>0</v></c><c r="B3" s="1"><v>60</v></c><c r="C3" s="1"><v>45000.75</v></c>"#,
        r#"<c r="D3" s="2"><v>1.5</v></c><c r="E3" s="3"><v>0.999988426</v></c><c r="F3" s="4"><v>-1234.5</v></c></row>"#,
        r#"<row r="4"><c r="A4"><v>1</v></c><c r="B4"><f t="shared" ref="B4:B6" si="0">A4*2</f><v>2</v></c></row>"#,
        r#"<row r="5"><c r="A5"><v>2</v></c><c r="B5"><f t="shared" si="0"/><v>4</v></c></row>"#,
        r#"<row r="6"><c r="A6"><v>1E+300</v></c><c r="B6"><f t="shared" si="0"/><v>2E+300</v></c></row>"#,
    ));
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    );
    p.write("xl/worksheets/sheet1.xml", sheet.into_bytes());
    let sst = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        r#"<si><r><t xml:space="preserve">Tổng </t></r><r><rPr><b/></rPr><t>cộng</t></r><rPh sb="0" eb="2"><t>ソウ</t></rPh></si>"#,
        r#"<si><t>東京_x000D_</t><rPh sb="0" eb="2"><t>トウキョウ</t></rPh></si></sst>"#,
    );
    p.write("xl/sharedStrings.xml", sst.as_bytes().to_vec());
    if date1904 {
        let xml = String::from_utf8(p.read("xl/workbook.xml").expect("workbook")).expect("utf-8");
        let xml = xml.replacen("<workbookPr", r#"<workbookPr date1904="1""#, 1);
        p.write("xl/workbook.xml", xml.into_bytes());
    }
    p.save().expect("save")
}

/// `s` with OOXML's `_xHHHH_` character escapes decoded (calamine keeps them in shared
/// strings).
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("_x") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let code = tail.get(2..6).filter(|_| tail.get(6..7) == Some("_"));
        match code
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.push(c);
                rest = &tail[7..];
            }
            None => {
                out.push_str("_x");
                rest = &tail[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn kind(v: &Value<'_>) -> &'static str {
    match v {
        Value::Empty => "empty",
        Value::Number(_) => "number",
        Value::Text(_) => "text",
        Value::Bool(_) => "bool",
        Value::Error(_) => "error",
        Value::DateTime(_) => "date",
    }
}

fn a1((row, col): (u32, u32)) -> String {
    format!(
        "{}{}",
        amba_office::a1::col_idx_to_letters(col as usize + 1),
        row + 1
    )
}
