//! Previews an Office file the way a file browser would: format, page count, a thumbnail and
//! optionally a PDF, with timings.
//!
//! ```text
//! cargo run --release --example preview -- <file> [max_px] [--info] [--page N] [--display N] [--text N] [--sheets] [--grid S] [--pdf out.pdf] [--png out.png] [--system-fonts]
//! cargo run --release --example preview -- --bench [--switch | --drawings] [--system-fonts] [--save <dir>]
//! ```
//!
//! `--bench` needs no files: it builds a fixed synthetic set in memory (10-page docx, docx
//! with an embedded thumbnail, 30-slide pptx, 5 MB xlsx, 300-page docx, 300-slide pptx, and
//! 100 MB docx and xlsx files) and prints a table of cold timings (a new `Document` per
//! measurement, median of 3 runs) with each call's peak heap, counted by a wrapper around the
//! system allocator.
//! `--info` prints the file's properties ([`Document::info`]); `--page N` draws page `N`
//! (0-based) with [`Document::render_page`], and `--png` then writes that page.
//! `--display N` takes page `N` as a display list ([`Document::page_display`]), writes it to
//! `<file>.ambd` and prints its size and fonts; `--sheets` lists a workbook's visible sheets
//! with their printed page counts ([`Document::sheets`]). `--text N` prints page `N` as plain
//! text ([`Document::page_text`]). `--grid S` prints the layout of visible sheet `S`
//! ([`Document::sheet_layout`]) and its fonts, writes its first tile
//! ([`Document::sheet_tile`]) to `<file>.s<S>.ambt`, and lists its charts, pictures and
//! shapes ([`Document::sheet_drawings`]) with their timings.
//! `--system-fonts` adds the machine's fonts to the bundled ones (its load time is printed).
//! `--save <dir>` also writes the bench files there (about 220 MB), to open them elsewhere.
//! With `--switch`, `--save <file.xlsx>` writes the synthetic multi-sheet workbook instead.
//! The bench ends with a "switch sheets" table: tab switches on a five-sheet report, cold,
//! warm and after [`Document::prefetch_layouts`], and the time of `sheet_layout` itself;
//! `--bench --switch` prints that table only. `--bench --drawings` times
//! [`Document::sheet_drawings`] on a sheet of 11 charts, a picture and a text box (cold, kept,
//! and in a prefetch step); with `--save <file.xlsx>` it writes that workbook.

mod alloc;
mod drawings;
mod grid;
mod switch;
mod synth;

/// Counts heap bytes for the bench's peak-memory column (this example only).
#[global_allocator]
static HEAP: alloc::Counting = alloc::Counting;

use std::sync::Arc;
use std::time::{Duration, Instant};

