//! Engine of `pnpm run fidelity:bin` (BIN20): read, no-op save and op save of one binary
//! Office file (.xls, .xlsb, .doc, .ppt), each phase printed as one JSON line.
//!
//! ```text
//! cargo run -p amba-office --example fidelity_bin -- check FILE OUT_DIR
//! cargo run -p amba-office --example fidelity_bin -- paras FILE.docx|FILE.pptx
//! ```
//!
//! `check` writes the converted twin and the saved outputs into `OUT_DIR` (for the x2t
//! re-read in `scripts/office-fidelity/bin.mjs`) and prints, per phase:
//! - `read`: conversion result or refusal code, and for sheets the cells and formulas that
//!   match calamine's reading of the same file;
//! - `noop`: a save without edits through both gates (ledger, round trip, calamine), and
//!   whether the file (and for .xls the `Workbook` stream) came back byte-identical;
//! - `op:<name>`: a fixed small edit through both gates; the gates check that `convert(out)`
//!   equals the edited twin.
//!
//! A panic in any phase is caught and reported with its message and location.
//! `paras` prints the body paragraphs of a docx or pptx as a JSON array of strings; `cells`
//! compares the values and formulas of two xlsx packages (ours and x2t's conversion).

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
use std::time::Instant;

use amba_office::xlsx::read::{Formulas, Value, Workbook};
use calamine::{open_workbook_auto_from_rs, Data, Reader};
use serde_json::{json, Value as Json};

static PANIC: Mutex<Option<String>> = Mutex::new(None);

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        *PANIC.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("{msg} at {at}"));
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["check", file, out] => check(file, out),
        ["paras", file] => println!("{}", json!(paragraphs(file))),
        ["cells", ours, theirs] => println!("{}", xlsx_diff(ours, theirs)),
        _ => {
            eprintln!("usage: fidelity_bin check FILE OUT_DIR | paras DOCX|PPTX | cells OURS.xlsx THEIRS.xlsx");
            std::process::exit(2);
        }
    }
}

/// Runs `f`, turning a panic into `{"panic": "..."}`, and prints the phase's JSON line.
fn phase(name: &str, f: impl FnOnce() -> Json) -> Json {
    let start = Instant::now();
    let mut v = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        let msg = PANIC.lock().unwrap_or_else(|e| e.into_inner()).take();
        json!({ "ok": false, "panic": msg.unwrap_or_default() })
    });
    v["phase"] = json!(name);
    v["ms"] = json!(start.elapsed().as_millis() as u64);
    println!("{v}");
    v
}

fn refused(code: &str, reason: impl ToString) -> Json {
    let reason: String = reason.to_string().chars().take(200).collect();
    json!({ "ok": false, "code": code, "reason": reason })
}

fn check(file: &str, out: &str) {
    let input = std::fs::read(file).expect("read the input file");
    std::fs::create_dir_all(out).expect("create the output directory");
    let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(format!("{out}/{name}"), bytes).expect("write an output file")
    };
    match ext.as_str() {
        "xls" | "xlsb" => sheets(&ext, &input, &write),
        "doc" => doc(&input, &write),
        "ppt" => ppt(&input, &write),
        _ => {
            phase("read", || refused("unknown_extension", &ext));
        }
    }
}

