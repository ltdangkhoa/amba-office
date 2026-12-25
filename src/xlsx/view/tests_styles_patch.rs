//! Formats spliced into a sheet ([`crate::edit::edit_styles_bytes`]) and patched into the open
//! view, against a fresh read of the written file.

use serde_json::json;

use super::tests_cells_patch::{assert_same, patch_book, Dir};
use super::{SheetRefresh, ViewWorkbook};
use crate::edit::edit_styles_bytes;
use crate::numfmt::Locale;
use crate::xlsx::ops::parse_ops;

/// One edit after another on the same view: what it shows is what the file holds.
#[test]
fn formats_patched_into_the_view_read_as_the_file() {
    let dir = Dir::new("styles");
    let path = dir.file();
    std::fs::write(&path, patch_book(40)).unwrap();
    let mut view = ViewWorkbook::open(&path).unwrap();
    view.sheet_at(0).unwrap();
    for (range, style) in [
        ("A2:C4", json!({ "bold": true })),
        (
            "H2:I10",
            json!({ "num_format": "#,##0.00", "font_color": "C00000" }),
        ),
        ("J5:K7", json!({ "size": 28.0 })),
        ("J14:P14", json!({ "replace": true })),
        ("L12:N13", json!({ "fill": "FFF2CC" })),
        ("J3:K3", json!({ "wrap": true, "align": "center" })),
        (
            "AA45:AC47",
            json!({ "border": { "top": { "style": "thin" } } }),
        ),
        ("A46:B46", json!({ "num_format": "0%" })),
    ] {
        let ops = json!([{ "op": "set_format", "sheet": "Data", "range": range, "style": style }]);
        let before = std::fs::read(&path).unwrap();
        let ops = parse_ops(&ops).unwrap();
        let made = edit_styles_bytes(&before, &ops).unwrap_or_else(|w| panic!("{range}: {w}"));
        std::fs::write(&path, &made.edited.bytes).unwrap();
        let (next, how) = view
            .with_sheet_cells_patched(&path, &made.patch, None)
            .unwrap();
        assert_eq!(how, SheetRefresh::Patched, "{range}");
        let fresh = ViewWorkbook::open(&path).unwrap();
        let (got, want) = (next.sheet_at(0).unwrap(), fresh.sheet_at(0).unwrap());
        assert_same(&got, &want, range);
        assert_eq!(next.xf_num_fmt_ids(), fresh.xf_num_fmt_ids(), "{range}");
        let formats = |wb: &ViewWorkbook| format!("{:?}", wb.style_table(Locale::EnUs).unwrap());
        assert!(formats(&next) == formats(&fresh), "{range}: formats");
        view = next;
    }
}