use amba_office::preview::{bundled_fonts, Document, FontLibrary, Limits};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let fonts = if flag("--system-fonts") {
        let t = Instant::now();
        let mut lib = FontLibrary::bundled();
        let before = lib.len();
        lib.load_system_fonts();
        println!(
            "system fonts: {} faces loaded in {} (cold, once per process)",
            lib.len() - before,
            ms(t.elapsed())
        );
        Arc::new(lib)
    } else {
        bundled_fonts()
    };
    if flag("--bench") && flag("--drawings") {
        return drawings::bench(&fonts, value("--save").as_deref());
    }
    if flag("--bench") && flag("--switch") {
        return switch::bench(&fonts, value("--save").as_deref());
    }
    if flag("--bench") {
        return bench(&fonts, value("--save").as_deref());
    }
    let Some(path) = args.iter().find(|a| {
        !a.starts_with("--")
            && Some(*a) != value("--pdf").as_ref()
            && Some(*a) != value("--png").as_ref()
            && Some(*a) != value("--page").as_ref()
            && Some(*a) != value("--display").as_ref()
            && Some(*a) != value("--text").as_ref()
            && Some(*a) != value("--grid").as_ref()
    }) else {
        eprintln!("usage: preview <file> [max_px] [--info] [--page N] [--display N] [--text N] [--sheets] [--grid S] [--pdf out.pdf] [--png out.png] [--system-fonts] | --bench [--save DIR] | --bench --switch [--save report.xlsx] | --bench --drawings [--save drawings.xlsx]");
        std::process::exit(2);
    };
    let page: Option<usize> = match value("--page") {
        Some(n) => Some(n.parse()?),
        None => None,
    };
    let max_px: u32 = args
        .iter()
        .filter(|a| {
            *a != path
                && Some(*a) != value("--page").as_ref()
                && Some(*a) != value("--display").as_ref()
                && Some(*a) != value("--text").as_ref()
                && Some(*a) != value("--grid").as_ref()
        })
        .find_map(|a| a.parse().ok())
        .unwrap_or(256);
    let bytes = std::fs::read(path)?;
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str());
    let limits = Limits::default().with_timeout(Duration::from_secs(10));

    let t = Instant::now();
    let mut doc = Document::open_with_fonts(&bytes, name, &limits, fonts.clone())?;
    println!(
        "format:     {:?} ({} bytes), open {}",
        doc.format(),
        bytes.len(),
        ms(t.elapsed())
    );
    if flag("--info") {
        let t = Instant::now();
        let info = doc.info()?;
        println!("info:       in {}", ms(t.elapsed()));
        let show = |label: &str, v: &Option<String>| {
            if let Some(v) = v {
                println!("  {label:<17} {v}");
            }
        };
        show("title", &info.title);
        show("subject", &info.subject);
        show("author", &info.author);
        show("last modified by", &info.last_modified_by);
        show("created", &info.created);
        show("modified", &info.modified);
        show("application", &info.application);
        if let Some((w, h)) = info.page_size_pt {
            println!("  {:<17} {w:.1} x {h:.1} pt", "page size");
        }
        if let Some(n) = info.pages {
            let how = if info.pages_stored {
                "stored"
            } else {
                "counted"
            };
            println!("  {:<17} {n} ({how})", "pages");
        }
    }
    if flag("--sheets") {
        let t = Instant::now();
        let sheets = doc.sheets()?;
        println!("sheets:     {} in {}", sheets.len(), ms(t.elapsed()));
        for (i, s) in sheets.iter().enumerate() {
            let (w, h) = s.page_size;
            println!("  {i}: {} ({} pages, {w:.1} x {h:.1} pt)", s.name, s.pages);
        }
    }
    if let Some(s) = value("--grid") {
        grid::show(&mut doc, s.parse()?, path)?;
    }
    if let Some(n) = value("--text") {
        let n: usize = n.parse()?;
        let t = Instant::now();
        let text = doc.page_text(n)?;
        println!("text {n}:     {} chars in {}", text.len(), ms(t.elapsed()));
        println!("{text}");
    }
    if let Some(n) = value("--display") {
        let n: usize = n.parse()?;
        let t = Instant::now();
        let shown = doc.page_display(n)?;
        let out = format!("{path}.ambd");
        std::fs::write(&out, &shown.ambd)?;
        println!(
            "display {n}:  {:.1} x {:.1} pt, {} bytes in {} -> {out}",
            shown.width,
            shown.height,
            shown.ambd.len(),
            ms(t.elapsed())
        );
        for f in &shown.fonts {
            let bytes = doc.font_data(f).map_or(0, |d| d.len());
            let style = if f.italic { "italic" } else { "normal" };
            println!(
                "  font \"{}\" {} {style} ({bytes} bytes)",
                f.family, f.weight
            );
        }
    }
    let t = Instant::now();
    let thumb = match page {
        Some(n) => doc.render_page(n, max_px)?,
        None => doc.thumbnail(max_px)?,
    };
    let what = match page {
        Some(n) => format!("page {n}:"),
        None => "thumbnail:".to_string(),
    };
    println!(
        "{what:<11} {}x{} {:?} in {}",
        thumb.width,
        thumb.height,
        thumb.source,
        ms(t.elapsed())
    );
    let t = Instant::now();
    match doc.page_count() {
        Ok(n) => println!("pages:      {n} in {}", ms(t.elapsed())),
        Err(e) => println!("pages:      {e}"),
    }
    println!("simplified: {}", doc.simplified());
    if let Some(out) = value("--png") {
        std::fs::write(&out, thumb.to_png()?)?;
        println!("png:        {out}");
    }
    if let Some(out) = value("--pdf") {
        let t = Instant::now();
        let pdf = doc.to_pdf(None)?;
        std::fs::write(&out, &pdf)?;
        println!(
            "pdf:        {out} ({} bytes) in {}",
            pdf.len(),
            ms(t.elapsed())
        );
    }
    Ok(())
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

/// One measured operation: its median time and the most heap it held at once, above what was
/// live before it started (the caller's input bytes are not counted).
struct Measured {
    time: Duration,
    peak: usize,
}

/// Median of `runs` cold runs of `f` (1 or 3), with the largest peak of them.
fn measure(runs: usize, mut f: impl FnMut() -> Res<()>) -> Res<Measured> {
    let mut times = Vec::new();
    let mut peak = 0;
    for _ in 0..runs.max(1) {
        let base = alloc::reset_peak();
        let t = Instant::now();
        f()?;
        times.push(t.elapsed());
        peak = peak.max(alloc::peak().saturating_sub(base));
    }
    times.sort();
    Ok(Measured {
        time: times[times.len() / 2],
        peak,
    })
}

