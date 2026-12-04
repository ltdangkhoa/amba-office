//! Engine of `pnpm run fidelity:doc` (BIN36): lays out one Word file as the app's viewer
//! does (a `.doc` through its docx twin; bundled fonts, then the machine's), writes the first
//! pages as a PDF for rasterizing, and prints one JSON object.
//!
//! ```text
//! cargo run -p amba-office --example doc_render -- [--max-pages N] [--twin OUT.docx] FILE OUT.pdf
//! ```
//!
//! Output: `{"pages": [[[y, "line text"], ...], ...], "sizes": [[w, h], ...], "truncated",
//! "report", "features"}` or `{"error": "..."}`. Lines are glyph runs grouped by baseline,
//! left to right, as in the `docx_lines` example. `report` is the `.doc` converter's report
//! (absent for a docx); `features` counts markup in the docx package that the harness uses to
//! label failing pages (tables, lists, pictures, fields, legacy Vietnamese fonts, …).

use std::io::{Cursor, Read};

use amba_office::display::{DisplayList, Item};
use amba_office::docx_layout::{layout_docx, LayoutOptions};
use amba_office::text::FontLibrary;
use serde_json::{json, Value};

/// Runs whose baselines are closer than this share a line (superscripts included).
const SAME_LINE: f32 = 4.5;

fn page_lines(list: &DisplayList) -> Vec<(f32, String)> {
    let mut runs: Vec<(f32, f32, &str)> = list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) if !g.text.trim().is_empty() => Some((g.y, g.x, g.text.as_str())),
            _ => None,
        })
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut lines: Vec<(f32, Vec<(f32, &str)>)> = Vec::new();
    for (y, x, t) in runs {
        match lines.last_mut() {
            Some((y0, items)) if y - *y0 < SAME_LINE => items.push((x, t)),
            _ => lines.push((y, vec![(x, t)])),
        }
    }
    lines
        .into_iter()
        .map(|(y, mut items)| {
            items.sort_by(|a, b| a.0.total_cmp(&b.0));
            (
                (y * 10.0).round() / 10.0,
                items.iter().map(|(_, t)| *t).collect(),
            )
        })
        .collect()
}

/// Occurrences of each marker in the package's XML parts, plus header/footer part counts.
fn features(docx: &[u8]) -> Value {
    const MARKERS: &[(&str, &str)] = &[
        ("tables", "<w:tbl>"),
        ("gridSpan", "<w:gridSpan"),
        ("vMerge", "<w:vMerge"),
        ("numPr", "<w:numPr>"),
        ("drawing", "<w:drawing>"),
        ("anchor", "<wp:anchor"),
        ("vml", "<w:pict>"),
        ("txbx", "txbxContent>"),
        ("fldChar", "<w:fldChar"),
        ("fldSimple", "<w:fldSimple"),
        ("toc", " TOC "),
        ("sectPr", "<w:sectPr"),
        ("cols", "<w:cols w:num="),
        ("cols1", "<w:cols w:num=\"1\""),
        ("tblpPr", "<w:tblpPr"),
        ("framePr", "<w:framePr"),
        ("footnoteRef", "<w:footnoteReference"),
        ("endnoteRef", "<w:endnoteReference"),
        ("highlight", "<w:highlight"),
        ("shd", "<w:shd"),
        ("color", "<w:color"),
        ("vnFont", "w:ascii=\".Vn"),
        ("vniFont", "w:ascii=\"VNI-"),
        ("symFont", "<w:sym "),
        ("eastAsia", "w:eastAsia=\""),
    ];
    let mut counts = serde_json::Map::new();
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(docx)) else {
        return json!({});
    };
    let (mut headers, mut footers, mut metafiles) = (0, 0, 0);
    for i in 0..zip.len() {
        let Ok(mut f) = zip.by_index(i) else { continue };
        let Ok(name) = f.name().map(|n| n.to_ascii_lowercase()) else {
            continue;
        };
        headers += usize::from(name.starts_with("word/header"));
        footers += usize::from(name.starts_with("word/footer"));
        metafiles += usize::from(name.ends_with(".wmf") || name.ends_with(".emf"));
        if !name.ends_with(".xml") || !name.starts_with("word/") {
            continue;
        }
        let mut xml = String::new();
        if f.read_to_string(&mut xml).is_err() {
            continue;
        }
        let story = name.starts_with("word/document")
            || name.starts_with("word/header")
            || name.starts_with("word/footer")
            || name.starts_with("word/footnotes");
        for (key, marker) in MARKERS {
            let n = if story || key.ends_with("Font") || *key == "eastAsia" {
                xml.matches(marker).count()
            } else {
                0
            };
            let e = counts.entry(*key).or_insert(json!(0));
            *e = json!(e.as_u64().unwrap_or(0) + n as u64);
        }
    }
    // Only sections with two or more columns count.
    let one = counts.remove("cols1").and_then(|v| v.as_u64()).unwrap_or(0);
    if let Some(cols) = counts.get_mut("cols") {
        *cols = json!(cols.as_u64().unwrap_or(0).saturating_sub(one));
    }
    counts.insert("headers".into(), json!(headers));
    counts.insert("footers".into(), json!(footers));
    counts.insert("metafiles".into(), json!(metafiles));
    Value::Object(counts)
}

