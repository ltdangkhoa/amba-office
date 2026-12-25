//! Markdown events (pulldown-cmark) → the WordprocessingML body of `word/document.xml`, plus
//! the numbering instances, pictures and hyperlinks the package must carry.

use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::{emphasis, numbers, rows, MarkdownOptions};
use crate::numfmt::Language;

/// Text width of the page (A4, 20 mm margins), twips.
pub(super) const TEXT_WIDTH_TW: u32 = 9638;
/// Indent per list level and per quote level, twips.
const LIST_STEP_TW: u32 = 425;
const QUOTE_STEP_TW: u32 = 340;
/// Hanging indent of a list label, twips.
const HANGING_TW: u32 = 300;
/// Spaces a tab stands for in code and plain text.
const TAB: &str = "    ";
/// Pictures are sized at 96 dpi and fitted inside this height, points.
const MAX_PICTURE_H_PT: f32 = 620.0;

/// Numbering instance id of every bullet list (abstract 0); ordered lists get their own.
pub(super) const BULLET_NUM: u32 = 1;

/// A picture the package stores as `word/media/<name>`.
pub(super) struct Media {
    pub rid: String,
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What [`convert`] produced.
pub(super) struct Body {
    /// The children of `w:body` before the section properties.
    pub xml: String,
    /// Ordered list instances: (numId, start, list level).
    pub ordered: Vec<(u32, u64, usize)>,
    pub media: Vec<Media>,
    /// External hyperlinks: (rId, target).
    pub links: Vec<(String, String)>,
}

/// The first relationship id free for pictures and hyperlinks (lower ids are the package's
/// own parts).
const FIRST_RID: u32 = 10;

struct Para {
    style: &'static str,
    runs: String,
    /// Opens with the label of the innermost list item (its first paragraph).
    labelled: bool,
    /// Its label is a number written as text.
    typed: bool,
    align: Option<&'static str>,
}

struct ListCtx {
    num: u32,
    ordered: bool,
    /// Opens on the line of a number that is text (`3.` in `15. 3. 2026`): no level of its own.
    inline: bool,
    /// The number of the last item, `None` behind one that is text.
    last: Option<u64>,
}

struct ItemCtx {
    labelled: bool,
    task: bool,
    /// Its number is written as text.
    typed: bool,
}

struct Cell {
    xml: String,
    chars: usize,
}

struct TableBuild {
    aligns: Vec<Alignment>,
    head: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    in_head: bool,
    /// The body outside the cell being written.
    outer: String,
    cell_chars: usize,
    col: usize,
}

struct Writer<'o> {
    opts: &'o MarkdownOptions,
    out: Body,
    para: Option<Para>,
    bold: u32,
    italic: u32,
    strike: u32,
    link: u32,
    quote: u32,
    lists: Vec<ListCtx>,
    items: Vec<ItemCtx>,
    table: Option<TableBuild>,
    code: Option<String>,
    html: Option<String>,
    image: Option<(String, String)>,
    next_rid: u32,
    next_num: u32,
    next_pic: u32,
    in_meta: bool,
    /// Text of the heading being written (its slug names a bookmark for `#slug` links).
    heading: Option<String>,
    slugs: super::slug::Slugs,
    next_bookmark: u32,
    /// Where the number just written as text ends in the source, until something follows it.
    typed: Option<usize>,
}

