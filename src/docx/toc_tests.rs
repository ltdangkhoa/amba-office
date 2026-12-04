//! Table of contents recompute and page setup of the Word page view (W3e-A): entries and
//! page numbers from the layout, the field code kept, the gate, refusals, the view-only
//! layout, `PAGE`/`NUMPAGES` values, and page setup per section.

use super::{layout_fresh, update_toc};
use crate::docx::owner_page::{
    read_page, set_page_setup, Margins4, PageSetupIn, SectionIn, SizeIn,
};
use crate::docx::test_support::{mini, part_text, texts};
use crate::docx_layout::LayoutOptions;
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

fn fonts() -> &'static FontLibrary {
    static F: std::sync::OnceLock<FontLibrary> = std::sync::OnceLock::new();
    F.get_or_init(FontLibrary::bundled)
}

fn run(t: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#)
}

fn fld(kind: &str) -> String {
    format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#)
}

fn heading(level: u32, t: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr>{}</w:p>"#,
        run(t)
    )
}

fn page_break() -> &'static str {
    r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#
}

/// A stale entry: text, tab, a wrong page number, as Word writes it with `\h`.
fn stale_entry(first: bool, t: &str, page: &str) -> String {
    let head = if first {
        format!(
            r#"{}<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r>{}"#,
            fld("begin"),
            fld("separate")
        )
    } else {
        String::new()
    };
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr>{head}<w:hyperlink w:anchor="_Toc1" w:history="1">{}<w:r><w:tab/></w:r>{}</w:hyperlink></w:p>"#,
        run(t),
        run(page)
    )
}

/// Contents (a stale 3-entry TOC reading "9"), then Alpha on page 1, Beta on `beta_page`
/// (2 or 3), Gamma on page 3 or 4.
fn toc_doc(extra_break: bool) -> Vec<u8> {
    let mut b = String::new();
    b.push_str(&format!("<w:p>{}</w:p>", run("Mục lục")));
    b.push_str(&stale_entry(true, "Alpha", "9"));
    b.push_str(&stale_entry(false, "Beta", "9"));
    b.push_str(&stale_entry(false, "Gamma", "9"));
    b.push_str(&format!("<w:p>{}</w:p>", fld("end")));
    b.push_str(page_break());
    b.push_str(&heading(1, "Alpha"));
    b.push_str(page_break());
    if extra_break {
        b.push_str(page_break());
    }
    b.push_str(&heading(1, "Beta"));
    b.push_str(&heading(2, "Beta one"));
    b.push_str(page_break());
    b.push_str(&heading(1, "Gamma"));
    mini(&b)
}

