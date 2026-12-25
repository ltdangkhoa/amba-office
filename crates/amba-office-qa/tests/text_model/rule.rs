//! The keys and the double click at every place of every document, against a rule that does not
//! come from the caret model ([`crate::grid`], [`crate::stops`]). The model writes the links and the
//! answers for the page's tests, so those cannot show that the model itself is wrong.
//!
//! What was decided is tested as decided: ⌥→ stops at the end of a word, and
//! ↓ on the last line of a text goes to its end (↑ on the first to its start).

use std::cell::Cell;
use std::sync::OnceLock;

use amba_office::docx::test_support::{mini, with_parts};
use amba_office::text::FontLibrary;
use amba_office_session::{Limits, Ports, Session};
use amba_office_view::{Dir, NoAnswer, Place, Story, To};

use crate::docs::{all, lay_out, para, plain, row, run, table, Laid, Shown};
use crate::follow::Pos;
use crate::grid::{Grid, Text, Want, COLUMNS, COLUMNS_AGAIN, WIDER};
use crate::stops::{Kind, Stops};
use crate::{area_of, over_all, Found};

/// So many places of a document are asked about at least; of a long one not each.
const PLACES: usize = 3_000;

/// At so many places the answer is not the one the rule wants, and stays so by decision. They are
/// known by what they are, in any document; anything else that is wrong fails at once.
const OPEN: [(&str, usize); 3] = [(COLUMNS, 28), (COLUMNS_AGAIN, 0), (WIDER, 16)];

const PROSE: &str = "Doanh thu thuần tăng so với năm trước nhờ mở rộng thị trường. ";

/// A line with the index of one of its places.
type Spot = (usize, usize);

struct Asked<'a> {
    doc: &'a Laid,
    grid: Grid<'a>,
}