fn sheets(ext: &str, input: &[u8], write: &dyn Fn(&str, &[u8])) {
    let xls = ext == "xls";
    let read = phase("read", || {
        let converted = if xls {
            amba_office::xls::convert(input)
                .map(|c| (c.xlsx, c.report.unsupported.len()))
                .map_err(|e| (e.code(), e.to_string()))
        } else {
            amba_office::xlsb::convert(input)
                .map(|c| (c.xlsx, c.report.unsupported.len()))
                .map_err(|e| (e.code(), e.to_string()))
        };
        match converted {
            Ok((xlsx, unsupported)) => {
                write("ours.xlsx", &xlsx);
                // calamine panics on some files; that is its finding, not ours.
                let mut v = catch_unwind(AssertUnwindSafe(|| calamine_diff(input, xlsx.clone())))
                    .unwrap_or_else(|_| {
                        let msg = PANIC.lock().unwrap_or_else(|e| e.into_inner()).take();
                        let names = Workbook::from_bytes(xlsx).map(|w| w.sheet_names());
                        let first = names.ok().and_then(|n| n.into_iter().next());
                        json!({ "first_sheet": first, "calamine_panic": msg })
                    });
                v["ok"] = json!(true);
                v["unsupported_formulas"] = json!(unsupported);
                v
            }
            Err((code, why)) => refused(code, why),
        }
    });
    if read["ok"] != json!(true) {
        return;
    }
    let edit = |ops: Json| {
        let ops = amba_office::xlsx::ops::parse_ops(&ops).expect("a valid op batch");
        if xls {
            amba_office::edit::edit_xls_bytes(input, &ops)
        } else {
            amba_office::edit::edit_xlsb_bytes(input, &ops)
        }
    };
    phase("noop", || {
        let ops = amba_office::xlsx::ops::parse_ops(&json!([])).unwrap_or_default();
        let r = if xls {
            amba_office::edit::edit_xls_bytes(input, &ops)
        } else {
            amba_office::edit::edit_xlsb_bytes(input, &ops)
        };
        match r {
            Ok(e) => {
                let mut v = json!({ "ok": true, "identical": e.bytes == input });
                if xls {
                    v["stream_identical"] =
                        json!(workbook_stream(input) == workbook_stream(&e.bytes));
                }
                v
            }
            Err(e) => refused(e.code, e.reason),
        }
    });
    let (sheet, last_row) = first_sheet(&read);
    let type_cell = json!([{ "op": "set_cells", "sheet": sheet,
        "cells": [{ "ref": format!("A{}", last_row + 2), "value": "AMBA" }], "style": { "bold": true } }]);
    let insert_row = json!([{ "op": "insert_rows", "sheet": sheet, "before": 1, "count": 1 }]);
    for (name, ops) in [("type", type_cell), ("insert_row", insert_row)] {
        phase(&format!("op:{name}"), || match edit(ops) {
            Ok(e) => {
                write(&format!("op-{name}.{ext}"), &e.bytes);
                json!({ "ok": true })
            }
            Err(e) => refused(e.code, e.reason),
        });
    }
}

fn first_sheet(read: &Json) -> (String, u64) {
    let sheet = read["first_sheet"].as_str().unwrap_or("Sheet1").to_string();
    (sheet, read["first_sheet_rows"].as_u64().unwrap_or(0))
}

/// The `Workbook` stream of an .xls compound file.
fn workbook_stream(bytes: &[u8]) -> Option<Vec<u8>> {
    let file =
        amba_office::cfb::Compound::open(bytes, &amba_office::cfb::Limits::default()).ok()?;
    file.stream("Workbook").ok()
}

