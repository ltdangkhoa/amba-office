//! The lines of typed text ([`TypedBase`]) are those of the document that has the text: each
//! question is answered from the paragraph alone, then written with the edits that write files, and
//! the pages of the written document are compared.

use super::fixture::{
    anchor, field, note, note_ref, p, pic_graphic, picture, position, r, tc, txbx_graphic, Fx, A4,
};
use super::lines_docs::{body, para, PAGE_BREAK, PROSE};
use super::{fonts, layout_docx, LayoutOptions, PagedDocument};
use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::para_delete::{delete_break, delete_range};
use crate::docx::para_edit::edit_paragraph_text_at;
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::target::{current, within, ParaScope};
use crate::docx_layout::{
    LineEnding, LineStyle, PageLines, ParagraphFragment, RecordedLines, TextLine, TurnedText,
    TypedAsk, TypedBase, TypedBreak, TypedError, TypedLines, TypedPlace, TypedRange, TypedRefusal,
    MAX_TYPED_CHARS, MAX_TYPED_TEXTS, STORY_BASE,
};

const JUSTIFIED: &str = r#"<w:jc w:val="both"/>"#;
const SPACED: &str = r#"<w:spacing w:before="120" w:after="200" w:line="300" w:lineRule="auto"/>"#;

fn shown(docx: &[u8], markup: bool) -> PagedDocument {
    let options = LayoutOptions {
        lines: true,
        markup,
        ..LayoutOptions::default()
    };
    layout_docx(docx, fonts(), &options).expect("layout")
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// The question for `texts` in place of `count` paragraphs from `first` on; the caret is at
/// `caret`: a text and an offset.
fn ask(first: u32, count: u32, texts: &[&str], (text, offset): (usize, usize)) -> TypedAsk {
    let texts = texts.iter().map(|t| t.to_string()).collect();
    let caret = TypedPlace {
        text,
        offset: offset as u32,
        before: false,
    };
    TypedAsk::new(first, count, texts, caret)
}

/// The number on the pages of paragraph `i` of the scope the test is in.
fn number(doc: &PagedDocument, i: u32) -> u32 {
    let is = |s: &crate::docx_layout::StoryPara| match current() {
        ParaScope::Body => false,
        ParaScope::Part(part) => s.part == Some(part) && s.note.is_none(),
        ParaScope::TextBox { host, ordinal } => {
            s.part.is_none() && (s.host, s.ordinal) == (host, ordinal)
        }
        ParaScope::Note { part, id } => s.part == Some(part) && s.note == Some(id),
    };
    if current() == ParaScope::Body {
        return i;
    }
    let at = doc.stories.iter().position(|s| s.index == i && is(s));
    STORY_BASE + at.expect("a paragraph there") as u32
}

/// The text of paragraph `i` of that scope.
fn text_of(doc: &PagedDocument, i: u32) -> &String {
    match number(doc, i) {
        n if n >= STORY_BASE => &doc.stories[(n - STORY_BASE) as usize].text,
        n => &doc.texts[n as usize],
    }
}

/// The first piece of paragraph `i` of that scope.
fn first_piece(doc: &PagedDocument, i: u32) -> Option<&ParagraphFragment> {
    let n = number(doc, i);
    let mut all = doc.fragments.iter().chain(&doc.story_fragments);
    all.find(|f| f.paragraph == n)
}

fn base_of(docx: &[u8], doc: &PagedDocument, ask: &TypedAsk) -> Result<TypedBase, TypedError> {
    TypedBase::new(docx, (doc, &doc.lines), ask, false, fonts())
}

/// Paragraph `first` with `new` typed at character `at`.
fn typed_at(doc: &PagedDocument, first: u32, at: usize, new: &str) -> TypedAsk {
    let old: Vec<char> = text_of(doc, first).chars().collect();
    let text: String = old[..at].iter().copied().chain(new.chars()).collect();
    let text = text + &old[at..].iter().collect::<String>();
    ask(first, 1, &[&text], (0, at + chars(new)))
}

/// Writes what `ask` says with the edits of a page: a selection goes first, then text is typed,
/// then it is formatted, then paragraphs are split.
fn write(docx: &[u8], doc: &PagedDocument, ask: &TypedAsk) -> Vec<u8> {
    let first = ask.first;
    let mut bytes = docx.to_vec();
    let olds = (0..ask.count).map(|i| text_of(doc, first + i).clone());
    let mut olds: Vec<String> = olds.collect();
    for b in ask.breaks.iter().rev() {
        let (i, at) = (first + b.paragraph as u32, b.offset as usize);
        let cut = delete_break(&bytes, i, &olds[b.paragraph], at, b.drop).expect("break");
        bytes = cut.edited.bytes;
        if b.drop {
            olds.remove(b.paragraph);
        }
    }
    let mut text = olds[0].clone();
    let new = ask.texts.concat();
    let before = |k: usize| ask.texts[..k].iter().map(|t| chars(t)).sum::<usize>();
    let caret = before(ask.caret.text) + ask.caret.offset as usize;
    let last = &olds[olds.len() - 1];
    if olds.len() == 2 && new.starts_with(&text) && new.ends_with(last) {
        let joined = merge_paragraphs(&bytes, first, &text, last).expect("join");
        (bytes, text) = (joined.edited.bytes, joined.text);
    } else if olds.len() > 1 {
        let to = first + olds.len() as u32 - 1;
        let kept = chars(&new) - caret;
        let same = text.chars().zip(new.chars()).take_while(|(a, b)| a == b);
        let from = same.count().min(caret);
        let end = chars(last) - kept;
        let cut = delete_range(&bytes, first, &text, from, to, last, end).expect("delete");
        (bytes, text) = (cut.edited.bytes, cut.text);
    }
    if text != new {
        let edited = edit_paragraph_text_at(&bytes, first, &text, &new, Some(caret));
        bytes = edited.expect("type").edited.bytes;
    }
    if let Some((r, change)) = &ask.format {
        let at = before(r.text);
        let span = Span {
            from: first,
            from_text: new.clone(),
            from_offset: at + r.start as usize,
            to: first,
            to_text: new.clone(),
            to_offset: at + r.end as usize,
        };
        bytes = format_span(&bytes, &span, change)
            .expect("format")
            .edited
            .bytes;
    }
    let mut rest = new;
    for (k, t) in ask.texts[..ask.texts.len() - 1].iter().enumerate() {
        let split = split_paragraph(&bytes, first + k as u32, &rest, chars(t)).expect("split");
        (bytes, rest) = (split.edited.bytes, split.second);
    }
    bytes
}

/// The lines of paragraph `p` of the scope over all pages, each with the left edge of its box, and
/// the looks. Those of a header are on `page`.
fn on_pages(
    doc: &PagedDocument,
    p: u32,
    page: Option<u32>,
) -> Vec<(f32, TextLine, Vec<LineStyle>)> {
    let p = number(doc, p);
    let page = match current() {
        ParaScope::Part(_) => Some(page.unwrap_or(0)),
        _ => None,
    };
    let mut out = Vec::new();
    for (i, lines) in doc.lines.iter().enumerate() {
        if page.is_some_and(|p| p != i as u32) {
            continue;
        }
        let page = lines.encoded().unwrap().decode().unwrap();
        for piece in page.pieces.iter().filter(|x| x.paragraph == p) {
            let lines = piece.lines.iter().cloned();
            out.extend(lines.map(|l| (piece.rect.x, l.clone(), looks(&page, &l))));
        }
    }
    out
}

fn looks(page: &PageLines, line: &TextLine) -> Vec<LineStyle> {
    let styles = line.styles.iter();
    styles
        .map(|s| page.styles[s.style as usize].clone())
        .collect()
}

/// How many paragraphs the scope has.
fn paragraphs(doc: &PagedDocument) -> usize {
    let start = match number(doc, 0) {
        n if n >= STORY_BASE => (n - STORY_BASE) as usize,
        _ => return doc.texts.len(),
    };
    let of =
        |s: &crate::docx_layout::StoryPara| (s.part.clone(), s.note.clone(), s.host, s.ordinal);
    let own = doc.stories[start..].iter();
    own.take_while(|s| of(s) == of(&doc.stories[start])).count()
}

#[track_caller]
fn near(what: &str, a: f32, b: f32, by: f32) {
    assert!((a - b).abs() <= by, "{what}: {a} alone, {b} on the page");
}

/// The answer for `ask` has the lines the pages of `written` show.
#[track_caller]
fn compare(typed: &TypedLines, ask: &TypedAsk, before: &PagedDocument, written: &PagedDocument) {
    let page = typed.lines.decode().unwrap();
    assert_eq!(page.pieces.len(), typed.parts.len());
    for k in 0..ask.texts.len() {
        // A paragraph with a break has a piece on each side of it.
        let pieces = page.pieces.iter().zip(&typed.parts);
        let own = pieces.filter(|(_, part)| part.text == k);
        let lines: Vec<&TextLine> = own.flat_map(|(piece, _)| &piece.lines).collect();
        let full = on_pages(written, ask.first + k as u32, ask.page);
        let breaks = |l: &TextLine| (l.start, l.end, l.ending, l.gaps);
        assert_eq!(
            lines.iter().map(|l| breaks(l)).collect::<Vec<_>>(),
            full.iter().map(|l| breaks(&l.1)).collect::<Vec<_>>(),
            "breaks of text {k}"
        );
        for (l, (left, f, styles)) in lines.iter().zip(&full) {
            let offsets = |l: &TextLine| l.places.iter().map(|p| p.offset).collect::<Vec<_>>();
            assert_eq!(offsets(l), offsets(f));
            for (a, b) in l.places.iter().zip(&f.places) {
                near("x", a.x, b.x - left, 0.01);
            }
            near("height", l.bottom - l.top, f.bottom - f.top, 0.01);
            near("baseline", l.baseline - l.top, f.baseline - f.top, 0.01);
            assert_eq!((l.ascent, l.descent), (f.ascent, f.descent));
            assert_eq!(&looks(&page, l), styles);
            let label = |l: &TextLine| l.label.as_ref().map(|l| l.text.clone());
            assert_eq!(label(l), label(f));
        }
    }
    // Down to the next paragraph, where one stands below on the same page.
    let reach = |doc: &PagedDocument, count: usize| {
        if ask.first as usize + count >= paragraphs(doc) {
            return None;
        }
        let a = first_piece(doc, ask.first)?;
        let b = first_piece(doc, ask.first + count as u32)?;
        let below = a.page == b.page && a.rect.x == b.rect.x && b.rect.y > a.rect.y;
        (below && a.cell == b.cell).then_some(b.rect.y - a.rect.y)
    };
    if let Some(h) = reach(written, ask.texts.len()) {
        near("height with the space below", typed.height, h, 0.05);
    }
    if let Some(h) = reach(before, ask.count as usize) {
        near("height before", typed.height_before, h, 0.05);
    }
    crate::display::decode(&typed.drawing).expect("drawing");
}

#[track_caller]
fn check_in(docx: &[u8], markup: bool, ask: &TypedAsk) -> TypedLines {
    let before = shown(docx, markup);
    let base = TypedBase::new(docx, (&before, &before.lines), ask, markup, fonts());
    let mut base = base.unwrap_or_else(|e| panic!("base: {e:?}"));
    let typed = base.type_lines(ask, fonts());
    let typed = typed.unwrap_or_else(|e| panic!("lines: {e:?}"));
    let written = write(docx, &before, ask);
    let after = shown(&written, markup);
    compare(&typed, ask, &before, &after);
    // The base goes on with the written version as one made for it.
    base.follow(ask, fonts()).expect("follow");
    let caret = ask.caret;
    let mut same = TypedAsk::new(ask.first, ask.texts.len() as u32, ask.texts.clone(), caret);
    same.page = ask.page;
    let now = base.type_lines(&same, fonts()).expect("after the write");
    assert_eq!((&now.lines, &now.drawing), (&typed.lines, &typed.drawing));
    near("followed height", now.height, now.height_before, 0.01);
    let anew = TypedBase::new(&written, (&after, &after.lines), &same, markup, fonts());
    let anew = anew.expect("a new base").type_lines(&same, fonts());
    let anew = anew.expect("lines of a new base");
    assert_eq!((&anew.lines, &anew.drawing), (&now.lines, &now.drawing));
    assert_eq!(anew.caret, now.caret);
    near("height of a new base", anew.height, now.height, 0.05);
    typed
}

#[track_caller]
fn check(docx: &[u8], ask: &TypedAsk) -> TypedLines {
    let typed = check_in(docx, false, ask);
    assert!(typed.exact, "nothing here depends on the pages");
    typed
}

/// The same for lines that the full layout could still change. Here it does not.
#[track_caller]
fn check_estimate(docx: &[u8], ask: &TypedAsk) -> TypedLines {
    let typed = check_in(docx, false, ask);
    assert!(!typed.exact, "the pages can change this");
    typed
}

/// Types a letter, a word and a tab at the start, inside and at the end of paragraph `first`.
#[track_caller]
fn check_typing(docx: &[u8], first: u32) {
    let doc = shown(docx, false);
    let len = chars(text_of(&doc, first));
    for at in [0, len / 3, len / 2, len] {
        for new in ["x", "chữ mới ", "\t"] {
            check(docx, &typed_at(&doc, first, at, new));
        }
    }
}

/// Why there are no lines for the paragraphs.
#[track_caller]
fn refused(docx: &[u8], (first, count): (u32, u32)) -> TypedRefusal {
    let doc = shown(docx, false);
    match base_of(docx, &doc, &ask(first, count, &[""], (0, 0))) {
        Err(TypedError::NotAlone(why)) => why,
        Err(e) => panic!("{e:?}"),
        Ok(_) => panic!("not refused"),
    }
}

fn mixed() -> String {
    let font = |name: &str, size: u32| {
        format!(r#"<w:rFonts w:ascii="{name}" w:hAnsi="{name}"/><w:sz w:val="{size}"/>"#)
    };
    [
        r(&font("Times New Roman", 26), "Phông có chân\t"),
        r(&font("Arial", 40), "chữ to "),
        r(r#"<w:b/><w:u w:val="single"/>"#, "đậm gạch\tchân "),
        r(r#"<w:i/><w:color w:val="C00000"/>"#, &PROSE.repeat(2)),
        r(&font("Cambria", 22), "office affine fi"),
    ]
    .concat()
}

/// A numbered list of three items between two paragraphs, with a level of its own indents.
fn list() -> Vec<u8> {
    let item = r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#;
    let numbering = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#;
    let items: String = ["Mục một", &PROSE.repeat(2), "Mục ba"]
        .iter()
        .map(|t| p(None, item, t))
        .collect();
    Fx {
        numbering: numbering.into(),
        ..body([p(None, "", "Trước"), items, p(None, "", "Sau")].concat())
    }
    .build()
}

fn table_xml() -> String {
    let cols = r#"<w:tblGrid><w:gridCol w:w="2400"/><w:gridCol w:w="4200"/></w:tblGrid>"#;
    let row = |a: &[&str], b: &[&str]| format!("<w:tr>{}{}</w:tr>", tc("", a), tc("", b));
    let rows = [
        row(&["Khoản mục"], &["Ghi chú"]),
        row(&["Doanh thu", "thuần"], &[PROSE, "Đoạn hai", PROSE]),
    ]
    .concat();
    format!("<w:tbl>{cols}{rows}</w:tbl>")
}

fn table() -> Vec<u8> {
    let table = table_xml();
    body([p(None, "", "Trước bảng"), table, p(None, "", "Sau bảng")].concat()).build()
}

#[test]
fn typing_in_a_plain_paragraph_has_the_lines_of_the_written_file() {
    let docx = body(
        [
            p(None, SPACED, "Đầu"),
            p(None, SPACED, &PROSE.repeat(3)),
            p(None, "", "Cuối"),
        ]
        .concat(),
    )
    .build();
    check_typing(&docx, 0);
    check_typing(&docx, 1);
    check_typing(&docx, 2);
}

#[test]
fn an_empty_paragraph_takes_the_look_of_its_mark() {
    let mark = r#"<w:rPr><w:b/><w:sz w:val="40"/></w:rPr>"#;
    let docx = body([para(mark, ""), p(None, "", "Sau")].concat()).build();
    check(&docx, &ask(0, 1, &["C"], (0, 1)));
    // And back: all its text deleted.
    check(&docx, &ask(1, 1, &[""], (0, 0)));
}

#[test]
fn mixed_fonts_with_tabs() {
    let docx = body([para("", &mixed()), p(None, "", "Sau")].concat()).build();
    check_typing(&docx, 0);
}

#[test]
fn stops_of_the_paragraph_itself() {
    let stops = r#"<w:tabs><w:tab w:val="center" w:pos="4500"/><w:tab w:val="right" w:pos="9000"/></w:tabs>"#;
    for text in ["Cột", "Cột\tGiữa", "Cột\tGiữa\tPhải"] {
        let docx = body([para(stops, &r("", text)), p(None, "", "Sau")].concat()).build();
        check_typing(&docx, 0);
    }
}

/// A label typed by hand: the tab after it goes to the hanging indent, which is a stop of its own.
#[test]
fn a_hanging_indent_is_a_stop() {
    let hanging = r#"<w:ind w:left="720" w:hanging="720"/>"#;
    let long = format!("a)\t{}", PROSE.repeat(2));
    for text in ["a)", "a)\tMục", &long] {
        let docx = body([para(hanging, &r("", text)), p(None, "", "Sau")].concat()).build();
        check_typing(&docx, 0);
    }
}

#[test]
fn a_list_item_keeps_its_number() {
    let docx = list();
    check_typing(&docx, 2);
    // Enter in an item: the second half is the next number.
    let doc = shown(&docx, false);
    let half: String = doc.texts[2].chars().take(30).collect();
    let rest: String = doc.texts[2].chars().skip(30).collect();
    let typed = check(&docx, &ask(2, 1, &[&half, &rest], (1, 0)));
    let page = typed.lines.decode().unwrap();
    let label = |k: usize| page.pieces[k].lines[0].label.clone().unwrap().text;
    assert_eq!([label(0).trim(), label(1).trim()], ["2.", "3."]);
}

#[test]
fn a_table_cell() {
    let docx = table();
    // Paragraphs 1.. are the cells': the header row's two, then two and three.
    for paragraph in [1, 3, 4, 5, 6, 7] {
        check_typing(&docx, paragraph);
    }
    let doc = shown(&docx, false);
    check(&docx, &ask(3, 2, &["Doanh thuthuần"], (0, 9)));
    let joined = doc.texts[5].clone() + &doc.texts[6];
    check(&docx, &ask(5, 2, &[&joined], (0, chars(&doc.texts[5]))));
}

#[test]
fn a_table_style_and_a_header_row_that_is_repeated() {
    let style = r#"<w:style w:type="table" w:styleId="G"><w:name w:val="G"/><w:pPr><w:spacing w:after="0"/></w:pPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:sz w:val="30"/></w:rPr></w:tblStylePr></w:style>"#;
    let cols = r#"<w:tblPr><w:tblStyle w:val="G"/><w:tblLook w:val="0020" w:firstRow="1"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid>"#;
    let head = format!(
        "<w:tr><w:trPr><w:tblHeader/></w:trPr>{}</w:tr>",
        tc("", &["Khoản mục của báo cáo"])
    );
    let rows: String = (0..60)
        .map(|_| format!("<w:tr>{}</w:tr>", tc("", &["Một dòng"])))
        .collect();
    let mut fx = body(format!("<w:tbl>{cols}{head}{rows}</w:tbl><w:p/>"));
    fx.styles += style;
    let docx = fx.build();
    assert!(shown(&docx, false).pages.len() > 1);
    // On the page the head is there twice: the lines of its paragraph are compared with one.
    let before = shown(&docx, false);
    let typed = typed_at(&before, 0, 5, "x");
    let mut base = base_of(&docx, &before, &ask(0, 1, &[""], (0, 0))).expect("base");
    let lines = base.type_lines(&typed, fonts()).expect("lines");
    let page = lines.lines.decode().unwrap();
    let full = on_pages(&shown(&write(&docx, &before, &typed), false), 0, None);
    let n = page.pieces[0].lines.len();
    assert!(full.len() > n);
    for (l, (left, f, styles)) in page.pieces[0].lines.iter().zip(&full) {
        assert_eq!((l.start, l.end, &looks(&page, l)), (f.start, f.end, styles));
        for (a, b) in l.places.iter().zip(&f.places) {
            near("x", a.x, b.x - left, 0.01);
        }
    }
    check_typing(&docx, 1);
}

#[test]
fn a_justified_paragraph() {
    let docx = body(
        [
            p(None, JUSTIFIED, &PROSE.repeat(4)),
            para(JUSTIFIED, &mixed()),
            p(None, "", "Sau"),
        ]
        .concat(),
    )
    .build();
    check_typing(&docx, 0);
    check_typing(&docx, 1);
}

#[test]
fn vietnamese_composed_and_not() {
    let nfd: String = unicode_normalization::UnicodeNormalization::nfd(PROSE).collect();
    let docx = body([p(None, "", &nfd), p(None, "", PROSE)].concat()).build();
    let doc = shown(&docx, false);
    let text: String = unicode_normalization::UnicodeNormalization::nfc(PROSE).collect();
    for first in [0, 1] {
        // Letters as a keyboard makes them one after the other: `o`, `ô`, `ộ`.
        for typed in ["mo", "mô", "mộ", "một "] {
            let new: String = text.chars().take(10).chain(typed.chars()).collect();
            let new = new + &text.chars().skip(10).collect::<String>();
            let question = ask(first, 1, &[&new], (0, 10 + chars(typed)));
            let base = base_of(&docx, &doc, &ask(first, 1, &[""], (0, 0)));
            let alone = base
                .expect("base")
                .type_lines(&question, fonts())
                .expect("lines");
            // The edit is asked with the text a page shows, which is composed.
            let bytes = edit_paragraph_text_at(&docx, first, &text, &new, Some(10 + chars(typed)));
            let after = shown(&bytes.expect("type").edited.bytes, false);
            compare(&alone, &question, &doc, &after);
        }
    }
}

#[test]
fn text_from_right_to_left() {
    let text = "abc שלום עולם 12 xyz";
    let docx = body([p(None, "", text), p(None, "", &"שלום עולם ".repeat(30))].concat()).build();
    check_typing(&docx, 0);
    check_typing(&docx, 1);
    // Typed inside a word: the caret stands inside text the lines have no places for.
    let doc = shown(&docx, false);
    let typed = check(&docx, &typed_at(&doc, 0, 6, "ש"));
    assert!(!typed.caret.exact);
    let page = typed.lines.decode().unwrap();
    let places = &page.pieces[0].lines[0].places;
    let left = places.iter().rfind(|p| p.offset < 7).unwrap();
    let right = places.iter().find(|p| p.offset > 7).unwrap();
    let x = typed.caret.x;
    assert!(left.x < x && x < right.x, "{typed:?}");
    // The letters around it come with the answer.
    let around = |t: &&TurnedText| (t.piece, t.line) == (0, 0) && t.start < 7 && 7 < t.end;
    let turned = typed.turned.iter().find(around).expect("turned text");
    assert!(turned.letters.iter().any(|l| l.offset == 7), "{turned:?}");
}

#[test]
fn a_picture_in_the_text() {
    let inner = [
        r("", "Trước hình "),
        picture(1, 40.0, 60.0),
        r("", &format!(" sau hình {PROSE}")),
    ]
    .concat();
    let docx = body([para("", &inner), p(None, "", "Sau")].concat()).build();
    check_typing(&docx, 0);
    let doc = shown(&docx, false);
    let typed = check(&docx, &typed_at(&doc, 0, 3, "xx"));
    let [picture] = typed.pictures[..] else {
        panic!("{:?}", typed.pictures)
    };
    assert_eq!((picture.text, picture.offset), (0, 13));
    near("width", picture.rect.w, 40.0, 0.01);
    near("height", picture.rect.h, 60.0, 0.01);
}

#[test]
fn enter_in_the_middle() {
    let heading = r#"<w:style w:type="paragraph" w:styleId="H"><w:name w:val="heading 1"/><w:pPr><w:contextualSpacing/><w:spacing w:before="240" w:after="120"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:style>"#;
    let mut fx = body(
        [
            p(None, "", "Trước"),
            p(None, SPACED, &PROSE.repeat(2)),
            p(Some("H"), "", "Tiêu đề của mục"),
            p(Some("H"), "", "Tiêu đề khác"),
        ]
        .concat(),
    );
    fx.styles += heading;
    let docx = fx.build();
    let doc = shown(&docx, false);
    for first in [1, 2] {
        let text: Vec<char> = doc.texts[first as usize].chars().collect();
        for at in [0, 1, text.len() / 2, text.len()] {
            let half = |r: &[char]| r.iter().collect::<String>();
            let (a, b) = (half(&text[..at]), half(&text[at..]));
            check(&docx, &ask(first, 1, &[&a, &b], (1, 0)));
            // Typed before and after it, in the same question.
            let (a, b) = (a + "x ", "y".to_string() + &b);
            check(&docx, &ask(first, 1, &[&a, "", &b], (2, 1)));
        }
    }
}

#[test]
fn backspace_joins_paragraphs() {
    let docx = body(
        [
            p(None, SPACED, "Đoạn thứ nhất. "),
            para(JUSTIFIED, &mixed()),
            p(None, "", ""),
            p(None, "", "Đoạn cuối"),
        ]
        .concat(),
    )
    .build();
    let doc = shown(&docx, false);
    for first in [0, 1, 2] {
        let a = &doc.texts[first];
        let joined = a.clone() + &doc.texts[first + 1];
        check(&docx, &ask(first as u32, 2, &[&joined], (0, chars(a))));
    }
    // A selection over three paragraphs, typed over.
    let a: String = doc.texts[0].chars().take(5).collect();
    let end: String = doc.texts[2 + 1].chars().skip(5).collect();
    check(&docx, &ask(0, 4, &[&format!("{a}{end}")], (0, 5)));
    check(&docx, &ask(0, 4, &[&format!("{a}zz{end}")], (0, 7)));
}

#[test]
fn a_tracked_insertion() {
    let who = r#"w:author="A" w:date="2026-01-01T00:00:00Z""#;
    let gone = r#"<w:r><w:delText xml:space="preserve">bị xoá </w:delText></w:r>"#;
    let inner = format!(
        r#"{}<w:ins w:id="2" {who}>{}</w:ins><w:del w:id="1" {who}>{gone}</w:del>{}"#,
        r("", "Câu có "),
        r("", "phần mới thêm vào "),
        r("", PROSE),
    );
    let other = who.replace("\"A\"", "\"B\"");
    let earlier = format!(r#"<w:ins w:id="3" {other}>{}</w:ins>"#, r("", "của B"));
    let docx = body([para("", &earlier), para("", &inner), p(None, "", "Sau")].concat()).build();
    for markup in [false, true] {
        let doc = shown(&docx, markup);
        // Before it, at its start, inside, at its end and after it.
        let start = chars("Câu có ");
        let end = start + chars("phần mới thêm vào ");
        for at in [2, start, 12, end, chars(&doc.texts[1])] {
            check_in(&docx, markup, &typed_at(&doc, 1, at, "gõ "));
        }
    }
}

#[test]
fn composing_changes_no_line() {
    let docx = body([p(None, "", &PROSE.repeat(2)), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    // Two lines: a composed word that begins on the first one and ends on the next.
    let end = on_pages(&doc, 0, None)[0].1.end;
    let from = end as usize - 3;
    let typed = typed_at(&doc, 0, from, "tiengviet");
    let plain = check(&docx, &typed);
    let range = TypedRange {
        text: 0,
        start: from as u32,
        end: from as u32 + 9,
    };
    let composing = check(&docx, &typed.clone().with_composing(range));
    assert_eq!(
        (&composing.lines, &composing.drawing),
        (&plain.lines, &plain.drawing)
    );
    assert_eq!(composing.caret, plain.caret);
    assert!(plain.composing.is_empty() && !composing.composing.is_empty());
    let page = composing.lines.decode().unwrap();
    for b in &composing.composing {
        let on = |l: &&TextLine| l.top == b.y;
        let line = page.pieces[0].lines.iter().find(on).expect("a line there");
        assert!(line.start < range.end && line.end > range.start);
        assert!(b.w > 0.0);
    }
    let last = composing.composing.last().unwrap();
    near(
        "the caret ends it",
        composing.caret.x,
        last.x + last.w,
        0.01,
    );
}

#[test]
fn a_format_that_waits_for_typed_text() {
    let docx = body([para("", &mixed()), p(None, SPACED, ""), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    let change = FormatChange {
        bold: Some(true),
        size: Some(28.0),
        color: Some("1F4E79".into()),
        ..FormatChange::default()
    };
    for (first, at) in [(0, 0), (0, 20), (1, 0)] {
        let range = TypedRange {
            text: 0,
            start: at as u32,
            end: at as u32 + 5,
        };
        let typed = typed_at(&doc, first, at, "to và");
        let formatted = check(&docx, &typed.clone().with_format(range, change.clone()));
        assert_ne!(formatted.lines, check(&docx, &typed).lines);
    }
}

#[test]
fn a_format_goes_on_behind_a_new_paragraph_mark() {
    let docx = body([para("", &mixed()), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    let old = text_of(&doc, 0).clone();
    let change = FormatChange {
        bold: Some(true),
        size: Some(28.0),
        ..FormatChange::default()
    };
    let start = chars(&old) as u32;
    let first = format!("{old} một");
    for (texts, len) in [
        (vec![first.as_str(), ""], 0),
        (vec![first.as_str(), "hai ba"], 6),
        (vec![first.as_str(), "", "hai", "ba"], 5),
    ] {
        let last = texts.len() - 1;
        let typed = ask(0, 1, &texts, (last, chars(texts[last])));
        let range = |end: u32| TypedRange {
            text: 0,
            start,
            end,
        };
        let all = typed
            .clone()
            .with_format(range(start + 4 + len), change.clone());
        let own = typed.clone().with_format(range(start + 4), change.clone());
        let all = check(&docx, &all);
        // Only letters tell the two apart.
        assert_eq!(all.lines == check(&docx, &own).lines, len == 0);
        // Not further than the last text goes.
        let mut base = base_of(&docx, &doc, &typed).unwrap();
        let over = typed.with_format(range(start + 5 + len), change.clone());
        assert!(base.type_lines(&over, fonts()).is_err());
    }
}

#[test]
fn the_caret_at_a_wrap_stands_on_the_side_asked_for() {
    let docx = body(p(None, "", &PROSE.repeat(2))).build();
    let doc = shown(&docx, false);
    let line = &on_pages(&doc, 0, None)[0];
    assert_eq!(line.1.ending, LineEnding::Wrap);
    let mut base = base_of(&docx, &doc, &ask(0, 1, &[""], (0, 0))).unwrap();
    let mut asked = ask(0, 1, &[&doc.texts[0]], (0, line.1.end as usize));
    let below = base.type_lines(&asked, fonts()).unwrap();
    asked.caret.before = true;
    let above = base.type_lines(&asked, fonts()).unwrap();
    assert_eq!([above.caret.line, below.caret.line], [0, 1]);
    assert!(above.caret.exact && below.caret.exact);
    assert!(above.caret.x > below.caret.x && above.caret.top < below.caret.top);
    // Nothing was typed: nothing moves.
    assert_eq!(below.grows(), 0.0);
}

#[test]
fn notes_keep_their_numbers() {
    let refs = |a: u32, b: u32| {
        [
            r("", "Có chú thích"),
            note_ref("footnote", a),
            r("", " và tiếp"),
            note_ref("footnote", b),
            r("", " hết"),
        ]
        .concat()
    };
    let docx = Fx {
        footnotes: (1..=4).map(|n| note("footnote", n, &["Nguồn"])).collect(),
        settings: r#"<w:footnotePr><w:numStart w:val="9"/></w:footnotePr>"#.into(),
        ..body(
            [
                para("", &refs(1, 2)),
                para("", &refs(3, 4)),
                p(None, "", "Sau"),
            ]
            .concat(),
        )
    }
    .build();
    let doc = shown(&docx, false);
    // The labels are characters of the text: "11" stands behind the first twelve.
    assert!(doc.texts[1].starts_with("Có chú thích11"));
    for at in [3, 12, 14, chars(&doc.texts[1])] {
        check(&docx, &typed_at(&doc, 1, at, "x"));
    }
}

#[test]
fn a_paragraph_over_two_pages() {
    let docx = body([p(None, JUSTIFIED, &PROSE.repeat(60)), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    assert!(doc.pages.len() > 1);
    check(&docx, &typed_at(&doc, 0, 100, "một từ nữa "));
}

#[test]
fn a_question_leaves_the_base_as_it_is() {
    let docx = body([p(None, "", PROSE), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    let mut base = base_of(&docx, &doc, &ask(0, 1, &[""], (0, 0))).unwrap();
    let asked = typed_at(&doc, 0, 4, "x");
    let first = base.type_lines(&asked, fonts()).unwrap();
    base.type_lines(&typed_at(&doc, 0, 9, "khác hẳn "), fonts())
        .unwrap();
    assert_eq!(base.type_lines(&asked, fonts()).unwrap(), first);
    assert_eq!(base.paragraphs(), (0, 1));
    let of = |first, count| ask(first, count, &[""], (0, 0));
    assert!(base.covers(&of(0, 1)) && !base.covers(&of(0, 2)) && !base.covers(&of(1, 1)));
    let header = ParaScope::Part("word/header1.xml".into());
    assert!(!within(&header, || base.covers(&of(0, 1))));
    assert!(base.reads(&of(0, 1), &[PROSE]) && !base.reads(&of(0, 1), &["Sau"]));
    assert!(!base.reads(&of(1, 1), &["Sau"]));
}

/// A header and a footer on three pages, notes of both kinds, and a text box.
fn stories() -> Vec<u8> {
    let heads = [
        para(
            "",
            &[r("", "Trang "), field("PAGE", "1"), r("", " của báo cáo")].concat(),
        ),
        p(None, SPACED, &PROSE.repeat(2)),
        p(None, "", "Dòng cuối"),
    ];
    let inner = [p(None, "", &PROSE.repeat(2)), p(None, "", "Hộp hai")].concat();
    let at = position("margin", 200.0, "paragraph", 10.0);
    let text_box = anchor(
        &format!("{at}<wp:wrapNone/>"),
        150.0,
        250.0,
        &txbx_graphic(&inner),
    );
    let noted = [
        text_box,
        r("", "Có chú"),
        note_ref("footnote", 1),
        r("", " thích"),
        note_ref("endnote", 1),
    ];
    let next = |t: &str| para("", &[PAGE_BREAK.to_string(), r("", t)].concat());
    Fx {
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>{A4}"#
        ),
        headers: vec![heads.concat()],
        footers: vec![[p(None, JUSTIFIED, &PROSE.repeat(2)), p(None, "", "Chân")].concat()],
        footnotes: note("footnote", 1, &[&PROSE.repeat(2), "Nguồn khác"]),
        endnotes: note("endnote", 1, &[&PROSE.repeat(2), "Hết"]),
        ..body([para("", &noted.concat()), next("Hai"), next("Ba")].concat())
    }
    .build()
}

/// Typing, Enter and Backspace in the first two of the paragraphs from `first` on.
#[track_caller]
fn check_editing(docx: &[u8], first: u32) {
    check_typing(docx, first);
    let doc = shown(docx, false);
    let text = text_of(&doc, first);
    let half: String = text.chars().take(20).collect();
    let rest: String = text.chars().skip(20).collect();
    check(docx, &ask(first, 1, &[&half, &rest], (1, 0)));
    let joined = text.clone() + text_of(&doc, first + 1);
    check(docx, &ask(first, 2, &[&joined], (0, chars(text))));
}

#[test]
fn a_header_and_a_footer() {
    let docx = stories();
    within(&ParaScope::Part("word/footer1.xml".into()), || {
        check_editing(&docx, 0)
    });
    within(&ParaScope::Part("word/header1.xml".into()), || {
        check_editing(&docx, 1);
        // Its number is that of the page someone types on.
        let doc = shown(&docx, false);
        assert_eq!(doc.pages.len(), 3);
        let typed = typed_at(&doc, 0, 3, "x");
        let lines: Vec<TypedLines> = (0..3)
            .map(|page| check_estimate(&docx, &typed.clone().on_page(page)))
            .collect();
        assert_ne!(lines[0].drawing, lines[2].drawing);
        assert_eq!(check_estimate(&docx, &typed).drawing, lines[0].drawing);
        let base = base_of(&docx, &doc, &typed.clone().on_page(1)).unwrap();
        assert!(base.covers(&typed) && !base.covers(&typed.clone().on_page(2)));
    });
}

#[test]
fn a_footnote_and_an_endnote() {
    let docx = stories();
    for kind in ["footnotes", "endnotes"] {
        let part = format!("word/{kind}.xml");
        within(
            &ParaScope::Note {
                part,
                id: "1".into(),
            },
            || {
                let doc = shown(&docx, false);
                for at in [5, 60, chars(text_of(&doc, 0))] {
                    check(&docx, &typed_at(&doc, 0, at, "chữ mới "));
                }
                check_typing(&docx, 1);
            },
        );
    }
}

#[test]
fn a_text_box() {
    let docx = stories();
    let scope = ParaScope::TextBox {
        host: 0,
        ordinal: 0,
    };
    within(&scope, || check_editing(&docx, 0));
}

#[test]
fn a_frame_with_a_width_and_one_as_wide_as_its_text() {
    let place = r#"w:wrap="around" w:hAnchor="page" w:vAnchor="page" w:x="3000" w:y="5000""#;
    let framed = |width: &str, texts: [&str; 2]| {
        let frame = format!("<w:framePr {width} {place}/>");
        let after = p(None, "", "Sau khung");
        body([p(None, &frame, texts[0]), p(None, &frame, texts[1]), after].concat()).build()
    };
    let docx = framed(r#"w:w="4000""#, [PROSE, "Khung hai"]);
    check_editing(&docx, 0);

    let docx = framed("", ["Khung", "Khung hai rộng hơn"]);
    let doc = shown(&docx, false);
    // Narrower than the other one, wider, and as wide as the column.
    for new in ["x", &"chữ dài hơn nhiều ".repeat(2), &PROSE.repeat(2)] {
        let typed = check_estimate(&docx, &typed_at(&doc, 0, 5, new));
        let width = first_piece(
            &shown(&write(&docx, &doc, &typed_at(&doc, 0, 5, new)), false),
            0,
        )
        .unwrap()
        .rect
        .w;
        near("width", typed.parts[0].width, width, 0.05);
    }
}

#[test]
fn columns_of_two_widths() {
    let cols = r#"<w:cols w:num="2" w:equalWidth="0"><w:col w:w="3000" w:space="500"/><w:col w:w="5000"/></w:cols>"#;
    let next = r#"<w:r><w:br w:type="column"/></w:r>"#;
    let over = [r("", PROSE), next.to_string(), r("", &PROSE.repeat(2))].concat();
    let docx = Fx {
        sect: format!("{A4}{cols}"),
        ..body([p(None, "", PROSE), para("", &over), p(None, "", PROSE)].concat())
    }
    .build();
    check_typing(&docx, 0);
    check_typing(&docx, 2);
    // One paragraph in both.
    let doc = shown(&docx, false);
    let len = chars(PROSE);
    for at in [4, len + 30] {
        let typed = check(&docx, &typed_at(&doc, 1, at, "chữ mới "));
        let [a, b] = typed.parts[..] else {
            panic!("{:?}", typed.parts)
        };
        assert!(!a.after_break && b.after_break && a.width < b.width);
        assert_eq!(typed.caret.piece, usize::from(at > len));
    }
}

#[test]
fn a_break_beside_the_typed_place() {
    let inside = [r("", "Trước"), PAGE_BREAK.into(), r("", &PROSE.repeat(2))].concat();
    let at_the_end = [r("", PROSE), PAGE_BREAK.into()].concat();
    let paras = [
        para("", &inside),
        para("", &at_the_end),
        p(None, SPACED, PROSE),
        p(None, "", "Sau"),
    ];
    let docx = body(paras.concat()).build();
    let doc = shown(&docx, false);
    for at in [0, 3, 30] {
        let typed = check(&docx, &typed_at(&doc, 0, at, "chữ "));
        assert_eq!(typed.parts.len(), 2);
    }
    // The mark behind the last break takes no line.
    let typed = check(&docx, &typed_at(&doc, 1, 3, "chữ "));
    assert_eq!(typed.parts.len(), 1);
    check_typing(&docx, 2);
    // Text behind it stands where no page shows anything of this paragraph now.
    check_in(&docx, false, &typed_at(&doc, 1, chars(PROSE), "chữ "));
    // Enter in front of the break.
    let rest = "ước".to_string() + &PROSE.repeat(2);
    check(&docx, &ask(0, 1, &["Tr", &rest], (1, 0)));
}

#[test]
fn a_break_that_goes() {
    let paras = [
        p(None, "", "Trước"),
        para("", PAGE_BREAK),
        p(None, SPACED, PROSE),
        para(
            "",
            &[r("", "Hai "), PAGE_BREAK.into(), r("", "nửa")].concat(),
        ),
        p(None, "", "Sau"),
    ];
    let docx = body(paras.concat()).build();
    let gone = TypedBreak {
        paragraph: 0,
        offset: 0,
        drop: true,
    };
    check_estimate(&docx, &ask(1, 2, &[PROSE], (0, 0)).without_break(gone));
    let inside = TypedBreak {
        offset: 4,
        drop: false,
        ..gone
    };
    let typed = check(
        &docx,
        &ask(3, 1, &["Hai nửa"], (0, 4)).without_break(inside),
    );
    assert_eq!(typed.parts.len(), 1);
}

#[test]
fn a_field_in_the_paragraph_and_around_it() {
    let docx = body(
        [
            para(
                "",
                &[
                    r("", "Trang "),
                    field("PAGE", "1"),
                    r("", " trên "),
                    field("NUMPAGES", "1"),
                ]
                .concat(),
            ),
            p(None, "", "Sau"),
        ]
        .concat(),
    )
    .build();
    let doc = shown(&docx, false);
    for at in [0, 3, 10] {
        check_estimate(&docx, &typed_at(&doc, 0, at, "x "));
    }
    // A paragraph of the result of a field that goes over several.
    let mark = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let code = r#"<w:r><w:instrText xml:space="preserve"> INDEX </w:instrText></w:r>"#;
    let start = [mark("begin"), code.into(), mark("separate"), r("", "Một")].concat();
    let paras = [
        para("", &start),
        p(None, "", &PROSE.repeat(2)),
        para("", &[r("", "Ba"), mark("end")].concat()),
        p(None, "", "Sau"),
    ];
    check_typing(&body(paras.concat()).build(), 1);
}

#[test]
fn beside_an_object() {
    let object = |wrap: &str, y: f32| {
        let at = position("margin", 0.0, "paragraph", y);
        anchor(&format!("{at}{wrap}"), 100.0, 70.0, &pic_graphic(1))
    };
    let square = r#"<wp:wrapSquare wrapText="bothSides"/>"#;
    for wrap in [square, "<wp:wrapTopAndBottom/>"] {
        let next = [PAGE_BREAK.to_string(), r("", "Trang mới")].concat();
        let paras = [
            p(None, "", "Đầu"),
            para("", &(object(wrap, 0.0) + &r("", "Có hình ở đây"))),
            p(None, "", &PROSE.repeat(2)),
            p(None, "", PROSE),
            para("", &next),
            p(None, "", "Tự do"),
        ];
        let docx = body(paras.concat()).build();
        let doc = shown(&docx, false);
        // In front of it nothing goes around it, and on the next page neither.
        check(&docx, &typed_at(&doc, 0, 2, "x"));
        check(&docx, &typed_at(&doc, 5, 2, "x"));
        // Its own paragraph, and the one after it, which is beside it or below it: also with lines
        // the page does not have yet.
        let after: fn(&[u8], &TypedAsk) -> TypedLines = match wrap == square {
            true => check_estimate,
            false => check,
        };
        for new in ["x", PROSE] {
            check_estimate(&docx, &typed_at(&doc, 1, 3, new));
            after(&docx, &typed_at(&doc, 2, 0, new));
            after(&docx, &typed_at(&doc, 2, 40, new));
        }
        let text = &doc.texts[2];
        let half = |from: usize, n: usize| text.chars().skip(from).take(n).collect::<String>();
        let halves = [half(0, 30), half(30, usize::MAX)];
        after(&docx, &ask(2, 1, &[&halves[0], &halves[1]], (1, 0)));
        let joined = doc.texts[1].clone() + text;
        check_estimate(&docx, &ask(1, 2, &[&joined], (0, chars(&doc.texts[1]))));
    }

    // In a table cell.
    let cell = [
        para("", &(object(square, 0.0) + &r("", &PROSE.repeat(2)))),
        p(None, "", PROSE),
    ]
    .concat();
    let docx = body(format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="6000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{cell}</w:tc></w:tr></w:tbl><w:p/>"#
    ))
    .build();
    let doc = shown(&docx, false);
    for at in [0, 20] {
        check_estimate(&docx, &typed_at(&doc, 0, at, "chữ mới "));
    }
}

/// A selection over a table, and one over more paragraphs than are kept: the two ends are.
#[test]
fn a_range_that_is_known_by_its_ends() {
    let paras = [
        p(None, SPACED, "Trước bảng"),
        table_xml(),
        p(None, "", "Sau bảng"),
        p(None, "", "Cuối"),
    ];
    let over_a_table = body(paras.concat()).build();
    let many = body(p(None, SPACED, "Sau bảng").repeat(20)).build();
    for (docx, count) in [(over_a_table, 9), (many, 18)] {
        let doc = shown(&docx, false);
        let start: String = doc.texts[0].chars().take(3).collect();
        for typed in ["", "xy"] {
            let text = format!("{start}{typed}bảng");
            let ask = ask(0, count, &[&text], (0, 3 + chars(typed)));
            check(&docx, &ask);
            let base = base_of(&docx, &doc, &ask).unwrap();
            assert_eq!(base.paragraphs(), (0, count));
            assert!(base.reads(&ask, &[&doc.texts[0], &doc.texts[count as usize - 1]]));
        }
    }
}

#[test]
fn what_no_page_can_show_is_refused() {
    let docx = table();
    // One in a cell and one outside, and two cells.
    assert_eq!(refused(&docx, (0, 2)), TypedRefusal::Apart);
    assert_eq!(refused(&docx, (2, 2)), TypedRefusal::Apart);

    let docx = body(p(None, "", "Ngắn").repeat(2)).build();
    let doc = shown(&docx, false);
    let question = ask(0, 1, &["Ngắn"], (0, 0));
    let blank = vec![RecordedLines::default(); doc.pages.len()];
    let base = TypedBase::new(&docx, (&doc, &blank), &question, false, fonts());
    let not_shown = TypedError::NotAlone(TypedRefusal::NotShown);
    assert_eq!(base.err(), Some(not_shown));
    // A layout made without lines cannot say where the text stands.
    let base = TypedBase::new(&docx, (&doc, &[]), &question, false, fonts());
    assert!(matches!(base, Err(TypedError::Failed(_))));

    let mut base = base_of(&docx, &doc, &question).unwrap();
    let too_long = Err(TypedError::NotAlone(TypedRefusal::TooLong));
    let many = vec!["a"; MAX_TYPED_TEXTS + 1];
    let long = "a".repeat(MAX_TYPED_CHARS + 1);
    for texts in [&many[..], &[long.as_str()]] {
        let answer = base.type_lines(&ask(0, 1, texts, (0, 0)), fonts());
        assert_eq!(answer, too_long);
    }
}

#[test]
fn what_the_edit_refuses_is_refused_with_its_reason() {
    let link = format!(
        r#"{}<w:hyperlink w:anchor="a">{}</w:hyperlink>{}"#,
        r("", "Xem "),
        r("", "liên kết"),
        r("", " này")
    );
    let ends = &format!("<w:sectPr>{A4}</w:sectPr>");
    let docx = body(
        [
            para("", &link),
            p(None, ends, "Hết phần"),
            p(None, "", "Phần hai"),
        ]
        .concat(),
    )
    .build();
    let doc = shown(&docx, false);
    let mut base = base_of(&docx, &doc, &ask(0, 1, &[""], (0, 0))).unwrap();
    let cut = base.type_lines(&ask(0, 1, &["Xem kết này"], (0, 4)), fonts());
    assert!(cut.is_ok(), "inside the link: {cut:?}");
    let cut = base.type_lines(&ask(0, 1, &["Xekết này"], (0, 2)), fonts());
    let Err(TypedError::NotAlone(why)) = cut else {
        panic!("{cut:?}")
    };
    assert_eq!(why.code(), "link");
    // Both sections would have the page of the second one.
    let mut base = base_of(&docx, &doc, &ask(1, 2, &[""], (0, 0))).unwrap();
    let joined = base.type_lines(&ask(1, 2, &["Hết phầnPhần hai"], (0, 8)), fonts());
    let Err(TypedError::NotAlone(why)) = joined else {
        panic!("{joined:?}")
    };
    assert_eq!(why.code(), "section");
}

#[test]
fn a_place_there_is_not_is_an_error() {
    let docx = body(p(None, "", "Ngắn")).build();
    let doc = shown(&docx, false);
    let mut base = base_of(&docx, &doc, &ask(0, 1, &[""], (0, 0))).unwrap();
    let range = TypedRange {
        text: 0,
        start: 3,
        end: 9,
    };
    for wrong in [
        ask(0, 1, &["Ngắn"], (0, 5)),
        ask(0, 1, &["Ngắn"], (1, 0)),
        ask(0, 1, &[], (0, 0)),
        ask(0, 0, &["Ngắn"], (0, 0)),
        ask(1, 1, &["Ngắn"], (0, 0)),
        ask(0, 1, &["Ngắn"], (0, 0)).with_composing(range),
    ] {
        let answer = base.type_lines(&wrong, fonts());
        assert!(matches!(answer, Err(TypedError::Failed(_))), "{answer:?}");
    }
    for (first, count) in [(1, 1), (0, 2), (0, 0)] {
        let base = base_of(&docx, &doc, &ask(first, count, &["a"], (0, 0)));
        assert!(matches!(base, Err(TypedError::Failed(_))));
    }
}

/// `cargo test --release typed_keys -- --ignored --nocapture`: what a key costs, and what the first
/// key in a paragraph of a long document costs before it.
#[test]
#[ignore = "a measurement"]
fn typed_keys_take_this_long() {
    let many = p(None, JUSTIFIED, &PROSE.repeat(4)).repeat(1200);
    let docx = body([many, para(JUSTIFIED, &mixed()), p(None, "", "Sau")].concat()).build();
    let doc = shown(&docx, false);
    println!("{} pages", doc.pages.len());
    for (first, what) in [(600, "540 characters"), (1200, "mixed fonts")] {
        let started = std::time::Instant::now();
        let mut base = base_of(&docx, &doc, &ask(first, 1, &[""], (0, 0))).unwrap();
        println!("{what}: base {:?}", started.elapsed());
        let mut took = Vec::new();
        for n in 1..=200 {
            let ask = typed_at(&doc, first, 40, &"gõ ".repeat(n / 10 + 1));
            let started = std::time::Instant::now();
            base.type_lines(&ask, fonts()).unwrap();
            took.push(started.elapsed());
        }
        took.sort();
        println!("{what}: median {:?}, p95 {:?}", took[100], took[190]);
    }
}
