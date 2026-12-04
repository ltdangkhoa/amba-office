//! Parity of [`super::SheetGrid`] with the app's canvas geometry: both run the case table in
//! `tests/fixtures/sheet_hit_cases.json` (the TS side in `geometry.spec.ts`).

use serde::Deserialize;

use super::{AxisRun, CellRange, Frozen, SheetHit, SheetLayout};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    first: u32,
    last: u32,
    size: f64,
    hidden: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrozenJson {
    rows: u32,
    cols: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Merge {
    first_row: u32,
    first_col: u32,
    last_row: u32,
    last_col: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutJson {
    last_row: Option<u32>,
    last_col: Option<u32>,
    default_row_height: f64,
    default_col_width: f64,
    default_col_width_px: u32,
    #[serde(default = "seven")]
    max_digit_width: f64,
    rows_hidden_by_default: bool,
    rows: Vec<Run>,
    cols: Vec<Run>,
    frozen: Option<FrozenJson>,
    show_grid_lines: bool,
    merges: Vec<Merge>,
}

#[derive(Deserialize)]
#[serde(tag = "area", rename_all = "camelCase")]
enum HitJson {
    Cell { row: u32, col: u32 },
    RowHeader { row: u32 },
    ColHeader { col: u32 },
    Corner,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    x: f64,
    y: f64,
    scroll_left: f64,
    scroll_top: f64,
    hit: HitJson,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    layout: LayoutJson,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Fixture {
    layouts: Vec<Named>,
}

fn runs(r: &[Run]) -> Vec<AxisRun> {
    r.iter()
        .map(|r| AxisRun {
            first: r.first,
            last: r.last,
            size: r.size,
            hidden: r.hidden,
        })
        .collect()
}

fn seven() -> f64 {
    7.0
}

fn layout(l: &LayoutJson) -> SheetLayout {
    SheetLayout {
        last_row: l.last_row,
        last_col: l.last_col,
        default_row_height: l.default_row_height,
        default_col_width: l.default_col_width,
        default_col_width_px: l.default_col_width_px,
        max_digit_width: l.max_digit_width,
        rows_hidden_by_default: l.rows_hidden_by_default,
        rows: runs(&l.rows),
        cols: runs(&l.cols),
        frozen: l.frozen.as_ref().map(|f| Frozen {
            rows: f.rows,
            cols: f.cols,
            top_left: None,
        }),
        show_grid_lines: l.show_grid_lines,
        zoom: None,
        merges: l
            .merges
            .iter()
            .map(|m| CellRange {
                first_row: m.first_row,
                first_col: m.first_col,
                last_row: m.last_row,
                last_col: m.last_col,
            })
            .collect(),
    }
}

#[test]
fn hits_match_the_shared_case_table() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/sheet_hit_cases.json"
    ))
    .unwrap();
    let fixture: Fixture = serde_json::from_str(&text).unwrap();
    let mut n = 0;
    for named in &fixture.layouts {
        let l = layout(&named.layout);
        let grid = l.grid();
        for (i, c) in named.cases.iter().enumerate() {
            let want = match c.hit {
                HitJson::Cell { row, col } => SheetHit::Cell { row, col },
                HitJson::RowHeader { row } => SheetHit::RowHeader { row },
                HitJson::ColHeader { col } => SheetHit::ColHeader { col },
                HitJson::Corner => SheetHit::Corner,
            };
            assert_eq!(
                grid.hit(c.x, c.y, c.scroll_left, c.scroll_top),
                want,
                "{} case {i}",
                named.name
            );
            if c.scroll_left == 0.0 && c.scroll_top == 0.0 {
                let cell = match want {
                    SheetHit::Cell { row, col } => Some((row, col)),
                    _ => None,
                };
                assert_eq!(l.cell_at(c.x, c.y), cell, "{} case {i}", named.name);
            }
            n += 1;
        }
    }
    assert!(n >= 15);
}

#[test]
fn grid_sizes_follow_the_canvas() {
    let l = layout(&serde_json::from_str::<LayoutJson>(
        r#"{"lastRow":9,"lastCol":4,"defaultRowHeight":15,"defaultColWidth":9.140625,"defaultColWidthPx":64,"rowsHiddenByDefault":false,
            "rows":[],"cols":[{"first":1,"last":1,"size":20,"hidden":false}],"frozen":null,"showGridLines":true,"merges":[]}"#,
    )
    .unwrap());
    let g = l.grid();
    assert_eq!((g.row_count(), g.col_count()), (100, 26));
    assert_eq!(g.header_width(), 37.0);
    assert_eq!((g.col_x(1), g.col_x(2), g.row_y(3)), (64.0, 204.0, 60.0));
    assert_eq!(super::col_width_px(9.140625, 7.0), 64);
    assert_eq!(super::row_height_px(15.0), 20.0);
    assert!(g.merge_at(0, 0).is_none());
}
