//! Changes of charts, pictures and shapes in both kinds of file, and what is refused.

use amba_office::ppt::test_writer::png;
use amba_office::xls::test_writer::picture_book;
use amba_office::xlsx::drawing_edit::Corner;
use rust_xlsxwriter::{Chart, ChartType, Image, Workbook};
use serde_json::json;

use super::*;
use crate::test_store::{refusal, Desk};
use crate::Actor;

/// `Data`: three numbers, a picture (0) and a chart of the numbers (1).
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..3u32 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    let image = Image::new_from_buffer(&png()).unwrap();
    s.insert_image(1, 3, &image).unwrap();
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("Data!$A$1:$A$3");
    s.insert_chart(6, 3, &chart).unwrap();
    wb.save_to_buffer().unwrap()
}

/// A box over rows 9–12 and columns E–G.
fn placement() -> Placement {
    let at = |row, col| Corner {
        row,
        col,
        dx: 0.0,
        dy: 0.0,
    };
    Placement {
        from: at(9, 4),
        to: at(12, 6),
        x: 256.0,
        y: 180.0,
        width: 128.0,
        height: 60.0,
    }
}

#[test]
fn a_chart_edit_keeps_to_its_chart() {
    let d = Desk::new("a.xlsx", book());
    let edit = json!({ "op": "set_chart_title", "text": "Sales", "sheet": "Other", "anchor": 9 });
    let op = chart_op("Data", 1, &edit).unwrap();
    let text = format!("{op:?}");
    assert!(
        text.contains("\"Data\"") && !text.contains("Other"),
        "{text}"
    );
    d.apply_and_undo(&[op]);

    let refused = |sheet: &str, edit: Value| refusal(chart_op(sheet, 0, &edit));
    assert_eq!(refused("Data", json!("x")).0, "chart_edit");
    let (code, message) = refused("Data", json!({ "op": "set_cells" }));
    assert_eq!(code, "chart_edit");
    assert_eq!(message, "not a chart edit: \"set_cells\"");
    let legend = json!({ "op": "set_chart_legend", "position": "top" });
    assert_eq!(refused(" ", legend).0, "no_sheet");
}

#[test]
fn a_picture_moves_gets_a_link_and_goes() {
    let input = book();
    let to = placement();
    let link = DrawingLink::to_url("https://example.com");
    let changes = [
        DrawingChange::Move(&to),
        DrawingChange::Link(Some(&link)),
        DrawingChange::Delete,
    ];
    for c in changes {
        let out = c.in_package(&input, "Data", 0).unwrap();
        assert!(out.bytes != input, "{c:?}");
        assert!(c.in_package(&input, "Data", 9).is_err(), "{c:?}");
    }
}

#[test]
fn an_xls_picture_moves_and_goes_but_takes_no_link() {
    let input = picture_book(&png());
    let to = placement();
    let moved = DrawingChange::Move(&to).in_xls(&input, "Hình", 2).unwrap();
    assert!(moved.bytes != input);
    let gone = DrawingChange::Delete.in_xls(&input, "Hình", 0).unwrap();
    assert!(gone.bytes != input);
    let Err(e) = DrawingChange::Link(None).in_xls(&input, "Hình", 0) else {
        panic!("no links there");
    };
    assert_eq!(e.code, "xls_edit_unsupported");
}

#[test]
fn a_change_of_an_object_is_one_write_for_the_version_it_was_made_on() {
    let to = placement();
    for (name, bytes, sheet) in [
        ("a.xlsx", book(), "Data"),
        ("a.xls", picture_book(&png()), "Hình"),
    ] {
        let d = Desk::new(name, bytes);
        let seen = d.version();
        let change = |c: DrawingChange<'_>, base: &Version| {
            let meta = WriteMeta::new(&Actor::Owner, "grid");
            (d.session).change_drawing(&d.target, sheet, 0, &c, base, &meta)
        };
        let out = change(DrawingChange::Move(&to), &seen).unwrap();
        assert_eq!(out.version, Some(d.version()), "{name}");
        d.check(1);

        let late = change(DrawingChange::Delete, &seen);
        assert!(
            matches!(late, Err(SessionError::Conflict { .. })),
            "{late:?}"
        );
        change(DrawingChange::Delete, &d.version()).unwrap();
        d.check(2);
    }
}

#[test]
fn a_refused_change_of_an_object_leaves_the_file() {
    let refused = |name: &str, bytes: Vec<u8>, sheet: &str, c: DrawingChange<'_>| {
        let d = Desk::new(name, bytes);
        let meta = WriteMeta::new(&Actor::Owner, "grid");
        let out = (d.session).change_drawing(&d.target, sheet, 0, &c, &d.version(), &meta);
        assert!(d.bytes() == d.original, "{name}");
        refusal(out).0
    };
    let xls = picture_book(&png());
    let (gone, link) = (DrawingChange::Delete, DrawingChange::Link(None));
    assert_eq!(refused("a.xlsx", book(), "Nowhere", gone), "edit");
    assert_eq!(refused("a.xls", xls, "Hình", link), "xls_edit_unsupported");
    assert_eq!(
        refused("a.xlsb", book(), "Data", gone),
        "xlsb_edit_unsupported"
    );
    assert_eq!(
        refused("a.csv", b"1".to_vec(), "Data", gone),
        "unsupported_type"
    );
}