/// Converts `source` (Markdown, or plain text by the options) to body XML.
pub(super) fn convert(source: &str, opts: &MarkdownOptions) -> Body {
    let mut w = Writer {
        opts,
        out: Body {
            xml: String::with_capacity(source.len() * 3),
            ordered: Vec::new(),
            media: Vec::new(),
            links: Vec::new(),
        },
        para: None,
        bold: 0,
        italic: 0,
        strike: 0,
        link: 0,
        quote: 0,
        lists: Vec::new(),
        items: Vec::new(),
        table: None,
        code: None,
        html: None,
        image: None,
        next_rid: FIRST_RID,
        next_num: BULLET_NUM + 1,
        next_pic: 1,
        in_meta: false,
        heading: None,
        slugs: super::slug::Slugs::default(),
        next_bookmark: 1,
        typed: None,
    };
    if opts.plain_text {
        w.plain(source);
    } else {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
        // Where the last cell the parser gave ends.
        let mut cell_end = 0;
        let mut signs = emphasis::Signs::default();
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            match event {
                Event::End(TagEnd::TableCell) => cell_end = range.end,
                Event::End(TagEnd::TableRow) => {
                    let rest = source.get(cell_end..range.end).unwrap_or("");
                    w.extra_cells(rest, options);
                }
                _ => {}
            }
            let line = matches!(event, Event::Rule);
            let event = signs.read(source, event, &range);
            w.behind_number(source, &event, range.start);
            let item = matches!(event, Event::Start(Tag::Item));
            if line {
                w.flush();
            }
            w.event(event);
            if line {
                w.flush();
            }
            if item {
                w.number(source, range.start);
            }
        }
        w.flush();
    }
    w.out
}

/// XML text: `&`, `<`, `>` and `"` escaped, characters XML 1.0 cannot hold dropped.
pub(super) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(' '),
            c => o.extend(crate::xml_chars::held(c)),
        }
    }
    o
}

fn text_run(rpr: &str, text: &str) -> String {
    let rpr = if rpr.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{rpr}</w:rPr>")
    };
    format!(
        "<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        esc(text)
    )
}

const BREAK: &str = "<w:r><w:br/></w:r>";

/// Lines as runs separated by line breaks (tabs as spaces).
fn line_runs(rpr: &str, text: &str) -> String {
    let mut runs = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            runs.push_str(BREAK);
        }
        let line = line.trim_end_matches('\r').replace('\t', TAB);
        if !line.is_empty() {
            runs.push_str(&text_run(rpr, &line));
        }
    }
    runs
}

fn is_remote(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    ["http:", "https:", "ftp:", "data:", "file:", "//"]
        .iter()
        .any(|p| lower.starts_with(p))
}

fn is_external_link(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// Pixel size of a PNG or JPEG.
fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return (w > 0 && h > 0).then_some((w, h));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        use image::ImageDecoder;
        let dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        let (w, h) = dec.dimensions();
        return (w > 0 && h > 0).then_some((w, h));
    }
    None
}

