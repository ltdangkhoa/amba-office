//! The W3 typing sweep's fixes: typing around fields and links, inside content controls and
//! inline wrappers, next to special run content; Enter and joins at their edges.

use crate::docx::para_edit::{check_paragraph, edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::test_support::{mini, part_text};
use crate::gate_docx::verify_docx_edit;

fn r(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn field(instr: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{instr}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r(result)
    )
}

/// The layout's text of body paragraph `i`.
fn laid(input: &[u8], i: usize) -> String {
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(input, &fonts, &Default::default())
        .unwrap()
        .texts[i]
        .clone()
}

/// Edits paragraph `i` from its layout text to `new`; the gate passes; the new document.xml.
fn typed(input: &[u8], i: u32, new: &str) -> (Vec<u8>, String) {
    let old = laid(input, i as usize);
    let done =
        edit_paragraph_text(input, i, &old, new).unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(laid(&done.edited.bytes, i as usize), new);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    (done.edited.bytes, xml)
}

fn refused(input: &[u8], i: u32, new: &str) -> ParaRefusal {
    let old = laid(input, i as usize);
    match edit_paragraph_text(input, i, &old, new) {
        Err(ParaError::Refused(r)) => r,
        other => panic!("not refused: {:?}", other.err()),
    }
}

/// Text of `xml` between `a` and `b` (both found once).
fn between<'a>(xml: &'a str, a: &str, b: &str) -> &'a str {
    let s = xml.find(a).unwrap() + a.len();
    &xml[s..s + xml[s..].find(b).unwrap()]
}

#[test]
fn types_beside_a_complex_field_never_into_it() {
    let input = mini(&format!(
        "<w:p>{}{}{}</w:p>",
        r("Trang "),
        field(" PAGE ", "1"),
        r(" cuối")
    ));
    assert_eq!(laid(&input, 0), "Trang 1 cuối");
    // Right after the field: a run of its own after the end fldChar.
    let (_, xml) = typed(&input, 0, "Trang 1x cuối");
    let after_end = between(&xml, r#"w:fldCharType="end"/></w:r>"#, "cuối");
    assert!(after_end.contains(">x<"), "{after_end}");
    // Right before it, at the paragraph start and the end.
    let (_, xml) = typed(&input, 0, "Trang x1 cuối");
    assert!(
        between(&xml, "Trang", "w:fldCharType=\"begin\"").contains(">x<"),
        "{xml}"
    );
    typed(&input, 0, "xTrang 1 cuối");
    typed(&input, 0, "Trang 1 cuốix");
    // Into the result, or deleting it: refused as a field.
    let lone = mini(&format!(
        "<w:p>{}{}{}</w:p>",
        r("A "),
        field(" REF x ", "Mục 2"),
        r(" B")
    ));
    assert_eq!(laid(&lone, 0), "A Mục 2 B");
    assert_eq!(refused(&lone, 0, "A Mxục 2 B"), ParaRefusal::Field);
    assert_eq!(refused(&lone, 0, "A Mục  B"), ParaRefusal::Field);
    assert_eq!(refused(&lone, 0, "A  B"), ParaRefusal::Field);
    // The check says where the field is.
    let info = check_paragraph(&lone, 0, "A Mục 2 B").unwrap();
    assert_eq!(info.fields, vec![(2, 7)]);
}

#[test]
fn a_field_at_the_paragraph_start_takes_text_before_it() {
    let input = mini(&format!(
        "<w:p>{}{}</w:p>",
        field(" DATE ", "19/11"),
        r(" hôm nay")
    ));
    let (_, xml) = typed(&input, 0, "x19/11 hôm nay");
    let p = between(&xml, "<w:p>", "fldCharType=\"begin\"");
    assert!(p.contains(">x<"), "{xml}");
}

#[test]
fn simple_fields_and_fields_in_links_keep_their_results() {
    let simple = mini(&format!(
        r#"<w:p>{}<w:fldSimple w:instr=" PAGE ">{}</w:fldSimple>{}</w:p>"#,
        r("Trang "),
        r("1"),
        r(".")
    ));
    let (_, xml) = typed(&simple, 0, "Trang 1x.");
    assert!(
        between(&xml, "</w:fldSimple>", "</w:p>").contains(">x<"),
        "{xml}"
    );
    assert_eq!(refused(&simple, 0, "Trang 2."), ParaRefusal::Field);
    // A table-of-contents entry: a link holding a PAGEREF field.
    let toc = mini(&format!(
        r#"<w:p><w:hyperlink w:anchor="_Toc1">{}<w:r><w:tab/></w:r>{}</w:hyperlink></w:p>"#,
        r("Mục một"),
        field(" PAGEREF _Toc1 \\h ", "3")
    ));
    assert_eq!(laid(&toc, 0), "Mục một\t3");
    typed(&toc, 0, "Mục một!\t3");
    assert_eq!(refused(&toc, 0, "Mục một\t4"), ParaRefusal::Field);
}

#[test]
fn a_field_spanning_paragraphs_is_refused() {
    let input = mini(&format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p><w:p>{}<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        r("Một"),
        r("Hai")
    ));
    assert_eq!(refused(&input, 0, "Mộtx"), ParaRefusal::Field);
    assert_eq!(refused(&input, 1, "Haix"), ParaRefusal::Field);
}

