//! Documents for the text line tests: together they hold every kind of line the layout draws.

use super::fixture::{
    anchor, field, note, note_ref, p, pic_graphic, picture, position, r, tc, tiny_png,
    txbx_graphic, Fx, A4,
};
use super::{perf_doc, samples, thuyet_minh};

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
const JUSTIFIED: &str = r#"<w:jc w:val="both"/>"#;
pub const PAGE_BREAK: &str = r#"<w:r><w:br w:type="page"/></w:r>"#;
const LINE_BREAK: &str = "<w:r><w:br/></w:r>";
pub const PROSE: &str = "Doanh thu thuần về bán hàng và cung cấp dịch vụ năm nay tăng so với năm trước nhờ mở rộng thị trường và kiểm soát chi phí tốt hơn. ";

pub struct Sample {
    pub name: &'static str,
    pub docx: Vec<u8>,
    /// Tracked changes are shown.
    pub markup: bool,
    /// Some shown characters are not those of the text (see `docx_layout/lines/offsets.rs`).
    pub mapped: bool,
}

pub fn sample(name: &'static str, fx: Fx) -> Sample {
    Sample {
        name,
        docx: fx.build(),
        markup: false,
        mapped: false,
    }
}

pub fn body(body: String) -> Fx {
    Fx {
        styles: NORMAL.into(),
        body,
        images: vec![tiny_png()],
        ..Fx::default()
    }
}

/// `inner` as the content of one paragraph.
pub fn para(ppr: &str, inner: &str) -> String {
    format!("<w:p><w:pPr>{ppr}</w:pPr>{inner}</w:p>")
}

