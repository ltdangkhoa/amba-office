//! What the model answers for a few small documents, written down for the page viewer in the package
//! `vue`, whose tests look the same up in the same bytes
//! (`vue/src/text/cases.testkit.ts` says what the files have).
//!
//! They lie in `tests/fixtures` here, and once more in the engine's `tests/fixtures`, where the page
//! viewer's tests read them. `AMBA_WRITE_TEXT_LINKS=1 cargo test -p amba-office-qa --test text_model
//! the_shared_cases` writes both anew; without the engine's folder it writes only the ones here.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use amba_office::docx::test_support::{mini, mini_hf, with_parts};
use amba_office::text::FontLibrary;
use amba_office::verifier::package::Package;
use amba_office_session::{Limits, Ports, Session};
use amba_office_view::{
    Area, Dir, NoAnswer, Page, PageLinks, Piece, Place, Range, Rect, Side, Story,
};

use crate::docs::{boxed, lay_out, para, plain, row, run, table, Laid, Shown};
use crate::follow::Pos;
use crate::{area_of, engine_fixtures, own_fixtures};

const FOLDER: &str = "text_links";
const WRITE: &str = "AMBA_WRITE_TEXT_LINKS";
const PROSE: &str = "Doanh thu thuần tăng so với năm trước nhờ mở rộng thị trường. ";

fn in_a_band(story: Story) -> bool {
    matches!(story, Story::Header(_) | Story::Footer(_))
}

/// `docx` on a sheet of this size, twips. `columns` stands in its one section.
fn sheet(docx: &[u8], (w, h): (u32, u32), columns: &str) -> Vec<u8> {
    let mut package = Package::open(docx.to_vec()).unwrap();
    let name = "word/document.xml";
    let document = package.read_str(name).unwrap();
    let size = format!("w:w=\"{w}\" w:h=\"{h}\"");
    let small = document.replace("w:w=\"11906\" w:h=\"16838\"", &size);
    let end = "w:gutter=\"0\"/></w:sectPr></w:body>";
    assert!(small != document && small.contains(end));
    let own = format!("w:gutter=\"0\"/>{columns}</w:sectPr></w:body>");
    package.write(name, small.replace(end, &own).into_bytes());
    package.save().unwrap()
}

fn with_footnotes(docx: &[u8], texts: &[&str]) -> Vec<u8> {
    let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes";
    let content = "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml";
    let note = |(i, text): (usize, &&str)| {
        let note = para("", &format!("<w:r><w:footnoteRef/></w:r>{}", run("", text)));
        format!("<w:footnote w:id=\"{}\">{note}</w:footnote>", i + 1)
    };
    let notes: String = texts.iter().enumerate().map(note).collect();
    let xml = format!(
        r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>{notes}</w:footnotes>"#
    );
    with_parts(docx, &[("word/footnotes.xml", &xml, content, kind)])
}

