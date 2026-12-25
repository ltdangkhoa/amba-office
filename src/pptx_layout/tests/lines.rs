//! The text lines for an editor: the same lines as [`SlideText`]'s, with what a caret needs, and
//! none for text that is turned.

use super::fixture::{shape, DeckSpec, SlideSpec};
use super::tables::{cell, table};
use crate::docx_layout::{LineEnding, PageLines, TextPiece};
use crate::pptx_layout::{layout_pptx, Slide, SlideOptions};
use crate::text::FontLibrary;

fn slide(tree: String) -> Slide {
    let deck = DeckSpec::default().with_slide(SlideSpec::new(tree));
    let options = SlideOptions {
        lines: true,
        ..SlideOptions::default()
    };
    let deck = layout_pptx(&deck.bytes(), &FontLibrary::bundled(), &options).unwrap();
    deck.slides.into_iter().next().unwrap()
}

fn text_box(id: u32, body: &str, paras: &str) -> String {
    let at = (50.0, 50.0 + 100.0 * id as f32, 300.0, 90.0);
    shape(id, at, r#"<a:prstGeom prst="rect"/>"#, Some((body, paras)))
}

fn lines_of(s: &Slide) -> PageLines {
    s.lines.as_ref().unwrap().lines.decode().unwrap()
}

/// Each line of `p` has the box, the places and the characters of the line in the slide's texts.
fn is_as_in_the_texts(s: &Slide, p: &TextPiece) {
    let texts = s.texts.iter().filter(|t| t.paragraph == p.paragraph);
    let texts: Vec<_> = texts.collect();
    assert_eq!(texts.len(), p.lines.len());
    for (t, l) in texts.iter().zip(&p.lines) {
        assert_eq!(t.start, l.start);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.02, "{a} {b} in {:?}", t.text);
        near(t.rect.y, l.top);
        near(t.rect.bottom(), l.bottom);
        assert_eq!(t.carets.len(), l.places.len(), "{:?}", t.text);
        for (c, place) in t.carets.iter().zip(&l.places) {
            assert_eq!(c.0, place.offset);
            near(c.1, place.x);
        }
        assert!(l.baseline - l.ascent >= l.top - 5.0 && l.baseline < l.bottom);
    }
}