/// Cells and formulas of the converted workbook that match calamine's reading of `input`.
fn calamine_diff(input: &[u8], xlsx: Vec<u8>) -> Json {
    let ours = match Workbook::from_bytes(xlsx) {
        Ok(w) => w,
        Err(e) => return json!({ "twin_error": e.to_string() }),
    };
    let names = ours.sheet_names();
    let first = names.first().cloned().unwrap_or_default();
    let mut first_rows = 0u32;
    let mut theirs = match open_workbook_auto_from_rs(Cursor::new(input.to_vec())) {
        Ok(t) => t,
        Err(e) => {
            return json!({ "first_sheet": first, "calamine_error": e.to_string() });
        }
    };
    let (mut cells, mut cells_same, mut formulas, mut formulas_same) =
        (0usize, 0usize, 0usize, 0usize);
    let mut formula_diffs = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let Ok(sheet) = ours.sheet_at(index, Formulas::Cached) else {
            continue;
        };
        let mut cal: HashMap<(u32, u32), Data> = HashMap::new();
        if let Ok(range) = theirs.worksheet_range(name) {
            let (r0, c0) = range.start().unwrap_or((0, 0));
            for (r, c, d) in range.used_cells() {
                cal.insert((r0 + r as u32, c0 + c as u32), d.clone());
            }
        }
        let mut cal_f: HashMap<(u32, u32), String> = HashMap::new();
        if let Ok(range) = theirs.worksheet_formula(name) {
            let (r0, c0) = range.start().unwrap_or((0, 0));
            for (r, c, f) in range.used_cells() {
                if !f.is_empty() {
                    cal_f.insert((r0 + r as u32, c0 + c as u32), f.clone());
                }
            }
        }
        for cell in sheet.cells() {
            let key = (cell.row, cell.col);
            if index == 0 {
                first_rows = first_rows.max(cell.row + 1);
            }
            if let Some(f) = cal_f.remove(&key) {
                formulas += 1;
                let norm = |s: &str| s.trim_start_matches('=').replace('$', "");
                if cell.formula.as_deref().map(norm) == Some(norm(&f)) {
                    formulas_same += 1;
                } else if formula_diffs.len() < 3 {
                    formula_diffs.push(json!([cell.formula, f]));
                }
            }
            let d = cal.remove(&key);
            if cell.value == Value::Empty && d.is_none() {
                continue;
            }
            cells += 1;
            cells_same += usize::from(same(&cell.value, d.as_ref()));
        }
        cells += cal.len();
        formulas += cal_f.len();
    }
    json!({ "first_sheet": first, "first_sheet_rows": first_rows,
        "cells": cells, "cells_same": cells_same, "formulas": formulas, "formulas_same": formulas_same, "formula_diffs": formula_diffs })
}

/// Values and formulas of `ours` that equal `theirs`, sheet by sheet in order; formulas are
/// compared without `$`, spaces and case.
fn xlsx_diff(ours: &str, theirs: &str) -> Json {
    let open = |p: &str| {
        std::fs::read(p)
            .ok()
            .and_then(|b| Workbook::from_bytes(b).ok())
    };
    let (Some(a), Some(b)) = (open(ours), open(theirs)) else {
        return json!({ "error": "cannot open" });
    };
    let norm = |f: &str| {
        f.trim_start_matches('=')
            .replace(['$', ' '], "")
            .to_uppercase()
    };
    let (mut cells, mut cells_same, mut formulas, mut formulas_same) =
        (0usize, 0usize, 0usize, 0usize);
    let mut diffs = Vec::new();
    for index in 0..a.sheet_names().len().min(b.sheet_names().len()) {
        let (Ok(sa), Ok(sb)) = (
            a.sheet_at(index, Formulas::Cached),
            b.sheet_at(index, Formulas::Cached),
        ) else {
            continue;
        };
        let mut theirs: HashMap<(u32, u32), _> = sb.cells().map(|c| ((c.row, c.col), c)).collect();
        for c in sa.cells() {
            let t = theirs.remove(&(c.row, c.col));
            let value = t.as_ref().map_or(Value::Empty, |t| t.value);
            if c.value != Value::Empty || value != Value::Empty {
                cells += 1;
                cells_same += usize::from(c.value == value);
            }
            let tf = t.as_ref().and_then(|t| t.formula.as_deref());
            if c.formula.is_some() || tf.is_some() {
                formulas += 1;
                if c.formula.as_deref().map(norm) == tf.map(norm) {
                    formulas_same += 1;
                } else if diffs.len() < 3 {
                    diffs.push(json!([c.formula, tf]));
                }
            }
        }
        for t in theirs.values() {
            cells += usize::from(t.value != Value::Empty);
            formulas += usize::from(t.formula.is_some());
        }
    }
    json!({ "cells": cells, "cells_same": cells_same, "formulas": formulas,
        "formulas_same": formulas_same, "formula_diffs": diffs })
}

