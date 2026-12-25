//! Paragraph text edits: diff to runs, formatting kept, refusals, layout order.

use super::*;
use crate::docx::test_support::{changed, mini, part_text};
use crate::gate_docx::verify_docx_edit;

const B: &str = "<w:rPr><w:b/></w:rPr>";
const I: &str = "<w:rPr><w:i/></w:rPr>";
const U: &str = r#"<w:rPr><w:u w:val="single"/></w:rPr>"#;

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para(runs: &[(&str, &str)]) -> String {
    let inner: String = runs.iter().map(|(p, t)| run(p, t)).collect();
    format!("<w:p>{inner}</w:p>")
}

/// Edits paragraph `i` and checks the gate passes and only the main part changed.
fn edit(input: &[u8], i: u32, old: &str, new: &str) -> (Vec<u8>, String) {
    let done = edit_paragraph_text(input, i, old, new).unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &done.edited.bytes),
        vec!["word/document.xml".to_string()]
    );
    assert_eq!(done.previous, old);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    (done.edited.bytes, xml)
}

fn refused(input: &[u8], i: u32, old: &str, new: &str) -> ParaRefusal {
    match edit_paragraph_text(input, i, old, new) {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("edit was not refused"),
    }
}

/// The read-only check's refusal.
fn check_refused(input: &[u8], i: u32, old: &str) -> ParaRefusal {
    match check_paragraph(input, i, old) {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("check was not refused"),
    }
}