impl<'a> Asked<'a> {
    fn new(doc: &'a Laid) -> Asked<'a> {
        let grid = Grid::new(doc);
        Asked { doc, grid }
    }

    fn spots(&self) -> Vec<Spot> {
        let lines = self.grid.lines.iter().enumerate();
        let places = lines.flat_map(|(i, r)| (0..r.is.places.len()).map(move |n| (i, n)));
        let places: Vec<Spot> = places.collect();
        let every = 1 + places.len() / PLACES;
        // The ends of a line are where most can go wrong.
        let is_end = |(i, n): &Spot| *n == 0 || n + 1 == self.grid.lines[*i].is.places.len();
        let asked = places.into_iter().enumerate();
        let asked = asked.filter(|(k, spot)| k % every == 0 || is_end(spot));
        asked.map(|(_, spot)| spot).collect()
    }

    fn place(&self, (i, index): Spot) -> Place {
        let r = &self.grid.lines[i];
        let line = To {
            page: r.page,
            piece: r.piece,
            line: r.line,
        };
        self.doc.place(Pos { line, index })
    }

    /// Where an answer stands; `None` when no line has it.
    fn spot(&self, p: Place) -> Option<Spot> {
        let i = *self.grid.index.get(&(p.page, p.piece, p.line))?;
        let r = &self.grid.lines[i];
        let n = r.is.places.iter().position(|q| q.offset == p.offset);
        n.filter(|_| r.of.paragraph == p.paragraph).map(|n| (i, n))
    }

    fn x(&self, (i, n): Spot) -> f32 {
        self.grid.lines[i].is.places[n].x
    }

    /// A place as a person finds it: page (from 1), paragraph and offset, x and baseline.
    fn say(&self, spot: Spot) -> String {
        let r = &self.grid.lines[spot.0];
        let own = r.of.paragraph;
        let story = amba_office::docx_layout::STORY_BASE;
        let paragraph = match own.checked_sub(story) {
            Some(n) => format!("{:?} n{n}", r.text),
            None => own.to_string(),
        };
        let skip = (r.is.start - r.of.lines[0].start) as usize;
        let text: String = r.of.text.chars().skip(skip).take(14).collect();
        format!(
            "p{} {paragraph}+{} (x {:.1} y {:.1} {text:?})",
            r.page + 1,
            r.is.places[spot.1].offset,
            self.x(spot),
            r.is.baseline
        )
    }

    fn say_answer(&self, answer: &Result<Place, NoAnswer>) -> String {
        match answer {
            Ok(p) => match self.spot(*p) {
                Some(spot) => self.say(spot),
                None => format!("{p:?}, which is on no line"),
            },
            Err(e) => format!("{e:?}"),
        }
    }

    fn say_all(&self, spots: &[Spot]) -> String {
        let spots: Vec<String> = spots.iter().map(|s| self.say(*s)).collect();
        spots.join(" or ")
    }
}

fn up_and_down(doc: &Laid, found: &mut Found) {
    let a = Asked::new(doc);
    let wants: Vec<[Want; 2]> = (0..a.grid.lines.len())
        .map(|i| [a.grid.want(i, false), a.grid.want(i, true)])
        .collect();
    for spot in a.spots() {
        let (i, _) = spot;
        let (x, from) = (a.x(spot), a.place(spot));
        let story = a.grid.lines[i].of.story;
        for (down, dir, key) in [(false, Dir::Back, "↑"), (true, Dir::Forward, "↓")] {
            let last = if down {
                a.grid.lines[i].is.places.len() - 1
            } else {
                0
            };
            let (lines, what) = match &wants[i][usize::from(down)] {
                Want::Open(why) => {
                    found.count(why, 1);
                    continue;
                }
                Want::Edge if matches!(story, Story::Header(_) | Story::Footer(_)) => {
                    found.count("out of a header or footer", 1);
                    continue;
                }
                Want::Edge => (Vec::new(), "the end of the text"),
                Want::Onward => (Vec::new(), "next to a table in a cell"),
                Want::Ways(ways) => (a.grid.at(ways, x), "to a line"),
                Want::Column { column, row } => {
                    let mut lines = a.grid.at(column, x);
                    if a.grid.is_askew(column, row, x) {
                        found.count("the cells do not stand in the grid's columns", 1);
                        lines.extend(a.grid.at(row, x));
                    }
                    (lines, "to a cell")
                }
            };
            found.count(what, 1);
            let answer = doc.model.step_line(from, dir, x, area_of(story));
            let to = answer.as_ref().ok().and_then(|p| a.spot(*p));
            if matches!(wants[i][usize::from(down)], Want::Onward) {
                let right = to.is_some_and(|to| match to.0 == i {
                    true => a.grid.is_last(i, down) && to.1 == last,
                    false => a.grid.is_onward(i, to.0, down),
                });
                found.check(right, || {
                    let (at, to) = (a.say(spot), a.say_answer(&answer));
                    format!("{at} {key} goes to {to}, the rule wants a line that way, not in another cell of the row")
                });
                continue;
            }
            let wanted: Vec<Spot> = match lines.is_empty() {
                true => vec![(i, last)],
                false => lines.iter().map(|l| (*l, nearest(&a, *l, x))).collect(),
            };
            let right = to.is_some_and(|to| {
                let same = |w: &Spot| {
                    let gap = |s: Spot| (a.x(s) - x).abs();
                    let near = !lines.is_empty() && gap(to) <= gap(*w) + 0.05;
                    w.0 == to.0 && (w.1 == to.1 || near)
                };
                wanted.iter().any(same)
            });
            let open = to.filter(|_| !right);
            if let Some(why) = open.and_then(|to| a.grid.open(i, to.0, x)) {
                found.count(why, 1);
                continue;
            }
            found.check(right, || {
                let (at, to) = (a.say(spot), a.say_answer(&answer));
                let wanted = a.say_all(&wanted);
                format!("{at} {key} goes to {to}, the rule wants {wanted}")
            });
        }
    }
}

fn nearest(a: &Asked, line: usize, x: f32) -> usize {
    let places = a.grid.lines[line].is.places.iter().enumerate();
    let near = places.min_by(|p, q| (p.1.x - x).abs().total_cmp(&(q.1.x - x).abs()));
    near.map_or(0, |p| p.0)
}

/// The stops of each text of a document.
fn every_text(a: &Asked) -> Vec<(Text, Stops)> {
    let texts = a.grid.texts.keys();
    texts.map(|t| (*t, Stops::new(&a.grid, *t))).collect()
}

/// The stops of the text `spot` is in and which one it is; `None` in a header row drawn again.
fn stop_of<'s>(a: &Asked, texts: &'s [(Text, Stops)], spot: Spot) -> Option<(&'s Stops, usize)> {
    let r = &a.grid.lines[spot.0];
    let own = texts.iter().find(|t| t.0 == r.text)?;
    Some((&own.1, own.1.of.get(&spot.0)?.start + spot.1))
}

