//! `.xls` books with drawings, notes, ranges, colour scales and a pivot table, from the office
//! crate's own BIFF writer: a few KB each.

use amba_office::doc::test_draw::png;
use amba_office::xls::test_writer as w;
use amba_office::xls::test_writer_art as art;

/// The book of `kind`; `None` when it is not one of these.
pub fn book(kind: &str) -> Option<Vec<u8>> {
    Some(match kind {
        // A PNG on B2:D5, a WMF on F2:G4 and a text box.
        "bin-xls-pictures" => w::picture_book(&png()),
        // The pictures book with a note on B2.
        "bin-xls-noted" => w::noted_picture_book(&png(), vec![]),
        // A drawing between the cell records of A1 and A41.
        "bin-xls-interleaved" => w::interleaved_book(),
        // A1:A3 with a page break before row 3 and a chart on A1:A3.
        "bin-xls-chart" => w::chart_book(),
        // An autofilter, a list validation and a conditional format on A1:B4.
        "bin-xls-ranges" => w::ranges_book(),
        // A colour scale on A1:A5 and a data bar on B1:B5, each up to the last cell.
        "bin-xls-scales" => w::scales_book(),
        // A1:A3 = 3, 7, 9 with a red fill above 5, B1:B3 under a data bar.
        "bin-xls-cf" => w::cf_book(),
        // A pivot table `Doanh thu` on Pivot!B4:C7 reading Data!A1:B5.
        "bin-xls-pivot" => w::pivot_book(),
        // A text box over F2:H6 ("Xin chào") and an oval over B8:C10.
        "bin-xls-text-box" => w::text_box_book(),
        // A column chart of two series (B1:C3 by A1:A3) over E2:K16.
        "bin-xls-column-chart" => art::column_chart_book(),
        // A group (red rectangle, blue arrow) over B2:F12, a callout text box and a freeform triangle.
        "bin-xls-shape-group" => art::shape_group_book(),
        // A pie of B1:B3 with varied slice colours and value and percent labels.
        "bin-xls-pie-chart" => art::pie_chart_book(),
        _ => return None,
    })
}
