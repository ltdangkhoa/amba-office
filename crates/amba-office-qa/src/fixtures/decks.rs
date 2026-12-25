//! Decks the engine builds on its neutral template (titles, bullets, notes, pictures), some
//! patched for hidden slides, 4:3 or theme fonts, and the list of all `.pptx` kinds ([`write`]).
//! The decks written by hand have a module each. Made-up text only.

use std::path::Path;

use amba_office::edit_pptx::edit_with_pre;
use amba_office::pptx::apply::Inputs;
use amba_office::pptx::neutral;
use amba_office::pptx::ops::Op;
use serde_json::{json, Value};

use super::pictures::{banded_png, solid_png};
use super::sheets::patch_zip;
use super::word_perf::words;

/// One slide of a built deck: a title, one bullet per line, and at the right maybe the picture.
struct OutlineSlide {
    title: String,
    lines: Vec<String>,
    notes: Option<&'static str>,
    /// Alt text of the deck's picture, on the slides that show it.
    picture: Option<String>,
}

/// Writes `slides` as a deck on the engine's neutral template; `png` is the one picture.
fn build(path: &Path, slides: &[OutlineSlide], png: Option<Vec<u8>>) -> Result<(), String> {
    const IMAGE: &str = "picture.png";
    let mut ops: Vec<Value> = vec![];
    for (i, s) in slides.iter().enumerate() {
        let lines: Vec<Value> = s.lines.iter().map(|t| json!({ "runs": [{ "text": t }], "level": 0 })).collect();
        // The template's layouts: 2 is title and content, 3 is two content (text at the left).
        let layout = if s.picture.is_some() { 3 } else { 2 };
        let mut add = json!({ "op": "add_slide", "layout": layout, "placeholders": { "title#0": s.title, "body#1": lines } });
        if let Some(notes) = s.notes {
            add["notes"] = json!(notes);
        }
        ops.push(add);
        if let Some(alt) = &s.picture {
            ops.push(json!({ "op": "add_picture", "slide": i + 1, "image": IMAGE, "description": alt, "in_placeholder": "body#2" }));
        }
    }
    let ops: Vec<Op> = ops.into_iter().map(|op| serde_json::from_value(op).map_err(|e| e.to_string())).collect::<Result<_, String>>()?;
    let media: Vec<(String, Vec<u8>)> = png.map(|b| (IMAGE.to_string(), b)).into_iter().collect();
    let inputs = Inputs { media: &media, limit: None };
    let made = edit_with_pre(&neutral::template_bytes()?, Some(&[]), &ops, &inputs, true, |_| Ok(()))?;
    std::fs::write(path, made.bytes).map_err(|e| e.to_string())
}

pub const DECK_SLIDES: usize = 6;
/// 1-based slide that is hidden in `deck-pptx`.
pub const HIDDEN_SLIDE: usize = 4;
pub const SLIDE1_NOTES: &str = "Ghi chú diễn giả của slide một";

pub fn slide_title(n: usize) -> String {
    format!("Slide QA số {n}")
}

fn deck(path: &Path, slides: usize) -> Result<(), String> {
    build(path, &(1..=slides).map(|n| plain_slide(n, (n == 1).then_some(SLIDE1_NOTES))).collect::<Vec<_>>(), None)
}

/// Slide `n` of the small decks: its title, one line of text and maybe `notes`.
fn plain_slide(n: usize, notes: Option<&'static str>) -> OutlineSlide {
    OutlineSlide { title: slide_title(n), lines: vec![format!("Nội dung slide {n}")], notes, picture: None }
}

/// Six 16:9 slides, slide 4 hidden, notes on slide 1.
fn deck_pptx(path: &Path) -> Result<(), String> {
    deck(path, DECK_SLIDES)?;
    let hidden = slide_title(HIDDEN_SLIDE);
    patch_zip(path, |name, xml| {
        if name.starts_with("ppt/slides/slide") && xml.contains(&hidden) {
            xml.replacen("<p:sld ", "<p:sld show=\"0\" ", 1)
        } else {
            xml
        }
    })
}

/// Two slides; the notes of slide 1 are a paragraph with the bold word "chậm", one with a line
/// break and one that ends with a date field.
fn deck_notes_pptx(path: &Path) -> Result<(), String> {
    const DATE: &str = r#"<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="datetime1"><a:rPr lang="vi-VN"/><a:t>20/11/2026</a:t></a:fld>"#;
    deck(path, 2)?;
    let notes = json!([
        { "runs": ["Nói ", { "text": "chậm", "bold": true }, " ở đây"] },
        "Dòng một\ndòng hai",
        "Ngày @"
    ]);
    let op: Op = serde_json::from_value(json!({ "op": "set_notes", "slide": 1, "text": notes })).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let made = edit_with_pre(&bytes, None, &[op], &Inputs::default(), false, |_| Ok(()))?;
    std::fs::write(path, made.bytes).map_err(|e| e.to_string())?;
    patch_zip(path, |name, xml| {
        if name.starts_with("ppt/notesSlides/") {
            xml.replacen("@</a:t></a:r>", &format!("</a:t></a:r>{DATE}"), 1)
        } else {
            xml
        }
    })
}

/// One slide whose title placeholder has no text body and whose content placeholder is missing
/// from the slide, so both are empty prompts in the view.
fn deck_empty_ph_pptx(path: &Path) -> Result<(), String> {
    use amba_office::pptx::shapes::{placeholder, sp_tree_mut};
    use amba_office::verifier::xml::Node;
    deck(path, 1)?;
    let mut d = amba_office::pptx::Deck::open(std::fs::read(path).map_err(|e| e.to_string())?)?;
    let part = d.slide(1)?.part;
    let tree = sp_tree_mut(&mut d.doc(&part)?.root)?;
    let titleless = |t: &str| t != "title" && t != "ctrTitle";
    tree.children.retain(|n| !matches!(n, Node::El(e) if e.local() == "sp" && placeholder(e).is_some_and(|(t, _)| titleless(&t))));
    for sp in tree.els_mut().filter(|e| e.local() == "sp") {
        sp.children.retain(|n| !matches!(n, Node::El(c) if c.local() == "txBody"));
    }
    d.touch(&part);
    std::fs::write(path, d.save()?).map_err(|e| e.to_string())
}