impl Writer<'_> {
    fn vi(&self) -> bool {
        self.opts.locale.language() == Language::ViVn
    }

    fn rid(&mut self) -> String {
        let id = format!("rId{}", self.next_rid);
        self.next_rid += 1;
        id
    }

    /// Left indent of the current context (quotes and list levels), twips.
    fn indent(&self) -> u32 {
        self.quote * QUOTE_STEP_TW + self.depth() as u32 * LIST_STEP_TW
    }

    /// The list levels of the current context.
    fn depth(&self) -> usize {
        self.lists.iter().filter(|l| !l.inline).count()
    }

    /// Forgets the number written as text unless `event`, at `at`, still belongs to its line: a
    /// numbered list behind it, that list's first item, or the paragraph.
    fn behind_number(&mut self, source: &str, event: &Event<'_>, at: usize) {
        if matches!(event, Event::Start(Tag::List(Some(_)))) && self.bullet_of_date(source, at) {
            self.ensure();
            self.typed = Some(at);
            return;
        }
        let Some(end) = self.typed else { return };
        let goes_on = match event {
            Event::Start(Tag::List(Some(_))) => {
                source.get(end..at).is_some_and(|s| !s.contains('\n'))
            }
            Event::Start(Tag::Item | Tag::Paragraph) => true,
            _ => false,
        };
        if !goes_on {
            self.typed = None;
        }
    }

    /// Whether the numbered list at `at` is a date that a bullet begins with: `- 15. 3. 2026`.
    fn bullet_of_date(&self, source: &str, at: usize) -> bool {
        self.lists.last().is_some_and(|l| !l.ordered)
            && self.items.last().is_some_and(|i| !i.labelled)
            && numbers::mark(source, at).is_some_and(|m| m.number.is_none())
    }

    /// Holds the numbered item that begins at `at` to its own number: as text when the line is no
    /// item (a date), as the start of a new list when the list does not come to it by counting.
    fn number(&mut self, source: &str, at: usize) {
        let inline = self.typed.take().is_some();
        let level = self.depth().saturating_sub(1).min(8);
        let Some(list) = self.lists.last_mut().filter(|l| l.ordered) else {
            return;
        };
        let Some(mark) = numbers::mark(source, at) else {
            return;
        };
        let Some(n) = mark.number.filter(|_| !inline) else {
            list.last = None;
            if let Some(item) = self.items.last_mut() {
                item.typed = true;
            }
            self.push_runs(&text_run("", &format!("{} ", mark.text)));
            self.typed = Some(mark.end);
            return;
        };
        if !numbers::goes_on(list.last, n) {
            list.num = self.next_num;
            self.next_num += 1;
            self.out.ordered.push((list.num, n, level));
        }
        list.last = Some(n);
    }

    fn rpr(&self) -> String {
        let mut r = String::new();
        if self.link > 0 {
            r.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if self.bold > 0 || self.table.as_ref().is_some_and(|t| t.in_head) {
            r.push_str("<w:b/><w:bCs/>");
        }
        if self.italic > 0 {
            r.push_str("<w:i/><w:iCs/>");
        }
        if self.strike > 0 {
            r.push_str("<w:strike/>");
        }
        r
    }

    fn default_style(&self) -> &'static str {
        if self.table.is_some() {
            "TableText"
        } else if !self.lists.is_empty() {
            "ListParagraph"
        } else if self.quote > 0 {
            "Quote"
        } else {
            "Normal"
        }
    }

    fn open(&mut self, style: &'static str) {
        self.flush();
        let labelled = match self.items.last_mut() {
            Some(item) if !item.labelled && self.table.is_none() => {
                item.labelled = true;
                true
            }
            _ => false,
        };
        let typed = self.items.last().is_some_and(|i| i.typed);
        let align = self.table.as_ref().and_then(|t| match t.aligns.get(t.col) {
            Some(Alignment::Center) => Some("center"),
            Some(Alignment::Right) => Some("right"),
            _ => None,
        });
        self.para = Some(Para {
            style,
            runs: String::new(),
            labelled,
            typed,
            align,
        });
    }

    fn ensure(&mut self) -> &mut Para {
        if self.para.is_none() {
            let style = self.default_style();
            self.open(style);
        }
        self.para.as_mut().expect("opened above")
    }

    fn push_runs(&mut self, runs: &str) {
        self.ensure().runs.push_str(runs);
    }

    fn text(&mut self, text: &str) {
        if let Some(h) = self.heading.as_mut() {
            h.push_str(text);
        }
        if let Some(t) = self.table.as_mut() {
            t.cell_chars += text.chars().count();
        }
        let run = text_run(&self.rpr(), text);
        self.push_runs(&run);
    }

    /// Writes the open paragraph.
    fn flush(&mut self) {
        let Some(mut p) = self.para.take() else {
            return;
        };
        if let Some(h) = self.heading.take() {
            // A bookmark named by the heading's slug, the target of `[x](#slug)`.
            let name = esc(&self.slugs.next(&h));
            let id = self.next_bookmark;
            self.next_bookmark += 1;
            p.runs = format!(
                "<w:bookmarkStart w:id=\"{id}\" w:name=\"{name}\"/>{}<w:bookmarkEnd w:id=\"{id}\"/>",
                p.runs
            );
        }
        let mut ppr = format!("<w:pStyle w:val=\"{}\"/>", p.style);
        let in_table = self.table.is_some();
        let own_label = p.typed || self.items.last().is_some_and(|i| i.task);
        if !in_table && !self.lists.is_empty() {
            let left = self.indent();
            if p.labelled && !own_label {
                let lvl = self.depth().saturating_sub(1).min(8);
                let list = self.lists.iter().rfind(|l| !l.inline);
                let num = list.map_or(BULLET_NUM, |l| l.num);
                ppr.push_str(&format!(
                    "<w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{num}\"/></w:numPr>\
                     <w:ind w:left=\"{left}\" w:hanging=\"{HANGING_TW}\"/>"
                ));
            } else if p.labelled {
                ppr.push_str(&format!(
                    "<w:ind w:left=\"{left}\" w:hanging=\"{HANGING_TW}\"/>"
                ));
            } else {
                ppr.push_str(&format!("<w:ind w:left=\"{left}\"/>"));
            }
        } else if !in_table && (self.quote > 1 || (self.quote > 0 && p.style != "Quote")) {
            ppr.push_str(&format!("<w:ind w:left=\"{}\"/>", self.indent()));
        }
        if let Some(jc) = p.align {
            ppr.push_str(&format!("<w:jc w:val=\"{jc}\"/>"));
        }
        // Inside a table cell `out.xml` holds the cell's content (see `Tag::TableCell`).
        let xml = format!("<w:p><w:pPr>{ppr}</w:pPr>{}</w:p>", p.runs);
        self.out.xml.push_str(&xml);
    }

    fn event(&mut self, event: Event<'_>) {
        if self.in_meta {
            if let Event::End(TagEnd::MetadataBlock(_)) = event {
                self.in_meta = false;
            }
            return;
        }
        if let Some(code) = self.code.as_mut() {
            match event {
                Event::Text(t) => code.push_str(&t),
                Event::End(TagEnd::CodeBlock) => self.end_code(),
                _ => {}
            }
            return;
        }
        if let Some((_, alt)) = self.image.as_mut() {
            match event {
                Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                Event::End(TagEnd::Image) => self.end_image(),
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => {
                if let Some(h) = self.html.as_mut() {
                    h.push_str(&t);
                } else {
                    self.text(&t);
                }
            }
            Event::Code(t) => {
                if let Some(h) = self.heading.as_mut() {
                    h.push_str(&t);
                }
                if let Some(t2) = self.table.as_mut() {
                    t2.cell_chars += t.chars().count();
                }
                let mut rpr = String::from("<w:rStyle w:val=\"InlineCode\"/>");
                if self.bold > 0 || self.table.as_ref().is_some_and(|t| t.in_head) {
                    rpr.push_str("<w:b/>");
                }
                if self.link > 0 {
                    rpr.push_str("<w:color w:val=\"1D4ED8\"/><w:u w:val=\"single\"/>");
                }
                let run = text_run(&rpr, &t);
                self.push_runs(&run);
            }
            Event::Html(t) => match self.html.as_mut() {
                Some(h) => h.push_str(&t),
                None => self.inline_html(&t),
            },
            Event::InlineHtml(t) => self.inline_html(&t),
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.push_runs(BREAK),
            Event::Rule => {
                self.open("Rule");
                self.flush();
            }
            Event::TaskListMarker(checked) => {
                if let Some(item) = self.items.last_mut() {
                    item.task = true;
                }
                // Ballot box glyphs (U+2610/2611) are in no bundled face; Liberation Sans has these.
                let mark = if checked { "\u{25A0} " } else { "\u{25A1} " };
                let run = text_run("<w:rStyle w:val=\"TaskBox\"/>", mark);
                self.push_runs(&run);
            }
            Event::FootnoteReference(t) | Event::InlineMath(t) | Event::DisplayMath(t) => {
                self.text(&t)
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            // The text behind a number that is text stands on its line.
            Tag::Paragraph if self.typed.take().is_some() => {}
            Tag::Paragraph => {
                let style = self.default_style();
                self.open(style);
            }
            Tag::Heading { level, .. } => {
                let style = match level {
                    HeadingLevel::H1 => "Heading1",
                    HeadingLevel::H2 => "Heading2",
                    HeadingLevel::H3 => "Heading3",
                    HeadingLevel::H4 => "Heading4",
                    HeadingLevel::H5 => "Heading5",
                    HeadingLevel::H6 => "Heading6",
                };
                self.open(style);
                self.heading = Some(String::new());
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.code = Some(String::new());
            }
            Tag::HtmlBlock => {
                self.flush();
                self.html = Some(String::new());
            }
            Tag::List(start) => {
                let inline = self.typed.is_some();
                if !inline {
                    self.flush();
                }
                let num = match start {
                    Some(start) => {
                        let id = self.next_num;
                        self.next_num += 1;
                        self.out.ordered.push((id, start, self.depth().min(8)));
                        id
                    }
                    None => BULLET_NUM,
                };
                self.lists.push(ListCtx {
                    num,
                    ordered: start.is_some(),
                    inline,
                    last: start.map(|n| n.wrapping_sub(1)),
                });
            }
            Tag::Item => {
                let inline = self.typed.is_some();
                if !inline {
                    self.flush();
                }
                self.items.push(ItemCtx {
                    labelled: inline,
                    task: false,
                    typed: inline,
                });
            }
            Tag::Table(aligns) => {
                self.flush();
                let outer = std::mem::take(&mut self.out.xml);
                self.table = Some(TableBuild {
                    aligns,
                    head: Vec::new(),
                    rows: Vec::new(),
                    in_head: false,
                    outer,
                    cell_chars: 0,
                    col: 0,
                });
            }
            Tag::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.in_head = true;
                    t.col = 0;
                }
            }
            Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.rows.push(Vec::new());
                    t.col = 0;
                }
            }
            Tag::TableCell => {
                self.flush();
                if let Some(t) = self.table.as_mut() {
                    t.cell_chars = 0;
                }
                self.out.xml.clear();
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => {
                self.link += 1;
                if is_external_link(&dest_url) {
                    let rid = self.rid();
                    self.out.links.push((rid.clone(), dest_url.to_string()));
                    self.push_runs(&format!("<w:hyperlink r:id=\"{rid}\">"));
                } else if let Some(anchor) = dest_url.strip_prefix('#').filter(|a| !a.is_empty()) {
                    let anchor = esc(anchor);
                    self.push_runs(&format!("<w:hyperlink w:anchor=\"{anchor}\">"));
                } else {
                    self.push_runs("<w:hyperlink>");
                }
            }
            Tag::Image { dest_url, .. } => {
                self.image = Some((dest_url.to_string(), String::new()));
            }
            Tag::MetadataBlock(_) => self.in_meta = true,
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition => self.flush(),
            Tag::Superscript | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) => self.flush(),
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::HtmlBlock => {
                let html = self.html.take().unwrap_or_default();
                let text = strip_tags(&html);
                if !text.trim().is_empty() {
                    let style = self.default_style();
                    self.open(style);
                    let runs = line_runs(&self.rpr(), text.trim_matches('\n'));
                    self.push_runs(&runs);
                    self.flush();
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                self.items.pop();
            }
            TagEnd::TableCell => {
                self.flush();
                let xml = std::mem::take(&mut self.out.xml);
                if let Some(t) = self.table.as_mut() {
                    let cell = Cell {
                        xml,
                        chars: t.cell_chars,
                    };
                    if t.in_head {
                        t.head.push(cell);
                    } else if let Some(row) = t.rows.last_mut() {
                        row.push(cell);
                    }
                    t.col += 1;
                }
            }
            TagEnd::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.in_head = false;
                }
            }
            TagEnd::Table => {
                self.flush();
                if let Some(t) = self.table.take() {
                    self.out.xml = t.outer.clone();
                    let xml = table_xml(&t);
                    self.out.xml.push_str(&xml);
                }
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => {
                self.link = self.link.saturating_sub(1);
                self.push_runs("</w:hyperlink>");
            }
            _ => {}
        }
    }

    /// Adds the cells of the row that stand beyond the header's columns (`rest` of its source).
    fn extra_cells(&mut self, rest: &str, options: Options) {
        let have = self
            .table
            .as_ref()
            .and_then(|t| t.rows.last())
            .map_or(0, |row| row.len());
        for cell in rows::extra_cells(rest, have) {
            for event in rows::cell_events(&cell, options) {
                self.event(event);
            }
        }
    }

    fn end_code(&mut self) {
        let code = self.code.take().unwrap_or_default();
        let code = code.strip_suffix('\n').unwrap_or(&code);
        self.open("Code");
        let runs = line_runs("", code);
        self.push_runs(&runs);
        // A code block inside a list item or quote keeps the item's indent.
        if let Some(p) = self.para.as_mut() {
            p.labelled = false;
        }
        self.flush();
    }

    fn inline_html(&mut self, html: &str) {
        let t = html.trim();
        if t.starts_with("<!--") {
            return;
        }
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("<br") {
            self.push_runs(BREAK);
            return;
        }
        let text = strip_tags(html);
        if !text.is_empty() {
            self.text(&text.replace('\n', " "));
        }
    }

    fn end_image(&mut self) {
        let Some((url, alt)) = self.image.take() else {
            return;
        };
        let bytes = if is_remote(&url) {
            None
        } else {
            self.opts.images.as_ref().and_then(|load| load(url.trim()))
        };
        let picture = bytes.and_then(|b| picture_size(&b).map(|size| (b, size)));
        let Some((bytes, (px_w, px_h))) = picture else {
            let shown = if alt.trim().is_empty() {
                url.rsplit('/').next().unwrap_or(&url).to_string()
            } else {
                alt.trim().to_string()
            };
            let label = if self.vi() { "Hình" } else { "Image" };
            let run = text_run(
                "<w:rStyle w:val=\"ImagePlaceholder\"/>",
                &format!("[{label}: {shown}]"),
            );
            self.push_runs(&run);
            return;
        };
        let max_w = (TEXT_WIDTH_TW.saturating_sub(self.indent()) as f32) / 20.0;
        let (mut w, mut h) = (px_w as f32 * 0.75, px_h as f32 * 0.75);
        let scale = (max_w / w).min(MAX_PICTURE_H_PT / h).min(1.0);
        w *= scale;
        h *= scale;
        let (cx, cy) = ((w * 12700.0).round() as u64, (h * 12700.0).round() as u64);
        let n = self.next_pic;
        self.next_pic += 1;
        let ext = if bytes.starts_with(b"\x89PNG") {
            "png"
        } else {
            "jpeg"
        };
        let rid = self.rid();
        let name = format!("image{n}.{ext}");
        self.out.media.push(Media {
            rid: rid.clone(),
            name: name.clone(),
            bytes,
        });
        let descr = esc(&alt);
        let run = format!(
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
             <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{descr}\"/>\
             <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
             <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"{name}\" descr=\"{descr}\"/><pic:cNvPicPr/></pic:nvPicPr>\
             <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
             <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
             </a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
        );
        self.push_runs(&run);
    }

    /// Plain text: blank lines separate paragraphs, every other line is kept as written.
    fn plain(&mut self, source: &str) {
        let source = source.strip_prefix('\u{FEFF}').unwrap_or(source);
        let mut block: Vec<&str> = Vec::new();
        let lines: Vec<&str> = source.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            let line = line.trim_end_matches('\r');
            let blank = line.trim().is_empty();
            if !blank {
                block.push(line);
            }
            if (blank || i + 1 == lines.len()) && !block.is_empty() {
                self.open("Normal");
                let runs = line_runs("", &block.join("\n"));
                self.push_runs(&runs);
                self.flush();
                block.clear();
            }
        }
    }
}

