//! Slides → PDF: a drawn deck written through [`crate::display::pdf`].
//!
//! [`deck_pdf`] lays a deck out with [`super::layout_pptx`] and writes one PDF page per slide at
//! the slide's own size; [`slides_pdf`] does the same for a deck already drawn (a viewer's
//! cache). The pages are the viewer's display lists, so the PDF has the same fonts, text layout,
//! native charts (vector paths), pictures (a video or audio frame shows its poster picture) and
//! stand-ins as the screen, with real, selectable text.
//!
//! **Hyperlinks:** external `a:hlinkClick` links on text runs and on shapes (resolved through the
//! slide's relationships) become link annotations. Limits: rotated or flipped shapes and vertical
//! text get no link rectangle (link rectangles are axis-aligned), links inside groups that are
//! rotated likewise, and slide-jump or other internal links are not written.
//!
//! [`DeckPdfOptions`] picks the slides (a list of slide numbers, all by default), skips hidden
//! slides unless asked, and can write **notes pages** instead: on A4 portrait, the slide scaled
//! into the upper part of the page with a thin frame, its speaker notes below, and the slide
//! number at the foot. Notes longer than the page continue on further A4 pages.
//!
//! ```
//! use amba_office::edit_pptx::edit_pptx_bytes;
//! use amba_office::pptx::{apply::Inputs, ops::parse_ops};
//! use amba_office::pptx_layout::pdf::{deck_pdf, DeckPdfOptions};
//! use amba_office::text::FontLibrary;
//!
//! // The neutral template has layouts but no slides: add one first.
//! let template = amba_office::pptx::neutral::template_bytes().unwrap();
//! let ops = parse_ops(&serde_json::json!([{ "op": "add_slide", "layout": 1, "title": "Quarterly review" }])).unwrap();
//! let deck = edit_pptx_bytes(&template, &ops, &Inputs { media: &[], limit: None }, true).unwrap().bytes;
//! let fonts = FontLibrary::bundled();
//! let mut options = DeckPdfOptions::default();
//! options.pdf = options.pdf.with_title("Quarterly review");
//! let pdf = deck_pdf(&deck, &fonts, &options).unwrap();
//! assert!(pdf.starts_with(b"%PDF-"));
//! ```

use crate::color::Rgba;
use crate::display::pdf::{render_pdf, PdfOptions};
use crate::display::{
    Affine, DisplayError, DisplayList, DisplayListBuilder, Item, Path, Rect, Stroke,
};
use crate::numfmt::NumberLocale;
use crate::text::{layout_paragraph, FontLibrary, LaidParagraph, Paragraph, RunStyle};

use super::{layout_pptx, Slide, SlideDeck, SlideError, SlideOptions};

/// A4 portrait, points: the size of a notes page.
pub const A4: (f32, f32) = (595.28, 841.89);

/// Page margin of a notes page, points.
const MARGIN: f32 = 54.0;
/// Most of the page height the slide takes on a notes page.
const SLIDE_SHARE: f32 = 0.45;
/// Notes text size, points.
const NOTES_SIZE: f32 = 12.0;
/// Notes text family: resolved like slide text (Carlito with the bundled fonts).
const NOTES_FONT: &str = "Calibri";
const NOTES_COLOR: Rgba = Rgba::rgb(0x20, 0x20, 0x20);
const FRAME_COLOR: Rgba = Rgba::rgb(0xA0, 0xA0, 0xA0);
const FOOT_COLOR: Rgba = Rgba::rgb(0x70, 0x70, 0x70);

/// Options of [`deck_pdf`] and [`slides_pdf`].
#[derive(Clone, Debug, PartialEq)]
pub struct DeckPdfOptions {
    /// Slide numbers to write (1-based, written in the order given, duplicates kept); `None`
    /// writes every slide in presentation order.
    pub slides: Option<Vec<u32>>,
    /// Also write hidden slides (`show="0"`). Off by default, as in a slide show; it applies to
    /// a listed slide too.
    pub include_hidden: bool,
    /// Write notes pages (slide above, speaker notes below, A4 portrait) instead of slide pages.
    pub notes_pages: bool,
    /// Document title, language, creator and date.
    pub pdf: PdfOptions,
    /// UI language of stand-in labels when [`deck_pdf`] lays the deck out (see
    /// [`SlideOptions::locale`]).
    pub locale: String,
    /// The signs of numbers and dates in charts; `None` (the default): those of `locale`.
    pub numbers: Option<NumberLocale>,
}