#[test]
fn a_shape_has_its_lines_with_bullet_breaks_and_looks() {
    let paras = r#"<a:p><a:pPr marL="228600" indent="-228600"><a:buChar char="•"/></a:pPr><a:r><a:rPr sz="1800"/><a:t>Một đoạn chữ khá dài để xuống dòng </a:t></a:r><a:r><a:rPr sz="1800" u="sng"/><a:t>trong ô</a:t></a:r></a:p><a:p><a:r><a:t>Địa chỉ:</a:t></a:r><a:br/><a:r><a:t>12 Huệ</a:t></a:r></a:p>"#;
    let s = slide(text_box(2, r#"wrap="square""#, paras));
    let page = lines_of(&s);
    assert_eq!(page.pieces.len(), 2);
    page.pieces.iter().for_each(|p| is_as_in_the_texts(&s, p));
    let own = s.lines.as_ref().unwrap();
    assert_eq!(own.texts[1], "Địa chỉ:\n12 Huệ");
    assert_eq!(own.bodies, [own.bodies[0]; 2], "one text");

    let first = &page.pieces[0].lines;
    assert!(first.len() > 1);
    let label = first[0].label.as_ref().unwrap();
    assert!(label.text.starts_with('•') && label.x0 < label.x1);
    assert_eq!(first[0].ending, LineEnding::Wrap);
    assert_eq!(first[0].end, first[1].start);
    let last = first.last().unwrap();
    assert_eq!(last.ending, LineEnding::End);
    let run = last.styles.last().unwrap();
    assert!(page.styles[run.style as usize].underline);
    let second = &page.pieces[1].lines;
    assert_eq!(second[0].ending, LineEnding::Break);
    assert_eq!((second[0].end, second[1].start), (9, 9));
    assert_eq!(second[0].places.last().unwrap().offset, 8);
}

#[test]
fn two_shapes_are_two_texts_and_turned_text_has_no_lines() {
    let para = "<a:p><a:r><a:t>Chữ</a:t></a:r></a:p>";
    let turned = text_box(3, r#"vert="vert270""#, para);
    let s = slide(text_box(2, "", para) + &turned + &text_box(4, "", para));
    let own = s.lines.as_ref().unwrap();
    let page = lines_of(&s);
    let paragraphs: Vec<u32> = page.pieces.iter().map(|p| p.paragraph).collect();
    assert_eq!(paragraphs, [0, 2]);
    assert_ne!(own.bodies[0], own.bodies[1]);
    assert_eq!(s.texts.len(), 3);
    assert!(s.texts[1].carets.is_empty());
}

#[test]
fn a_cell_is_a_text_with_its_box_which_a_merged_one_has_whole() {
    let wide = cell("Gộp", r#"gridSpan="2""#, "/>") + &cell("", r#"hMerge="1""#, "/>");
    let rows = [
        wide + &cell("C", "", "/>"),
        cell("A", "", "/>") + &cell("B", "", "/>") + &cell("D", "", "/>"),
    ];
    let s = slide(table("", &rows));
    let page = lines_of(&s);
    let own = s.lines.as_ref().unwrap();
    assert_eq!(own.texts, ["Gộp", "C", "A", "B", "D"]);
    assert_eq!(own.bodies, [0, 1, 2, 3, 4]);
    let boxes: Vec<_> = page.pieces.iter().map(|p| p.cell.unwrap()).collect();
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    assert!(near(boxes[0].w, 300.0) && near(boxes[2].w, 200.0));
    assert!(near(boxes[1].x, 400.0) && near(boxes[3].x, 300.0));
    assert!(near(boxes[0].bottom(), boxes[2].y));
    page.pieces.iter().for_each(|p| is_as_in_the_texts(&s, p));
}

#[test]
fn a_letter_with_two_capitals_is_one_character() {
    let run = r#"<a:r><a:rPr cap="all"/><a:t>aßb</a:t></a:r>"#;
    let s = slide(text_box(
        2,
        "",
        &format!("<a:p>{run}<a:r><a:t>c</a:t></a:r></a:p>"),
    ));
    let page = lines_of(&s);
    is_as_in_the_texts(&s, &page.pieces[0]);
    let line = &page.pieces[0].lines[0];
    let places: Vec<u32> = line.places.iter().map(|p| p.offset).collect();
    assert_eq!((places, line.end), (vec![0, 1, 2, 3, 4], 4));
    let caps: Vec<bool> = line
        .styles
        .iter()
        .map(|r| page.styles[r.style as usize].caps)
        .collect();
    assert_eq!(caps, [true, false]);
    assert_eq!(s.lines.as_ref().unwrap().texts, ["aßbc"]);
}

#[test]
fn empty_paragraphs_and_lines_of_blanks_are_beside_the_texts() {
    let run = |t: &str| format!("<a:r><a:t>{t}</a:t></a:r>");
    let (a, b, blank) = (run("Một"), run("Hai"), run("  "));
    let paras =
        format!("<a:p>{a}</a:p><a:p/><a:p>{a}<a:br/>{blank}<a:br/>{b}</a:p><a:p>{a}<a:br/></a:p>");
    let s = slide(text_box(2, "", &paras) + &text_box(3, "", "<a:p/>"));
    let own = s.lines.as_ref().unwrap();
    let blank: Vec<_> = own.blank.iter().map(|t| (t.paragraph, t.start)).collect();
    assert_eq!(blank, [(1, 0), (2, 4), (3, 4)], "none of the empty shape");
    assert_eq!(own.blank[1].text, "  ");
    assert!(own
        .blank
        .iter()
        .all(|t| t.rect.h > 5.0 && !t.carets.is_empty()));
    assert!(s.texts.iter().all(|t| !t.text.trim().is_empty()));
    let page = lines_of(&s);
    let lines: Vec<_> = page.pieces.iter().map(|p| p.lines.len()).collect();
    assert_eq!(lines, [1, 1, 3, 2]);

    let s = slide(table("", &[cell("A", "", "/>") + &cell("", "", "/>")]));
    let blank = &s.lines.as_ref().unwrap().blank;
    assert_eq!((blank.len(), blank[0].cell), (1, Some((0, 1))));
}

#[test]
fn letters_from_right_to_left_are_kept_beside_the_lines() {
    let s = slide(text_box(2, "", "<a:p><a:r><a:t>אבגד</a:t></a:r></a:p>"));
    let own = s.lines.as_ref().unwrap();
    assert!(lines_of(&s).pieces[0].lines[0].gaps);
    assert_eq!((own.turned.len(), own.turned[0].letters.len()), (1, 4));
}

#[test]
fn nobody_who_does_not_ask_gets_lines() {
    let deck = DeckSpec::default().with_slide(SlideSpec::new(text_box(
        2,
        "",
        "<a:p><a:r><a:t>Chữ</a:t></a:r></a:p>",
    )));
    let plain = deck.layout().slides.remove(0);
    assert!(plain.lines.is_none());
    let asked = slide(deck.slides[0].tree.clone());
    let without = Slide {
        lines: None,
        ..asked
    };
    assert_eq!(without, plain);
}

#[test]
fn lines_of_blanks_in_turned_text_are_kept_too() {
    let run = |t: &str| format!("<a:r><a:t>{t}</a:t></a:r>");
    let (a, b, blank) = (run("Một"), run("Hai"), run("  "));
    let paras = format!("<a:p>{a}<a:br/>{blank}<a:br/>{b}<a:br/></a:p>");
    let s = slide(text_box(2, r#"vert="vert270""#, &paras));
    let own = s.lines.as_ref().unwrap();
    let blank: Vec<_> = own.blank.iter().map(|t| (t.start, &t.text[..])).collect();
    assert_eq!(blank, [(4, "  "), (11, "")]);
}

#[test]
fn an_empty_cell_with_turned_text_can_be_entered() {
    let row = cell("A", "", "/>") + &cell("", "", r#"vert="vert270"/>"#);
    let s = slide(table("", &[row]));
    let blank = &s.lines.as_ref().unwrap().blank;
    assert_eq!((blank.len(), blank[0].cell), (1, Some((0, 1))));
    assert!(blank[0].carets.is_empty() && blank[0].rect.w > 5.0);
}

#[test]
fn a_cell_with_turned_text_has_its_box_unless_the_table_is_turned() {
    let row = |tc_pr| [cell("A", "", "/>") + &cell("B", "", tc_pr)];
    let rows = row(r#"vert="vert270"/>"#);
    let own = |tree| slide(tree).lines.unwrap();
    let level = own(table("", &row("/>")));
    assert!(level.turned_cells.is_empty());
    let [(1, turned)] = own(table("", &rows)).turned_cells[..] else {
        panic!("one box");
    };
    let own_box = level.lines.decode().unwrap().pieces[1].cell.unwrap();
    assert!((turned.x - own_box.x).abs() < 0.02 && (turned.w - own_box.w).abs() < 0.02);
    // A table has no angle of its own: it turns with its group.
    let group = |rot: &str| {
        let place = r#"<a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="762000"/><a:chOff x="1270000" y="1270000"/><a:chExt cx="5080000" cy="762000"/>"#;
        let head =
            r#"<p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>"#;
        let table = table("", &rows);
        own(format!(
            "<p:grpSp>{head}<p:grpSpPr><a:xfrm{rot}>{place}</a:xfrm></p:grpSpPr>{table}</p:grpSp>"
        ))
    };
    assert_eq!(group("").turned_cells.len(), 1);
    assert!(group(r#" rot="5400000""#).turned_cells.is_empty());
}
