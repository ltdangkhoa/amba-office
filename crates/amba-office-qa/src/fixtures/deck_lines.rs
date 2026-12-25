//! `deck-lines-pptx`: a paragraph that goes on over several lines, and a table whose middle column
//! has a cell over two rows. The scenario `p-caret-lines` relies on the texts below.

use std::path::Path;

use super::deck_edit::{pt, table, tc, tc_merged, textbox, title, write_deck, Deck, Slide};

/// Short words of about one length: a line begins with one and ends just after another.
const WORDS: &str = "một hai ba bốn năm sáu bảy tám chín mười";

fn deck() -> Deck {
    let cell = |t: &str| tc("", &pt(t));
    let long = [WORDS; 5].join(" ");
    let rows = [
        vec![cell("Cột một"), cell("Cột hai"), cell("Cột ba")],
        vec![
            cell("Trái một"),
            tc(r#" rowSpan="2""#, &pt("Ô gộp dọc")),
            cell("Phải một"),
        ],
        vec![
            cell("Trái hai"),
            tc_merged(r#" vMerge="1""#),
            cell("Phải hai"),
        ],
        vec![cell("Dưới trái"), cell("Dưới giữa"), cell("Dưới phải")],
    ];
    Deck {
        name: "deck-lines",
        styled: false,
        slides: vec![
            Slide::new(5).add(title(2, "Nhiều dòng")).add(textbox(
                3,
                "Đoạn dài",
                "",
                (838_200, 1_800_000, 5_000_000, 2_600_000),
                r#"<a:bodyPr wrap="square"/>"#,
                &pt(&long),
            )),
            Slide::new(5).add(title(2, "Gộp giữa bảng")).add(table(
                3,
                "Bảng gộp",
                (838_200, 1_800_000, 9_000_000),
                3,
                &rows,
            )),
        ],
    }
}

/// Fixture `deck-lines-pptx`.
pub fn deck_lines_pptx(path: &Path) -> Result<(), String> {
    write_deck(&deck(), path)
}