/// Tabs of all four kinds, with and without a leader, first, last and between words.
fn tabs() -> Fx {
    let stop = |kind: &str, pos: u32, leader: &str| {
        format!(r#"<w:tab w:val="{kind}" w:leader="{leader}" w:pos="{pos}"/>"#)
    };
    let stops = format!(
        "<w:tabs>{}{}{}{}</w:tabs>",
        stop("left", 1500, "none"),
        stop("center", 4000, "none"),
        stop("right", 6500, "dot"),
        stop("decimal", 8500, "none")
    );
    let toc = format!("<w:tabs>{}</w:tabs>", stop("right", 9000, "dot"));
    body(
        [
            p(None, &stops, "Một\tHai\tBa\tBốn\t1.234,56"),
            p(None, &stops, "\tĐầu dòng là tab"),
            p(None, &stops, "Cuối dòng là tab\t"),
            p(None, &toc, "Chương 1\t3"),
            p(None, &toc, "Chương hai có tên dài hơn\t12"),
            p(None, "", "a\tb\t\tc"),
            p(None, r#"<w:jc w:val="center"/>"#, "Giữa"),
            p(None, r#"<w:jc w:val="right"/>"#, "Phải "),
        ]
        .concat(),
    )
}

/// Labels of three levels and an item without text.
fn lists() -> Fx {
    let lvl = |i: u32, text: &str| {
        format!(
            r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="720"/></w:pPr></w:lvl>"#,
            720 * (i + 1)
        )
    };
    let num =
        |level: u32| format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr>"#);
    Fx {
        numbering: format!(
            r#"<w:abstractNum w:abstractNumId="0">{}{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#,
            lvl(0, "Điều %1."),
            lvl(1, "%1.%2."),
            lvl(2, "%1.%2.%3.")
        ),
        ..body(
            [
                p(None, &num(0), "Điều khoản chung"),
                p(None, &num(1), &PROSE.repeat(3)),
                p(None, &num(2), "Mục nhỏ"),
                p(None, &num(2), ""),
                p(None, &num(1), "\tTab đứng đầu"),
                p(None, "", "Đoạn thường"),
            ]
            .concat(),
        )
    }
}

/// A table with a header row over two pages, cells side by side, an empty cell, a merged cell
/// and a table in a cell.
fn tables() -> Fx {
    let grid = |cols: &[u32]| {
        let cols = cols.iter().map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#));
        format!("<w:tblGrid>{}</w:tblGrid>", cols.collect::<String>())
    };
    let inner = format!(
        "<w:tbl>{}<w:tr>{}{}</w:tr></w:tbl>",
        grid(&[1400, 1400]),
        tc("", &["Trong 1"]),
        tc("", &["Trong 2 dài hơn một dòng"])
    );
    let mut rows = format!(
        "<w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}{}</w:tr>",
        tc("", &["Khoản mục"]),
        tc("", &["Kỳ này"]),
        tc("", &["Kỳ trước"])
    );
    rows += &format!(
        "<w:tr>{}{}<w:tc>{inner}<w:p/></w:tc></w:tr>",
        tc(r#"<w:vMerge w:val="restart"/>"#, &["Gộp", "Hai đoạn"]),
        tc("", &[])
    );
    rows += &format!(
        "<w:tr>{}{}{}</w:tr>",
        tc("<w:vMerge/>", &[]),
        tc(r#"<w:vAlign w:val="bottom"/>"#, &["Dưới"]),
        tc("", &[PROSE])
    );
    for i in 0..30 {
        let name = format!("Dòng {i}");
        rows += &format!(
            "<w:tr>{}{}{}</w:tr>",
            tc("", &[name.as_str()]),
            tc("", &["1.234"]),
            tc("", &[PROSE])
        );
    }
    body(format!(
        "{}<w:tbl>{}{rows}</w:tbl>{}",
        p(None, "", "Trước bảng"),
        grid(&[3000, 3000, 3000]),
        p(None, "", "Sau bảng")
    ))
}

/// Text beside a picture, below one that takes the whole width, and pictures in the text.
fn pictures() -> Fx {
    let float = |wrap: &str, y: f32| {
        let at = position("margin", 0.0, "paragraph", y);
        anchor(&format!("{at}{wrap}"), 100.0, 70.0, &pic_graphic(1))
    };
    let beside = float(r#"<wp:wrapSquare wrapText="bothSides"/>"#, 0.0);
    let above = float("<wp:wrapTopAndBottom/>", 0.0);
    body(
        [
            para("", &format!("{beside}{}", r("", &PROSE.repeat(6)))),
            para("", &format!("{above}{}", r("", &PROSE.repeat(2)))),
            para(
                "",
                &[r("", "Trước "), picture(1, 40.0, 60.0), r("", " sau hình")].concat(),
            ),
            para("", &picture(1, 80.0, 30.0)),
            para("", &[picture(1, 20.0, 9.0), picture(1, 30.0, 9.0)].concat()),
            p(None, "", "Cuối"),
        ]
        .concat(),
    )
}

/// Fonts, sizes, raised and lowered text, spacing, links between letters, justified lines and
/// line breaks.
fn looks() -> Fx {
    let font = |name: &str, size: u32| {
        format!(r#"<w:rFonts w:ascii="{name}" w:hAnsi="{name}"/><w:sz w:val="{size}"/>"#)
    };
    let raised = |how: &str| format!(r#"<w:vertAlign w:val="{how}"/>"#);
    let mixed = [
        r(&font("Times New Roman", 26), "Phông có chân "),
        r(&font("Arial", 40), "chữ to "),
        r("<w:b/><w:u w:val=\"single\"/>", "đậm gạch chân "),
        r(r#"<w:i/><w:color w:val="C00000"/>"#, "nghiêng đỏ "),
        r("", "m"),
        r(&raised("superscript"), "2"),
        r("", " và H"),
        r(&raised("subscript"), "2"),
        r("", "O "),
        r(r#"<w:spacing w:val="40"/>"#, "giãn chữ "),
        r("<w:strike/>", "bỏ "),
        r(&font("Cambria", 22), "office affine fi"),
    ]
    .concat();
    let breaks = [r("", "Dòng một"), LINE_BREAK.into(), r("", "dòng hai")].concat();
    let last = [r("<w:u w:val=\"single\"/>", "Hết dòng"), LINE_BREAK.into()].concat();
    body(
        [
            para("", &mixed),
            para(
                JUSTIFIED,
                &[mixed.as_str(), &r("", &PROSE.repeat(3))].concat(),
            ),
            p(None, r#"<w:jc w:val="distribute"/>"#, "Dàn đều cả dòng"),
            para("", &breaks),
            para("", &last),
            para("", LINE_BREAK),
            p(None, "", ""),
            para(r#"<w:rPr><w:b/><w:sz w:val="40"/></w:rPr>"#, ""),
            p(
                None,
                r#"<w:spacing w:line="200" w:lineRule="exact"/>"#,
                PROSE,
            ),
            p(
                None,
                r#"<w:ind w:left="700" w:firstLine="500"/>"#,
                &PROSE.repeat(2),
            ),
            p(None, "", "   Ba dấu cách đầu và cuối   "),
        ]
        .concat(),
    )
}

/// Paragraphs over two pages, by themselves and at a page break inside them.
fn pages() -> Fx {
    let broken = [r("", "Trước ngắt "), PAGE_BREAK.into(), r("", "sau ngắt")].concat();
    let ends = [r("", "Hết trang"), PAGE_BREAK.into()].concat();
    body(
        [
            p(None, JUSTIFIED, &PROSE.repeat(60)),
            para("", &broken),
            para("", &ends),
            p(None, "", "Trang mới"),
        ]
        .concat(),
    )
}

/// Decomposed letters, in one run and at the edge of a page break.
fn decomposed() -> Fx {
    let nfd = |s: &str| -> String { unicode_normalization::UnicodeNormalization::nfd(s).collect() };
    let broken = [
        r("", &nfd("Tiếng Việt ")),
        PAGE_BREAK.into(),
        r("", &nfd("ở trang sau")),
    ];
    body(
        [
            p(None, "", &nfd(&PROSE.repeat(3))),
            p(
                None,
                JUSTIFIED,
                &nfd("Nghị định số 24 về đấu thầu\tđiều khoản "),
            ),
            p(None, "", "Đoạn dựng sẵn: đấu thầu"),
            para("", &broken.concat()),
        ]
        .concat(),
    )
}

/// Capitals, fields and accents in a run of their own: what is shown is not what the text has.
fn mapped() -> Fx {
    let caps = "<w:caps/>";
    let nfd: String = unicode_normalization::UnicodeNormalization::nfd("tiếng việt").collect();
    let page = |cached: &str| [r("", "Trang "), field("PAGE", cached), r("", " hết")].concat();
    body(
        [
            para("", &[r(caps, "Straße ở huế"), r("", " sau")].concat()),
            para("", &[r("<w:smallCaps/>", &nfd), r("", " nhỏ")].concat()),
            para("", &page("345")),
            para("", &page("")),
            para("", &page("7")),
            // The letter and its accents in two runs: one character of the text.
            para(
                "",
                &[r("", "Vie"), r("<w:b/>", "\u{323}\u{302}t"), r("", " Nam")].concat(),
            ),
        ]
        .concat(),
    )
}

/// Every kind of paragraph outside the body.
fn stories() -> Fx {
    let boxed = anchor(
        &format!(
            "{}<wp:wrapNone/>",
            position("margin", 250.0, "paragraph", 60.0)
        ),
        150.0,
        60.0,
        &txbx_graphic(&[p(None, "", "Hộp một"), p(None, "", "Hộp hai")].concat()),
    );
    let cells = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>"#,
        tc("", &["Trái"]),
        tc("", &["Phải"])
    );
    let text = [
        r("", "Có chú thích"),
        note_ref("footnote", 1),
        note_ref("endnote", 1),
    ]
    .concat();
    Fx {
        headers: vec![format!(
            "{}{cells}{}",
            p(None, "", "Đầu trang"),
            p(None, "", "")
        )],
        footers: vec![para("", &[r("", "Trang "), field("PAGE", "1")].concat())],
        footnotes: note("footnote", 1, &[PROSE, "Đoạn hai của chú thích"]),
        endnotes: note("endnote", 1, &["Chú thích cuối"]),
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>{A4}"#
        ),
        ..body([para("", &boxed), para("", &text), p(None, "", PROSE)].concat())
    }
}

/// The numbers of [`numbered_notes`] with more than one character.
pub const NUMBERS: [&str; 5] = ["12", "viii", "99", "100", "xviii"];

/// `feet` footnotes numbered from `foot`, and an endnote with the roman number `end`.
fn numbered_notes(foot: u32, feet: u32, end: u32) -> Fx {
    let mut text = r("", "Có chú thích");
    let mut footnotes = String::new();
    for id in 1..=feet {
        text += &[note_ref("footnote", id), r("", " và tiếp")].concat();
        footnotes += &note("footnote", id, &["Nguồn số liệu"]);
    }
    text += &[note_ref("endnote", 1), r("", " hết")].concat();
    let start =
        |kind: &str, n: u32| format!(r#"<w:{kind}Pr><w:numStart w:val="{n}"/></w:{kind}Pr>"#);
    Fx {
        footnotes,
        endnotes: note("endnote", 1, &["Nguồn cuối"]),
        settings: [start("footnote", foot), start("endnote", end)].concat(),
        ..body(para("", &text))
    }
}

/// `abc1def` in a frame: `1` is a footnote's number, `last` the run after it.
pub fn note_in_a_frame(last: &str) -> Fx {
    let frame =
        r#"<w:framePr w:w="4000" w:hAnchor="page" w:vAnchor="page" w:x="3000" w:y="5000"/>"#;
    let text = [r("", "abc"), note_ref("footnote", 1), last.to_string()].concat();
    Fx {
        footnotes: note("footnote", 1, &["Nguồn"]),
        ..body([para(frame, &text), p(None, "", "Sau khung")].concat())
    }
}

/// Text in columns, and a paragraph that goes on in the next one.
fn columns() -> Fx {
    let broken = [
        r("", "Cột một"),
        r#"<w:r><w:br w:type="column"/></w:r>"#.into(),
        r("", "cột hai"),
    ];
    Fx {
        sect: format!(r#"{A4}<w:cols w:num="2" w:space="720"/>"#),
        ..body(
            [
                p(None, "", &PROSE.repeat(32)),
                para("", &broken.concat()),
                p(None, "", PROSE),
            ]
            .concat(),
        )
    }
}

/// Inserted and deleted text.
fn tracked() -> Fx {
    let who = r#"w:author="A" w:date="2026-01-01T00:00:00Z""#;
    let del =
        r#"<w:r><w:delText xml:space="preserve">bị xoá khá dài trong câu này </w:delText></w:r>"#;
    body(
        [
            para(
                "",
                &format!(
                    r#"{}<w:del w:id="1" {who}>{del}</w:del><w:ins w:id="2" {who}>{}</w:ins>{}"#,
                    r("", PROSE),
                    r("", "mới thêm vào "),
                    r("", PROSE)
                ),
            ),
            p(None, "", "Đoạn sau"),
        ]
        .concat(),
    )
}

pub fn all() -> Vec<Sample> {
    let shown = |name, markup| Sample {
        markup,
        ..sample(name, tracked())
    };
    let kept = |name, docx| Sample {
        name,
        docx,
        markup: false,
        mapped: false,
    };
    let mut all = vec![
        sample("tabs", tabs()),
        sample("lists", lists()),
        sample("tables", tables()),
        sample("pictures", pictures()),
        sample("looks", looks()),
        sample("pages", pages()),
        sample("decomposed", decomposed()),
        Sample {
            mapped: true,
            ..sample("mapped", mapped())
        },
        sample("stories", stories()),
        sample("notes-12", numbered_notes(12, 1, 8)),
        sample("notes-100", numbered_notes(99, 2, 18)),
        sample("columns", columns()),
        shown("tracked", false),
        shown("tracked-markup", true),
        kept("sample-columns", samples::columns()),
        kept("sample-notes", samples::notes()),
        kept(
            "long",
            perf_doc::package(perf_doc::body(3), &r("", "Chân trang")),
        ),
        Sample {
            // The footer shows page numbers the file has other digits for.
            mapped: true,
            ..kept("report", thuyet_minh::document())
        },
    ];
    all.extend(super::lines_odd::all());
    all
}