impl Default for DeckPdfOptions {
    /// Every visible slide, slide pages, English labels, default PDF metadata.
    fn default() -> DeckPdfOptions {
        DeckPdfOptions {
            slides: None,
            include_hidden: false,
            notes_pages: false,
            pdf: PdfOptions::default(),
            locale: "en".into(),
            numbers: None,
        }
    }
}

/// Errors of [`deck_pdf`] and [`slides_pdf`].
#[derive(Debug, Clone, PartialEq)]
pub enum DeckPdfError {
    /// The deck could not be laid out.
    Layout(SlideError),
    /// The PDF could not be written.
    Pdf(DisplayError),
    /// A listed slide number is not in the deck (1-based).
    NoSuchSlide(u32),
    /// No slide is left to write (every chosen slide is hidden, or the deck is empty).
    NoSlides,
}

impl std::fmt::Display for DeckPdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeckPdfError::Layout(e) => e.fmt(f),
            DeckPdfError::Pdf(e) => write!(f, "cannot write the PDF: {e}"),
            DeckPdfError::NoSuchSlide(n) => write!(f, "the deck has no slide {n}"),
            DeckPdfError::NoSlides => write!(f, "no visible slide to export"),
        }
    }
}

impl std::error::Error for DeckPdfError {}

/// Lays out the `.pptx` `bytes` with `fonts` and writes the chosen slides as a PDF.
pub fn deck_pdf(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &DeckPdfOptions,
) -> Result<Vec<u8>, DeckPdfError> {
    let slide_options = SlideOptions {
        hit_regions: false,
        locale: options.locale.clone(),
        numbers: options.numbers,
        ..SlideOptions::default()
    };
    let deck = layout_pptx(bytes, fonts, &slide_options).map_err(DeckPdfError::Layout)?;
    slides_pdf(&deck, fonts, options)
}

/// Writes the chosen slides of a drawn deck as a PDF; `fonts` must be the library the deck was
/// laid out with.
pub fn slides_pdf(
    deck: &SlideDeck,
    fonts: &FontLibrary,
    options: &DeckPdfOptions,
) -> Result<Vec<u8>, DeckPdfError> {
    let chosen = chosen_slides(deck, options)?;
    let mut pdf = options.pdf.clone();
    // One outline entry per slide: its title, or "Slide N".
    let entry = |s: &Slide| {
        let title = s.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            format!("Slide {}", s.index + 1)
        } else {
            title
        }
    };
    let notes_lists;
    let pages: Vec<&DisplayList> = if options.notes_pages {
        let mut out = Vec::new();
        for s in &chosen {
            pdf = pdf.with_outline_entry(out.len(), 1, entry(s));
            out.extend(notes_pages(s, deck.width, deck.height, fonts)?);
        }
        notes_lists = out;
        notes_lists.iter().collect()
    } else {
        for (i, s) in chosen.iter().enumerate() {
            pdf = pdf.with_outline_entry(i, 1, entry(s));
        }
        chosen.iter().map(|s| &s.list).collect()
    };
    render_pdf(&pages, fonts, &pdf).map_err(DeckPdfError::Pdf)
}

/// The slides to write, in order.
pub fn chosen_slides<'a>(
    deck: &'a SlideDeck,
    options: &DeckPdfOptions,
) -> Result<Vec<&'a Slide>, DeckPdfError> {
    let picked: Vec<&Slide> = match &options.slides {
        None => deck.slides.iter().collect(),
        Some(list) => list
            .iter()
            .map(|&n| {
                n.checked_sub(1)
                    .and_then(|i| deck.slides.get(i as usize))
                    .ok_or(DeckPdfError::NoSuchSlide(n))
            })
            .collect::<Result<_, _>>()?,
    };
    let out: Vec<&Slide> = picked
        .into_iter()
        .filter(|s| options.include_hidden || !s.hidden)
        .collect();
    if out.is_empty() {
        return Err(DeckPdfError::NoSlides);
    }
    Ok(out)
}

