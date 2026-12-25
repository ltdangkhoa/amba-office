//! The documents, laid out once for all tests.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use amba_office::docx::test_support::{mini, mini_hf};
use amba_office::docx_layout::{LineEnding, PageLines, STORY_BASE};
use amba_office::text::FontLibrary;
use amba_office_qa::fixtures;
use amba_office_session::{LaidDocument, LayoutAsk, Limits, Ports, Session, ShownLayout, Target};
use amba_office_view::{Page, PageLinks, TextModel};

/// How tracked changes are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Accepted,
    Changes,
}

pub struct Laid {
    pub name: String,
    pub shown: Shown,
    pub laid: Arc<LaidDocument>,
    pub lines: Vec<PageLines>,
    pub pages: Vec<Page>,
    pub model: TextModel,
    /// As they are sent.
    pub links: Vec<PageLinks>,
    /// The bytes of a page with its links.
    pub sent: Vec<Vec<u8>>,
    /// The size of a page, without its links and with them.
    pub sizes: Vec<(usize, usize)>,
}

const KINDS: &[&str] = &[
    "cjk-docx",
    "capitals-docx",
    "edit-docx",
    "format-select-docx",
    "word-sweep-docx",
    "word-notes-docx",
    "word-comments-docx",
    "word-lists-docx",
    "word-tabs-docx",
    "word-footer-frame-docx",
    "word-header-frames-docx",
    "hunt-blank-docx",
    "hunt-contract-docx",
    "hunt-long-docx",
    "hunt-hf-docx",
    "hunt-pic-docx",
    "hunt-table-docx",
    "hunt-30-docx",
    "hdr-txbx-docx",
    "hdr-first-docx",
    "watermark-docx",
    "review-docx",
    "table-docx",
    "headings-docx",
    "toc-docx",
    "styles-docx",
    "corpus-nda-docx",
    "corpus-psa-docx",
    "corpus-contract-docx",
    "perf-docx-2",
    "bin-doc-pages",
    "bin-doc-unknown-font",
    "bin-doc-toc",
    "bin-doc-positioned",
    "bin-doc-padded",
    "bin-doc-stories",
    "bin-doc-word-layout",
    "bin-doc-tables",
    "bin-doc-notes",
    "bin-doc-revisions",
    "bin-doc-comments",
    "bin-doc-pictures",
    "bin-doc-pictures-fields",
    "bin-doc-group",
];

/// All documents. One with tracked changes comes twice: with the changes shown, and as if they
/// were accepted.
pub fn all() -> &'static [Laid] {
    static ALL: OnceLock<Vec<Laid>> = OnceLock::new();
    ALL.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("amba-qa-text-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        let kinds = KINDS.iter().map(|k| k.to_string());
        for kind in kinds.chain(fixtures::word_edit::word_edit_kinds()) {
            let ending = match kind.starts_with("bin-doc-") {
                true => "doc",
                false => "docx",
            };
            let path = dir.join(format!("{kind}.{ending}"));
            fixtures::write(&kind, &path).unwrap().unwrap();
            files.push((kind, path));
        }
        for (name, docx) in own() {
            let path = dir.join(format!("{name}.docx"));
            std::fs::write(&path, docx).unwrap();
            files.push((name.to_string(), path));
        }
        let session = Session::new(Ports::new(FontLibrary::bundled()), Limits::default());
        let mut all = Vec::new();
        for (name, path) in files {
            all.push(lay_out(
                &session,
                name.clone(),
                path.clone(),
                Shown::Accepted,
            ));
            let changes = !all[all.len() - 1].laid.doc.revisions.is_empty();
            if changes || name.contains("revisions") {
                all.push(lay_out(&session, name, path, Shown::Changes));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        all
    })
}

pub fn lay_out(session: &Session, name: String, path: PathBuf, shown: Shown) -> Laid {
    let target = Target::new(&path, name.clone());
    let markup = shown == Shown::Changes;
    let ask = LayoutAsk::new(markup).with_lines();
    let layout = session.document_layout(&target, &ask);
    let layout = layout.unwrap_or_else(|e| panic!("{name}: {e}"));
    let held = ShownLayout::from(&layout);
    let mut model = TextModel::new(layout.page_count);
    let (mut lines, mut pages) = (Vec::new(), Vec::new());
    let (mut links, mut sent, mut sizes) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..layout.page_count {
        let page = session.document_page_with_lines(&target, n, &held).unwrap();
        lines.push(page.lines.unwrap().decode().unwrap());
        let page = session.document_text_page(&target, n, &held).unwrap();
        model.set_page(n, page.clone());
        let bytes = |links: bool| {
            let page = match links {
                true => session.document_page_with_links(&target, n, &held),
                false => session.document_page_with_lines(&target, n, &held),
            };
            page.unwrap().into_bytes()
        };
        let (without, with) = (bytes(false), bytes(true));
        let (own, head) = PageLinks::from_bytes(&with).unwrap();
        assert!(with[head.len..] == without, "the page follows its links");
        assert_eq!((head.page, head.generation), (n, layout.generation));
        assert_eq!(head.file_version, layout.file_version);
        links.push(own);
        sizes.push((without.len(), with.len()));
        sent.push(with);
        pages.push(page);
    }
    let name = match shown {
        Shown::Accepted => name,
        Shown::Changes => format!("{name} with its changes"),
    };
    Laid {
        name,
        shown,
        laid: session.laid_document(&target, markup).unwrap(),
        lines,
        pages,
        model,
        links,
        sent,
        sizes,
    }
}

