//! Word fidelity rules measured against a reference renderer and Word's own page breaks:
//! paragraph spacing, page-break paragraphs, table border widths, keep-with-next rows,
//! section-break paragraphs in lists, justified lines in Word 2013+ documents and column
//! regions after a continuous section break.

use super::fixture::{p, r, tc, Fx, A4};
use super::{layout, page_text, TOP};

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;

fn doc(body: String) -> Vec<u8> {
    Fx {
        styles: NORMAL.into(),
        body,
        ..Fx::default()
    }
    .build()
}

/// A paragraph of exact 20 pt lines without spacing.
fn line(text: &str) -> String {
    p(
        None,
        r#"<w:spacing w:before="0" w:after="0" w:line="400" w:lineRule="exact"/>"#,
        text,
    )
}

#[test]
fn space_between_paragraphs_is_the_larger_of_after_and_before() {
    let body = [
        p(
            None,
            r#"<w:spacing w:before="0" w:after="400" w:line="400" w:lineRule="exact"/>"#,
            "A",
        ),
        p(
            None,
            r#"<w:spacing w:before="120" w:after="0" w:line="400" w:lineRule="exact"/>"#,
            "B",
        ),
        p(
            None,
            r#"<w:spacing w:before="480" w:after="0" w:line="400" w:lineRule="exact"/>"#,
            "C",
        ),
    ]
    .concat();
    let d = layout(&doc(body));
    let y = |i: u32| d.place_of(i).unwrap().rect.y;
    assert!(
        (y(1) - (y(0) + 20.0 + 20.0)).abs() < 0.01,
        "after 20 wins over before 6"
    );
    assert!(
        (y(2) - (y(1) + 20.0 + 24.0)).abs() < 0.01,
        "before 24 wins over after 0"
    );
}

#[test]
fn page_break_paragraph_mark_stays_on_the_old_page() {
    // Word 2013+: `<w:p><w:r><w:br w:type="page"/></w:r></w:p>` leaves its paragraph mark
    // beside the break; the next paragraph starts the page at the top margin, its space
    // before dropped (the reference renderer agrees).
    let body = [
        line("A"),
        r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#.to_string(),
        p(None, r#"<w:spacing w:before="240"/>"#, "B"),
    ]
    .concat();
    let d = layout(&doc(body));
    assert_eq!(d.pages.len(), 2);
    assert_eq!(page_text(&d.pages[1].list), "B");
    let b = d.place_of(2).unwrap();
    assert_eq!(b.page, 1);
    assert!((b.rect.y - TOP).abs() < 0.01, "{}", b.rect.y);
    // Text after the break in the same paragraph still starts the new page.
    let body = [
        line("A"),
        format!(
            r#"<w:p><w:r><w:br w:type="page"/></w:r>{}</w:p>"#,
            r("", "C")
        ),
    ]
    .concat();
    let d = layout(&doc(body));
    assert_eq!(d.pages.len(), 2);
    assert_eq!(page_text(&d.pages[1].list), "C");
}

#[test]
fn split_page_break_and_paragraph_mark_moves_the_mark_to_the_new_page() {
    // `w:splitPgBreakAndParaMark` (Word 2010 and earlier): the mark after the break is an
    // empty line at the top of the new page (BIN43).
    let mark = r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="400" w:lineRule="exact"/></w:pPr><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let d = layout(
        &Fx {
            styles: NORMAL.into(),
            body: [line("A"), mark.to_string(), line("B")].concat(),
            settings: "<w:compat><w:splitPgBreakAndParaMark/></w:compat>".into(),
            ..Fx::default()
        }
        .build(),
    );
    assert_eq!(d.pages.len(), 2);
    let b = d.place_of(2).unwrap();
    assert_eq!(b.page, 1);
    assert!((b.rect.y - (TOP + 20.0)).abs() < 0.01, "{}", b.rect.y);
}

#[test]
fn a_section_break_paragraph_does_not_open_a_blank_page() {
    // 36 lines of 20 pt fill the page; the empty paragraph ending the section does not fit
    // but stays there, so the next section starts on page 2, not 3 (BIN43).
    let lines: String = (0..36).map(|i| line(&format!("L{i}"))).collect();
    let mark = format!(
        r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="400" w:lineRule="exact"/><w:sectPr>{A4}</w:sectPr></w:pPr></w:p>"#
    );
    let d = layout(&doc([lines, mark, line("Next")].concat()));
    assert_eq!(d.pages.len(), 2);
    assert_eq!(page_text(&d.pages[1].list), "Next");
}

fn table(borders: &str, rows: usize, keep: bool) -> String {
    let ppr = if keep { "<w:keepNext/>" } else { "" };
    let row = |i: usize| {
        format!(
            r#"<w:tr><w:trPr><w:trHeight w:val="400" w:hRule="exact"/></w:trPr><w:tc><w:p><w:pPr>{ppr}</w:pPr>{}</w:p></w:tc></w:tr>"#,
            r("", &format!("row {i}"))
        )
    };
    let rows: String = (0..rows).map(row).collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="dxa"/><w:tblLayout w:type="fixed"/>{borders}</w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>{rows}</w:tbl>"#
    )
}