#[test]
fn a_field_nested_in_an_instruction_is_not_text() {
    let input = mini(&format!(
        r#"<w:p>{}<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> IF </w:instrText></w:r>{}<w:r><w:instrText> = "" "a" "b" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>{}</w:p>"#,
        r("Đầu "),
        field(" MERGEFIELD Ten ", "«Ten»"),
        r("b"),
        r(" cuối")
    ));
    assert_eq!(laid(&input, 0), "Đầu b cuối");
    typed(&input, 0, "Đầu xb cuối");
    typed(&input, 0, "Đầu bx cuối");
}

#[test]
fn types_inside_a_link_and_beside_it_at_its_edges() {
    let input = mini(&format!(
        r#"<w:p><w:hyperlink w:anchor="a"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>liên kết</w:t></w:r></w:hyperlink>{}</w:p>"#,
        r(" sau")
    ));
    // Inside: the link's own run.
    let (_, xml) = typed(&input, 0, "liên xkết sau");
    assert!(
        between(&xml, "<w:hyperlink", "</w:hyperlink>").contains("liên xkết")
            || between(&xml, "<w:hyperlink", "</w:hyperlink>").contains(">x<"),
        "{xml}"
    );
    // At its end and its start: outside it, without the link's style.
    let (_, xml) = typed(&input, 0, "liên kếtx sau");
    let after = between(&xml, "</w:hyperlink>", "</w:p>");
    assert!(
        after.contains(">x<") && !after.contains("Hyperlink"),
        "{xml}"
    );
    let (_, xml) = typed(&input, 0, "xliên kết sau");
    assert!(
        between(&xml, "<w:p>", "<w:hyperlink").contains(">x<"),
        "{xml}"
    );
    // Replacing across its edge is still refused.
    assert_eq!(refused(&input, 0, "liên kếxsau"), ParaRefusal::Link);
}

#[test]
fn special_run_content_is_typed_around() {
    for (inner, shown) in [
        ("<w:r><w:t>Hà</w:t><w:br/><w:t>Nội</w:t></w:r>", "Hà\nNội"),
        ("<w:r><w:t>Hà</w:t><w:cr/><w:t>Nội</w:t></w:r>", "Hà\nNội"),
        (
            "<w:r><w:t>Hà</w:t><w:noBreakHyphen/><w:t>Nội</w:t></w:r>",
            "Hà\u{2011}Nội",
        ),
        (
            "<w:r><w:t>Hà</w:t><w:softHyphen/><w:t>Nội</w:t></w:r>",
            "HàNội",
        ),
        (
            r#"<w:r><w:t>Hà</w:t><w:sym w:font="Wingdings" w:char="F0FC"/><w:t>Nội</w:t></w:r>"#,
            "Hà✓Nội",
        ),
        (
            r#"<w:r><w:t>Hà</w:t><w:ptab w:relativeTo="margin" w:alignment="center" w:leader="none"/><w:t>Nội</w:t></w:r>"#,
            "Hà\tNội",
        ),
        (
            r#"<w:r><w:t>Hà</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>ẩn</w:t></w:r><w:r><w:t>Nội</w:t></w:r>"#,
            "HàNội",
        ),
        (
            r#"<w:r><w:t>Hà</w:t></w:r><w:r><w:ruby><w:rubyPr><w:hps w:val="12"/></w:rubyPr><w:rt><w:r><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:t>Nội</w:t></w:r>"#,
            "HàNội",
        ),
        (
            r#"<w:r><w:t>Hà</w:t></w:r><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath><w:r><w:t>Nội</w:t></w:r>"#,
            "HàNội",
        ),
    ] {
        let input = mini(&format!("<w:p>{inner}</w:p>"));
        assert_eq!(laid(&input, 0), shown, "{inner}");
        typed(&input, 0, &format!("x{shown}"));
        typed(&input, 0, &format!("{shown}y"));
        let mid = shown.replacen("Hà", "Hà!", 1);
        typed(&input, 0, &mid);
        let after: String = shown.replacen("Nội", "!Nội", 1);
        typed(&input, 0, &after);
    }
}

