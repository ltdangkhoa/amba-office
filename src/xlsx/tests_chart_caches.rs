//! `add_chart` writes caches filled from the stored cells, for every chart kind.

use serde_json::json;

use super::test_support::{run, small_book};
use crate::pptx::tests_chart_caches::assert_cached;

fn chart_part(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let name = z
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
        .max()
        .unwrap()
        .to_string();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(&name).unwrap(), &mut s).unwrap();
    s
}

#[test]
fn every_kind_add_chart_writes_has_caches_from_the_cells() {
    for kind in ["column", "bar", "line", "area", "pie"] {
        let (out, _) = run(
            &small_book(),
            json!([{ "op": "add_chart", "sheet": "Summary", "type": kind, "title": "Số lượng", "anchor": "D2",
                     "series": [{ "name": "Data!$B$1", "categories": "Data!$A$2:$A$5", "values": "Data!$B$2:$B$5" }] }]),
        );
        let xml = chart_part(&out.bytes);
        assert_cached(xml.as_bytes(), kind);
        // Text categories become a string reference; values and the name come from the cells.
        assert!(
            xml.contains("<c:cat><c:strRef><c:f>Data!$A$2:$A$5</c:f><c:strCache>"),
            "{xml}"
        );
        for v in [
            "Item 1",
            "Item 4",
            "<c:v>10</c:v>",
            "<c:v>40</c:v>",
            "<c:v>Qty</c:v>",
        ] {
            assert!(xml.contains(v), "{kind}: {v} in {xml}");
        }
    }
}

#[test]
fn every_type_can_be_added_and_numbers_keep_their_format() {
    use rust_xlsxwriter::{Format, Workbook as Writer};
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let (day, share) = (
        Format::new().set_num_format("dd/mm/yyyy"),
        Format::new().set_num_format("0%"),
    );
    for r in 0..4u32 {
        let (date, part) = (46_000.0 + f64::from(r), f64::from(r) / 4.0);
        s.write_number_with_format(r, 0, date, &day).unwrap();
        s.write_number_with_format(r, 1, part, &share).unwrap();
    }
    let book = wb.save_to_buffer().unwrap();
    for kind in crate::xlsx::chart_edit::CHART_TYPES {
        let op = json!([{ "op": "add_chart", "sheet": "Data", "type": kind, "anchor": "D2",
            "series": [{ "categories": "Data!$A$1:$A$4", "values": "Data!$B$1:$B$4" }] }]);
        let (out, report) = run(&book, op);
        assert!(report.problems.is_empty(), "{kind}: {:?}", report.problems);
        let xml = chart_part(&out.bytes);
        for code in ["dd/mm/yyyy", "0%"] {
            let code = format!("<c:formatCode>{code}</c:formatCode>");
            assert!(xml.contains(&code), "{kind}: {code} in {xml}");
        }
        let scatter = *kind == "scatter";
        assert_eq!(xml.contains("<c:xVal>"), scatter, "{kind}: {xml}");
        assert!(!xml.contains("#,##0"), "{kind}: {xml}");
    }
}