impl Laid {
    /// A paragraph's text in the file, as far as text can be copied: without its pictures, and
    /// with a line break where a page break stands between two parts of it.
    pub fn text(&self, paragraph: u32) -> String {
        let doc = &self.laid.doc;
        let text = match paragraph.checked_sub(STORY_BASE) {
            Some(i) => &doc.stories[i as usize].text,
            None => &doc.texts[paragraph as usize],
        };
        let mut chars: Vec<char> = composed(text).chars().collect();
        let own = doc.text_breaks.iter().filter(|b| b.0 == paragraph);
        let mut breaks: Vec<u32> = own.map(|b| b.1).collect();
        let pieces = self.lines.iter().flat_map(|p| &p.pieces);
        let last = pieces.rev().find(|p| p.paragraph == paragraph);
        // Nothing of the paragraph follows this one.
        let ends = last.and_then(|p| p.lines.last()).map(|l| l.ending);
        if ends == Some(LineEnding::PageBreak) {
            breaks.pop();
        }
        for at in breaks.into_iter().rev() {
            chars.insert(at as usize, '\n');
        }
        chars.retain(|c| *c != '\u{FFFC}');
        chars.into_iter().collect()
    }

    /// The file has a letter and its accent as two characters.
    pub fn decomposed(&self) -> bool {
        self.laid.doc.texts.iter().any(|t| composed(t) != *t)
    }
}

/// The Vietnamese letters of the documents here, composed (NFC).
fn composed(text: &str) -> String {
    unicode_normalization::UnicodeNormalization::nfc(text).collect()
}

pub fn run(props: &str, text: &str) -> String {
    format!("<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
}

pub fn para(props: &str, inner: &str) -> String {
    format!("<w:p><w:pPr>{props}</w:pPr>{inner}</w:p>")
}

pub fn row(props: &str, cells: &[String]) -> String {
    let cell = |c: &String| {
        format!("<w:tc><w:tcPr><w:tcW w:w=\"2400\" w:type=\"dxa\"/></w:tcPr>{c}</w:tc>")
    };
    let cells: String = cells.iter().map(cell).collect();
    format!("<w:tr><w:trPr>{props}</w:trPr>{cells}</w:tr>")
}

pub fn table(rows: &str, columns: usize) -> String {
    let grid = "<w:gridCol w:w=\"2400\"/>".repeat(columns);
    format!("<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl>")
}

pub fn plain(text: &str) -> String {
    para("", &run("", text))
}

/// A run with a text box that is anchored at the start of its paragraph.
pub fn boxed(wrap: &str, text: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" layoutInCell="1"><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="635000" cy="508000"/><wp:{wrap}/><a:graphic><a:graphicData><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:spPr/><wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
        plain(text)
    )
}