fn with_part(bytes: &[u8], name: &str, xml: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in crate::docx::test_support::parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(if n == name { xml.as_bytes() } else { &c })
            .unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn lay(bytes: &[u8]) -> crate::docx_layout::PagedDocument {
    crate::docx_layout::layout_docx(bytes, fonts(), &LayoutOptions::default()).unwrap()
}

fn page_of(d: &crate::docx_layout::PagedDocument, text: &str) -> u32 {
    d.headings.iter().find(|h| h.text == text).unwrap().page + 1
}

fn toc_lines(bytes: &[u8]) -> Vec<String> {
    texts(bytes)
        .lines()
        .filter(|l| {
            ["Alpha\t", "Beta\t", "Beta one\t", "Gamma\t"]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .map(String::from)
        .collect()
}

fn update(bytes: &[u8]) -> Vec<u8> {
    let (e, n) = update_toc(bytes, fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(n, 1);
    let g = verify_docx_edit(bytes, &e.bytes, &e.scope, e.untracked.as_deref());
    assert!(g.ok, "gate rejected: {:?}", g.problems);
    crate::verifier::xml::parse(part_text(&e.bytes, "word/document.xml").as_bytes())
        .expect("well-formed");
    e.bytes
}

#[test]
fn update_writes_entries_with_the_laid_out_pages_and_keeps_the_field_code() {
    let input = toc_doc(false);
    let out = update(&input);
    let d = lay(&out);
    let (a, b, g) = (
        page_of(&d, "Alpha"),
        page_of(&d, "Beta"),
        page_of(&d, "Gamma"),
    );
    // The contents take page 1, so Alpha starts page 2.
    assert_eq!((a, b, g), (2, 3, 4));
    assert_eq!(
        toc_lines(&out),
        vec![
            format!("Alpha\t{a}"),
            format!("Beta\t{b}"),
            format!("Beta one\t{b}"),
            format!("Gamma\t{g}")
        ]
    );
    let xml = part_text(&out, "word/document.xml");
    assert!(xml.contains(r#"TOC \o "1-3" \h \z \u"#));
    assert_eq!(xml.matches(r#"w:fldCharType="begin""#).count(), 1);
    assert_eq!(xml.matches(r#"w:fldCharType="end""#).count(), 1);
    assert_eq!(xml.matches("<w:hyperlink").count(), 4);
    assert!(xml.contains(r#"w:leader="dot""#) && xml.contains(r#"w:val="right""#));
    // The headings got bookmarks the entries point at.
    assert_eq!(xml.matches("<w:bookmarkStart").count(), 4);
    // A second update changes nothing.
    assert_eq!(texts(&update(&out)), texts(&out));
}

#[test]
fn a_heading_moving_to_page_three_changes_its_number() {
    let before = update(&toc_doc(false));
    let after = update(&toc_doc(true));
    let line = |b: &[u8]| {
        toc_lines(b)
            .into_iter()
            .find(|l| l.starts_with("Beta\t"))
            .unwrap()
    };
    assert_eq!(line(&before), "Beta\t3");
    assert_eq!(line(&after), "Beta\t4");
}

#[test]
fn the_view_shows_fresh_pages_when_the_paragraphs_stay() {
    let input = toc_doc(false);
    let (paged, view) = layout_fresh(&input, fonts(), &LayoutOptions::default()).unwrap();
    // Three stale entries become four (Beta one): the paragraphs would shift.
    assert_eq!(view.count, 1);
    assert!(!view.applied);
    assert_eq!(paged, lay(&input));
    // Four stale entries: the fresh ones take the same paragraphs.
    let mut b = String::new();
    b.push_str(&format!("<w:p>{}</w:p>", run("Mục lục")));
    for (i, t) in ["Alpha", "Beta", "Beta one", "Gamma"].iter().enumerate() {
        b.push_str(&stale_entry(i == 0, t, "9"));
    }
    b.push_str(&format!("<w:p>{}</w:p>{}", fld("end"), page_break()));
    b.push_str(&heading(1, "Alpha"));
    b.push_str(page_break());
    b.push_str(&heading(1, "Beta"));
    b.push_str(&heading(2, "Beta one"));
    b.push_str(page_break());
    b.push_str(&heading(1, "Gamma"));
    let input = mini(&b);
    let (paged, view) = layout_fresh(&input, fonts(), &LayoutOptions::default()).unwrap();
    assert!(view.applied);
    let text: String = paged
        .pages
        .iter()
        .flat_map(|p| p.list.items.iter())
        .filter_map(|i| {
            if let crate::display::Item::Glyphs(g) = i {
                Some(g.text.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("|");
    assert!(!text.contains('9'), "stale pages are gone: {text}");
    assert_eq!(paged.headings.len(), 4);
}

#[test]
fn an_entry_split_by_enter_stays_drawn() {
    // bao-cao-tai-chinh p2 (F-w-edit WE4): the field ends in its last entry, so the fresh
    // entries take one paragraph more (a separate end paragraph). Enter in the middle entry
    // makes the counts equal; the view must still draw the file's split, not fresh entries.
    let mut b = String::new();
    b.push_str(&stale_entry(true, "Alpha", "1"));
    b.push_str(&stale_entry(false, "Beta", "1"));
    b.push_str(&stale_entry(false, "Gamma", "1").replace(
        "</w:hyperlink></w:p>",
        &format!("</w:hyperlink>{}</w:p>", fld("end")),
    ));
    b.push_str(&heading(1, "Alpha"));
    b.push_str(&heading(1, "Beta"));
    b.push_str(&heading(1, "Gamma"));
    let input = mini(&b);
    let (_, view) = layout_fresh(&input, fonts(), &LayoutOptions::default()).unwrap();
    assert!(!view.applied, "3 entries + an end paragraph against 3");
    let split = crate::docx::para_split::split_paragraph(&input, 1, "Beta\t1", 2).unwrap();
    let after = split.edited.bytes;
    let (paged, view) = layout_fresh(&after, fonts(), &LayoutOptions::default()).unwrap();
    assert!(!view.applied, "the split entry is not drawn away");
    assert_eq!(&paged.texts[..4], &["Alpha\t1", "Be", "ta\t1", "Gamma\t1"]);
    // Only page numbers differ: fresh entries are drawn.
    let mut stale = String::new();
    for (i, t) in ["Alpha", "Beta", "Gamma"].iter().enumerate() {
        stale.push_str(&stale_entry(i == 0, t, "9"));
    }
    stale.push_str(&format!("<w:p>{}</w:p>", fld("end")));
    stale.push_str(&heading(1, "Alpha"));
    stale.push_str(&heading(1, "Beta"));
    stale.push_str(&heading(1, "Gamma"));
    let (paged, view) = layout_fresh(&mini(&stale), fonts(), &LayoutOptions::default()).unwrap();
    assert!(view.applied);
    assert_eq!(&paged.texts[..3], &["Alpha\t1", "Beta\t1", "Gamma\t1"]);
}

#[test]
fn refusals_are_typed() {
    let tracked = mini(&format!(
        r#"<w:p>{}<w:r><w:instrText> TOC \o "1-3" </w:instrText></w:r>{}<w:ins w:id="1" w:author="a">{}</w:ins></w:p><w:p>{}</w:p>{}"#,
        fld("begin"),
        fld("separate"),
        run("x"),
        fld("end"),
        heading(1, "A")
    ));
    let r = update_toc(&tracked, fonts(), &LayoutOptions::default()).err();
    assert_eq!(
        r,
        Some(crate::docx::para_edit::ParaError::Refused(
            crate::docx::para_edit::ParaRefusal::Tracked
        ))
    );
    let sdt = mini(&format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent><w:p>{}<w:r><w:instrText> TOC \o "1-3" </w:instrText></w:r>{}{}</w:p><w:p>{}</w:p></w:sdtContent></w:sdt>{}"#,
        fld("begin"),
        fld("separate"),
        run("x"),
        fld("end"),
        heading(1, "A")
    ));
    let r = update_toc(&sdt, fonts(), &LayoutOptions::default()).err();
    assert_eq!(
        r,
        Some(crate::docx::para_edit::ParaError::Refused(
            crate::docx::para_edit::ParaRefusal::Control
        ))
    );
    let figures = toc_doc(false);
    let figures = {
        let xml = part_text(&figures, "word/document.xml").replace(r#"\o "1-3""#, r#"\c "Figure""#);
        with_part(&figures, "word/document.xml", &xml)
    };
    let r = update_toc(&figures, fonts(), &LayoutOptions::default()).err();
    assert_eq!(
        r,
        Some(crate::docx::para_edit::ParaError::Refused(
            crate::docx::para_edit::ParaRefusal::Unsupported("")
        ))
    );
    let none = mini(&heading(1, "A"));
    let r = update_toc(&none, fonts(), &LayoutOptions::default()).err();
    assert_eq!(
        r,
        Some(crate::docx::para_edit::ParaError::Refused(
            crate::docx::para_edit::ParaRefusal::NotFound
        ))
    );
}

#[test]
fn page_and_numpages_show_the_laid_out_values() {
    let fields = |kind: &str| {
        format!(
            r#"{}<w:r><w:instrText> {kind} </w:instrText></w:r>{}{}{}"#,
            fld("begin"),
            fld("separate"),
            run("77"),
            fld("end")
        )
    };
    let body = format!(
        "<w:p>{}</w:p>{}<w:p>{}{}{}</w:p>{}<w:p>{}{}{}</w:p>",
        run("one"),
        page_break(),
        run("p "),
        fields("PAGE"),
        run(" of ") + &fields("NUMPAGES"),
        page_break(),
        run("q "),
        fields("PAGE"),
        run(" of ") + &fields("NUMPAGES"),
    );
    let d = lay(&mini(&body));
    let text = |i: usize| -> String {
        d.pages[i]
            .list
            .items
            .iter()
            .filter_map(|x| {
                if let crate::display::Item::Glyphs(g) = x {
                    Some(g.text.as_str())
                } else {
                    None
                }
            })
            .collect()
    };
    assert_eq!(d.pages.len(), 3);
    assert_eq!(text(1), "p 2 of 3");
    assert_eq!(text(2), "q 3 of 3");
}

fn doc2() -> Vec<u8> {
    let sect = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>"#;
    mini(&format!(
        "<w:p><w:pPr>{sect}</w:pPr>{}</w:p><w:p>{}</w:p>",
        run("Section one"),
        run("Section two")
    ))
}

fn setup(f: impl FnOnce(&mut PageSetupIn)) -> PageSetupIn {
    let mut s = PageSetupIn::default();
    f(&mut s);
    s
}

fn page_json(bytes: &[u8], n: usize) -> serde_json::Value {
    read_page(bytes, Some(n)).unwrap().page
}

#[test]
fn page_setup_applies_the_cong_van_preset_to_every_section() {
    let input = doc2();
    let s = setup(|s| {
        s.size = Some(SizeIn::Named("A4".into()));
        s.orientation = Some("portrait".into());
        s.margins_mm = Some(Margins4 {
            top: 20.0,
            bottom: 20.0,
            left: 30.0,
            right: 15.0,
        });
    });
    let done = set_page_setup(&input, &s).unwrap();
    assert_eq!(done.sections, vec![1, 2]);
    let g = verify_docx_edit(&input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    for n in 1..=2 {
        let m = &page_json(&done.edited.bytes, n)["margins_mm"];
        assert_eq!(
            (
                m["top"].as_f64(),
                m["left"].as_f64(),
                m["right"].as_f64(),
                m["bottom"].as_f64()
            ),
            (Some(20.0), Some(30.0), Some(15.0), Some(20.0))
        );
    }
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert_eq!(xml.matches(r#"w:left="1701""#).count(), 2);
    // The input is untouched (undo is the revision snapshot, tested with the host command).
    assert_eq!(
        read_page(&input, Some(1)).unwrap().page["margins_mm"]["left"].as_f64(),
        Some(25.4)
    );
}

#[test]
fn page_setup_current_section_only_and_custom_size() {
    let input = doc2();
    let s = setup(|s| {
        s.section = Some(SectionIn::Current { current: 1 });
        s.size = Some(SizeIn::Custom {
            custom: crate::docx::owner_page::CustomMm {
                w_mm: 200.0,
                h_mm: 250.0,
            },
        });
        s.orientation = Some("landscape".into());
        s.header_mm = Some(10.0);
        s.footer_mm = Some(11.0);
    });
    let done = set_page_setup(&input, &s).unwrap();
    assert_eq!(done.sections, vec![1]);
    assert!(verify_docx_edit(&input, &done.edited.bytes, &done.edited.scope, None).ok);
    let one = page_json(&done.edited.bytes, 1);
    assert_eq!(one["orientation"], "landscape");
    assert_eq!(
        (one["w_mm"].as_f64(), one["h_mm"].as_f64()),
        (Some(250.0), Some(200.0))
    );
    assert_eq!(one["margins_mm"]["header"].as_f64(), Some(10.0));
    let two = page_json(&done.edited.bytes, 2);
    assert_eq!(
        (two["size"].as_str(), two["orientation"].as_str()),
        (Some("A4"), Some("portrait"))
    );
    let bad = setup(|s| {
        s.margins_mm = Some(Margins4 {
            top: 20.0,
            bottom: 20.0,
            left: 150.0,
            right: 150.0,
        })
    });
    assert!(set_page_setup(&input, &bad).is_err());
    let missing = setup(|s| s.section = Some(SectionIn::Current { current: 9 }));
    assert!(set_page_setup(&input, &missing).is_err());
    assert_eq!(read_page(&input, None).unwrap().sections, 2);
}