/// Copies `list` into `b`, scaled by `scale` with its top-left corner at `(x, y)` and clipped
/// to its box; fonts and images move to `b`'s tables. Hit regions are not copied; links are, moved and scaled with the slide.
fn embed(b: &mut DisplayListBuilder, list: &DisplayList, x: f32, y: f32, scale: f32) {
    let font_ids: Vec<_> = list.fonts.iter().map(|f| b.font(f)).collect();
    let image_ids: Vec<_> = list
        .images
        .iter()
        .map(|i| b.image(&i.mime, &i.data))
        .collect();
    let base = b.depth();
    b.push_clip_rect(Rect::new(x, y, list.width * scale, list.height * scale));
    b.push_transform(Affine::translate(x, y).then_after(Affine::scale(scale, scale)));
    for item in &list.items {
        let item = match item {
            Item::Glyphs(run) => {
                let mut run = run.clone();
                run.font = font_ids[run.font.0 as usize];
                Item::Glyphs(run)
            }
            Item::Image { image, dest, crop } => Item::Image {
                image: image_ids[image.0 as usize],
                dest: *dest,
                crop: *crop,
            },
            other => other.clone(),
        };
        b.push_item(item);
    }
    while b.depth() > base {
        b.pop();
    }
    // Links are in page points, outside the transforms: move them with the slide.
    for l in &list.links {
        let r = l.rect;
        b.link(
            Rect::new(x + r.x * scale, y + r.y * scale, r.w * scale, r.h * scale),
            l.target.clone(),
        );
    }
}

/// The notes page(s) of one slide: A4 portrait, the slide on top, the notes below.
fn notes_pages(
    slide: &Slide,
    width: f32,
    height: f32,
    fonts: &FontLibrary,
) -> Result<Vec<DisplayList>, DeckPdfError> {
    let (pw, ph) = A4;
    let avail_w = pw - 2.0 * MARGIN;
    let scale = (avail_w / width.max(1.0)).min(ph * SLIDE_SHARE / height.max(1.0));
    let (sw, sh) = (width * scale, height * scale);
    let sx = (pw - sw) / 2.0;

    let mut b = DisplayListBuilder::new(pw, ph);
    b.fill_rect(Rect::new(0.0, 0.0, pw, ph), Rgba::WHITE);
    embed(&mut b, &slide.list, sx, MARGIN, scale);
    b.stroke_path(
        Path::rect(Rect::new(sx, MARGIN, sw, sh)),
        Stroke::new(0.5),
        FRAME_COLOR,
    );

    let number = (slide.index + 1).to_string();
    let foot = |b: &mut DisplayListBuilder| -> Result<(), DeckPdfError> {
        let laid = layout_paragraph(
            fonts,
            &Paragraph::plain(number.clone(), styled(10.0, FOOT_COLOR)),
            avail_w,
        )
        .map_err(|e| DeckPdfError::Layout(SlideError::Text(e)))?;
        let w = laid.lines.first().map(|l| l.width_used).unwrap_or(0.0);
        b.paragraph(&laid, pw - MARGIN - w, ph - MARGIN / 2.0 - laid.height);
        Ok(())
    };
    foot(&mut b)?;

    let mut pages = Vec::new();
    let bottom = ph - MARGIN;
    let mut y = MARGIN + sh + 24.0;
    let style = styled(NOTES_SIZE, NOTES_COLOR);
    for text in slide.notes.split('\n') {
        let laid = layout_paragraph(fonts, &Paragraph::plain(text, style.clone()), avail_w)
            .map_err(|e| DeckPdfError::Layout(SlideError::Text(e)))?;
        for line in &laid.lines {
            if y + line.height > bottom && y > MARGIN {
                pages.push(std::mem::replace(&mut b, DisplayListBuilder::new(pw, ph)));
                b.fill_rect(Rect::new(0.0, 0.0, pw, ph), Rgba::WHITE);
                foot(&mut b)?;
                y = MARGIN;
            }
            let one = LaidParagraph {
                text: String::new(),
                run_ranges: Vec::new(),
                width: laid.width,
                lines: vec![line.clone()],
                height: line.height,
            };
            b.paragraph(&one, MARGIN, y - line.y_top);
            y += line.height;
        }
    }
    pages.push(b);
    Ok(pages.into_iter().map(DisplayListBuilder::finish).collect())
}

fn styled(size: f32, color: Rgba) -> RunStyle {
    let mut s = RunStyle::new(NOTES_FONT, size);
    s.color = color;
    s
}