/// A stop as a place of the lines.
fn spot_of(a: &Asked, stops: &Stops, s: usize) -> Spot {
    let own = &stops.all[s];
    let line = own.lines[own.lines.len() - 1];
    let places = &a.grid.lines[line].is.places;
    let n = places.iter().position(|p| p.offset == own.offset);
    (line, n.unwrap_or(0))
}

fn left_and_right(doc: &Laid, found: &mut Found) {
    let a = Asked::new(doc);
    let texts = every_text(&a);
    for spot in a.spots() {
        let Some((stops, s)) = stop_of(&a, &texts, spot) else {
            found.count("in a header row that is drawn again", 1);
            continue;
        };
        found.count("places", 1);
        let (from, places) = (a.place(spot), a.grid.lines[spot.0].is.places.len());
        let m = &doc.model;
        for (forward, dir, keys) in [
            (false, Dir::Back, ["←", "⌥←", "Home"]),
            (true, Dir::Forward, ["→", "⌥→", "End"]),
        ] {
            let edge = if forward { places - 1 } else { 0 };
            let end = m.line_edge(from, dir);
            let to = end.as_ref().ok().and_then(|p| a.spot(*p));
            found.check(to == Some((spot.0, edge)), || {
                let (at, to) = (a.say(spot), a.say_answer(&end));
                let wanted = a.say((spot.0, edge));
                format!("{at} {} goes to {to}, the rule wants {wanted}", keys[2])
            });
            let by_word = stops.by_word(s, forward);
            for (answer, wanted, key) in [
                (
                    m.step_char(from, dir),
                    vec![stops.beside(s, forward)],
                    keys[0],
                ),
                (m.step_word(from, dir), by_word, keys[1]),
            ] {
                let to = answer.as_ref().ok().and_then(|p| a.spot(*p));
                // The stops of another text have other numbers.
                let to = to.filter(|to| a.grid.lines[to.0].text == a.grid.lines[spot.0].text);
                let to = to.and_then(|to| stop_of(&a, &texts, to));
                found.check(to.is_some_and(|to| wanted.contains(&to.1)), || {
                    let (at, to) = (a.say(spot), a.say_answer(&answer));
                    let wanted: Vec<Spot> = wanted.iter().map(|s| spot_of(&a, stops, *s)).collect();
                    let wanted = a.say_all(&wanted);
                    format!("{at} {key} goes to {to}, the rule wants {wanted}")
                });
            }
        }
    }
}

fn double_click(doc: &Laid, found: &mut Found) {
    let a = Asked::new(doc);
    let texts = every_text(&a);
    for spot in a.spots() {
        let r = &a.grid.lines[spot.0];
        // Past the end of a line it is the word before.
        if spot.1 + 1 == r.is.places.len() {
            continue;
        }
        let word = stop_of(&a, &texts, spot).and_then(|(stops, s)| Some((stops, stops.word(s)?)));
        let Some((stops, (first, ends))) = word else {
            continue;
        };
        found.count("places in words", 1);
        let answer = doc.model.word_and_space(a.place(spot));
        if r.of.lines.iter().any(|l| l.gaps) && answer.is_err() {
            found.count("letters without places", 1);
            continue;
        }
        let is = |p: Place, s: usize| {
            let s = &stops.all[s];
            (p.paragraph, p.offset) == (s.paragraph, s.offset)
        };
        let right = answer
            .as_ref()
            .is_ok_and(|w| is(w.from, first) && ends.iter().any(|e| is(w.to, *e)));
        found.check(right, || {
            let text = |to: u32| -> String {
                let start = r.of.lines[0].start;
                let from = stops.all[first].offset;
                let own = r.of.text.chars().skip(from.saturating_sub(start) as usize);
                own.take(to.saturating_sub(from) as usize).collect()
            };
            let wanted: Vec<String> = ends
                .iter()
                .map(|e| format!("{:?}", text(stops.all[*e].offset)))
                .collect();
            let (at, wanted) = (a.say(spot), wanted.join(" or "));
            let from = answer.as_ref().map(|w| w.from).map_err(|e| *e);
            let to = answer.as_ref().map(|w| w.to).map_err(|e| *e);
            let (from, to) = (a.say_answer(&from), a.say_answer(&to));
            format!("{at} a double click takes {from} to {to}, the rule wants {wanted}")
        });
    }
}