#[test]
fn table_rows_grow_by_their_border_lines() {
    let one_line = |borders: &str| {
        let rows: String = (0..3)
            .map(|i| format!("<w:tr>{}</w:tr>", tc("", &[&format!("r{i}")])))
            .collect();
        let t = format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="dxa"/>{borders}</w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>{rows}</w:tbl>"#
        );
        let d = layout(&doc([t, line("after")].concat()));
        (0..4)
            .map(|i| d.place_of(i).unwrap().rect.y)
            .collect::<Vec<f32>>()
    };
    let plain = one_line("");
    // 1 pt outer lines, 2 pt inside lines.
    let ruled = one_line(
        r#"<w:tblBorders><w:top w:val="single" w:sz="8"/><w:bottom w:val="single" w:sz="8"/><w:insideH w:val="single" w:sz="16"/></w:tblBorders>"#,
    );
    let pitch = |v: &[f32], i: usize| v[i + 1] - v[i];
    assert!(
        (ruled[0] - plain[0] - 1.0).abs() < 0.01,
        "content below the top line"
    );
    assert!((pitch(&ruled, 0) - pitch(&plain, 0) - 2.0).abs() < 0.01);
    assert!((pitch(&ruled, 1) - pitch(&plain, 1) - 2.0).abs() < 0.01);
    // The last row also holds the bottom line.
    assert!((pitch(&ruled, 2) - pitch(&plain, 2) - 1.0).abs() < 0.01);
}

#[test]
fn keep_with_next_rows_move_to_the_next_page_together() {
    // 35 lines of 20 pt leave 28.5 pt on the page (728.5 pt of body): one 20 pt row fits.
    let fill: String = (0..35).map(|i| line(&format!("l{i}"))).collect();
    let rows_page = |keep: bool| {
        let d = layout(&doc([fill.clone(), table("", 3, keep)].concat()));
        (35..38)
            .map(|i| d.place_of(i).unwrap().page)
            .collect::<Vec<u32>>()
    };
    assert_eq!(rows_page(false), [0, 1, 1]);
    assert_eq!(rows_page(true), [1, 1, 1]);
    // A keep-with-next paragraph before such a table goes with it.
    let fill: String = (0..34).map(|i| line(&format!("l{i}"))).collect();
    let intro = p(
        None,
        r#"<w:keepNext/><w:spacing w:before="0" w:after="0" w:line="400" w:lineRule="exact"/>"#,
        "intro",
    );
    let d = layout(&doc([fill, intro, table("", 3, true)].concat()));
    assert_eq!(
        d.place_of(34).unwrap().page,
        1,
        "the paragraph moves with the rows"
    );
    assert_eq!(d.place_of(35).unwrap().page, 1);
}

#[test]
fn bare_section_break_paragraph_takes_no_list_number() {
    let numbering = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#;
    let num = r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#;
    let body = [
        format!(r#"<w:p><w:pPr>{num}<w:sectPr>{A4}</w:sectPr></w:pPr></w:p>"#),
        p(None, num, "Services"),
        p(None, num, "Fees"),
    ]
    .concat();
    let d = layout(
        &Fx {
            styles: NORMAL.into(),
            numbering: numbering.into(),
            body,
            ..Fx::default()
        }
        .build(),
    );
    assert_eq!(page_text(&d.pages[0].list), "");
    assert_eq!(page_text(&d.pages[1].list), "1.Services2.Fees");
}

#[test]
fn justified_lines_shrink_spaces_only_in_word_2013_documents() {
    let text = "Doanh thu thuần về bán hàng và cung cấp dịch vụ năm nay tăng so với năm trước nhờ mở rộng thị trường và kiểm soát chi phí tốt hơn trong toàn bộ chuỗi cung ứng. ".repeat(12);
    let body = p(None, r#"<w:jc w:val="both"/>"#, &text);
    let lines = |settings: &str| {
        let d = layout(
            &Fx {
                styles: NORMAL.into(),
                body: body.clone(),
                settings: settings.into(),
                ..Fx::default()
            }
            .build(),
        );
        let f = d.place_of(0).unwrap();
        (f.rect.h / 15.0).round() as i32
    };
    let w15 = r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>"#;
    let w14 = r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="14"/></w:compat>"#;
    let (old, new) = (lines(w14), lines(w15));
    assert_eq!(lines(""), old, "no compatibility mode: as Word 2010");
    assert!(new < old, "{new} lines vs {old}");
}

#[test]
fn columns_of_a_continuous_section_start_level() {
    // The space after the paragraph above a continuous section break goes above every
    // column, so the first lines of both columns line up.
    let cols = r#"<w:type w:val="continuous"/><w:cols w:num="2" w:space="567"/>"#;
    let body = [
        format!(
            r#"<w:p><w:pPr><w:spacing w:after="400"/><w:sectPr><w:type w:val="continuous"/>{A4}</w:sectPr></w:pPr>{}</w:p>"#,
            r("", "intro")
        ),
        (0..6).map(|i| line(&format!("c{i}"))).collect(),
        format!(r#"<w:p><w:pPr><w:sectPr>{cols}{A4}</w:sectPr></w:pPr></w:p>"#),
        line("after"),
    ]
    .concat();
    let d = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect: format!(r#"<w:type w:val="continuous"/>{A4}"#),
            ..Fx::default()
        }
        .build(),
    );
    let first = d.place_of(1).unwrap();
    let col2: Vec<_> = d
        .fragments
        .iter()
        .filter(|f| f.page == 0 && f.rect.x > first.rect.x + 100.0)
        .collect();
    assert!(!col2.is_empty(), "the section is balanced over two columns");
    assert!(
        (col2[0].rect.y - first.rect.y).abs() < 0.01,
        "{} vs {}",
        col2[0].rect.y,
        first.rect.y
    );
}