/// Runs of the first paragraph as (properties, text).
fn runs_of(xml: &str, nth: usize) -> Vec<(String, String)> {
    let doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    let body = doc.root.child("body").unwrap();
    let p = body.els().filter(|e| e.local() == "p").nth(nth).unwrap();
    p.els()
        .filter(|e| e.local() == "r")
        .map(|r| {
            let props = r
                .child("rPr")
                .map(|x| {
                    x.els()
                        .map(|e| e.local().to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            let text = r
                .els()
                .filter(|e| e.local() == "t")
                .map(|t| t.text())
                .collect::<String>();
            (props, text)
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn insert_inside_one_run_keeps_its_formatting() {
    let input = mini(&para(&[(B, "Hello world")]));
    let (_, xml) = edit(&input, 0, "Hello world", "Hello brave world");
    let runs = runs_of(&xml, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<String>(),
        "Hello brave world"
    );
    assert!(runs.iter().all(|r| r.0 == "b"), "{runs:?}");
}

#[test]
fn replace_across_a_run_boundary_keeps_both_formats() {
    let input = mini(&para(&[(B, "Hello "), (I, "world")]));
    let (_, xml) = edit(&input, 0, "Hello world", "Hello, World");
    // Changed: " w" → ", W" (first replaced character is bold); "Hello" and "orld" untouched.
    assert_eq!(
        runs_of(&xml, 0),
        pairs(&[("b", "Hello"), ("b", ", W"), ("i", "orld")])
    );
}

#[test]
fn insert_at_a_run_boundary_takes_the_left_run() {
    let input = mini(&para(&[(B, "AB"), (I, "CD")]));
    let (_, xml) = edit(&input, 0, "ABCD", "ABxCD");
    assert_eq!(
        runs_of(&xml, 0),
        pairs(&[("b", "AB"), ("b", "x"), ("i", "CD")])
    );
    // At the paragraph's start there is no left run: the first run's formatting.
    let (_, xml) = edit(&input, 0, "ABCD", "xABCD");
    assert_eq!(
        runs_of(&xml, 0),
        pairs(&[("b", "x"), ("b", "AB"), ("i", "CD")])
    );
}

#[test]
fn deleting_a_whole_run_keeps_its_neighbours() {
    let input = mini(&para(&[(B, "AB"), (I, "CD"), (U, "EF")]));
    let (_, xml) = edit(&input, 0, "ABCDEF", "ABEF");
    assert_eq!(runs_of(&xml, 0), pairs(&[("b", "AB"), ("u", "EF")]));
}

#[test]
fn other_paragraphs_stay_byte_identical() {
    let body = format!(
        "{}{}{}",
        para(&[(B, "First")]),
        para(&[(I, "Second")]),
        para(&[(U, "Third")])
    );
    let input = mini(&body);
    let (_, xml) = edit(&input, 1, "Second", "2nd");
    assert!(
        xml.contains(&run(B, "First")) && xml.contains(&run(U, "Third")),
        "{xml}"
    );
}

#[test]
fn vietnamese_text_nfc_and_nfd() {
    let input = mini(&para(&[(B, "Tiếng "), (I, "Việt")]));
    let (_, xml) = edit(&input, 0, "Tiếng Việt", "Tiếng Việt Nam");
    assert_eq!(
        runs_of(&xml, 0),
        pairs(&[("b", "Tiếng "), ("i", "Việt"), ("i", " Nam")])
    );
    // A file with decomposed letters: the view reads NFC, a letter and its marks change together,
    // and the letters beside the edit stay as the file has them.
    let file = "Hoa\u{300} bi\u{300}nh";
    let input = mini(&para(&[(B, file)]));
    let (_, xml) = edit(&input, 0, "Hoà bình", "Hoá bình");
    let text: String = runs_of(&xml, 0).iter().map(|r| r.1.as_str()).collect();
    assert_eq!(text, "Ho\u{e1} bi\u{300}nh");
    // NFC typed over NFD text.
    assert_eq!(text_diff("Hoa\u{300}", "Hoà"), (2, 4, "à".to_string()));
}

/// Characters of the file that are composed in a group: a letter typed beside them leaves them as
/// the file has them, and they are deleted together.
#[test]
fn characters_that_are_composed_in_a_group_stay_together() {
    let groups = [
        (
            "a syllable of three letters",
            "\u{1100}\u{1161}\u{11A8}",
            "\u{AC01}",
        ),
        (
            "more marks than fit the letter",
            "a\u{30D}\u{323}",
            "\u{1EA1}\u{30D}",
        ),
        ("a letter that stands for two", "\u{958}", "\u{915}\u{93C}"),
        (
            "a mark that stands for two",
            "\u{F40}\u{F73}",
            "\u{F40}\u{F71}\u{F72}",
        ),
    ];
    for (what, group, shown) in groups {
        let file = format!("x{group}yz");
        let input = mini(&para(&[(B, file.as_str())]));
        let old = format!("x{shown}yz");
        // The text the file has after the edit; an edit reads it back as `new`.
        let made = |new: String| -> String {
            let (bytes, xml) = edit(&input, 0, &old, &new);
            let back = check_paragraph(&bytes, 0, &new);
            assert!(back.is_ok(), "{what}: {new:?} is not read back");
            runs_of(&xml, 0).into_iter().map(|r| r.1).collect()
        };
        let after = made(format!("x{shown}qyz"));
        assert_eq!(after, format!("x{group}qyz"), "{what}: typed after");
        let before = made(format!("xq{shown}yz"));
        assert_eq!(before, format!("xq{group}yz"), "{what}: typed before");
        let beside = made(format!("x{shown}z"));
        assert_eq!(beside, format!("x{group}z"), "{what}: deleted beside");
        assert_eq!(made("xyz".to_string()), "xyz", "{what}: deleted");
    }
}

#[test]
fn text_diff_is_minimal() {
    assert_eq!(text_diff("abc", "abc"), (3, 3, String::new()));
    assert_eq!(text_diff("aaa", "aaaa"), (3, 3, "a".to_string()));
    assert_eq!(text_diff("abcd", "ad"), (1, 3, String::new()));
    assert_eq!(text_diff("", "x"), (0, 0, "x".to_string()));
}

#[test]
fn an_empty_paragraph_takes_its_mark_formatting() {
    let input = mini("<w:p><w:pPr><w:rPr><w:b/></w:rPr></w:pPr></w:p>");
    let (_, xml) = edit(&input, 0, "", "New text");
    assert_eq!(runs_of(&xml, 0), pairs(&[("b", "New text")]));
}

#[test]
fn table_cells_count_in_layout_order() {
    let cell = |t: &str| format!("<w:tc>{}</w:tc>", para(&[("", t)]));
    let body = format!(
        "{}<w:tbl><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>{}",
        para(&[("", "Before")]),
        cell("One"),
        cell("Two"),
        para(&[("", "After")])
    );
    let input = mini(&body);
    let (out, _) = edit(&input, 2, "Two", "Twelve");
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&out, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.texts, vec!["Before", "One", "Twelve", "After"]);
    assert_eq!(refused(&input, 4, "", "x"), ParaRefusal::NotFound);
}

#[test]
fn a_hyperlink_the_edit_does_not_touch_is_fine() {
    let p = format!(
        r#"<w:p>{}<w:hyperlink w:anchor="top">{}</w:hyperlink>{}</w:p>"#,
        run("", "See "),
        run("", "site"),
        run("", " now ok")
    );
    let input = mini(&p);
    edit(&input, 0, "See site now ok", "See site now fine");
    // Inside the link the text changes in it; right after it the new text goes after it.
    let (_, xml) = edit(&input, 0, "See site now ok", "See page now ok");
    assert!(
        xml.contains(r#"<w:hyperlink w:anchor="top"><w:r><w:t xml:space="preserve">pag</w:t>"#),
        "{xml}"
    );
    let (_, xml) = edit(&input, 0, "See site now ok", "See site, now ok");
    assert!(
        xml.contains(
            r#"site</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve">,</w:t></w:r>"#
        ),
        "{xml}"
    );
    // Across its edge: refused.
    assert_eq!(
        refused(&input, 0, "See site now ok", "See sitxnow ok"),
        ParaRefusal::Link
    );
}

#[test]
fn refuses_what_it_does_not_handle() {
    let cases: Vec<(String, ParaRefusal)> = vec![
        // A field that ends in another paragraph (fields inside one are typed around,
        // `para_atoms`).
        (
            format!(
                r#"<w:p>{}<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>TOC</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#,
                run("", "Text")
            ),
            ParaRefusal::Field,
        ),
        // Tracked changes are typed around (`para_tracked_tests`), not refused.
        (
            format!(
                r#"<w:p><w:sdt><w:sdtPr><w:dropDownList/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></w:p>"#,
                run("", "Text")
            ),
            ParaRefusal::Control,
        ),
        (
            format!(
                r#"<w:sdt><w:sdtPr><w:lock w:val="contentLocked"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
                para(&[("", "Text")])
            ),
            ParaRefusal::Control,
        ),
        (
            format!(r#"<w:p>{}<w:r><w:drawing/></w:r></w:p>"#, run("", "Text")),
            ParaRefusal::Object,
        ),
        (
            r#"<w:p><w:r><w:t>Te</w:t><w:pgNum/><w:t>xt</w:t></w:r></w:p>"#.to_string(),
            ParaRefusal::Unsupported(""),
        ),
    ];
    for (body, want) in cases {
        let input = mini(&body);
        let fonts = crate::text::FontLibrary::bundled();
        let laid = crate::docx_layout::layout_docx(&input, &fonts, &Default::default()).unwrap();
        let old = laid.texts[0].clone();
        assert_eq!(
            refused(&input, 0, &old, &format!("{}!", old.replace('\n', " "))),
            want,
            "{body}"
        );
        // The check before the owner types refuses the same way (one set of rules).
        assert_eq!(check_refused(&input, 0, &old), want, "check: {body}");
    }
}

#[test]
fn check_allows_what_the_edit_allows_and_lists_links() {
    let p = format!(
        r#"<w:p><w:bookmarkStart w:id="0" w:name="a"/>{}<w:hyperlink w:anchor="top">{}</w:hyperlink>{}<w:bookmarkEnd w:id="0"/></w:p>"#,
        run(B, "Xin chào "),
        run("", "trang"),
        run(I, " đây")
    );
    let input = mini(&format!("{p}{}", para(&[("", "Plain")])));
    let info = check_paragraph(&input, 0, "Xin chào trang đây").unwrap();
    assert_eq!(info.text, "Xin chào trang đây");
    assert_eq!(info.links, vec![(9, 14)]);
    let plain = check_paragraph(&input, 1, "Plain").unwrap();
    assert!(plain.links.is_empty());
    // An empty paragraph is editable too.
    let empty = mini("<w:p/>");
    assert_eq!(check_paragraph(&empty, 0, "").unwrap().text, "");
    // The edit agrees: away from the link it passes, touching it it is refused.
    edit(&input, 0, "Xin chào trang đây", "Xin chào trang đây nhé");
    assert_eq!(
        refused(&input, 0, "Xin chào trang đây", "Xin chào tran!"),
        ParaRefusal::Link
    );
    assert!(!touches_link(&info.links, 14, 14));
    assert!(touches_link(&info.links, 13, 15));
    assert!(!touches_link(&info.links, 15, 16));
}

#[test]
fn check_refuses_missing_and_text_read_differently() {
    let input = mini(&para(&[("", "Text")]));
    assert_eq!(check_refused(&input, 1, "Text"), ParaRefusal::NotFound);
    assert_eq!(
        check_refused(&input, 0, "Txt"),
        ParaRefusal::Unsupported("")
    );
    let hidden = mini(&para(&[
        ("", "Shown"),
        ("<w:rPr><w:vanish/></w:rPr>", " hidden"),
    ]));
    // A run hidden by its own properties is skipped as the layout skips it.
    assert_eq!(check_paragraph(&hidden, 0, "Shown").unwrap().text, "Shown");
    assert!(matches!(
        check_paragraph(b"not a zip", 0, ""),
        Err(ParaError::Failed(_))
    ));
}

#[test]
fn refuses_bad_text_and_text_read_differently() {
    let input = mini(&para(&[("", "Text")]));
    assert_eq!(
        refused(&input, 0, "Text", "Te\u{fff9}xt"),
        ParaRefusal::BadText
    );
    assert_eq!(
        refused(&input, 0, "Text", "Te\u{7}xt\u{fffe}"),
        ParaRefusal::NoChange
    );
    assert_eq!(refused(&input, 0, "Text", "Text"), ParaRefusal::NoChange);
    assert_eq!(
        refused(&input, 0, "Txt", "Text!"),
        ParaRefusal::Unsupported("")
    );
    // Hidden text: the layout does not show it, the runs hold it; typing goes around it, a
    // range across it is refused.
    let hidden = mini(&para(&[
        ("", "Shown"),
        ("<w:rPr><w:vanish/></w:rPr>", " hidden"),
        ("", " text"),
    ]));
    let (_, xml) = edit(&hidden, 0, "Shown text", "Shown! text");
    assert!(xml.contains(" hidden"), "{xml}");
    // Typed at the shown start of a paragraph that opens with hidden text (F-w-edit WE3): the
    // text is shown, with the first shown run's properties, and the hidden run stays hidden.
    let lead = mini(&para(&[
        ("<w:rPr><w:vanish/></w:rPr>", "chữ ẩn"),
        (B, " sau chữ ẩn."),
    ]));
    let (bytes, xml) = edit(&lead, 0, " sau chữ ẩn.", "x sau chữ ẩn.");
    assert_eq!(
        check_paragraph(&bytes, 0, "x sau chữ ẩn.").unwrap().text,
        "x sau chữ ẩn."
    );
    assert!(
        xml.contains("<w:vanish/></w:rPr><w:t xml:space=\"preserve\">chữ ẩn</w:t>"),
        "{xml}"
    );
    assert!(
        xml.contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">x</w:t>"),
        "{xml}"
    );
    assert_eq!(
        refused(&hidden, 0, "Shown text", "Showext"),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn a_replaced_line_break_comes_back_on_undo() {
    // thong-bao-2cot's signature (F-w-edit WE3): a selection over the soft break is replaced;
    // the undo writes the text before it back, line break included, in its runs' properties.
    let input = mini(&format!(
        "<w:p>{}<w:r><w:br/></w:r>{}</w:p>",
        run(B, "TỔNG GIÁM ĐỐC"),
        run("", "Nguyễn Văn Hoàng")
    ));
    let orig = "TỔNG GIÁM ĐỐC\nNguyễn Văn Hoàng";
    let (bytes, _) = edit(&input, 0, orig, "TỔNG GIÁM ĐỐCxyễn Văn Hoàng");
    let (back, xml) = edit(&bytes, 0, "TỔNG GIÁM ĐỐCxyễn Văn Hoàng", orig);
    assert_eq!(check_paragraph(&back, 0, orig).unwrap().text, orig);
    assert!(xml.contains("<w:br/>"), "{xml}");
    // A line break typed into plain text is a `w:br` too.
    let (_, xml) = edit(&mini(&para(&[("", "Text")])), 0, "Text", "Te\nxt");
    assert!(xml.contains("<w:br/>"), "{xml}");
}

#[test]
fn types_before_a_position_tab_at_the_start() {
    // cong-van's signature line (F-w-edit WE3): a paragraph opening with a `w:ptab`.
    let ptab = r#"<w:r><w:ptab w:relativeTo="margin" w:alignment="center" w:leader="none"/></w:r>"#;
    let input = mini(&format!(
        "<w:p>{ptab}{}{ptab}{}</w:p>",
        run("", "Người lập"),
        run("", "Giám đốc")
    ));
    let (old, new) = ("\tNgười lập\tGiám đốc", "x\tNgười lập\tGiám đốc");
    let (bytes, _) = edit(&input, 0, old, new);
    assert_eq!(check_paragraph(&bytes, 0, new).unwrap().text, new);
}

#[test]
fn locate_follows_the_layout_order() {
    let body = format!(
        "{}<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt><w:tbl><w:tr><w:tc>{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl><w:customXml>{}</w:customXml>{}",
        para(&[("", "a")]),
        para(&[("", "b")]),
        para(&[("", "c")]),
        para(&[("", "d")]),
        para(&[("", "e")]),
        para(&[("", "f")])
    );
    let input = mini(&body);
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&input, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.texts, vec!["a", "b", "c", "d", "e", "f"]);
    let mut doc = Document::open(input).unwrap();
    let body = doc.body().unwrap().clone();
    let plain: Vec<bool> = (0..6)
        .map(|i| locate_paragraph(&body, i).unwrap().1)
        .collect();
    // Content controls with text and custom XML hold paragraphs the editor types in.
    assert_eq!(plain, vec![true; 6]);
    assert!(locate_paragraph(&body, 6).is_none());
}

/// [`edit`] of paragraph 0 with the caret where the owner typed (in `new`, characters).
fn edit_at(input: &[u8], old: &str, new: &str, caret: usize) -> String {
    let done = edit_paragraph_text_at(input, 0, old, new, Some(caret))
        .unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    part_text(&done.edited.bytes, "word/document.xml")
}

#[test]
fn text_typed_after_a_bold_word_stays_bold() {
    // WB-fix: " và thêm" typed right after a bold word that a plain space follows. The diff
    // alone puts "và thêm " after the space (plain); the caret puts " và thêm" after "đậm".
    let input = mini(&para(&[("", "Chữ "), (B, "đậm"), ("", " tiếp")]));
    let (old, new) = ("Chữ đậm tiếp", "Chữ đậm và thêm tiếp");
    assert_eq!(text_diff(old, new), (8, 8, "và thêm ".to_string()));
    assert_eq!(text_diff_at(old, new, 15), (7, 7, " và thêm".to_string()));
    assert_eq!(
        runs_of(&edit_at(&input, old, new, 15), 0),
        pairs(&[("", "Chữ "), ("b", "đậm"), ("b", " và thêm"), ("", " tiếp")])
    );
    // One space, as a typing burst may write it.
    let xml = edit_at(&input, old, "Chữ đậm  tiếp", 8);
    assert_eq!(runs_of(&xml, 0)[2], ("b".to_string(), " ".to_string()));
    // The caret after the plain space: the plain run.
    let xml = edit_at(&input, old, "Chữ đậm x tiếp", 10);
    assert_eq!(
        runs_of(&xml, 0)[2..],
        pairs(&[("", " "), ("", "x "), ("", "tiếp")])[..]
    );
}

#[test]
fn text_typed_between_two_formats_and_at_the_start_follows_word() {
    let input = mini(&para(&[(I, "nghiêng"), (U, "gạch")]));
    let old = "nghiênggạch";
    // Between italic and underline: the character before the caret (italic).
    let xml = edit_at(&input, old, "nghiêngXgạch", 8);
    assert_eq!(
        runs_of(&xml, 0),
        pairs(&[("i", "nghiêng"), ("i", "X"), ("u", "gạch")])
    );
    // At the paragraph's start: the next character's.
    let xml = edit_at(&input, old, "Ynghiênggạch", 1);
    assert_eq!(runs_of(&xml, 0)[0], ("i".to_string(), "Y".to_string()));
    // A caret the change cannot end at is ignored.
    let xml = edit_at(&input, old, "nghiêngXgạch", 3);
    assert_eq!(runs_of(&xml, 0)[1], ("i".to_string(), "X".to_string()));
}

#[test]
fn a_caret_never_splits_a_letter_from_its_mark() {
    // "e" + combining circumflex: a caret between them is no place for the insertion.
    assert_eq!(
        text_diff_at("e\u{302}", "ee\u{302}", 2),
        (0, 0, "e".to_string())
    );
    assert_eq!(
        text_diff_at("e\u{302} x", "e\u{302}  x", 3),
        (2, 2, " ".to_string())
    );
}