/// What the fixtures have not: a header row over columns and pages, a table in a cell whose row
/// is cut by a page's end, breaks one after the other, decomposed text, letters from right to
/// left, capitals, headers with a table, positioned tables with one in them,
/// and objects in cells.
fn own() -> Vec<(&'static str, Vec<u8>)> {
    let prose = "Doanh thu thuần tăng so với năm trước nhờ mở rộng thị trường và chi phí giảm. ";
    let columns =
        "<w:sectPr><w:type w:val=\"continuous\"/><w:cols w:num=\"2\" w:space=\"720\"/></w:sectPr>";
    let brk = "<w:r><w:br w:type=\"page\"/></w:r>";
    let column = "<w:r><w:br w:type=\"column\"/></w:r>";

    let head = [plain("Khoản mục"), plain("Kỳ này")];
    let mut rows = row("<w:tblHeader/>", &head);
    for i in 0..90 {
        rows += &row("", &[plain(&format!("Dòng {i}")), plain("1.234")]);
    }
    let in_columns = [
        plain(&prose.repeat(20)),
        table(&rows, 2),
        para(
            columns,
            &[run("", "Cột một"), column.into(), run("", "cột hai")].concat(),
        ),
        plain("Sau hai cột"),
    ];

    let inner = table(&row("", &[plain("Trong 1"), plain(&prose.repeat(2))]), 2);
    let long: String = (0..30).map(|i| plain(&format!("{i}. {prose}"))).collect();
    let nested = [
        plain("Trước bảng"),
        table(
            &[
                row(
                    "",
                    &[plain("Trái"), format!("{inner}{}", plain("")), plain("")],
                ),
                row("", &[long.clone(), plain("ngắn"), long]),
            ]
            .concat(),
            3,
        ),
        plain("Sau bảng"),
    ];

    let breaks = [
        para(
            "",
            &[run("", "Trước "), brk.into(), run("", "sau")].concat(),
        ),
        para("", &[brk.to_string(), run("", "đứng sau ngắt")].concat()),
        para(
            "",
            &[run("", "a"), brk.into(), brk.into(), run("", "b")].concat(),
        ),
        para("", &[run("", "Hết trang"), brk.into()].concat()),
        plain("Trang cuối"),
    ];

    let decomposed: String =
        unicode_normalization::UnicodeNormalization::nfd(prose.repeat(8).as_str()).collect();
    let letters = [
        plain(&decomposed),
        para("<w:jc w:val=\"both\"/>", &run("", &decomposed)),
        para(
            "",
            &[run("<w:caps/>", "Straße ở huế"), run("", " sau")].concat(),
        ),
        plain(&prose.repeat(6)),
    ];

    let turned = [
        plain("Trước שלום עולם sau"),
        plain("السلام عليكم"),
        plain(&"מילה ארוכה מאוד ".repeat(20)),
        plain("Sau cùng"),
    ];

    let bands = mini_hf(
        &[prose, brk, prose]
            .map(|t| if t == brk { para("", brk) } else { plain(t) })
            .concat(),
        &[
            plain("Đầu trang"),
            table(&row("", &[plain("Trái"), plain("Phải")]), 2),
            plain(""),
        ]
        .concat(),
        &[plain("Chân trang"), plain("dòng hai")].concat(),
    );
    // A table of two cells that stands at `y` below the paragraph after it.
    let positioned = |y: u32, cells: &[String]| {
        let at = format!("<w:tblpPr w:vertAnchor=\"text\" w:horzAnchor=\"text\" w:tblpY=\"{y}\"/>");
        table(&row("", cells), cells.len()).replacen(
            "<w:tblPr/>",
            &format!("<w:tblPr>{at}</w:tblPr>"),
            1,
        )
    };
    let within = table(&row("", &[plain("Lồng 1"), plain("Lồng 2")]), 2);
    let placed = |y| {
        let long = [
            plain("Ô phải"),
            plain(&prose.repeat(2)),
            within.clone(),
            plain(""),
        ];
        positioned(y, &[plain("Ô trái"), long.concat()])
    };
    let with_positioned = mini_hf(
        &[plain("Trước"), placed(1200), plain(prose), plain("Sau")].concat(),
        &[plain("Đầu trang"), placed(400), plain("Dưới bảng")].concat(),
        &plain("Chân trang"),
    );
    // Objects in the cells of a table: a box with text beside it, one in front of it, and a table.
    let square = r#"wrapSquare wrapText="bothSides""#;
    let small = positioned(300, &[plain("Lồng 1"), plain("Lồng 2")]);
    let objects = [
        plain("Trước"),
        table(
            &[
                row(
                    "",
                    &[
                        para("", &[boxed(square, "Hộp"), run("", prose)].concat()),
                        para("", &[boxed("wrapNone", "Nổi"), run("", "Chữ")].concat()),
                    ],
                ),
                row(
                    "",
                    &[
                        plain("Trái"),
                        [plain("Trên"), small, plain("Dưới")].concat(),
                    ],
                ),
            ]
            .concat(),
            2,
        ),
        plain("Sau"),
    ];
    // Merged cells, whose rows the page's end cuts apart at different heights.
    let merge = |kind: &str, height: u32, text: &str, beside: &str| {
        let first = format!("<w:tc><w:tcPr><w:tcW w:w=\"2400\" w:type=\"dxa\"/><w:vMerge{kind}/></w:tcPr>{text}</w:tc>");
        let height = format!("<w:trHeight w:val=\"{height}\"/>");
        row(&height, &[plain(beside)]).replacen("<w:tc>", &format!("{first}<w:tc>"), 1)
    };
    let merged: String = (0..14)
        .map(|n| {
            let lines: String = match n % 3 {
                2 => plain(&prose.repeat(3)),
                _ => (0..9).map(|i| plain(&format!("Gộp {n}.{i}"))).collect(),
            };
            let rows = merge(" w:val=\"restart\"", 400, &lines, "Trên")
                + &merge("", 2000 + n * 60, &plain(""), "Dưới");
            table(&rows, 2) + &plain(&format!("Giữa {n}"))
        })
        .collect();
    vec![
        ("own-columns", mini(&in_columns.concat())),
        ("own-nested", mini(&nested.concat())),
        ("own-breaks", mini(&breaks.concat())),
        ("own-letters", mini(&letters.concat())),
        ("own-right-to-left", mini(&turned.concat())),
        ("own-bands", bands),
        ("own-positioned", with_positioned),
        ("own-objects-in-cells", mini(&objects.concat())),
        ("own-merged", mini(&merged)),
    ]
}