fn mb(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
}

/// A table cell: time and peak, or the error the call returned.
fn cell(m: &Result<Measured, Box<dyn std::error::Error>>) -> String {
    match m {
        Ok(m) => format!("{} / {}", ms(m.time), mb(m.peak)),
        Err(e) => format!("error: {e}"),
    }
}

/// One file of the bench set.
struct Case {
    name: &'static str,
    ext: &'static str,
    bytes: Vec<u8>,
    limits: Limits,
    /// Runs per measurement: 3 (median), 1 for the 100 MB files.
    runs: usize,
}

fn bench(fonts: &Arc<FontLibrary>, save: Option<&str>) -> Res<()> {
    let thumb_png = synth::png(512, 384);
    let case = |name, ext, bytes| Case {
        name,
        ext,
        bytes,
        limits: Limits::default(),
        runs: 3,
    };
    let big = |name, ext, bytes, limits| Case {
        name,
        ext,
        bytes,
        limits,
        runs: 1,
    };
    let xlsx_100 = synth::xlsx_streamed(100 << 20);
    let set = vec![
        case("docx-10", "docx", synth::docx(10, None)),
        case(
            "docx-10-embedded",
            "docx",
            synth::docx(10, Some(&thumb_png)),
        ),
        case("pptx-30", "pptx", synth::pptx(30)),
        case("xlsx-5mb", "xlsx", synth::xlsx(5 << 20)),
        case("docx-300", "docx", synth::docx(300, None)),
        case("pptx-300", "pptx", synth::pptx(300)),
        big(
            "docx-100mb-media",
            "docx",
            synth::docx_with_media(10, 100 << 20),
            Limits::default(),
        ),
        big(
            "docx-60mb-xml",
            "docx",
            synth::docx_of_xml(60 << 20),
            Limits::default(),
        ),
        big("xlsx-100mb", "xlsx", xlsx_100.clone(), Limits::default()),
        big("xlsx-100mb (page limits)", "xlsx", xlsx_100, Limits::page()),
    ];
    if let Some(dir) = save {
        std::fs::create_dir_all(dir)?;
        for c in &set {
            let name = c.name.split(' ').next().unwrap_or(c.name);
            std::fs::write(
                std::path::Path::new(dir).join(format!("{name}.{}", c.ext)),
                &c.bytes,
            )?;
        }
        println!("bench files written to {dir}\n");
    }
    println!(
        "| file | bytes | pages | open | info | thumbnail 256 | source | page_count | render_page(mid) 1024 | page_display(mid) | page_text(mid) | warm page_text / page_display | sheet_page_display first / next | sheet_tile first / next | sheet_find | to_pdf(0..10) |"
    );
    println!("|---|---:|---:|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    let mut progressive = Vec::new();
    for c in &set {
        let hint = format!("{}.{}", c.name, c.ext);
        let open_doc =
            || Document::open_with_fonts(&c.bytes, Some(&hint), &c.limits, fonts.clone());
        let open = measure(c.runs, || {
            open_doc()?;
            Ok(())
        });
        let info = measure(c.runs, || {
            open_doc()?.info()?;
            Ok(())
        });
        let mut source = String::from("-");
        let thumb = measure(c.runs, || {
            let mut d = open_doc()?;
            source = format!("{:?}", d.thumbnail(256)?.source);
            Ok(())
        });
        let mut pages = String::from("-");
        let count = measure(c.runs, || {
            let mut d = open_doc()?;
            pages = d.page_count()?.to_string();
            Ok(())
        });
        // The middle page: of the page count for documents and decks, of the printed pages
        // (as many as to_pdf writes) for workbooks.
        let mid = match open_doc().and_then(|mut d| {
            if d.format() == amba_office::preview::Format::Xlsx {
                printed_pages(&mut d)
            } else {
                d.page_count()
            }
        }) {
            Ok(n) => n / 2,
            Err(_) => 0,
        };
        let page = measure(c.runs, || {
            open_doc()?.render_page(mid, 1024)?;
            Ok(())
        });
        let display = measure(c.runs, || {
            open_doc()?.page_display(mid)?;
            Ok(())
        });
        let text = measure(c.runs, || {
            open_doc()?.page_text(mid)?;
            Ok(())
        });
        let warm = grid::bench_text_warm(c.runs, &open_doc, mid);
        let sheet = sheet_paging(c.runs, &open_doc, mid);
        let (tiles, find) = grid::bench_tiles(c.runs, &open_doc);
        if let Some(row) = grid::bench_progressive(c.runs, &open_doc) {
            progressive.push(format!("| {} | {row}", c.name));
        }
        let pdf = measure(c.runs, || {
            let mut d = open_doc()?;
            d.to_pdf(Some(0..10))?;
            Ok(())
        });
        println!(
            "| {} | {} | {pages} | {} | {} | {} | {source} | {} | {} (p{mid}) | {} | {} | {warm} | {sheet} | {tiles} | {find} | {} |",
            c.name,
            c.bytes.len(),
            cell(&open),
            cell(&info),
            cell(&thumb),
            cell(&count),
            cell(&page),
            cell(&display),
            cell(&text),
            cell(&pdf)
        );
    }
    println!(
        "\nEach cell: time / peak heap. Each column opens a new Document (cold layout); time is the \
         median of 3 runs (1 run for the 100 MB files). Peak heap is the most memory the call held \
         at once above what was live before it (the input bytes, held by the caller, are not \
         counted). thumbnail = open + thumbnail(256); info, page_count, render_page and to_pdf \
         also include open. render_page draws the middle page (pN, 0-based) at 1024 px: of a \
         workbook, the middle printed page of its first sheet. page_display is the same page as a \
         display list (open included). sheet_page_display (workbooks only): first = open + \
         sheet_page_display(0, mid), next = page mid + 1 on the same Document. page_text is \
         the same page as plain text (open included); warm = page_text(mid) and \
         page_display(mid) again on a Document that already drew that page (median of 3). sheet_tile (workbooks only): first = open + \
         a 100 x 20 tile of the first sheet (from its head), next = the next 100 rows on the same \
         Document; sheet_find = then, after sheet_complete, a case-insensitive find of \"item 99\" in that sheet (kept, no \
         re-read), with the cells found (+ when truncated at 10,000)."
    );
    println!(
        "\n| file | first tile (cold) / peak | sheet_layout (partial) | tile at row 20,000 | sheet_complete / peak | tile after complete |"
    );
    println!("|---|---:|---:|---:|---:|---:|");
    for row in &progressive {
        println!("{row}");
    }
    println!(
        "\nProgressive grid read (workbooks): first tile = open + a 100 x 20 tile of the first \
         sheet, served from its head; peak = heap of that call. sheet_layout (partial) = a cold \
         sheet_layout on a new Document (rows read in brackets). tile at row 20,000 = then a \
         tile there on that Document (the head grows, or the whole sheet is read past half of \
         it). sheet_complete = the whole read after the first tile, with its peak; tile after \
         complete = the next 100 rows."
    );
    switch::bench(fonts, None)
}

/// A workbook's `sheet_page_display(0, mid)` on a new Document (open included), then page
/// `mid + 1` (or `mid` again on a one-page sheet) on the same one: "first / next" medians,
/// or "-" for other formats.
fn sheet_paging(
    runs: usize,
    open_doc: &impl Fn() -> Result<Document, amba_office::preview::Error>,
    mid: usize,
) -> String {
    let (mut first, mut next) = (Vec::new(), Vec::new());
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let Ok(mut d) = open_doc() else {
            return "-".into();
        };
        if d.format() != amba_office::preview::Format::Xlsx {
            return "-".into();
        }
        if let Err(e) = d.sheet_page_display(0, mid) {
            return format!("error: {e}");
        }
        first.push(t.elapsed());
        let t = Instant::now();
        if d.sheet_page_display(0, mid + 1).is_err() && d.sheet_page_display(0, mid).is_err() {
            return "error: next page".into();
        }
        next.push(t.elapsed());
    }
    first.sort();
    next.sort();
    format!(
        "{} / {}",
        ms(first[first.len() / 2]),
        ms(next[next.len() / 2])
    )
}

/// The printed pages of a workbook's first visible sheet: the first index render_page refuses,
/// found by halving (each probe draws one page).
fn printed_pages(doc: &mut Document) -> Result<usize, amba_office::preview::Error> {
    use amba_office::preview::Error;
    let (mut lo, mut hi) = (0usize, 1usize);
    // Grow until a page is missing, then bisect: lo exists, hi does not.
    loop {
        match doc.render_page(hi, 8) {
            Ok(_) => {
                lo = hi;
                hi *= 2;
            }
            Err(Error::OutOfRange) => break,
            Err(e) => return Err(e),
        }
    }
    while hi - lo > 1 {
        let m = lo + (hi - lo) / 2;
        match doc.render_page(m, 8) {
            Ok(_) => lo = m,
            Err(Error::OutOfRange) => hi = m,
            Err(e) => return Err(e),
        }
    }
    Ok(lo + 1)
}
