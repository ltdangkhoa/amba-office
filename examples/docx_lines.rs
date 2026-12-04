//! Lays out Word documents and prints, as JSON, the text lines of every page: glyph runs
//! grouped by baseline, left to right. The docx fidelity harness
//! (`pnpm run fidelity:docx`) compares them with the lines of a reference renderer's PDF.
//!
//! ```text
//! cargo run -p amba-office --example docx_lines -- [--system-fonts] [--y] A.docx [B.docx ...] > lines.json
//! ```
//!
//! Output: `[{"file": "...", "pages": [["line text", ...], ...], "truncated": false}]`, or
//! `{"file": "...", "error": "..."}` for a file that cannot be laid out. Only the fonts
//! bundled in the crate are used, unless `--system-fonts` adds the machine's installed fonts
//! after them (as the app's Word viewer does). `--y` prefixes each line with its baseline
//! (`"123.4|text"`) for debugging.

use amba_office::display::Item;
use amba_office::docx_layout::{layout_docx, LayoutOptions};
use amba_office::text::FontLibrary;

/// Runs whose baselines are closer than this share a line (superscripts included).
const SAME_LINE: f32 = 4.5;

fn page_lines(list: &amba_office::display::DisplayList, with_y: bool) -> Vec<String> {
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
            let text = items.iter().map(|(_, t)| *t).collect::<String>();
            if with_y {
                format!("{y:.1}|{text}")
            } else {
                text
            }
        })
        .collect()
}

fn main() {
    let mut fonts = FontLibrary::bundled();
    let mut out = Vec::new();
    let mut with_y = false;
    for path in std::env::args().skip(1) {
        if path == "--system-fonts" {
            fonts.load_system_fonts();
            continue;
        }
        if path == "--y" {
            with_y = true;
            continue;
        }
        let entry = match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                layout_docx(&b, &fonts, &LayoutOptions::default()).map_err(|e| e.to_string())
            }) {
            Ok(doc) => serde_json::json!({
                "file": path,
                "pages": doc.pages.iter().map(|p| page_lines(&p.list, with_y)).collect::<Vec<_>>(),
                "truncated": doc.truncated,
            }),
            Err(e) => serde_json::json!({ "file": path, "error": e }),
        };
        out.push(entry);
    }
    println!("{}", serde_json::Value::Array(out));
}