/// One slide whose theme names its own fonts: Georgia for headings (`+mj-lt`, the title) and
/// Trebuchet MS for the body (`+mn-lt`), so the format bar's font box has a theme name to show.
fn deck_themefont_pptx(path: &Path) -> Result<(), String> {
    deck(path, 1)?;
    patch_zip(path, |name, xml| {
        if name != "ppt/theme/theme1.xml" {
            return xml;
        }
        xml.replacen("<a:majorFont><a:latin typeface=\"Arial\"", "<a:majorFont><a:latin typeface=\"Georgia\"", 1)
            .replacen("<a:minorFont><a:latin typeface=\"Arial\"", "<a:minorFont><a:latin typeface=\"Trebuchet MS\"", 1)
    })
}

/// Three slides at 4:3 (10 × 7.5 in).
fn deck43_pptx(path: &Path) -> Result<(), String> {
    deck(path, 3)?;
    patch_zip(path, |name, xml| {
        if name != "ppt/presentation.xml" {
            return xml;
        }
        let Some(at) = xml.find("<p:sldSz") else { return xml };
        let end = at + xml[at..].find("/>").unwrap_or(0) + 2;
        format!("{}<p:sldSz cx=\"9144000\" cy=\"6858000\" type=\"screen4x3\"/>{}", &xml[..at], &xml[end..])
    })
}

/// The picture slide of `deck-pic-pptx` (1-based).
pub const PICTURE_SLIDE: usize = 3;

/// `deck-pptx`'s six slides with a picture (a red PNG) on slide 3.
fn deck_pic_pptx(path: &Path) -> Result<(), String> {
    let slides: Vec<OutlineSlide> = (1..=DECK_SLIDES)
        .map(|n| OutlineSlide { picture: (n == PICTURE_SLIDE).then(|| "Ảnh QA".to_string()), ..plain_slide(n, None) })
        .collect();
    build(path, &slides, Some(solid_png([200, 30, 30])?))
}

/// Slides of `perf-pptx`.
pub const PERF_PPTX_SLIDES: usize = 80;

/// `PERF_PPTX_SLIDES` 16:9 slides "Slide QA số N", each with four bullets; every fourth has a
/// picture (an 800 × 600 PNG) beside them.
pub fn perf_pptx(path: &Path) -> Result<(), String> {
    perf_pptx_slides(path, PERF_PPTX_SLIDES)
}

/// `perf-pptx` with `slides` slides.
pub fn perf_pptx_slides(path: &Path, slides: usize) -> Result<(), String> {
    let slides: Vec<OutlineSlide> = (1..=slides)
        .map(|n| OutlineSlide {
            title: slide_title(n),
            lines: (1..=4).map(|i| format!("Nội dung {i} của slide {n}: {}", words(n * 4 + i, 8))).collect(),
            notes: None,
            picture: (n % 4 == 0).then(|| format!("Ảnh slide {n}")),
        })
        .collect();
    build(path, &slides, Some(banded_png(800, 600)?))
}

/// Slides of `big-pptx-200`, `perf-pptx` at another size.
pub const BIG_PPTX_SLIDES: usize = 200;

/// Slides of `strip-pptx`.
pub const STRIP_PPTX_SLIDES: usize = 300;

/// `STRIP_PPTX_SLIDES` slides "Slide QA số N" with three bullets each and no pictures (a few
/// hundred KB): the thumbnail strip's virtualization and the multi-paragraph Tab scenario.
pub fn strip_pptx(path: &Path) -> Result<(), String> {
    let slides: Vec<OutlineSlide> = (1..=STRIP_PPTX_SLIDES)
        .map(|n| OutlineSlide {
            title: slide_title(n),
            lines: (1..=3).map(|i| format!("Ý {i} của slide {n}: {}", words(n * 3 + i, 5))).collect(),
            notes: None,
            picture: None,
        })
        .collect();
    build(path, &slides, None)
}

/// Writes the deck of `kind`; `None` when it is not one of these.
pub(super) fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    Some(match kind {
        k if k.starts_with("pptx-edit-") => return super::deck_edit::pptx_edit(k, path),
        "deck-pptx" => deck_pptx(path),
        "deck43-pptx" => deck43_pptx(path),
        "deck-themefont-pptx" => deck_themefont_pptx(path),
        "deck-empty-ph-pptx" => deck_empty_ph_pptx(path),
        "deck-pic-pptx" => deck_pic_pptx(path),
        "deck-notes-pptx" => deck_notes_pptx(path),
        "deck-roundtrip-pptx" => super::deck_roundtrip::deck_roundtrip_pptx(path),
        "deck-capitals-pptx" => super::deck_capitals::deck_capitals_pptx(path),
        "deck-charts-pptx" => super::deck_charts::deck_charts_pptx(path),
        "deck-lines-pptx" => super::deck_lines::deck_lines_pptx(path),
        "deck-motion-pptx" => super::deck_motion::deck_motion_pptx(path),
        "shapes-render-pptx" => super::shapes_render::shapes_render_pptx(path),
        "perf-pptx" => perf_pptx(path),
        "strip-pptx" => strip_pptx(path),
        "big-pptx-200" => perf_pptx_slides(path, BIG_PPTX_SLIDES),
        _ => return None,
    })
}
