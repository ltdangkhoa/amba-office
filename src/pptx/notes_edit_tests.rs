//! Notes typed as plain text: what is not changed keeps its paragraphs, runs, links and fields.

use super::super::para_edit::VISITS;
use super::*;
use crate::verifier::xml::{parse, write_el};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn body(paras: &str) -> El {
    let xml = format!("<p:txBody {NS}><a:bodyPr/><a:lstStyle/>{paras}</p:txBody>");
    parse(xml.as_bytes()).unwrap().root
}

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<a:r><a:rPr lang="en-US"{rpr}/><a:t>{text}</a:t></a:r>"#)
}

/// "Speak slowly here" with a bold word, "See site" with a link, "Day 20/11" with a date and a
/// line break before "end".
fn talk() -> El {
    let link =
        r#"<a:r><a:rPr lang="en-US"><a:hlinkClick r:id="rId9"/></a:rPr><a:t>site</a:t></a:r>"#;
    let date = r#"<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="datetime1"><a:rPr lang="en-US"/><a:t>20/11</a:t></a:fld>"#;
    body(&format!(
        r#"<a:p><a:pPr lvl="1"/>{}{}{}</a:p><a:p>{}{link}</a:p><a:p>{}{date}<a:br><a:rPr lang="en-US"/></a:br>{}</a:p>"#,
        run("", "Speak "),
        run(r#" b="1""#, "slowly"),
        run("", " here"),
        run("", "See "),
        run("", "Day "),
        run("", "end"),
    ))
}
const TALK: [&str; 3] = ["1:Speak *slowly* here", "0:See <site>", "0:Day {20/11}|end"];

/// Each paragraph as its level and its content: `*bold*`, `<link>`, `{field}`, `|` for a line
/// break and `#` for anything else.
fn shown(tx: &El) -> Vec<String> {
    let para = |p: &El| {
        let level = p.child("pPr").and_then(|x| x.get("lvl")).unwrap_or("0");
        let mut s = format!("{level}:");
        for c in p.els() {
            let text = c.child("t").map(|t| t.text()).unwrap_or_default();
            let rpr = c.child("rPr");
            let link = rpr.is_some_and(|r| r.child("hlinkClick").is_some());
            let bold = rpr.is_some_and(|r| r.get("b") == Some("1"));
            s += &match c.local() {
                "pPr" | "endParaRPr" => String::new(),
                "br" => "|".to_string(),
                "fld" => format!("{{{text}}}"),
                "r" if link => format!("<{text}>"),
                "r" if bold => format!("*{text}*"),
                "r" => text,
                _ => "#".to_string(),
            };
        }
        s
    };
    tx.els().filter(|e| e.local() == "p").map(para).collect()
}

fn xml(tx: &El) -> Vec<String> {
    let one = |p: &El| {
        let mut s = String::new();
        write_el(p, &mut s);
        s
    };
    tx.els().filter(|e| e.local() == "p").map(one).collect()
}

/// `tx` after `text` was typed over it; the pane then shows that text.
fn typed(tx: &El, text: &str) -> El {
    let mut out = tx.clone();
    write_text(&mut out, text);
    assert_eq!(Notes::read(&out).text.trim(), text.trim());
    out
}

#[test]
fn a_letter_changes_its_own_run_only() {
    let tx = talk();
    assert_eq!(shown(&tx), TALK);
    let done = typed(&tx, "Speak slowly here.\nSee site\nDay 20/11\nend");
    assert_eq!(shown(&done), ["1:Speak *slowly* here.", TALK[1], TALK[2]]);
    assert_eq!(xml(&done)[1..], xml(&tx)[1..]);
    let same = typed(&tx, "Speak slowly here\nSee site\nDay 20/11\nend");
    assert_eq!(xml(&same), xml(&tx));
}

#[test]
fn changes_in_two_paragraphs_leave_the_one_between_them() {
    let tx = talk();
    let done = typed(&tx, "Do speak slowly here\nSee site\nDay 20/11\nthe end");
    assert_eq!(
        shown(&done),
        ["1:Do speak *slowly* here", TALK[1], "0:Day {20/11}|the end"]
    );
    assert_eq!(xml(&done)[1], xml(&tx)[1]);
}

#[test]
fn lines_added_above_leave_the_paragraphs_below() {
    let tx = talk();
    let done = typed(&tx, "First\nSpeak slowly here\nSee site\nDay 20/11\nend");
    assert_eq!(shown(&done), ["1:First", TALK[0], TALK[1], TALK[2]]);
    // A line typed after a paragraph takes its properties, at once or after a pause.
    let done = typed(&tx, "Speak slowly here\nnew\nSee site\nDay 20/11\nend");
    assert_eq!(shown(&done), [TALK[0], "1:new", TALK[1], TALK[2]]);
    assert_eq!(xml(&done)[2..], xml(&tx)[1..]);
    let pause = typed(&tx, "Speak slowly here\n\nSee site\nDay 20/11\nend");
    assert_eq!(shown(&pause), [TALK[0], "1:", TALK[1], TALK[2]]);
    let done = typed(&pause, "Speak slowly here\nnew\nSee site\nDay 20/11\nend");
    assert_eq!(shown(&done), [TALK[0], "1:new", TALK[1], TALK[2]]);
}

#[test]
fn lines_removed_leave_the_others() {
    let tx = talk();
    let done = typed(&tx, "See site\nDay 20/11\nend");
    assert_eq!(xml(&done), xml(&tx)[1..]);
    let done = typed(&tx, "Speak slowly here\nDay 20/11\nend");
    assert_eq!(xml(&done), [xml(&tx)[0].clone(), xml(&tx)[2].clone()]);
    let done = typed(&tx, "Speak slowly here\nSee site");
    assert_eq!(shown(&done), TALK[..2]);
}

#[test]
fn a_paragraph_is_split_and_joined() {
    let tx = talk();
    let done = typed(&tx, "Speak slo\nwly here\nSee site\nDay 20/11\nend");
    assert_eq!(
        shown(&done),
        ["1:Speak *slo*", "1:*wly* here", TALK[1], TALK[2]]
    );
    let done = typed(&tx, "Speak slowly here See site\nDay 20/11\nend");
    assert_eq!(shown(&done), ["1:Speak *slowly* here See <site>", TALK[2]]);
}

#[test]
fn text_beside_a_link_is_not_part_of_it() {
    let tx = talk();
    let done = typed(&tx, "Speak slowly here\nSee site!\nDay 20/11\nend");
    assert_eq!(shown(&done)[1], "0:See <site>!");
    let done = typed(&tx, "Speak slowly here\nSee siite\nDay 20/11\nend");
    assert_eq!(shown(&done)[1], "0:See <siite>");
}

#[test]
fn a_field_stays_unless_its_text_is_edited() {
    let tx = talk();
    let done = typed(&tx, "Speak slowly here\nSee site\nDay on 20/11\nend");
    assert_eq!(shown(&done)[2], "0:Day on {20/11}|end");
    let done = typed(&tx, "Speak slowly here\nSee site\nDay 21/11\nend");
    assert_eq!(shown(&done)[2], "0:Day 21/11|end");
}

#[test]
fn a_field_between_two_rewritten_words_is_kept() {
    let number = r#"<a:fld type="slidenum"><a:rPr lang="en-US"/><a:t>3</a:t></a:fld>"#;
    let tx = body(&format!(
        "<a:p>{}{number}{}</a:p>",
        run("", "Slide "),
        run(r#" b="1""#, " overview")
    ));
    let done = typed(&tx, "Trang 3 tổng quan");
    assert_eq!(shown(&done), ["0:Trang {3}* tổng quan*"]);
}

#[test]
fn two_changes_in_a_date_leave_the_other_paragraphs() {
    let tx = talk();
    let done = typed(&tx, "Speak slowly here.\nSee site\nDay 21/12\nend");
    assert_eq!(
        shown(&done),
        ["1:Speak *slowly* here.", TALK[1], "0:Day 21/12|end"]
    );
}

#[test]
fn a_long_paragraph_put_in_leaves_the_others() {
    let tx = talk();
    let long = "một đoạn mới ".repeat(200);
    let long = long.trim_end();
    let done = typed(
        &tx,
        &format!("Talk slowly here\nSee site\nDay 20/11\nend\n{long}"),
    );
    assert_eq!(
        shown(&done),
        [
            "1:Talk *slowly* here",
            TALK[1],
            TALK[2],
            &format!("0:{long}")
        ]
    );
}

/// The work of an edit is that of the paragraphs it changes, however many there are.
#[test]
fn a_letter_in_long_notes_looks_at_its_paragraphs_only() {
    const PARAS: usize = 2_000;
    let para = format!("<a:p>{}{}</a:p>", run("", "one "), run(r#" b="1""#, "two"));
    let tx = body(&para.repeat(PARAS));
    let mut lines = vec!["one two"; PARAS];
    lines[3] = "one two!";
    lines[1_500] = "one of two";
    let text = lines.join("\n");
    let mut done = tx.clone();
    VISITS.with(|v| v.set(0));
    write_text(&mut done, &text);
    let visits = VISITS.with(|v| v.get());
    assert!(visits <= 50, "{visits} items looked at");
    assert_eq!(Notes::read(&done).text, text);
    assert_eq!(shown(&done)[1_500], "0:one of *two*");
}

#[test]
fn a_formula_beside_a_change_is_kept() {
    let math = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"/>"#;
    let tx = body(&format!(
        "<a:p>{}{math}{}</a:p>",
        run("", "x"),
        run(r#" b="1""#, "y")
    ));
    assert_eq!(shown(&tx), ["0:x#*y*"]);
    assert_eq!(shown(&typed(&tx, "xyz")), ["0:x#*yz*"]);
    assert_eq!(shown(&typed(&tx, "xz")), ["0:x#*z*"]);
}

#[test]
fn blank_paragraphs_around_the_notes_stay() {
    let blank = r#"<a:p><a:endParaRPr lang="en-US" sz="2000"/></a:p>"#;
    let tx = body(&format!("{blank}<a:p>{}</a:p>{blank}", run("", "A")));
    let done = typed(&tx, "Ax");
    assert_eq!(shown(&done), ["0:", "0:Ax", "0:"]);
    assert_eq!(
        (&xml(&done)[0], &xml(&done)[2]),
        (&xml(&tx)[0], &xml(&tx)[2])
    );
    // Enter, a pause that saves, and more text: no blank paragraph is left over.
    let one = body(&format!("<a:p>{}</a:p>", run("", "A")));
    let pause = typed(&one, "A\n");
    assert_eq!(shown(&pause), ["0:A", "0:"]);
    assert_eq!(shown(&typed(&pause, "A\n")), ["0:A", "0:"]);
    assert_eq!(shown(&typed(&pause, "A\nb")), ["0:A", "0:b"]);
    // Blank lines taken back are gone, before and after more text is typed.
    let two = typed(&one, "A\n\n");
    assert_eq!(shown(&two), ["0:A", "0:", "0:"]);
    let back = typed(&two, "A\n");
    assert_eq!(shown(&back), ["0:A", "0:"]);
    assert_eq!(shown(&typed(&back, "A")), ["0:A"]);
    assert_eq!(shown(&typed(&back, "A\nb")), ["0:A", "0:b"]);
    assert_eq!(shown(&typed(&two, "A\nb")), ["0:A", "0:b"]);
    let above = typed(&one, "\n\nA");
    assert_eq!(shown(&typed(&above, "b\nA")), ["0:b", "0:A"]);
    // Notes that are emptied are empty.
    assert_eq!(shown(&typed(&tx, "")), ["0:"]);
}

#[test]
fn notes_without_a_paragraph_take_text() {
    assert_eq!(shown(&typed(&body(""), "a\nb")), ["0:a", "0:b"]);
}

/// Any short notes and any short text: the text is what the notes say then, and nothing the
/// pane does not show is doubled.
#[test]
fn the_notes_say_what_was_typed() {
    let text = |mut n: usize| {
        let mut s = String::new();
        while n > 0 {
            s.push(['a', 'b', '\n'][n % 3]);
            n /= 3;
        }
        s
    };
    let field = r#"<a:fld type="datetime1"><a:t>b</a:t></a:fld><a:x/>"#;
    for i in 0..81 {
        let paras = text(i).replace('a', &run("", "a")).replace('b', field);
        let paras: String = paras
            .split('\n')
            .map(|p| format!("<a:p>{p}</a:p>"))
            .collect();
        let tx = body(&paras);
        let hidden = |tx: &El| shown(tx).concat().matches('#').count();
        for k in 0..81 {
            let mut done = tx.clone();
            write_text(&mut done, &text(k));
            let want = with_blanks(&text(i), &text(k));
            let now = Notes::read(&done).text;
            assert_eq!(now, want, "{:?} {:?}", text(i), text(k));
            assert_eq!(now.trim(), text(k).trim(), "{:?}", text(i));
            assert!(hidden(&done) <= hidden(&tx), "{:?} {:?}", text(i), text(k));
        }
    }
}
