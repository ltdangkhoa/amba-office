//! `--grid S` drawing lines and `--bench --drawings`: what the charts, pictures and shapes of
//! a sheet cost ([`Document::sheet_drawings`]), cold, kept, and inside a prefetch.

use std::time::Instant;

use amba_office::preview::{Document, FontLibrary, Limits};

use super::{ms, synth, Res};

/// Charts on the bench's dashboard sheet (a report's KPI sheet holds about this many).
const CHARTS: usize = 11;

/// The drawings of visible sheet `sheet` (the whole sheet read already): count, kinds, AMBD
/// and JSON sizes and timings, cold then kept.
pub fn show(doc: &mut Document, sheet: usize) -> Res<()> {
    let t = Instant::now();
    let got = doc.sheet_drawings(sheet)?;
    let cold = t.elapsed();
    let t = Instant::now();
    let json = doc.sheet_drawings_json(sheet)?;
    let kept = t.elapsed();
    let ambd: usize = got.drawings.iter().map(|d| d.ambd.len()).sum();
    println!(
        "  drawings     {} in {} (kept: {}), AMBD {ambd} bytes, JSON {} bytes, {} fonts",
        got.drawings.len(),
        ms(cold),
        ms(kept),
        json.len(),
        got.fonts.len()
    );
    for d in &got.drawings {
        println!(
            "    {:<8} {:?} at r{} c{} +({:.0}, {:.0}) px, {:.0} x {:.0} px{}",
            d.kind.as_str(),
            d.name,
            d.from.row,
            d.from.col,
            d.from.dx,
            d.from.dy,
            d.width,
            d.height,
            if d.native { "" } else { " (stand-in)" }
        );
    }
    Ok(())
}

/// `--bench --drawings [--save file.xlsx]`: a sheet of [`CHARTS`] charts, a picture and a
/// text box over cells; times `sheet_drawings` cold and kept, and a prefetch step of that
/// sheet (layout, fonts and drawings) against `sheet_complete` alone.
pub fn bench(fonts: &std::sync::Arc<FontLibrary>, save: Option<&str>) -> Res<()> {
    let bytes = synth::xlsx_drawings(CHARTS);
    if let Some(path) = save {
        std::fs::write(path, &bytes)?;
        println!("wrote {path} ({} bytes)", bytes.len());
    }
    let open = || {
        Document::open_with_fonts(
            &bytes,
            Some("drawings.xlsx"),
            &Limits::page(),
            fonts.clone(),
        )
    };
    let mut doc = open()?;
    let t = Instant::now();
    doc.sheet_complete(0)?;
    println!("sheet_complete          {}", ms(t.elapsed()));
    show(&mut doc, 0)?;

    let mut doc = open()?;
    let mut prefetch = doc.prefetch_layouts()?;
    let t = Instant::now();
    if let Some(step) = prefetch.run_next() {
        let step = step?;
        let read = t.elapsed();
        let t = Instant::now();
        doc.finish_prefetched_sheet(step)?;
        println!(
            "prefetch step (sheet 0, layout + fonts + drawings) {} off the document, finish {}",
            ms(read),
            ms(t.elapsed())
        );
    }
    let t = Instant::now();
    let n = doc.sheet_drawings(0)?.drawings.len();
    println!(
        "sheet_drawings after it {} ({n} drawings, kept)",
        ms(t.elapsed())
    );
    Ok(())
}
