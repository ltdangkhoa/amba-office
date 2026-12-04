//! `add_chart` writes caches filled from the stored cells (TASK-808), for every chart kind.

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
    for kind in super::chart_xml::KINDS {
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