fn same(ours: &Value<'_>, theirs: Option<&Data>) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
    match (ours, theirs) {
        (Value::Text(""), None) => true,
        (Value::Empty, Some(Data::String(s))) => s.is_empty(),
        (Value::Number(a), Some(Data::Float(b))) => near(*a, *b),
        (Value::Number(a), Some(Data::Int(b))) => near(*a, *b as f64),
        (Value::Number(a), Some(Data::DateTime(t))) => near(*a, t.as_f64()),
        (Value::DateTime(d), Some(Data::DateTime(t))) => near(d.serial, t.as_f64()),
        (Value::DateTime(d), Some(Data::Float(b))) => near(d.serial, *b),
        (Value::Text(a), Some(Data::String(b))) => a == b,
        (Value::Bool(a), Some(Data::Bool(b))) => a == b,
        (Value::Error(a), Some(Data::Error(b))) => *a == b.to_string(),
        _ => false,
    }
}

fn doc(input: &[u8], write: &dyn Fn(&str, &[u8])) {
    use amba_office::edit_docx::{edit_doc_with, edit_docx_bytes};
    let read = phase("read", || match amba_office::doc::convert(input) {
        Ok(c) => {
            write("ours.docx", &c.docx);
            json!({ "ok": true })
        }
        Err(e) => refused(e.code(), e),
    });
    if read["ok"] != json!(true) {
        return;
    }
    let run = |ops: Json| {
        edit_doc_with(
            input,
            move |twin: &[u8]| {
                let ops = amba_office::docx::ops::parse_ops(&ops)?;
                edit_docx_bytes(twin, &ops, false, None, false)
            },
            |_| {},
        )
    };
    phase("noop", || {
        let r = edit_doc_with(
            input,
            |twin: &[u8]| edit_docx_bytes(twin, &[], false, None, false),
            |_| {},
        );
        match r {
            Ok(e) => {
                json!({ "ok": true, "identical": e.bytes == input, "unchanged": e.report.unchanged })
            }
            Err(e) => refused(e.code, e.reason),
        }
    });
    // Typing goes into the first paragraph from block 1 on: a table there is skipped, as a
    // user types beside it (BIN23); its cells are edited with set_cell.
    let type_word = |twin: &[u8]| {
        let mut block = 1;
        loop {
            let ops = json!([{ "op": "set_text", "block": block, "text": "AMBA" }]);
            let ops = amba_office::docx::ops::parse_ops(&ops)?;
            match edit_docx_bytes(twin, &ops, false, None, false) {
                Err(e) if e.to_string().contains("is a tbl") && block < 50 => block += 1,
                r => return r,
            }
        }
    };
    phase("op:type", || {
        match edit_doc_with(input, type_word, |_| {}) {
            Ok(e) => {
                write("op-type.doc", &e.bytes);
                json!({ "ok": true })
            }
            Err(e) => refused(e.code, e.reason),
        }
    });
    // Bold, italic and underline take the same CHPX path (BIN33).
    for name in ["bold", "italic", "underline"] {
        let ops = json!([{ "op": "format_runs", "target": { "block": 1 }, name: true }]);
        phase(&format!("op:{name}"), || match run(ops) {
            Ok(e) => {
                write(&format!("op-{name}.doc"), &e.bytes);
                json!({ "ok": true })
            }
            Err(e) => refused(e.code, e.reason),
        });
    }
}

