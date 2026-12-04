//! Targeted layout rules: page breaks and sections, line spacing, style inheritance,
//! headers on even pages, pictures, table geometry.

use super::fixture::{field, p, picture, r, tc, tiny_png, Fx, A4};
use super::{layout, page_text, runs};
use crate::display::Item;

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;

fn simple(body: String) -> Vec<u8> {
    Fx {
        styles: NORMAL.into(),
        body,
        ..Fx::default()
    }
    .build()
}

#[test]
fn page_breaks_sections_and_page_numbers() {
    let sect1 =
        format!(r#"<w:sectPr>{A4}<w:pgNumType w:fmt="lowerRoman" w:start="1"/></w:sectPr>"#);
    let body = [
        p(None, "", "A"),
        format!(
            r#"<w:p>{}<w:r><w:br w:type="page"/></w:r>{}</w:p>"#,
            r("", "B1"),
            r("", "B2")
        ),
        format!(
            r#"<w:p><w:pPr><w:pageBreakBefore/>{sect1}</w:pPr>{}</w:p>"#,
            r("", "C")
        ),
        p(None, "", "D"),
    ]
    .concat();
    let landscape = r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="709" w:footer="709" w:gutter="0"/><w:pgNumType w:start="1"/>"#;
    let doc = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect: landscape.into(),
            ..Fx::default()
        }
        .build(),
    );
    let texts: Vec<String> = doc.pages.iter().map(|p| page_text(&p.list)).collect();
    assert_eq!(texts, vec!["AB1", "B2", "C", "D"]);
    let numbers: Vec<&str> = doc.pages.iter().map(|p| p.number.as_str()).collect();
    assert_eq!(numbers, vec!["i", "ii", "iii", "1"]);
    assert_eq!(doc.pages[3].section, 1);
    assert!(doc.pages[3].list.width > doc.pages[3].list.height);
    // B is one paragraph on two pages: two fragments, characters continue.
    let b: Vec<_> = doc.fragments.iter().filter(|f| f.paragraph == 1).collect();
    assert_eq!(b.len(), 2);
    assert_eq!((b[0].page, b[0].start, b[0].end), (0, 0, 2));
    assert_eq!((b[1].page, b[1].start, b[1].end), (1, 2, 4));
}

#[test]
fn exact_line_spacing_and_paragraph_spacing() {
    let long =
        "Doanh thu thuần về bán hàng và cung cấp dịch vụ tăng mạnh so với cùng kỳ năm trước. "
            .repeat(6);
    let body = [
        p(
            None,
            r#"<w:spacing w:before="0" w:after="240" w:line="400" w:lineRule="exact"/>"#,
            &long,
        ),
        p(
            None,
            r#"<w:spacing w:before="120" w:after="0"/>"#,
            "Tiếp theo",
        ),
    ]
    .concat();
    let doc = layout(&simple(body));
    let f0 = doc.place_of(0).unwrap();
    let f1 = doc.place_of(1).unwrap();
    assert!(
        (f0.rect.y - 56.7).abs() < 0.01,
        "first paragraph at the top margin"
    );
    let lines = (f0.rect.h / 20.0).round();
    assert!(lines >= 3.0);
    assert!(
        (f0.rect.h - lines * 20.0).abs() < 0.01,
        "exact 20 pt lines: {}",
        f0.rect.h
    );
    // 12 pt after and 6 pt before: the larger one, as Word lays out.
    assert!(
        (f1.rect.y - (f0.rect.y + f0.rect.h + 12.0)).abs() < 0.01,
        "{} vs {}",
        f1.rect.y,
        f0.rect.y + f0.rect.h
    );
    // Text box: page width minus the margins.
    assert!((f0.rect.x - 85.05).abs() < 0.01 && (f0.rect.w - (595.3 - 85.05 - 42.5)).abs() < 0.01);
}

