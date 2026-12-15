//! Previews an Office file the way a file browser would: format, page count, a thumbnail and
//! optionally a PDF, with timings.
//!
//! ```text
//! cargo run --release --example preview -- <file> [max_px] [--pdf out.pdf] [--png out.png] [--system-fonts]
//! cargo run --release --example preview -- --bench [--system-fonts]
//! ```
//!
//! `--bench` needs no files: it builds a fixed synthetic set (10-page docx, docx with an
//! embedded thumbnail, 30-slide pptx, 5 MB xlsx, 300-page docx, 300-slide pptx) and prints a
//! table of cold timings (a new `Document` per measurement, median of 3 runs).
//! `--system-fonts` adds the machine's fonts to the bundled ones (its load time is printed).

mod synth;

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
    if flag("--bench") {
        return bench(&fonts);
    }
    let Some(path) = args.iter().find(|a| {
        !a.starts_with("--")
            && Some(*a) != value("--pdf").as_ref()
            && Some(*a) != value("--png").as_ref()
    }) else {
        eprintln!("usage: preview <file> [max_px] [--pdf out.pdf] [--png out.png] [--system-fonts] | --bench");
        std::process::exit(2);
    };
    let max_px: u32 = args
        .iter()
        .filter(|a| *a != path)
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
    let t = Instant::now();
    let thumb = doc.thumbnail(max_px)?;
    println!(
        "thumbnail:  {}x{} {:?} in {}",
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

/// Median of three cold runs of `f`.
fn median3(mut f: impl FnMut() -> Res<()>) -> Res<Duration> {
    let mut runs = Vec::new();
    for _ in 0..3 {
        let t = Instant::now();
        f()?;
        runs.push(t.elapsed());
    }
    runs.sort();
    Ok(runs[1])
}

fn bench(fonts: &Arc<FontLibrary>) -> Res<()> {
    let thumb_png = synth::png(512, 384);
    let set: Vec<(&str, &str, Vec<u8>)> = vec![
        ("docx-10", "docx", synth::docx(10, None)),
        (
            "docx-10-embedded",
            "docx",
            synth::docx(10, Some(&thumb_png)),
        ),
        ("pptx-30", "pptx", synth::pptx(30)),
        ("xlsx-5mb", "xlsx", synth::xlsx(5 << 20)),
        ("docx-300", "docx", synth::docx(300, None)),
        ("pptx-300", "pptx", synth::pptx(300)),
    ];
    let limits = Limits::default();
    println!(
        "| file | bytes | pages | open | thumbnail 256 | source | page_count | to_pdf(0..10) |"
    );
    println!("|---|---:|---:|---:|---:|---|---:|---:|");
    for (name, ext, bytes) in &set {
        let hint = format!("{name}.{ext}");
        let open = median3(|| {
            Document::open_with_fonts(bytes, Some(&hint), &limits, fonts.clone())?;
            Ok(())
        })?;
        let mut source = String::new();
        let thumb = median3(|| {
            let mut d = Document::open_with_fonts(bytes, Some(&hint), &limits, fonts.clone())?;
            source = format!("{:?}", d.thumbnail(256)?.source);
            Ok(())
        })?;
        let mut pages = 0;
        let count = median3(|| {
            let mut d = Document::open_with_fonts(bytes, Some(&hint), &limits, fonts.clone())?;
            pages = d.page_count()?;
            Ok(())
        })?;
        let pdf = median3(|| {
            let mut d = Document::open_with_fonts(bytes, Some(&hint), &limits, fonts.clone())?;
            d.to_pdf(Some(0..10))?;
            Ok(())
        })?;
        println!(
            "| {name} | {} | {pages} | {} | {} | {source} | {} | {} |",
            bytes.len(),
            ms(open),
            ms(thumb),
            ms(count),
            ms(pdf)
        );
    }
    println!("\nopen = Document::open; each column is a new Document (cold layout), median of 3.");
    Ok(())
}
