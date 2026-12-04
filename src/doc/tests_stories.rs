//! Stories, fields, bookmarks, revisions, nested tables and `Prm0` (B2b).

use super::fib::Fib;
use super::model::{Item, Link};
use super::subdoc::Ref;
use super::test_writer::{run, sample_doc, stories_doc, streams, write, Pieces};
use super::*;

fn part(docx: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

fn model_of(doc: &test_writer::Doc) -> model::Model {
    let (wd, table) = streams(doc);
    let fib = Fib::parse(&wd).unwrap();
    model::read(&fib, &wd, &table, &[]).unwrap()
}

fn items(p: &model::Para) -> Vec<&Item> {
    p.runs.iter().flat_map(|r| r.items.iter()).collect()
}

#[test]
fn stories_notes_comments_and_headers() {
    let m = model_of(&stories_doc());
    let kinds: Vec<&str> = m.stories.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        ["main", "footnotes", "headers", "comments", "endnotes"]
    );
    // Six separators, then even/odd header, even/odd footer, first header, first footer.
    let header = |i: usize| {
        m.headers
            .get(i)
            .map(|h| h.iter().map(story::text_of).collect::<Vec<_>>())
    };
    assert_eq!(header(7).unwrap(), ["Đầu trang chung"]);
    assert_eq!(header(9).unwrap(), ["Trang 2"]);
    assert_eq!(header(10).unwrap(), ["Bìa trước"]);
    assert_eq!(header(11).unwrap(), ["Chân bìa"]);
    assert!(header(6).unwrap().is_empty());
    assert_eq!(
        story::text_of(&m.footnotes[0][0]),
        " Nguồn: báo cáo nội bộ."
    );
    assert_eq!(items(&m.footnotes[0][0])[0], &Item::NoteMark);
    assert_eq!(story::text_of(&m.endnotes[0][0]), " Ghi chú cuối.");
    let (c, paras) = &m.comments[0];
    assert_eq!((c.author.as_str(), c.initials.as_str()), ("Lan", "L"));
    assert_eq!(story::text_of(&paras[0]), "Cần kiểm tra số liệu.");
    // References in the main text.
    let refs: Vec<Ref> = m
        .paras
        .iter()
        .flat_map(items)
        .filter_map(|i| match i {
            Item::NoteRef(r) => Some(*r),
            _ => None,
        })
        .collect();
    assert_eq!(refs, [Ref::Footnote(0), Ref::Comment(0), Ref::Endnote(0)]);
    assert!(m.has_ref(Ref::Comment(0)) && !m.has_ref(Ref::Footnote(1)));
}

#[test]
fn fields_links_bookmarks_and_comment_ranges() {
    let m = model_of(&stories_doc());
    // The TOC stays a field around its result; the inner HYPERLINK becomes a link.
    let toc = items(&m.paras[1]);
    assert_eq!(toc[0], &Item::FieldBegin);
    assert!(matches!(toc[1], Item::Instr(t) if t.starts_with("TOC")));
    assert_eq!(toc[2], &Item::FieldSep);
    assert_eq!(
        toc[3],
        &Item::LinkStart(Link {
            address: None,
            anchor: Some("_Toc1".into())
        })
    );
    assert_eq!(toc.last().unwrap(), &&Item::FieldEnd);
    assert_eq!(story::text_of(&m.paras[1]), "Giới thiệu\t2");
    let heading = items(&m.paras[3]);
    assert_eq!(heading.first().unwrap(), &&Item::BookmarkStart(0));
    assert_eq!(heading.last().unwrap(), &&Item::BookmarkEnd(0));
    assert_eq!(m.bookmarks, ["_Toc1"]);
    let commented = items(&m.paras[5]);
    let at = |x: Item| commented.iter().position(|i| **i == x).unwrap();
    assert!(at(Item::CommentStart(0)) < at(Item::CommentEnd(0)));
    assert!(at(Item::CommentEnd(0)) < at(Item::NoteRef(Ref::Comment(0))));
    let link = items(&m.paras[6]);
    assert!(link.contains(&&Item::LinkStart(Link {
        address: Some("https://example.com/".into()),
        anchor: None
    })));
    assert!(!link.iter().any(|i| matches!(i, Item::Instr(_))));
    // The PAGE field of the footer stays a field.
    assert!(items(&m.headers[9][0]).contains(&&Item::Instr("PAGE".into())));
}

#[test]
fn revisions_carry_author_and_date() {
    let m = model_of(&stories_doc());
    let p = &m.paras[7];
    let ins = p.runs.iter().find(|r| r.chp.ins).unwrap();
    let del = p.runs.iter().find(|r| r.chp.del).unwrap();
    assert_eq!(ins.chp.ins_by, Some((0, test_stories::DTTM)));
    assert_eq!(del.chp.del_by, Some((0, test_stories::DTTM)));
    assert_eq!(m.authors, ["Minh"]);
    assert_eq!(
        xml_body::dttm(test_stories::DTTM).as_deref(),
        Some("2026-11-28T09:30:00Z")
    );
    assert_eq!(xml_body::dttm(0), None);
}

#[test]
fn paragraph_mark_revisions() {
    let mut doc = sample_doc(Pieces::Unicode);
    let ins = [test_writer::s8(0x0801, 1), test_writer::s16(0x4804, 0)].concat();
    doc.paras[0].runs.push(run("\u{E4FF}", ins));
    doc.extra.rmark_authors = vec!["Minh"];
    let m = model_of(&doc);
    assert_eq!(m.paras[0].mark_ins, Some((0, 0)));
    let c = convert(&write(&doc)).unwrap();
    let body = part(&c.docx, "word/document.xml");
    assert!(
        body.contains("<w:rPr><w:ins w:id=\"1\" w:author=\"Minh\"/></w:rPr>"),
        "{body}"
    );
}