/// The documents. Each is small: a case has every place of its document.
fn documents() -> Vec<(&'static str, Vec<u8>, Shown)> {
    let small = (5400, 5200);
    let brk = "<w:r><w:br w:type=\"page\"/></w:r>";
    let wrapped = [plain(&PROSE.repeat(8)), plain(""), plain("Hết, thật.")];

    let inner = table(&row("", &[plain("Trong 1"), plain("Trong 2")]), 2);
    let long: String = (0..9).map(|i| plain(&format!("dòng {i}"))).collect();
    let nested = [
        plain("Trước"),
        table(
            &[
                row("<w:tblHeader/>", &[plain("Mục"), plain("Kỳ này")]),
                row("", &[plain("Trái"), format!("{inner}{}", plain("dưới"))]),
                row("", &[long, plain("ngắn")]),
            ]
            .concat(),
            2,
        ),
        plain("Sau"),
    ];
    let bands = mini_hf(
        &[plain("Một"), para("", brk), plain("Hai")].concat(),
        &[plain("Đầu trang"), plain("dòng hai")].concat(),
        &plain("Chân trang"),
    );
    let note = "<w:r><w:footnoteReference w:id=\"1\"/></w:r>";
    let noted = [run("", "Có chú thích"), note.into(), run("", " ở đây.")].concat();
    let noted = with_footnotes(&mini(&para("", &noted)), &["Theo quy chế nội bộ, bản mới."]);
    // Two notes on the first page, none on the second, one on the third.
    let mark = |id| format!("<w:r><w:footnoteReference w:id=\"{id}\"/></w:r>");
    let notes = [
        para(
            "",
            &[run("", "Một"), mark(1), run("", " hai"), mark(2)].concat(),
        ),
        para("", &[brk, &run("", "Giữa"), brk].concat()),
        para("", &[run("", "Ba"), mark(3)].concat()),
    ];
    let notes = with_footnotes(&mini(&notes.concat()), &["Chú một.", "Chú hai.", "Chú ba."]);
    let framed = [
        para(
            "",
            &[boxed("wrapNone", "Chữ trong hộp"), run("", "Neo")].concat(),
        ),
        plain("Sau hộp"),
    ];
    let turned = [plain("Tên שלום 12 עולם sau"), plain("מילה ארוכה מאוד כאן")];
    // A letter and its point in two looks: the text drawn as one starts inside a letter.
    let unknown = [run("", "Tên ש"), run("<w:b/>", "\u{5B8}לום עולם sau")].concat();
    let unknown = [para("", &unknown), plain("Dưới")];
    let breaks = [run("", "a"), brk.into(), brk.into(), run("", "b")].concat();
    let columns = "<w:cols w:num=\"2\" w:space=\"400\"/>";
    let in_columns = [plain(&PROSE.repeat(4)), plain("Cuối")].concat();
    // `ß` is drawn as two letters.
    let capitals = [
        run("", "Straße "),
        run("<w:caps/>", "Straße mới"),
        run("<w:smallCaps/>", " và ß nhỏ"),
    ];
    let capitals = [para("", &capitals.concat()), plain("Straße")].concat();
    // One row over three pages, with a cell that ends on the first.
    let tall: String = (0..24).map(|i| plain(&format!("t{i}"))).collect();
    let tall = table(&row("", &[tall, plain("một")]), 2);
    let tall = [plain("Trên"), tall, plain("Dưới")].concat();
    // A box in a header row, which is drawn again on the next page with it.
    let head = para("", &[boxed("wrapNone", "Hộp"), run("", "Mục")].concat());
    let head = [head + &plain("") + &plain(""), plain("Kỳ")];
    let rows: String = (0..11)
        .map(|i| row("", &[plain(&format!("d{i}")), plain("x")]))
        .collect();
    let headed = table(&(row("<w:tblHeader/>", &head) + &rows), 2) + &plain("Hết");
    // A merged cell, and rows that the page's end cuts where only one cell goes on.
    let merge = |kind: &str, text: &str, beside: &str| {
        let first = format!("<w:tc><w:tcPr><w:tcW w:w=\"2400\" w:type=\"dxa\"/><w:vMerge{kind}/></w:tcPr>{text}</w:tc>");
        row("", &[plain(beside)]).replacen("<w:tc>", &format!("{first}<w:tc>"), 1)
    };
    let ten = |c: char| {
        (0..10)
            .map(|i| plain(&format!("{c}{i}")))
            .collect::<String>()
    };
    let cut = [
        merge(" w:val=\"restart\"", &plain("gộp"), "trên"),
        merge("", &plain(""), "dưới"),
        row("", &[plain("p"), ten('q')]),
        row("", &[ten('r'), plain("s")]),
        row("", &[plain("t"), plain("u")]),
    ];
    let cut = [plain("Trước"), table(&cut.concat(), 2), plain("Sau")].concat();
    let numbers = [
        "Thu 1.234.567,89 đồng, tăng 1,5.",
        "",
        "",
        "Quý 3/2026: 12.",
    ];
    let numbers: String = numbers.iter().map(|t| plain(t)).collect();
    let by = "w:author=\"Lan\" w:date=\"2026-11-01T09:00:00Z\"";
    let gone = "<w:r><w:delText xml:space=\"preserve\">một trăm </w:delText></w:r>";
    let changed = [
        run("", "Trả "),
        format!("<w:del w:id=\"1\" {by}>{gone}</w:del>"),
        format!("<w:ins w:id=\"2\" {by}>{}</w:ins>", run("", "hai trăm ")),
        run("", "đồng."),
    ];
    let changed = para("", &changed.concat()) + &plain("Hết");
    let accepted = |name, docx: &[u8], size, columns: &str| {
        (name, sheet(docx, size, columns), Shown::Accepted)
    };
    let wide = (8000, 5200);
    vec![
        accepted("wrapped", &mini(&wrapped.concat()), small, ""),
        accepted("nested-table", &mini(&nested.concat()), wide, ""),
        accepted("header-and-footer", &bands, small, ""),
        accepted("columns", &mini(&in_columns), (7600, 4600), columns),
        accepted("text-box", &mini(&framed.concat()), small, ""),
        accepted("footnote", &noted, small, ""),
        accepted("right-to-left", &mini(&turned.concat()), small, ""),
        accepted("unknown-text", &mini(&unknown.concat()), small, ""),
        accepted("page-breaks", &mini(&para("", &breaks)), small, ""),
        accepted("capitals", &mini(&capitals), small, ""),
        accepted("row-over-pages", &mini(&tall), wide, ""),
        accepted("box-in-header-row", &mini(&headed), wide, ""),
        accepted("notes-over-pages", &notes, small, ""),
        accepted("merged-and-cut", &mini(&cut), wide, ""),
        accepted("numbers", &mini(&numbers), small, ""),
        accepted("changes-accepted", &mini(&changed), small, ""),
        ("changes", sheet(&mini(&changed), small, ""), Shown::Changes),
    ]
}

