//! A deck the way the agent builds one: the bundled neutral template plus edit ops (title,
//! bullets, a table with the default style, notes, a native chart drawn natively).

use serde_json::json;

use super::super::{layout_pptx, SlideOptions};
use crate::pptx::test_support::run;
use crate::text::FontLibrary;

#[test]
fn an_agent_built_deck_renders_with_its_text_table_notes_and_native_chart() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let e = run(
        &template,
        json!([
            { "op": "add_slide", "layout": "Title and Content", "title": "Kết quả kinh doanh", "body": ["Doanh thu tăng 18%", "Biên EBIT 14%", { "text": "Hai thị trường mới", "level": 1 }] },
            { "op": "add_slide", "layout": "Title Only", "title": "Theo khu vực", "notes": "Nhấn mạnh miền Bắc" },
            { "op": "add_table", "slide": 2, "rows": [["Khu vực", "Doanh thu"], ["Miền Bắc", 3.1], ["Miền Nam", 1.6]] },
            { "op": "add_slide", "layout": "Title Only", "title": "Doanh thu theo quý" },
            { "op": "add_chart", "slide": 3, "type": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{ "name": "Doanh thu", "values": [2.1, 2.4, 2.2, 2.9] }] }
        ]),
    );
    let fonts = FontLibrary::bundled();
    let deck = layout_pptx(&e.bytes, &fonts, &SlideOptions::default()).unwrap();
    let n = deck.slides.len();
    assert!(n >= 3, "{n} slides");
    let last3 = &deck.slides[n - 3..];
    assert_eq!(last3[0].title, "Kết quả kinh doanh");
    let text = |i: usize| {
        last3[i]
            .texts
            .iter()
            .map(|t| t.text.clone())
            .collect::<Vec<_>>()
    };
    assert!(
        text(0).contains(&"Doanh thu tăng 18%".to_string()),
        "{:?}",
        text(0)
    );
    assert!(
        text(0).contains(&"Hai thị trường mới".to_string()),
        "{:?}",
        text(0)
    );
    assert!(
        text(1).contains(&"Miền Bắc".to_string()) && text(1).contains(&"3.1".to_string()),
        "{:?}",
        text(1)
    );
    assert_eq!(last3[1].notes, "Nhấn mạnh miền Bắc");
    // The chart is drawn natively: its category labels, no stand-in.
    assert!(
        !deck.fallbacks.contains_key("chart"),
        "{:?}",
        deck.fallbacks
    );
    let chart_text: Vec<String> = super::fixture::runs(&last3[2].list)
        .iter()
        .map(|r| r.text.clone())
        .collect();
    assert!(chart_text.contains(&"Q4".to_string()), "{chart_text:?}");
    for s in last3 {
        let png = crate::display::render_png(&s.list, &fonts, 0.25).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        // Every slide encodes to AMBD and back.
        let bytes = crate::display::encode(&s.list);
        assert_eq!(crate::display::decode(&bytes).unwrap(), s.list);
    }
}