fn ppt(input: &[u8], write: &dyn Fn(&str, &[u8])) {
    use amba_office::edit_pptx::{edit_ppt_with, edit_pptx_bytes};
    use amba_office::pptx::apply::Inputs;
    let read = phase("read", || match amba_office::ppt::convert(input) {
        Ok(c) => {
            write("ours.pptx", &c.pptx);
            json!({ "ok": true, "slides": c.index.slides.len() })
        }
        Err(e) => refused(e.code(), e),
    });
    if read["ok"] != json!(true) {
        return;
    }
    let run = |ops: Json| {
        edit_ppt_with(
            input,
            move |twin| {
                let ops = amba_office::pptx::ops::parse_ops(&ops)?;
                let e = edit_pptx_bytes(twin, &ops, &Inputs::default(), false)?;
                Ok((e.bytes, e.scope))
            },
            |_| {},
        )
    };
    phase("noop", || {
        let r = edit_ppt_with(
            input,
            |twin| Ok((twin.to_vec(), Default::default())),
            |_| {},
        );
        match r {
            Ok(e) => json!({ "ok": true, "identical": e.bytes == input }),
            Err(e) => refused(e.code, e.reason),
        }
    });
    // Type a word into slide 1's title, or its notes when it has no title placeholder. A deck
    // without slides has nowhere to type: skipped, not counted.
    if read["slides"] == json!(0) {
        phase("op:type", || json!({ "skip": "no slides" }));
        return;
    }
    phase("op:type", || {
        let title =
            json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "AMBA" }]);
        let notes = json!([{ "op": "set_notes", "slide": 1, "text": "AMBA" }]);
        let r = match run(title) {
            Err(e) if e.code == "ppt_edit_failed" => run(notes),
            r => r,
        };
        match r {
            Ok(e) => {
                write("op-type.ppt", &e.bytes);
                json!({ "ok": true })
            }
            Err(e) => refused(e.code, e.reason),
        }
    });
}

/// Body paragraphs of a docx (`word/document.xml`) or pptx (slides in number order), with
/// white space collapsed and empty paragraphs left out.
fn paragraphs(file: &str) -> Vec<String> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    let docx = file.to_ascii_lowercase().ends_with(".docx");
    let mut parts: Vec<(u32, String)> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter_map(|n| {
            if docx {
                (n == "word/document.xml").then(|| (0, n.to_string()))
            } else {
                let num = n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?;
                num.parse().ok().map(|k| (k, n.to_string()))
            }
        })
        .collect();
    parts.sort();
    let (p, t) = if docx {
        (&b"w:p"[..], &b"w:t"[..])
    } else {
        (&b"a:p"[..], &b"a:t"[..])
    };
    let mut out = Vec::new();
    for (_, name) in parts {
        let mut xml = String::new();
        if zip
            .by_name(&name)
            .map(|mut f| f.read_to_string(&mut xml))
            .is_err()
        {
            continue;
        }
        collect_paragraphs(&xml, p, t, &mut out);
    }
    out
}

fn collect_paragraphs(xml: &str, p: &[u8], t: &[u8], out: &mut Vec<String>) {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack: Vec<String> = Vec::new();
    let mut in_text = false;
    let push = |s: String, out: &mut Vec<String>| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if !s.is_empty() {
            out.push(s);
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref().as_bytes() == p => stack.push(String::new()),
            Ok(Event::End(e)) if e.name().as_ref().as_bytes() == p => {
                if let Some(s) = stack.pop() {
                    push(s, out);
                }
            }
            Ok(Event::Start(e)) if e.name().as_ref().as_bytes() == t => in_text = true,
            Ok(Event::End(e)) if e.name().as_ref().as_bytes() == t => in_text = false,
            Ok(Event::Empty(e))
                if matches!(e.name().as_ref().as_bytes(), b"w:tab" | b"w:br" | b"a:br") =>
            {
                if let Some(s) = stack.last_mut() {
                    s.push(' ');
                }
            }
            Ok(Event::Text(x)) if in_text => {
                if let Some(s) = stack.last_mut() {
                    s.push_str(&x);
                }
            }
            Ok(Event::GeneralRef(r)) if in_text => {
                let reference = format!("&{};", &*r);
                if let (Some(s), Ok(text)) =
                    (stack.last_mut(), quick_xml::escape::unescape(&reference))
                {
                    s.push_str(&text);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}