/// A document has what it is here for.
fn check_kind(name: &str, doc: &Laid) {
    let links = || doc.links.iter().flat_map(|p| &p.pieces);
    let links = || links().flat_map(|p| &p.lines);
    let pieces = || doc.pages.iter().flat_map(|p| &p.pieces);
    let has = match name {
        "wrapped" => doc.pages.len() > 1 && pieces().any(|p| p.text.is_empty()),
        "nested-table" => doc.pages.len() > 1 && pieces().any(|p| p.repeated),
        "header-and-footer" => pieces().any(|p| in_a_band(p.story)),
        "columns" => pieces().any(|p| p.rect.x > 150.0),
        "text-box" => pieces().any(|p| matches!(p.story, Story::TextBox(_)) && p.clip.is_some()),
        "footnote" => pieces().any(|p| matches!(p.story, Story::Footnote(_))),
        "right-to-left" => links().filter(|l| !l.turned.is_empty()).count() > 1,
        "unknown-text" => links().any(|l| !l.unknown.is_empty()),
        "page-breaks" => doc.pages.len() == 3,
        "capitals" => {
            let styles = || doc.lines.iter().flat_map(|p| &p.styles);
            styles().any(|s| s.caps) && styles().any(|s| s.small_caps)
        }
        "row-over-pages" => {
            let on = |page: &&Page| page.pieces.iter().any(|p| p.cell.is_some());
            doc.pages.iter().filter(on).count() == 3
        }
        "box-in-header-row" => {
            let is_box = |p: &Piece| matches!(p.story, Story::TextBox(_));
            let on = |page: &&Page| page.pieces.iter().any(is_box);
            pieces().any(|p| p.repeated) && doc.pages.iter().filter(on).count() > 1
        }
        "notes-over-pages" => {
            let is_note = |p: &Piece| matches!(p.story, Story::Footnote(_));
            let on = doc
                .pages
                .iter()
                .map(|p| p.pieces.iter().filter(|p| is_note(p)).count());
            on.eq([2, 0, 1])
        }
        "merged-and-cut" => {
            let cut = |p: &Page| {
                let cells = p.pieces.iter().filter(|p| p.cell.is_some());
                let rows = cells.map(|p| p.cell.map(|c| c.x.to_bits()));
                p.pieces[0].cell.is_some()
                    && rows
                        .take(3)
                        .collect::<Vec<_>>()
                        .windows(2)
                        .all(|c| c[0] == c[1])
            };
            doc.laid.doc.tables[0].cells.iter().any(|c| c.v_merge == 1) && doc.pages.iter().any(cut)
        }
        "numbers" => pieces().any(|p| p.text.contains("1.234.567,89")),
        "changes" => pieces().any(|p| p.text.contains("một trăm hai trăm")),
        "changes-accepted" => pieces().any(|p| p.text.contains("Trả hai trăm")),
        _ => false,
    };
    let texts: Vec<_> = pieces().map(|p| &p.text).collect();
    let pages = doc.pages.len();
    assert!(
        has,
        "{name} does not have what it is to show: {pages} pages, {texts:?}"
    );
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn rect(r: &Rect) -> String {
    format!("[{},{},{},{}]", r.x, r.y, r.w, r.h)
}

/// The JSON of a document's answers.
struct Case<'a>(&'a Laid);