#[test]
fn docx_parts_for_stories() {
    let c = convert(&write(&stories_doc())).unwrap();
    assert!(c.report.left.is_empty(), "{:?}", c.report.left);
    let doc = part(&c.docx, "word/document.xml");
    for want in [
        "<w:headerReference w:type=\"default\"",
        "<w:footerReference w:type=\"first\"",
        "<w:titlePg/>",
        "<w:fldChar w:fldCharType=\"begin\"/>",
        "<w:instrText xml:space=\"preserve\">TOC \\o &quot;1-3&quot; \\h</w:instrText>",
        "<w:hyperlink w:anchor=\"_Toc1\" w:history=\"1\">",
        "<w:hyperlink r:id=\"rIdL1\" w:history=\"1\">",
        "<w:bookmarkStart w:id=\"0\" w:name=\"_Toc1\"/>",
        "<w:footnoteReference w:id=\"1\"/>",
        "<w:endnoteReference w:id=\"1\"/>",
        "<w:commentRangeStart w:id=\"0\"/>",
        "<w:commentReference w:id=\"0\"/>",
        "w:author=\"Minh\" w:date=\"2026-11-28T09:30:00Z\"><w:r>",
        "<w:delText xml:space=\"preserve\"> đã xoá</w:delText>",
    ] {
        assert!(doc.contains(want), "{want} in {doc}");
    }
    // The nested table sits inside a cell of the outer one.
    let inner = doc
        .find("<w:tbl>")
        .and_then(|a| doc[a + 7..].find("<w:tbl>").map(|i| a + 7 + i));
    assert!(inner.is_some_and(|i| doc[..i].contains("<w:tc>")));
    let rels = part(&c.docx, "word/_rels/document.xml.rels");
    assert!(rels.contains("Target=\"https://example.com/\" TargetMode=\"External\""));
    assert!(part(&c.docx, "word/footnotes.xml").contains("<w:footnoteRef/>"));
    assert!(part(&c.docx, "word/endnotes.xml").contains("<w:endnoteRef/>"));
    let comments = part(&c.docx, "word/comments.xml");
    assert!(comments.contains("w:author=\"Lan\" w:initials=\"L\""));
    assert!(comments.contains("<w:annotationRef/>"));
    assert!(part(&c.docx, "word/footer1.xml").contains("PAGE"));
    assert!(!part(&c.docx, "word/settings.xml").contains("evenAndOddHeaders"));
}

#[test]
fn stories_lay_out_with_headers_and_notes() {
    let page_text = |l: &crate::display::DisplayList| -> String {
        l.items
            .iter()
            .filter_map(|i| match i {
                crate::display::Item::Glyphs(g) => Some(g.text.as_str()),
                _ => None,
            })
            .collect()
    };
    let c = convert(&write(&stories_doc())).unwrap();
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.pages.len(), 2);
    let one = page_text(&laid.pages[0].list);
    let two = page_text(&laid.pages[1].list);
    assert!(
        one.contains("Bìa trước") && one.contains("Chân bìa"),
        "{one}"
    );
    assert!(
        two.contains("Đầu trang chung") && two.contains("Trang 2"),
        "{two}"
    );
    assert!(two.contains("Nguồn: báo cáo nội bộ."), "{two}");
    assert!(two.contains("Trong A") && two.contains("Ngoài"), "{two}");
}

#[test]
fn even_headers_follow_facing_pages() {
    let mut doc = stories_doc();
    doc.extra.facing_pages = true;
    doc.extra.headers[6] = vec![test_writer::para(
        0,
        vec![],
        vec![run("Trang chẵn", vec![])],
        0x0D,
    )];
    let c = convert(&write(&doc)).unwrap();
    assert!(part(&c.docx, "word/settings.xml").contains("<w:evenAndOddHeaders/>"));
    assert!(part(&c.docx, "word/document.xml").contains("<w:headerReference w:type=\"even\""));
}

#[test]
fn prm0_modifies_its_piece() {
    let mut doc = sample_doc(Pieces::Complex);
    // isprm 0x55 (sprmCFBold), operand 1.
    doc.extra.prm0 = Some((0x55 << 1) | (1 << 8));
    let m = model_of(&doc);
    let last = m.paras.iter().rev().find(|p| !p.runs.is_empty()).unwrap();
    assert!(last.runs.iter().all(|r| r.chp.bold == Some(true)));
    assert_eq!(m.paras[0].runs[0].chp.italic, None);
    assert_eq!(piece::prm0_sprm(0x7F), None);
}

#[test]
fn stories_hostile_inputs_never_panic() {
    let (wd, table) = streams(&stories_doc());
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut ok = 0;
    for _ in 0..4000 {
        let (mut a, mut b) = (wd.clone(), table.clone());
        let target = if next() % 3 == 0 { &mut a } else { &mut b };
        for _ in 0..1 + next() % 4 {
            let at = (next() as usize) % target.len();
            match next() % 3 {
                0 => target[at] = next() as u8,
                1 => {
                    let v = [0u32, 0xFFFF_FFFF, 0x7FFF_FFFF, 0xFFFF][(next() % 4) as usize];
                    let end = (at + 4).min(target.len());
                    target[at..end].copy_from_slice(&v.to_le_bytes()[..end - at]);
                }
                _ => target.truncate(at.max(1)),
            }
        }
        ok += convert_streams(&a, &b, None).is_ok() as usize;
    }
    assert!(ok > 0);
}
