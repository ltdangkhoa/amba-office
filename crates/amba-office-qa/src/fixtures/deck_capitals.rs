//! `deck-capitals-pptx`: text that is drawn in capitals and written in small letters: a title with
//! `cap="all"`, a text box with `cap="small"` and one with "ß". "2026" is bold in each. The scenario
//! `p-capitals` relies on the texts and the shape ids.

use std::path::Path;

use super::deck_edit::{p, ph, rf, textbox, write_deck, Deck, Slide};

/// A paragraph drawn in capitals (`cap`: `all` or `small`) with `before`, a bold "2026" and `after`.
fn para(cap: &str, before: &str, after: &str) -> String {
    let run = |attrs: &str, t: &str| rf(attrs, "", t);
    let plain = format!(r#"cap="{cap}""#);
    let bold = format!(r#"b="1" cap="{cap}""#);
    p(
        "",
        "",
        &(run(&plain, before) + &run(&bold, "2026") + &run(&plain, after)),
    )
}

/// Fixture `deck-capitals-pptx`.
pub fn deck_capitals_pptx(path: &Path) -> Result<(), String> {
    let text = |id: u32, name: &str, y: i64, paras: String| {
        let at = (838_200, y, 9_000_000, 700_000);
        textbox(id, name, "", at, r#"<a:bodyPr wrap="square"/>"#, &paras)
    };
    let title = para("all", "Báo cáo ", " quý III");
    let slide = Slide::new(5)
        .add(ph(2, "Title", r#"type="title""#, "<a:bodyPr/>", &title))
        .add(text(
            3,
            "Chữ hoa nhỏ",
            2_400_000,
            para("small", "Báo cáo ", " quý III"),
        ))
        .add(text(4, "Chữ ß", 3_400_000, para("all", "Straße ", " groß")));
    let deck = Deck {
        name: "deck-capitals",
        styled: false,
        slides: vec![slide],
    };
    write_deck(&deck, path)
}