impl Case<'_> {
    fn at(&self, p: Place) -> String {
        let p = self.0.pos(p);
        let l = p.line;
        format!("[{},{},{},{}]", l.page, l.piece, l.line, p.index)
    }

    /// `ask`: the question a viewer puts where the place is unknown.
    fn said(&self, answer: Result<Place, NoAnswer>, ask: &str) -> String {
        match answer {
            Ok(p) => self.at(p),
            Err(NoAnswer::RightToLeft { .. }) => format!("\"{ask}\""),
            Err(NoAnswer::Nowhere) => "null".into(),
            Err(e) => panic!("{}: {e}", self.0.name),
        }
    }

    fn every_place(&self) -> Vec<Pos> {
        let lines = self.0.all_lines().into_iter();
        let places = lines.flat_map(|line| {
            let last = self.0.places(line).last();
            (0..=last).map(move |index| Pos { line, index })
        });
        places.collect()
    }

    fn place(&self, n: usize, at: Pos) -> String {
        let (doc, m) = (self.0, &self.0.model);
        let p = doc.place(at);
        let bar = m.caret(p).unwrap();
        let area = area_of(doc.story(at.line));
        let links = doc.line(at.line).1;
        // The own column, and one of those that matter on the line it goes to.
        let steps = |dir: Dir| {
            let ways = match dir {
                Dir::Back => &links.up,
                Dir::Forward => &links.down,
            };
            let mut goals = vec![40.0, 130.0, 220.0];
            for (x, _) in ways.iter().flat_map(|l| &l.more) {
                goals.extend([x.next_down(), *x]);
            }
            let goals = [bar.x, goals[n % goals.len()]].into_iter();
            list(goals.map(|x| {
                // In text with unknown places a viewer asks, though the model has the nearer end.
                match doc.up_down(at, dir == Dir::Back, x) {
                    Ok(_) => format!("[{x},{}]", self.said(m.step_line(p, dir, x, area), "step")),
                    Err(_) => format!("[{x},\"step\"]"),
                }
            }))
        };
        let side = match p.side {
            Side::Before => "before",
            Side::After => "after",
        };
        let mut out = format!(
            "{{\"at\":{},\"paragraph\":{},\"offset\":{},\"side\":\"{side}\",\"bar\":[{},{},{}]",
            self.at(p),
            p.paragraph,
            p.offset,
            bar.x,
            bar.y,
            bar.h
        );
        for (name, to) in [
            ("left", m.step_char(p, Dir::Back)),
            ("right", m.step_char(p, Dir::Forward)),
            ("wordLeft", m.step_word(p, Dir::Back)),
            ("wordRight", m.step_word(p, Dir::Forward)),
            ("home", m.line_edge(p, Dir::Back)),
            ("end", m.line_edge(p, Dir::Forward)),
        ] {
            let _ = write!(out, ",\"{name}\":{}", self.said(to, "step"));
        }
        let (up, down) = (steps(Dir::Back), steps(Dir::Forward));
        let _ = write!(out, ",\"up\":{up},\"down\":{down}");
        let found = m.place(p.paragraph, p.offset, p.side, p.page);
        let found = self.said(found, "step");
        if found != self.at(p) {
            let _ = write!(out, ",\"found\":{found}");
        }
        out + "}"
    }

    /// Clicks all over the pages, and beside each place of a line with text from right to left.
    fn clicks(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (n, page) in self.0.pages.iter().enumerate() {
            let width = self.0.laid.doc.pages[n].list.width;
            let grid = (0..8).flat_map(|i| (0..14).map(move |j| (i as f32, j as f32)));
            let grid = grid.map(|(i, j)| (i * width / 7.3, j * page.height / 13.7));
            let mut points: Vec<(f32, f32)> = grid.collect();
            let lines = page.pieces.iter().flat_map(|p| &p.lines);
            for l in lines.filter(|l| l.gaps) {
                let xs = l.places.iter().flat_map(|p| [p.x - 0.75, p.x + 0.75]);
                points.extend(xs.map(|x| (x, l.baseline - 1.0)));
            }
            let has_bands = page.pieces.iter().any(|p| in_a_band(p.story));
            for (x, y) in points {
                out.push(self.click(n as u32, x, y, Area::Text));
                if has_bands {
                    out.push(self.click(n as u32, x, y, Area::HeadersAndFooters));
                }
            }
        }
        out
    }

    fn click(&self, page: u32, x: f32, y: f32, area: Area) -> String {
        let m = &self.0.model;
        let band = match area {
            Area::HeadersAndFooters => ",\"band\":true",
            _ => "",
        };
        let hit = self.said(m.hit(page, x, y, area), "hit");
        let word = m.under(page, x, y, area);
        let word = match word.and_then(|p| m.word_and_space(p)) {
            Ok(w) if self.is_known(w) => format!("[{},{}]", self.at(w.from), self.at(w.to)),
            Err(NoAnswer::Nowhere) => "null".into(),
            _ => "\"step\"".into(),
        };
        format!("{{\"page\":{page},\"x\":{x},\"y\":{y}{band},\"hit\":{hit},\"word\":{word}}}")
    }

    /// Whether each letter of a word has a place. Else a viewer has to ask for the word.
    fn is_known(&self, word: Range) -> bool {
        let mut p = word.from;
        while p.offset < word.to.offset {
            let at = self.0.pos(p);
            let unknown = &self.0.line(at.line).1.unknown;
            if unknown.contains(&(at.index as u32)) {
                return false;
            }
            p = self.0.model.step_char(p, Dir::Forward).unwrap();
        }
        true
    }

    fn boxes(&self, places: &[Pos]) -> Vec<String> {
        let m = &self.0.model;
        let some = places.iter().step_by(1 + places.len() / 23);
        let some: Vec<Place> = some.map(|p| self.0.place(*p)).collect();
        let mut out = Vec::new();
        for (i, from) in some.iter().enumerate() {
            for to in [i + 1, i + 4, i + 11].iter().filter_map(|k| some.get(*k)) {
                let range = Range::new(*from, *to);
                let pages = 0..self.0.pages.len() as u32;
                let rects: Result<Vec<_>, _> = pages.map(|n| m.rects(range, n)).collect();
                // The ends are in two texts.
                let Ok(rects) = rects else { continue };
                let rects = list(rects.iter().map(|page| list(page.iter().map(rect))));
                let (from, to) = (self.at(*from), self.at(*to));
                out.push(format!("{{\"from\":{from},\"to\":{to},\"rects\":{rects}}}"));
            }
        }
        out
    }

    fn json(&self) -> String {
        let all = self.every_place();
        let places = all.iter().enumerate().map(|(n, p)| self.place(n, *p));
        let places: Vec<String> = places.collect();
        let (clicks, boxes) = (self.clicks(), self.boxes(&all));
        assert!(!clicks.is_empty() && !boxes.is_empty(), "{}", self.0.name);
        format!(
            "{{\"pages\":{},\n\"places\":[\n{}\n],\n\"clicks\":[\n{}\n],\n\"boxes\":[\n{}\n]}}\n",
            self.0.pages.len(),
            places.join(",\n"),
            clicks.join(",\n"),
            boxes.join(",\n")
        )
    }
}