#[test]
fn styles_inherit_and_direct_formatting_wins() {
    let styles = r#"
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:sz w:val="20"/><w:color w:val="333333"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Base"><w:name w:val="Base"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Child"><w:name w:val="Child"/><w:basedOn w:val="Base"/><w:rPr><w:sz w:val="30"/><w:rFonts w:ascii="Cambria" w:hAnsi="Cambria"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Emph"><w:name w:val="Emph"/><w:rPr><w:i/></w:rPr></w:style>"#;
    let body = format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Child"/></w:pPr>{}{}</w:p>{}"#,
        r("", "Plain "),
        r(
            r#"<w:rStyle w:val="Emph"/><w:color w:val="FF0000"/>"#,
            "Red"
        ),
        p(None, "", "Normal text"),
    );
    let doc = layout(
        &Fx {
            styles: styles.into(),
            body,
            ..Fx::default()
        }
        .build(),
    );
    let list = &doc.pages[0].list;
    let rs = runs(list);
    let plain = rs.iter().find(|r| r.text.starts_with("Plain")).unwrap();
    let red = rs.iter().find(|r| r.text == "Red").unwrap();
    let normal = rs.iter().find(|r| r.text.starts_with("Normal")).unwrap();
    assert_eq!(plain.size, 15.0);
    assert_eq!(plain.color, crate::color::Rgba::rgb(0x33, 0x33, 0x33));
    assert_eq!(red.color, crate::color::Rgba::rgb(0xFF, 0, 0));
    let (pf, rf, nf) = (
        &list.fonts[plain.font.0 as usize],
        &list.fonts[red.font.0 as usize],
        &list.fonts[normal.font.0 as usize],
    );
    assert!(
        pf.weight >= 700 && !pf.italic,
        "Child inherits bold from Base"
    );
    assert!(rf.weight >= 700 && rf.italic, "character style adds italic");
    assert!(nf.weight < 700);
    assert_eq!(normal.size, 10.0);
    if cfg!(feature = "bundled-fonts") {
        assert_eq!(pf.family, "Caladea", "Cambria resolves to its metric twin");
        assert_eq!(
            nf.family, "Carlito",
            "theme minor font Calibri from the document defaults"
        );
    }
    // Centred: the line's middle is the text box's middle.
    let f = doc.place_of(0).unwrap();
    let mid = f.rect.x + f.rect.w / 2.0;
    assert!(plain.x > f.rect.x + 20.0 && plain.x < mid);
}

#[test]
fn even_and_first_page_headers() {
    let body = [
        p(None, "", "one"),
        format!(
            r#"<w:p><w:r><w:br w:type="page"/></w:r>{}<w:r><w:br w:type="page"/></w:r>{}</w:p>"#,
            r("", "two"),
            r("", "three")
        ),
    ]
    .concat();
    let sect = format!(
        r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="even" r:id="rIdH2"/>{A4}"#
    );
    let doc = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect,
            headers: vec![p(None, "", "ODD"), p(None, "", "EVEN")],
            settings: "<w:evenAndOddHeaders/>".into(),
            ..Fx::default()
        }
        .build(),
    );
    let heads: Vec<bool> = doc
        .pages
        .iter()
        .map(|p| page_text(&p.list).starts_with("one") || page_text(&p.list).contains("ODD"))
        .collect();
    assert_eq!(heads, vec![true, false, true]);
    assert!(page_text(&doc.pages[1].list).contains("EVEN"));
}

#[test]
fn inline_picture_is_drawn_centred() {
    let body = format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr>{}</w:p>{}"#,
        picture(1, 100.0, 50.0),
        p(None, "", "Caption")
    );
    let doc = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            images: vec![tiny_png()],
            ..Fx::default()
        }
        .build(),
    );
    let list = &doc.pages[0].list;
    let dest = list
        .items
        .iter()
        .find_map(|i| {
            if let Item::Image { dest, .. } = i {
                Some(*dest)
            } else {
                None
            }
        })
        .unwrap();
    let center = 85.05 + (595.3 - 85.05 - 42.5) / 2.0;
    assert!((dest.x + dest.w / 2.0 - center).abs() < 0.01 && dest.w == 100.0 && dest.h == 50.0);
    assert!((dest.y - 56.7).abs() < 0.01);
    assert_eq!(list.images.len(), 1);
    let caption = doc.place_of(1).unwrap();
    assert!(caption.rect.y >= dest.y + 50.0);
}

