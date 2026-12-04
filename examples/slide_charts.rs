//! Reports how each chart of a deck is drawn and writes every slide with a chart to a PNG.
//!
//! ```text
//! cargo run -p amba-office --example slide_charts -- DECK.pptx [OUT_DIR]
//! ```
//!
//! For each chart part a slide uses it prints the slide, the chart's plot types, its series
//! count, and whether it draws natively or as a stand-in (with the reason). PNGs go to
//! `OUT_DIR` (the system temp directory by default).

use std::io::Read;

use amba_office::chart::{self, OfficeTheme};
use amba_office::display;
use amba_office::numfmt::FormatOptions;
use amba_office::pptx_layout::{layout_pptx, SlideOptions};
use amba_office::text::FontLibrary;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let deck = args
        .next()
        .ok_or("usage: slide_charts DECK.pptx [OUT_DIR]")?;
    let out = args
        .next()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let bytes = std::fs::read(&deck)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&deck)?)?;
    let mut read = |name: &str| -> Option<String> {
        let mut s = String::new();
        zip.by_name(name).ok()?.read_to_string(&mut s).ok()?;
        Some(s)
    };

    let fonts = FontLibrary::bundled();
    let laid = layout_pptx(&bytes, &fonts, &SlideOptions::default())?;
    let mut charts = 0;
    for slide in &laid.slides {
        let n = slide.index + 1;
        let rels = read(&format!("ppt/slides/_rels/slide{n}.xml.rels")).unwrap_or_default();
        let parts: Vec<&str> = rels
            .split("Target=\"")
            .skip(1)
            .filter_map(|t| t.split('"').next())
            .filter(|t| t.contains("charts/chart"))
            .collect();
        if parts.is_empty() {
            continue;
        }
        for p in parts {
            charts += 1;
            let path = format!("ppt/{}", p.trim_start_matches("../"));
            let xml = read(&path).unwrap_or_default();
            let kinds: Vec<&str> = xml
                .split("<c:")
                .skip(1)
                .filter_map(|t| t.split(['>', ' ', '/']).next())
                .filter(|t| t.ends_with("Chart") && *t != "Chart")
                .collect();
            let series = xml.matches("<c:ser>").count();
            let verdict = match chart::parse_xml(
                xml.as_bytes(),
                &OfficeTheme,
                None,
                &FormatOptions::default(),
            ) {
                Ok(_) => "native".to_string(),
                Err(e) => format!("stand-in ({e})"),
            };
            println!(
                "slide {n:>2}  {path:<26} {:<22} series {series}  {verdict}",
                kinds.join("+")
            );
        }
        let png = display::render_png(&slide.list, &fonts, 1.0)?;
        std::fs::write(out.join(format!("slide{n:02}.png")), png)?;
    }
    println!("{charts} chart(s); deck stand-ins: {:?}", laid.fallbacks);
    Ok(())
}
