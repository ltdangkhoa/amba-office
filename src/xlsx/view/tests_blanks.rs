//! Runs of styled empty cells (X5): the parse (fast read included) and the store give the
//! cells the file wrote, and only empty cells that add a format stretch the shown range.

use std::sync::Arc;

use super::corpus::{styled_blanks_book, STYLED_BLANKS_VALUE_COLS};
use super::{CellValue, SharedStrings, ViewSheet, ViewWorkbook};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1)) as u32
    }
}

fn letters(mut n: u32) -> String {
    let mut s = Vec::new();
    n += 1;
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

/// A random sheet: rows of numbers, booleans and empty cells in runs of mixed styles, written
/// in the forms a producer may use (quotes, spaces, line breaks, `<c></c>`, a cell without
/// `r`, empty cells with `t`). With the cells as (row, col, style, value).
#[allow(clippy::type_complexity)]
fn random_sheet(g: &mut Rng) -> (String, Vec<(u32, u32, u32, Option<f64>)>) {
    let mut xml = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    let mut cells = Vec::new();
    let mut row = g.below(3);
    for _ in 0..1 + g.below(12) {
        xml.push_str(&format!(r#"<row r="{}">"#, row + 1));
        let mut col = g.below(4);
        for _ in 0..g.below(9) {
            let long = g.below(3) == 0;
            let n = 1 + g.below(if long { 300 } else { 6 });
            let style = g.below(4);
            let value = g.below(3) == 0;
            for _ in 0..n {
                let r = format!("{}{}", letters(col), row + 1);
                let sep = ["", "\n  ", " "][g.below(3) as usize];
                xml.push_str(sep);
                if value {
                    let v = g.below(1000);
                    xml.push_str(&format!(r#"<c r="{r}" s="{style}"><v>{v}</v></c>"#));
                    cells.push((row, col, style, Some(f64::from(v))));
                } else {
                    let tag = match g.below(7) {
                        0 => format!(r#"<c s='{style}' r='{r}' />"#),
                        1 => format!(r#"<c r="{r}" s="{style}"></c>"#),
                        2 => format!(r#"<c r="{r}" s="{style}" t="s"/>"#),
                        3 if style == 0 => format!(r#"<c r="{r}"/>"#),
                        _ => format!(r#"<c r="{r}" s="{style}"/>"#),
                    };
                    xml.push_str(&tag);
                    cells.push((row, col, style, None));
                }
                col += 1;
            }
            col += g.below(3);
        }
        xml.push_str("</row>");
        row += 1 + g.below(3);
    }
    xml.push_str("</sheetData></worksheet>");
    (xml, cells)
}

#[test]
fn sheets_with_runs_of_empty_cells_read_the_cells_written() {
    for seed in 1..300u64 {
        let mut g = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (xml, want) = random_sheet(&mut g);
        let s = ViewSheet::parse(xml.as_bytes(), Arc::new(SharedStrings::default())).unwrap();
        let got: Vec<_> = s
            .cells_in(0..u32::MAX, 0..u32::MAX)
            .map(|c| {
                let v = match c.value {
                    CellValue::Number(n) => Some(n),
                    CellValue::Empty => None,
                    v => panic!("seed {seed}: {v:?}"),
                };
                (c.row, c.col, c.style, v)
            })
            .collect();
        assert_eq!(got, want, "seed {seed}\n{xml}");
        assert_eq!(s.cell_count(), want.len(), "seed {seed}");
        assert!(s.held_cell_count() <= want.len(), "seed {seed}");
        for _ in 0..40 {
            let (r, c) = (g.below(40), g.below(400));
            let hit = want.iter().find(|x| (x.0, x.1) == (r, c));
            let cell = s.cell(r, c).map(|c| (c.row, c.col, c.style));
            assert_eq!(
                cell,
                hit.map(|x| (x.0, x.1, x.2)),
                "seed {seed}: ({r}, {c})"
            );
        }
        for _ in 0..20 {
            let (r0, c0) = (g.below(30), g.below(300));
            let (rows, cols) = (r0..r0 + g.below(10), c0..c0 + g.below(80));
            let tile = s.tile(rows.clone(), cols.clone());
            let inside: Vec<_> = want
                .iter()
                .filter(|x| rows.contains(&x.0) && cols.contains(&x.1))
                .map(|x| (x.0, x.1, x.2))
                .collect();
            let got: Vec<_> = tile.cells.iter().map(|c| (c.row, c.col, c.style)).collect();
            assert_eq!(got, inside, "seed {seed}: {rows:?} x {cols:?}");
        }
        // Find and stats walk only the cells with a value.
        let values = s
            .scan_values(0..u32::MAX, 0..u32::MAX)
            .filter(|c| !c.value.is_empty());
        assert_eq!(
            values.count(),
            want.iter().filter(|x| x.3.is_some()).count(),
            "seed {seed}"
        );
    }
}

/// The used range counts every cell (as Excel's does); the shown range, and so the
/// layout's extent, stops at the values and the empty cells that add a visible format.
#[test]
fn styled_blanks_stretch_the_used_range_not_the_extent() {
    let wb = ViewWorkbook::from_bytes(styled_blanks_book(120, 300)).unwrap();
    let s = wb.sheet_at(0).unwrap();
    assert_eq!(s.cell_count(), 120 * 300);
    assert!(s.held_cell_count() < 4_000, "{}", s.held_cell_count());
    assert_eq!(s.used_range().map(|r| r.last_col), Some(299));
    assert_eq!(
        s.value_range().map(|r| r.last_col),
        Some(STYLED_BLANKS_VALUE_COLS - 1)
    );
    // Column 40 (index 39) has a column style of its own; border cells there show.
    assert_eq!(
        s.shown_range().map(|r| (r.last_row, r.last_col)),
        Some((119, 39))
    );
    let layout = super::sheet_layout(&s);
    assert_eq!(layout.last_col, Some(39));
    // A tile past the extent still paints the empty cells it covers.
    let tile = s.tile(4..5, 250..260);
    assert_eq!(tile.cells.len(), 10);
    assert!(tile
        .cells
        .iter()
        .all(|c| c.style == 5 && c.value.is_empty()));
}