#[test]
fn table_columns_spans_and_merges() {
    let grid = r#"<w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/><w:gridCol w:w="1000"/></w:tblGrid>"#;
    let rows = [
        format!(
            "<w:tr>{}{}{}</w:tr>",
            tc(r#"<w:vMerge w:val="restart"/>"#, &["merged"]),
            tc("", &["b"]),
            tc("", &["c"])
        ),
        format!(
            "<w:tr>{}{}</w:tr>",
            tc("<w:vMerge/>", &[]),
            tc(r#"<w:gridSpan w:val="2"/>"#, &["wide"])
        ),
    ]
    .concat();
    let borders = r#"<w:tblBorders><w:top w:val="single" w:sz="8"/><w:left w:val="single" w:sz="8"/><w:bottom w:val="single" w:sz="8"/><w:right w:val="single" w:sz="8"/><w:insideH w:val="single" w:sz="4"/><w:insideV w:val="single" w:sz="4"/></w:tblBorders>"#;
    let body = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblLayout w:type="fixed"/>{borders}</w:tblPr>{grid}{rows}</w:tbl>{}"#,
        p(None, r#"<w:jc w:val="center"/>"#, "after")
    );
    let doc = layout(&simple(body));
    // Fragments in a cell carry the cell's box inside its border lines (TASK-829): outer
    // borders 1 pt, inside ones 0.5 pt, centred on the edges; the merged cell spans both rows.
    let cell = |para: u32| doc.place_of(para).unwrap().cell.expect("in a cell");
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let (c0, c4) = (cell(0), cell(4));
    assert!(
        near(c0.x, 85.05 + 0.5) && near(c0.x + c0.w, 85.05 + 100.0 - 0.25),
        "{c0:?}"
    );
    assert!(
        c0.y + c0.h > doc.place_of(4).unwrap().rect.y + 1.0,
        "{c0:?}"
    );
    assert!(
        near(c4.x, 85.05 + 100.0 + 0.25) && near(c4.w, 200.0 - 0.25 - 0.5),
        "{c4:?}"
    );
    assert!(c4.y > c0.y && c4.y + c4.h <= c0.y + c0.h + 0.01);
    let after = doc.place_of(5).unwrap();
    assert!(after.cell.is_none());
    assert_eq!(after.align, crate::text::Align::Center);
    assert_eq!(doc.place_of(0).unwrap().align, crate::text::Align::Left);
    let x = |para: u32| doc.place_of(para).unwrap().rect.x;
    let w = |para: u32| doc.place_of(para).unwrap().rect.w;
    let left = 85.05;
    // Default cell margins: 5.4 pt each side.
    assert!((x(0) - (left + 5.4)).abs() < 0.01);
    assert!((x(1) - (left + 100.0 + 5.4)).abs() < 0.01);
    assert!((x(2) - (left + 250.0 + 5.4)).abs() < 0.01);
    // Paragraph 3 is the (empty) paragraph of the merged-away cell.
    assert!(doc.place_of(3).is_none());
    assert!((x(4) - (left + 100.0 + 5.4)).abs() < 0.01);
    assert!(
        (w(4) - (200.0 - 10.8)).abs() < 0.01,
        "spans two grid columns"
    );
    // The merged cell's box covers both rows: no inside border crosses it.
    let r0 = doc.place_of(1).unwrap();
    let r1 = doc.place_of(4).unwrap();
    let lines: Vec<(f32, f32, f32, f32)> = doc.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, .. } => match path.cmds.as_slice() {
                [crate::display::PathCmd::MoveTo(x0, y0), crate::display::PathCmd::LineTo(x1, y1)] => Some((*x0, *y0, *x1, *y1)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let between = r1.rect.y - 0.0;
    let crosses_merged = lines.iter().any(|(x0, y0, x1, y1)| {
        (y0 - y1).abs() < 0.01
            && *x0 < left + 50.0
            && *x1 > left + 50.0
            && *y0 > r0.rect.y + 1.0
            && *y0 < between - 0.5
    });
    assert!(!crosses_merged, "{lines:?}");
    // The row starts above its content by the width of its 1 pt top border.
    let top = r0.rect.y - 1.0;
    assert!(
        lines.iter().any(|(x0, y0, x1, _)| (x0 - left).abs() < 0.01
            && (x1 - (left + 100.0)).abs() < 0.01
            && (y0 - top).abs() < 0.01),
        "outer top border of the first cell"
    );
    assert!(
        lines
            .iter()
            .any(|(_, y0, _, y1)| (y0 - y1).abs() < 0.01 && (y0 - (r1.rect.y - 0.5)).abs() < 0.01),
        "inside border above 'wide' (0.5 pt wide, above the row's content)"
    );
}

/// Three pages whose footer reads "Trang PAGE / NUMPAGES" (a simple and a complex field), in
/// a section with the `pgNumType` element `num_type`: each page's footer line.
fn three_pages_numbered(num_type: &str) -> Vec<String> {
    let brk = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let body = [
        p(None, "", "One"),
        brk.into(),
        p(None, "", "Two"),
        brk.into(),
        p(None, "", "Three"),
    ]
    .concat();
    let footer = format!(
        r#"<w:p>{}<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>{}{}</w:p>"#,
        r("", "Trang "),
        r("", " / "),
        field("NUMPAGES", "1")
    );
    let doc = layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            sect: format!(r#"<w:footerReference w:type="default" r:id="rIdF1"/>{A4}{num_type}"#),
            footers: vec![footer],
            ..Fx::default()
        }
        .build(),
    );
    doc.pages
        .iter()
        .map(|p| {
            let t = page_text(&p.list);
            t[t.find("Trang").expect("footer drawn")..].to_string()
        })
        .collect()
}

#[test]
fn page_fields_in_a_footer_show_each_pages_number_and_the_total() {
    assert_eq!(
        three_pages_numbered(""),
        vec!["Trang 1 / 3", "Trang 2 / 3", "Trang 3 / 3"]
    );
}

#[test]
fn page_fields_in_a_footer_follow_the_sections_start_and_format() {
    assert_eq!(
        three_pages_numbered(r#"<w:pgNumType w:start="5"/>"#),
        vec!["Trang 5 / 3", "Trang 6 / 3", "Trang 7 / 3"]
    );
    assert_eq!(
        three_pages_numbered(r#"<w:pgNumType w:fmt="upperRoman" w:start="4"/>"#),
        vec!["Trang IV / 3", "Trang V / 3", "Trang VI / 3"]
    );
}

/// Filler paragraphs, then a one-row table whose cell holds 20 lines.
fn tall_row_after_filler(tr_pr: &str) -> super::PagedDocument {
    let filler: String = (0..25)
        .map(|i| p(None, "", &format!("Filler {i}")))
        .collect();
    let lines: Vec<String> = (0..20).map(|i| format!("Cell line {i}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let table = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr>{tr_pr}{}</w:tr></w:tbl>",
        tc("", &lines)
    );
    layout(&simple(format!("{filler}{table}{}", p(None, "", "After"))))
}

#[test]
fn a_tall_row_splits_at_the_page_end_unless_cant_split() {
    let doc = tall_row_after_filler("");
    let first = page_text(&doc.pages[0].list);
    assert!(
        first.contains("Filler 24") && first.contains("Cell line 0"),
        "{first}"
    );
    assert!(!first.contains("Cell line 19"));
    assert!(page_text(&doc.pages[1].list).contains("Cell line 19"));

    let kept = tall_row_after_filler("<w:trPr><w:cantSplit/></w:trPr>");
    let first = page_text(&kept.pages[0].list);
    assert!(!first.contains("Cell line"), "the row moves whole: {first}");
    let second = page_text(&kept.pages[1].list);
    assert!(second.contains("Cell line 0") && second.contains("Cell line 19"));
}

/// Baselines of "One", "Two", "Cell" and "After" when Normal has `spacing`.
fn auto_spaced(spacing: &str) -> Vec<f32> {
    let styles = format!(
        r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr>{spacing}</w:pPr></w:style>"#
    );
    let table = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr>{}</w:tr></w:tbl>",
        tc("", &["Cell"])
    );
    let body = format!(
        "{}{}{table}{}",
        p(None, "", "One"),
        p(None, "", "Two"),
        p(None, "", "After")
    );
    let fx = Fx {
        styles,
        body,
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let glyphs = runs(&doc.pages[0].list);
    ["One", "Two", "Cell", "After"]
        .iter()
        .map(|t| glyphs.iter().find(|g| g.text == *t).unwrap().y)
        .collect()
}

#[test]
fn html_auto_spacing_is_dropped_at_the_document_start_and_cell_edges() {
    let auto = auto_spaced(
        r#"<w:spacing w:before="100" w:after="100" w:beforeAutospacing="1" w:afterAutospacing="1"/>"#,
    );
    let none = auto_spaced(r#"<w:spacing w:before="0" w:after="0"/>"#);
    let gaps = |y: &[f32]| [y[0], y[1] - y[0], y[2] - y[1], y[3] - y[2]];
    let (a, n) = (gaps(&auto), gaps(&none));
    assert!(
        (a[0] - n[0]).abs() < 0.01,
        "no space before the first paragraph"
    );
    for k in 1..4 {
        assert!((a[k] - n[k] - 14.0).abs() < 0.01, "gap {k}: {a:?} {n:?}");
    }
}
