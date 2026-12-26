//! Tests of the text engine. Bundled fonts only, so every number here is deterministic.

use super::*;

mod bench;
mod breaking;
mod fonts;
mod hit;
mod render;
mod right_to_left;
mod script_fallback;
pub(crate) mod synth_font;
mod tabs;

pub(super) fn lib() -> FontLibrary {
    FontLibrary::bundled()
}

pub(super) fn noto(size: f32) -> RunStyle {
    RunStyle::new("Noto Sans", size)
}

/// `(text, x, width_used)` per line, for goldens.
pub(super) fn line_texts(l: &LaidParagraph) -> Vec<(String, f32)> {
    l.lines
        .iter()
        .map(|ln| (l.text[ln.range.clone()].to_string(), ln.width_used))
        .collect()
}

#[allow(dead_code)] // debugging aid: prints the lines of a layout
pub(super) fn dump(l: &LaidParagraph) {
    for ln in &l.lines {
        eprintln!(
            "{:?} y={:.2} base={:.2} h={:.2} used={:.2} end={:?} spans={}",
            &l.text[ln.range.clone()],
            ln.y_top,
            ln.baseline,
            ln.height,
            ln.width_used,
            ln.end,
            ln.spans
                .iter()
                .map(|s| format!("[{:?} {:.2}+{:.2} {:?}]", s.kind, s.x, s.width, s.text))
                .collect::<String>()
        );
    }
}

/// Every letter is given to its atom in one pass: once, and once more where the next atom starts.
#[test]
fn a_long_paragraph_is_shaped_in_one_pass() {
    let words = "Doanh thu thuần tăng nhờ mở rộng thị trường. ";
    let latin: String = words.chars().cycle().take(5000).collect();
    let hebrew: String = "שלום עולם ".chars().cycle().take(5000).collect();
    for text in [latin, hebrew] {
        let atoms_of = |text: &str| {
            let para = Paragraph {
                runs: vec![Run::new(text, noto(11.0))],
                props: ParagraphProps::default(),
            };
            shape::LOOKED_AT.set(0);
            let lib = lib();
            let atoms = shape::prepare(&mut shape::Faces::new(&lib), &para)
                .unwrap()
                .atoms;
            (atoms, shape::LOOKED_AT.get())
        };
        let (atoms, looked_at) = atoms_of(&text);
        let letters: Vec<usize> = atoms.into_iter().flat_map(|a| a.graphemes).collect();
        let all: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        assert_eq!(letters, all, "each letter once, in order");
        assert!(
            (5000..=10_000).contains(&looked_at),
            "{looked_at} for 5,000 letters"
        );
    }
}