#[test]
fn types_inside_wrappers_and_text_controls() {
    for inner in [
        format!(
            r#"<w:smartTag w:uri="u" w:element="place">{}</w:smartTag>"#,
            r("Hà Nội")
        ),
        format!(
            r#"<w:customXml w:element="ten">{}</w:customXml>"#,
            r("Hà Nội")
        ),
        format!(r#"<w:dir w:val="rtl">{}</w:dir>"#, r("Hà Nội")),
        format!(r#"<w:bdo w:val="rtl">{}</w:bdo>"#, r("Hà Nội")),
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="1"/><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
            r("Hà Nội")
        ),
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="2"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
            r("Hà Nội")
        ),
    ] {
        let input = mini(&format!("<w:p>{}{inner}{}</w:p>", r("Ở "), r(".")));
        assert_eq!(laid(&input, 0), "Ở Hà Nội.", "{inner}");
        typed(&input, 0, "Ở Hà xNội.");
        typed(&input, 0, "Ở Hà Nộix.");
    }
    // A drop-down list, a locked or bound control stays as it is.
    for pr in [
        r#"<w:dropDownList><w:listItem w:displayText="Có" w:value="1"/></w:dropDownList>"#,
        r#"<w:lock w:val="contentLocked"/>"#,
        r#"<w:showingPlcHdr/>"#,
    ] {
        let input = mini(&format!(
            r#"<w:p>{}<w:sdt><w:sdtPr><w:id w:val="3"/>{pr}</w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></w:p>"#,
            r("Ở "),
            r("Có")
        ));
        assert_eq!(refused(&input, 0, "Ở xCó"), ParaRefusal::Control, "{pr}");
    }
}

#[test]
fn paragraphs_in_block_controls_and_custom_xml_take_text() {
    let input = mini(&format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="5"/></w:sdtPr><w:sdtContent><w:p>{}</w:p></w:sdtContent></w:sdt><w:customXml w:element="k"><w:p>{}</w:p></w:customXml><w:sdt><w:sdtPr><w:id w:val="6"/><w:lock w:val="sdtContentLocked"/></w:sdtPr><w:sdtContent><w:p>{}</w:p></w:sdtContent></w:sdt>"#,
        r("Một"),
        r("Hai"),
        r("Ba")
    ));
    typed(&input, 0, "Mộtx");
    typed(&input, 1, "Haix");
    assert_eq!(refused(&input, 2, "Bax"), ParaRefusal::Control);
}

#[test]
fn a_page_field_shown_with_another_number_refuses_as_a_field() {
    // Saved "12", the page shows another number: the view's text differs around the field.
    let input = mini(&format!(
        "<w:p>{}{}{}</w:p>",
        r("Trang "),
        field(" PAGE ", "12"),
        r(".")
    ));
    assert_eq!(
        check_paragraph(&input, 0, "Trang 3.").err(),
        Some(ParaError::Refused(ParaRefusal::Field))
    );
}

#[test]
fn enter_at_a_content_control_s_start_goes_before_it_and_inside_is_refused() {
    let input = mini(&format!(
        r#"<w:p>{}<w:sdt><w:sdtPr><w:id w:val="4"/><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>{}</w:p>"#,
        r("Tên: "),
        r("Nguyễn Văn A"),
        r(".")
    ));
    let text = "Tên: Nguyễn Văn A.";
    let s = split_paragraph(&input, 0, text, 5).unwrap();
    assert_eq!(
        (s.first.as_str(), s.second.as_str()),
        ("Tên: ", "Nguyễn Văn A.")
    );
    assert_eq!(
        split_paragraph(&input, 0, text, 8).err(),
        Some(ParaError::Refused(ParaRefusal::Control))
    );
}