/// Notes of one kind, each with its text, for a document that refers to them by their numbers.
fn notes_part(kind: &str, texts: &[String]) -> String {
    let own = |(n, text): (usize, &String)| {
        let mark = format!("<w:r><w:{kind}Ref/></w:r>");
        let text = para("", &(mark + &run("", text)));
        format!("<w:{kind} w:id=\"{}\">{text}</w:{kind}>", n + 1)
    };
    let own: String = texts.iter().enumerate().map(own).collect();
    let line = |name: &str, id: i32| {
        format!("<w:{kind} w:type=\"{name}\" w:id=\"{id}\"><w:p><w:r><w:{name}/></w:r></w:p></w:{kind}>")
    };
    let lines = line("separator", -1) + &line("continuationSeparator", 0);
    let xml = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    format!("<w:{kind}s xmlns:w=\"{xml}\">{lines}{own}</w:{kind}s>")
}

/// Several footnotes, one of them longer than a page has room for, and two endnotes.
fn with_notes() -> Vec<u8> {
    let foot = [
        "một.".to_string(),
        PROSE.repeat(45),
        "ba.".into(),
        "bốn.".into(),
    ];
    let end = ["cuối một.".to_string(), "cuối hai.".into()];
    let mark = |kind: &str, n: usize| format!("<w:r><w:{kind}Reference w:id=\"{n}\"/></w:r>");
    let mut body = String::new();
    for n in 1..=foot.len() {
        body += &para("", &(run("", "Có chú thích") + &mark("footnote", n)));
        body += &plain(&PROSE.repeat(6));
    }
    for n in 1..=end.len() {
        body += &para("", &(run("", "Có chú thích cuối") + &mark("endnote", n)));
    }
    let kind = |kind: &str| {
        format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}s")
    };
    let content = |kind: &str| {
        format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}s+xml")
    };
    let (foot, end) = (notes_part("footnote", &foot), notes_part("endnote", &end));
    let (foot_kind, end_kind) = (kind("footnote"), kind("endnote"));
    let (foot_content, end_content) = (content("footnote"), content("endnote"));
    let foot: (&str, &str, &str, &str) = ("word/footnotes.xml", &foot, &foot_content, &foot_kind);
    let end: (&str, &str, &str, &str) = ("word/endnotes.xml", &end, &end_content, &end_kind);
    with_parts(&mini(&body), &[foot, end])
}

/// A header row over rows whose third cell alone goes on on the next page, with cells merged
/// downwards and across.
fn with_rows_over_pages() -> Vec<u8> {
    let header = [plain("Khoản mục"), plain("Kỳ này"), plain("Ghi chú")];
    let mut rows = row("<w:tblHeader/>", &header);
    let own = |n: usize, lines: usize| {
        [
            plain(&format!("Dòng {n}")),
            plain("1.234"),
            plain(&PROSE.repeat(lines)),
        ]
    };
    let merged = |kind: &str| format!("<w:tcPr><w:vMerge{kind}/>");
    for n in 0..40 {
        // The rows are of many heights, so that a page's end falls into one.
        rows += &row("", &own(n, 1 + n % 4));
        if n % 6 == 2 {
            let start = row("", &own(n, 1));
            rows += &start.replacen("<w:tcPr>", &merged(" w:val=\"restart\""), 1);
            let under = [plain(""), plain("Dưới"), plain(PROSE)];
            rows += &row("", &under).replacen("<w:tcPr>", &merged(""), 1);
        }
        if n % 6 == 4 {
            let wide = row("", &[plain("Hai cột"), plain("Một")]);
            let own = "<w:tcPr><w:tcW w:w=\"2400\"";
            let both = "<w:tcPr><w:gridSpan w:val=\"2\"/><w:tcW w:w=\"4800\"";
            assert!(wide.contains(own));
            rows += &wide.replacen(own, both, 1);
        }
    }
    let table = table(&rows, 3);
    mini(&[plain("Trước bảng"), table, plain("Sau bảng")].concat())
}

fn with_words() -> Vec<u8> {
    let tab = "<w:r><w:tab/></w:r>";
    let paragraphs = [
        plain("Trả 1.234 và 1,5 rồi 13.007.000 đồng, tức 15,5%. Hết 5. Sau"),
        plain(""),
        plain("Giữa"),
        plain(""),
        plain(""),
        para("", &[run("", "chữ"), tab.into(), run("", "sau")].concat()),
        para("", &[run("", "2.500"), tab.into(), run("", "x")].concat()),
        plain("Cuối"),
    ];
    mini(&paragraphs.concat())
}

