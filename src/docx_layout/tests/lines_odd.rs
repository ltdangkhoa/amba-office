//! Documents for the text line tests whose shown characters are not simply those of the file, or
//! whose text is drawn another way than most.

use super::fixture::{anchor, field, p, position, r, txbx_graphic, Fx};
use super::lines_docs::{body, para, sample, Sample, PAGE_BREAK, PROSE};

const COLUMN_BREAK: &str = r#"<w:r><w:br w:type="column"/></w:r>"#;
/// The text of a box in a box: drawn, but no edit names it, so it has no lines.
pub const NESTED: &str = "Trong";
const BOLD: &str = "<w:b/>";
const CAPS: &str = "<w:caps/>";
const HEBREW: &str = "שלום עולם ";
const ARABIC: &str = "السلام عليكم ";

/// `runs` as the content of one paragraph.
pub fn joined(runs: &[&str]) -> String {
    para("", &runs.concat())
}

/// A letter and its accent on both sides of a break or of a run's border, and syllables cut so.
fn split() -> Fx {
    body(
        [
            joined(&[&r("", "Ve"), PAGE_BREAK, &r("", "\u{301}x sau")]),
            joined(&[&r("", "Ve"), COLUMN_BREAK, &r("", "\u{301}")]),
            joined(&[&r("", "a"), PAGE_BREAK, PAGE_BREAK, &r("", "\u{323}b")]),
            // Three letters of one syllable, in two runs and at a break.
            joined(&[&r("", "\u{1100}\u{1161}"), &r(BOLD, "\u{11A8}x")]),
            joined(&[&r("", "\u{1100}"), PAGE_BREAK, &r("", "\u{1161}\u{11A8}x")]),
            // An accent no letter is composed with.
            joined(&[&r("", "q"), &r(BOLD, "\u{302}bc")]),
            joined(&[&r("", "q\u{302}bc"), PAGE_BREAK, &r("", "\u{302}d")]),
            // Something hidden stands between the letter and its accent.
            joined(&[&r("", "e"), &r("<w:vanish/>", "ẩn"), &r("", "\u{301}x")]),
        ]
        .concat(),
    )
}

/// Capitals that have more or fewer characters than the letters of the text.
fn capitals() -> Fx {
    let nfd: String = unicode_normalization::UnicodeNormalization::nfd("tiếng Việt").collect();
    let dotted = "i\u{307}stanbul và izmir";
    let page = field("PAGE", "7").replace("<w:r><w:t>", "<w:r><w:rPr><w:caps/></w:rPr><w:t>");
    body(
        [
            joined(&[&r(CAPS, dotted), &r("", " sau")]),
            joined(&[&r("<w:smallCaps/>", dotted)]),
            joined(&[&r(CAPS, "ß\u{301}a ŉ ǰ ΐ ﬁ xong")]),
            joined(&[&r(CAPS, &nfd), &r("", "x")]),
            joined(&[&r(CAPS, "Trang "), &page]),
        ]
        .concat(),
    )
}

/// Text written right to left, alone and between other text.
fn right_to_left() -> Fx {
    body(
        [
            p(None, "", HEBREW),
            p(None, "", &HEBREW.repeat(20)),
            p(None, r#"<w:jc w:val="both"/>"#, &ARABIC.repeat(20)),
            p(None, "<w:bidi/>", ARABIC),
            p(None, "", "Tên שלום עולם 12, số 34 và السلام."),
            joined(&[&r("", "a "), &r(BOLD, "שלום"), &r("", "עולם b")]),
        ]
        .concat(),
    )
}

/// Characters outside the first plane, and pictures of several characters.
fn emoji() -> Fx {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    body(
        [
            joined(&[&r("", &format!("a😀b {family} c 👍🏽 𝒳y"))]),
            // The parts of one picture in two runs.
            joined(&[&r("", "a 👍"), &r(BOLD, "🏽 b")]),
            joined(&[&r("", "a 😀"), &r(BOLD, "😀 b")]),
        ]
        .concat(),
    )
}

/// Fields that show another number, a field in a field, symbols, hyphens, links and controls.
fn wrapped() -> Fx {
    let instr =
        |t: &str| format!("<w:r><w:instrText xml:space=\"preserve\"> {t} </w:instrText></w:r>");
    let mark = |t: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{t}"/></w:r>"#);
    let nested = [
        mark("begin"),
        instr("IF"),
        field("PAGE", "1"),
        instr("= 1 \"một\" \"hai\""),
        mark("separate"),
        r("", "một"),
        mark("end"),
    ]
    .concat();
    let symbol = r#"<w:r><w:sym w:font="Wingdings" w:char="F0FC"/></w:r>"#;
    let hyphens =
        "<w:r><w:t>Hà</w:t><w:noBreakHyphen/><w:t>Nội và</w:t><w:softHyphen/><w:t>nhau</w:t></w:r>";
    let control = format!(
        "<w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt>",
        r("", "Ve\u{301} ")
    );
    let link = format!(
        r#"<w:hyperlink w:anchor="x">{}</w:hyperlink>"#,
        r("<w:u w:val=\"single\"/>", "liên kết")
    );
    body(
        [
            joined(&[
                &r("", "Trang "),
                &field("PAGE", "12"),
                &r("", " trên "),
                &field("NUMPAGES", "3456"),
                &r("", " hết"),
            ]),
            joined(&[&r("", "Có "), &nested, &r("", " sau")]),
            joined(&[&r("", "a"), symbol, &r("", "b")]),
            joined(&[hyphens]),
            joined(&[&r("", "a "), &control, &r("", "b")]),
            joined(&[&r("", "a "), &link, &r("", " b")]),
        ]
        .concat(),
    )
}

/// Decomposed capitals and fields in a paragraph over several pages.
fn long_mapped() -> Fx {
    let nfd: String = unicode_normalization::UnicodeNormalization::nfd(PROSE).collect();
    let text = r(CAPS, &nfd.repeat(12));
    let page = field("PAGE", "1000");
    let runs = [
        &text,
        &page,
        &r("", " straße "),
        &r(CAPS, "straße "),
        &text,
        &page,
    ];
    let runs = runs.map(String::as_str);
    body([joined(&runs), joined(&runs), p(None, "", "Cuối")].concat())
}

/// A text box lower than its text, one with a box in it, and a frame.
fn boxes() -> Fx {
    let boxed = |w: f32, h: f32, inner: &str| {
        let at = position("margin", 100.0, "paragraph", 30.0);
        anchor(&format!("{at}<wp:wrapNone/>"), w, h, &txbx_graphic(inner))
    };
    let frame =
        r#"<w:framePr w:w="2000" w:hAnchor="page" w:vAnchor="page" w:x="8000" w:y="9000"/>"#;
    let inner = boxed(200.0, 60.0, &p(None, "", NESTED));
    body(
        [
            joined(&[&boxed(120.0, 40.0, &p(None, "", PROSE))]),
            joined(&[&boxed(150.0, 90.0, &joined(&[&inner, &r("", "Hộp ngoài")]))]),
            p(None, frame, "Trong khung có chữ dài hơn một dòng"),
            p(None, "", PROSE),
        ]
        .concat(),
    )
}

pub fn all() -> Vec<Sample> {
    let odd = |name, fx| Sample {
        mapped: true,
        ..sample(name, fx)
    };
    vec![
        odd("split", split()),
        odd("capitals", capitals()),
        odd("right-to-left", right_to_left()),
        odd("emoji", emoji()),
        odd("wrapped", wrapped()),
        odd("long-mapped", long_mapped()),
        sample("boxes", boxes()),
    ]
}