/// Text of an HTML fragment: tags removed, `<br>` as a newline, the common entities decoded.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt..];
        if after.starts_with("<!--") {
            rest = after.find("-->").map(|e| &after[e + 3..]).unwrap_or("");
            continue;
        }
        match after.find('>') {
            Some(gt) => {
                let tag = after[1..gt].trim().to_ascii_lowercase();
                if tag.starts_with("br") || tag.starts_with("/p") || tag.starts_with("/div") {
                    out.push('\n');
                }
                rest = &after[gt + 1..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.replace("&nbsp;", "\u{a0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The finished table: borders, a repeated shaded header row, widths by content.
fn table_xml(t: &TableBuild) -> String {
    let cols = t
        .head
        .len()
        .max(t.rows.iter().map(|r| r.len()).max().unwrap_or(0))
        .max(1);
    let weight = |j: usize| -> f32 {
        let longest = std::iter::once(t.head.get(j))
            .chain(t.rows.iter().map(|r| r.get(j)))
            .flatten()
            .map(|c| c.chars)
            .max()
            .unwrap_or(0);
        longest.clamp(4, 40) as f32
    };
    let weights: Vec<f32> = (0..cols).map(weight).collect();
    let sum: f32 = weights.iter().sum();
    let mut widths: Vec<u32> = weights
        .iter()
        .map(|w| ((w / sum) * TEXT_WIDTH_TW as f32).floor() as u32)
        .collect();
    let used: u32 = widths.iter().sum();
    if let Some(last) = widths.last_mut() {
        *last += TEXT_WIDTH_TW.saturating_sub(used);
    }
    let border = |side: &str| {
        format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"CBD5E1\"/>")
    };
    let mut x = String::from("<w:tbl><w:tblPr><w:tblW w:w=\"");
    x.push_str(&TEXT_WIDTH_TW.to_string());
    x.push_str("\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/><w:tblBorders>");
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        x.push_str(&border(side));
    }
    x.push_str(
        "</w:tblBorders><w:tblCellMar><w:top w:w=\"45\" w:type=\"dxa\"/><w:left w:w=\"100\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"45\" w:type=\"dxa\"/><w:right w:w=\"100\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
    );
    for w in &widths {
        x.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
    }
    x.push_str("</w:tblGrid>");
    let filled: usize = t.rows.iter().map(|r| cols - r.len()).sum();
    let square = filled <= rows::MAX_FILLED;
    let row = |x: &mut String, cells: &[Cell], head: bool| {
        x.push_str("<w:tr>");
        if head {
            x.push_str("<w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>");
        }
        let shown = if head || square { cols } else { cells.len() };
        for (j, w) in widths.iter().enumerate().take(shown) {
            x.push_str(&format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>"
            ));
            if head {
                x.push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/>");
            }
            x.push_str("</w:tcPr>");
            match cells.get(j).filter(|c| !c.xml.is_empty()) {
                Some(c) => x.push_str(&c.xml),
                None => x.push_str("<w:p><w:pPr><w:pStyle w:val=\"TableText\"/></w:pPr></w:p>"),
            }
            x.push_str("</w:tc>");
        }
        x.push_str("</w:tr>");
    };
    if !t.head.is_empty() {
        row(&mut x, &t.head, true);
    }
    for r in &t.rows {
        row(&mut x, r, false);
    }
    x.push_str("</w:tbl>");
    // An empty paragraph after a table keeps two tables in a row apart (as Word does).
    x.push_str("<w:p><w:pPr><w:pStyle w:val=\"TableAfter\"/></w:pPr></w:p>");
    x
}