/// Documents for the rule, whose kinds the others may lack.
fn own() -> &'static [Laid] {
    static OWN: OnceLock<Vec<Laid>> = OnceLock::new();
    OWN.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("amba-qa-text-rule-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let session = Session::new(Ports::new(FontLibrary::bundled()), Limits::default());
        let files = [
            ("rule-notes", with_notes()),
            ("rule-rows-over-pages", with_rows_over_pages()),
            ("rule-words", with_words()),
        ];
        let laid = files.into_iter().map(|(name, docx)| {
            let path = dir.join(format!("{name}.docx"));
            std::fs::write(&path, docx).unwrap();
            lay_out(&session, name.to_string(), path, Shown::Accepted)
        });
        let laid = laid.collect();
        let _ = std::fs::remove_dir_all(&dir);
        laid
    })
}

fn over_own(name: &str, check: impl Fn(&Laid, &mut Found)) {
    let mut wrong = Vec::new();
    for doc in own() {
        let mut found = Found::default();
        check(doc, &mut found);
        println!("{name} | {} | {:?}", doc.name, found.counts);
        let n = found.wrong.len();
        let first = found.wrong.iter().take(6);
        wrong.extend(first.map(|w| format!("{} ({n}): {w}", doc.name)));
    }
    assert!(wrong.is_empty(), "{name}\n{}", wrong.join("\n"));
}

#[test]
fn up_and_down_keep_the_column_of_the_table() {
    let open = OPEN.map(|(what, _)| (what, Cell::new(0)));
    let check = |doc: &Laid, found: &mut Found| {
        up_and_down(doc, found);
        for (what, sum) in &open {
            sum.set(sum.get() + found.counts.get(what).copied().unwrap_or(0));
        }
    };
    over_own("rule: up and down", check);
    over_all("rule: up and down", check);
    let open = open.map(|(what, sum)| (what, sum.get()));
    assert_eq!(
        open, OPEN,
        "places that are open by decision: more is a new fault, fewer a repair to write down here"
    );
}

#[test]
fn left_right_home_end_and_words_go_through_the_text() {
    over_own("rule: left and right", left_and_right);
    over_all("rule: left and right", left_and_right);
}

#[test]
fn a_double_click_takes_the_word_or_number() {
    over_own("rule: double click", double_click);
    over_all("rule: double click", double_click);
}

/// The rule has something to say: the documents have what it is about.
#[test]
fn the_documents_have_what_the_rule_is_about() {
    let (mut split, mut merged, mut again) = (0, 0, 0);
    let (mut footnotes, mut endnotes, mut empty, mut pictures) = (0, 0, 0, 0);
    for doc in all().iter().chain(own()) {
        let a = Asked::new(doc);
        let lines = &a.grid.lines;
        let pages = |c: &crate::grid::Cell| {
            let page = |i: Option<&usize>| i.map(|i| lines[*i].page);
            (page(c.lines.first()), page(c.lines.last()))
        };
        for c in &a.grid.cells {
            split += usize::from(pages(c).0 != pages(c).1);
            merged += usize::from(c.rows > 1);
        }
        let header = |r: &&crate::grid::Row| r.of.repeated && r.cell.is_some();
        again += lines.iter().filter(header).count();
        for (text, stops) in every_text(&a) {
            let notes = stops.all.iter().map(|s| s.paragraph);
            let mut notes: Vec<u32> = notes.collect();
            notes.dedup();
            let several = usize::from(notes.len() > 1);
            footnotes += several * usize::from(text == Text::Footnotes);
            endnotes += several * usize::from(text == Text::Endnotes);
            empty += stops.kinds().filter(|k| *k == Kind::Empty).count();
            pictures += stops.kinds().filter(|k| *k == Kind::Pictures).count();
        }
    }
    let all = [
        ("cells over pages", split),
        ("merged cells", merged),
        ("header rows drawn again", again),
        ("texts of several footnotes", footnotes),
        ("texts of several endnotes", endnotes),
        ("empty paragraphs", empty),
        ("paragraphs with only a picture", pictures),
    ];
    println!("rule: documents | {all:?}");
    let missing: Vec<&str> = all.iter().filter(|a| a.1 == 0).map(|a| a.0).collect();
    assert!(missing.is_empty(), "no document has {missing:?}");
}