/// The files of all cases by name. The number of the layout and the version of the file are other
/// ones in each run, so they are 1 and `v1` here.
fn files() -> BTreeMap<String, Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("amba-qa-text-links-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let session = Session::new(Ports::new(FontLibrary::bundled()), Limits::default());
    let mut out = BTreeMap::new();
    for (name, docx, shown) in documents() {
        let path = dir.join(format!("{name}.docx"));
        std::fs::write(&path, docx).unwrap();
        let doc = lay_out(&session, name.to_string(), path, shown);
        check_kind(name, &doc);
        for (n, (sent, links)) in doc.sent.iter().zip(&doc.links).enumerate() {
            let page = n as u32;
            let (_, head) = PageLinks::from_bytes(sent).unwrap();
            let body = links.body(page);
            let own = PageLinks::with_head(&body, page, head.generation, &head.file_version);
            assert!(own == sent[..head.len], "{name}: read and written again");
            let mut bytes = PageLinks::with_head(&body, page, 1, "v1");
            bytes.extend(&sent[head.len..]);
            out.insert(format!("{name}.{n}.bin"), bytes);
        }
        out.insert(format!("{name}.json"), Case(&doc).json().into_bytes());
    }
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[test]
fn the_shared_cases_are_what_the_model_says() {
    let files = files();
    let size: usize = files.values().map(Vec::len).sum();
    println!("{} files, {size} B", files.len());
    assert!(size < 1_000_000, "{size} B is too much for the repository");
    let own = own_fixtures().join(FOLDER);
    if std::env::var_os(WRITE).is_some() {
        let engine = engine_fixtures().map(|f| f.join(FOLDER));
        for folder in [Some(own), engine].into_iter().flatten() {
            write_anew(&folder, &files);
        }
        return;
    }
    let other = others(&own, &files);
    assert!(
        other.is_empty(),
        "these files in tests/fixtures/text_links are not what the layout and the caret model say \
         now: {other:?}. If that is meant, write them anew with {WRITE}=1 and run the tests of the \
         package vue, which read the same files in the engine's tests/fixtures/text_links."
    );
}

/// The names of the files in `folder`.
fn names(folder: &Path) -> Vec<String> {
    let kept = std::fs::read_dir(folder).into_iter().flatten();
    kept.map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// The names of `files` that `folder` lacks or has with other bytes, and of its files that are none
/// of them.
fn others(folder: &Path, files: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let is_other = |(name, bytes): &(&String, &Vec<u8>)| {
        let kept = std::fs::read(folder.join(name));
        kept.map_or(true, |kept| kept != **bytes)
    };
    let other = files.iter().filter(is_other).map(|f| f.0.clone());
    let gone = names(folder).into_iter().filter(|n| !files.contains_key(n));
    other.chain(gone).collect()
}

fn write_anew(folder: &Path, files: &BTreeMap<String, Vec<u8>>) {
    std::fs::create_dir_all(folder).unwrap();
    for name in names(folder) {
        if !files.contains_key(&name) {
            std::fs::remove_file(folder.join(name)).unwrap();
        }
    }
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
}

/// The page viewer's tests and the tests here read the same cases.
#[test]
fn the_engines_folder_has_the_same_files() {
    let own = own_fixtures();
    let Some(engine) = engine_fixtures() else {
        println!("the engine is a packed crate here, without its fixtures");
        return;
    };
    let read = |file: PathBuf| std::fs::read(&file).unwrap_or_else(|e| panic!("{file:?}: {e}"));
    let words = "words.json";
    assert!(
        read(own.join(words)) == read(engine.join(words)),
        "{words} in tests/fixtures and in the engine's tests/fixtures differ: make them the same"
    );
    let folder = own.join(FOLDER);
    let files = names(&folder).into_iter();
    let files: BTreeMap<_, _> = files.map(|n| (n.clone(), read(folder.join(n)))).collect();
    assert!(!files.is_empty());
    let other = others(&engine.join(FOLDER), &files);
    assert!(
        other.is_empty(),
        "these files differ from the ones in the engine's tests/fixtures/text_links: {other:?}. \
         Write both anew with {WRITE}=1."
    );
}