#[test]
fn decomposed_vietnamese_is_edited_as_the_view_reads_it() {
    use unicode_normalization::UnicodeNormalization;
    let nfd = "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t";
    let nfc: String = nfd.nfc().collect();
    let input = mini(&format!("<w:p>{}</w:p>{}", r(nfd), "<w:p/>"));
    // The view's text is the layout's fragments, NFC.
    assert_eq!(check_paragraph(&input, 0, &nfc).unwrap().text, nfc);
    // Text beside the edit stays as the file has it: decomposed, byte for byte.
    let done = edit_paragraph_text(&input, 0, &nfc, &format!("{nfc}!")).unwrap();
    let g = verify_docx_edit(&input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(xml.contains(nfd) && xml.contains("!</w:t>"), "{xml}");
    // The undo restores the file's bytes.
    let back = edit_paragraph_text(&done.edited.bytes, 0, &format!("{nfc}!"), &nfc).unwrap();
    assert!(part_text(&back.edited.bytes, "word/document.xml").contains(&format!("{nfd}</w:t>")));
    // An edit in the middle replaces the one letter it touches and keeps the others as they are.
    let mid = nfc.replacen("ng", "nxg", 1);
    let done = edit_paragraph_text(&input, 0, &nfc, &mid).unwrap();
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(
        xml.contains("Tie\u{302}\u{301}n") && xml.contains("g Vie\u{323}\u{302}t"),
        "{xml}"
    );
    let s = split_paragraph(&input, 0, &nfc, 5).unwrap();
    assert_eq!(s.second, " Việt");
    let m = merge_paragraphs(&input, 0, &nfc, "").unwrap();
    assert_eq!(m.text, nfc);
}

#[test]
fn text_is_typed_beside_a_floating_box_and_the_box_stays() {
    let anchor = r#"<w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="900000" cy="300000"/><wp:wrapNone/><wp:docPr id="7" name="Hộp"/></wp:anchor></w:drawing></w:r>"#;
    let input = mini(&format!("<w:p>{}{anchor}{}</w:p>", r("Trước "), r("sau")));
    assert_eq!(laid(&input, 0), "Trước sau");
    let (_, xml) = typed(&input, 0, "Trước xsau");
    assert!(xml.contains("wp:anchor"), "{xml}");
    let (_, xml) = typed(&input, 0, "Trưsau");
    assert!(xml.contains("wp:anchor"), "{xml}");
    // An inline picture is still refused: it is a character of the line.
    let inline = mini(&format!(
        r#"<w:p>{}<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"/></w:drawing></w:r></w:p>"#,
        r("Ảnh ")
    ));
    assert_eq!(refused(&inline, 0, "Ảnh x"), ParaRefusal::Object);
}

#[test]
fn enter_splits_links_and_wrappers_and_stops_at_fields_and_sections() {
    let input = mini(&format!(
        r#"<w:p>{}<w:hyperlink w:anchor="a">{}</w:hyperlink>{}{}</w:p><w:p><w:pPr><w:sectPr/></w:pPr>{}</w:p>{}"#,
        r("Đầu "),
        r("liên kết"),
        field(" PAGE ", "7"),
        r(" cuối"),
        r("Mục"),
        "<w:p/>"
    ));
    let text = laid(&input, 0);
    assert_eq!(text, "Đầu liên kết7 cuối");
    // Inside the link: two links with the same target.
    let s = split_paragraph(&input, 0, &text, 8).unwrap();
    assert_eq!(
        (s.first.as_str(), s.second.as_str()),
        ("Đầu liên", " kết7 cuối")
    );
    let xml = part_text(&s.edited.bytes, "word/document.xml");
    assert_eq!(xml.matches(r#"w:anchor="a""#).count(), 2, "{xml}");
    // At the field's start and end; inside it is refused.
    let s = split_paragraph(&input, 0, &text, 12).unwrap();
    assert_eq!(s.second, "7 cuối");
    let s = split_paragraph(&input, 0, &text, 13).unwrap();
    assert_eq!(s.second, " cuối");
    let deep = mini(&format!(
        "<w:p>{}{}</w:p>",
        r("A "),
        field(" REF x ", "Mục 2")
    ));
    assert_eq!(
        split_paragraph(&deep, 0, "A Mục 2", 4).err(),
        Some(ParaError::Refused(ParaRefusal::Field))
    );
    // A section's last paragraph: Enter keeps the mark on the second half; a join with the
    // next paragraph removes the break and the two sections become one (as in Word).
    let s = split_paragraph(&input, 1, "Mục", 1).unwrap();
    assert_eq!((s.first.as_str(), s.second.as_str()), ("M", "ục"));
    assert!(merge_paragraphs(&input, 1, "Mục", "").is_ok());
}