fn render(path: &str, pdf: &str, max_pages: usize, twin: Option<&str>) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (docx, report) = if path.to_ascii_lowercase().ends_with(".doc") {
        let c = amba_office::doc::convert(&bytes).map_err(|e| format!("{}: {e}", e.code()))?;
        let r = &c.report;
        let report = json!({
            "tables": r.tables,
            "paragraphs": r.paragraphs,
            "metafilePlaceholders": r.metafile_placeholders,
            "left": r.left,
            "complex": r.complex,
        });
        (c.docx, report)
    } else {
        (bytes, Value::Null)
    };
    if let Some(twin) = twin {
        std::fs::write(twin, &docx).map_err(|e| e.to_string())?;
    }
    let mut fonts = FontLibrary::bundled();
    fonts.load_system_fonts();
    let doc = layout_docx(&docx, &fonts, &LayoutOptions::default()).map_err(|e| e.to_string())?;
    let lists: Vec<&DisplayList> = doc.lists().into_iter().take(max_pages).collect();
    if !lists.is_empty() {
        let out = amba_office::display::pdf::render_pdf(&lists, &fonts, &Default::default())
            .map_err(|e| format!("pdf: {e}"))?;
        std::fs::write(pdf, out).map_err(|e| e.to_string())?;
    }
    Ok(json!({
        "pages": doc.pages.iter().map(|p| page_lines(&p.list)).collect::<Vec<_>>(),
        "sizes": doc.pages.iter().map(|p| [p.list.width, p.list.height]).collect::<Vec<_>>(),
        "truncated": doc.truncated,
        "report": report,
        "features": features(&docx),
    }))
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut max_pages = 30;
    if let Some(i) = args.iter().position(|a| a == "--max-pages") {
        max_pages = args.get(i + 1).and_then(|n| n.parse().ok()).unwrap_or(30);
        args.drain(i..(i + 2).min(args.len()));
    }
    let mut twin = None;
    if let Some(i) = args.iter().position(|a| a == "--twin") {
        twin = args.get(i + 1).cloned();
        args.drain(i..(i + 2).min(args.len()));
    }
    let [file, pdf] = &args[..] else {
        eprintln!("usage: doc_render [--max-pages N] [--twin OUT.docx] FILE OUT.pdf");
        std::process::exit(2);
    };
    let out =
        render(file, pdf, max_pages, twin.as_deref()).unwrap_or_else(|e| json!({ "error": e }));
    println!("{out}");
}
