//! Decks as drawn slides: [`Session::deck_layout`], [`Session::deck_slide`] and
//! [`Session::deck_pdf`], with the answers as a viewer reads them (as JSON). Slides are counted
//! from 0; lengths are points.

use std::sync::Arc;

use amba_office::display::encode;
use amba_office::pptx_layout::{Slide, SlideText, SlideTextLook};
use serde::Serialize;

use crate::deck_cache::{check_drawable, DeckLocale, DrawnDeck};
use crate::deck_lines::with_lines;
use crate::page_layout::PtRect;
use crate::pdf::{self, slides_pdf, DeckPdfOptions};
use crate::reads::go_on;
use crate::session::version_of;
use crate::{Session, SessionError, Target, Version};

/// A slide.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideInfo {
    /// The text of its title.
    pub title: String,
    /// The speaker notes.
    pub notes: String,
    /// A slide show leaves it out.
    pub hidden: bool,
    /// The file has no slide here that can be read; it is shown empty.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unreadable: bool,
    /// Its own shapes, in drawing order.
    pub shapes: Vec<SlideShapeInfo>,
    /// Its empty text placeholders.
    pub placeholders: Vec<SlidePlaceholderInfo>,
    /// A digest of what it shows: a viewer keeps its picture while this stays the same.
    pub digest: String,
}

/// An empty text placeholder: the slide's own shape, or one of the layout that the slide has no
/// shape for.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlidePlaceholderInfo {
    /// The id of the slide's shape; `None` while it has none.
    pub shape: Option<String>,
    /// The type of the layout's placeholder, empty when it has none.
    pub ph_type: String,
    /// Its index.
    pub idx: u32,
    /// `title`, `subtitle` or `body`.
    pub role: String,
    /// Its place.
    pub rect: PtRect,
    /// The layout's own prompt, when it has one.
    pub prompt: Option<String>,
    /// The font size of the first level.
    pub size: Option<f32>,
    /// The look of text typed there.
    pub look: Option<SlideLookInfo>,
}

/// How text on a slide looks.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideLookInfo {
    /// The CSS font, as the slide's drawing names it.
    pub font: String,
    /// The font size as drawn.
    pub size: f32,
    /// How far the text stands below the baseline of its line; negative when raised.
    pub shift: f32,
    /// The CSS colour.
    pub color: String,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// Drawn in capitals, whatever letters the text has.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub capitals: bool,
}

impl From<&SlideTextLook> for SlideLookInfo {
    fn from(l: &SlideTextLook) -> SlideLookInfo {
        SlideLookInfo {
            font: l.font.clone(),
            size: l.size,
            shift: l.shift,
            color: l.color.to_css(),
            underline: l.underline,
            strike: l.strike,
            capitals: l.capitals,
        }
    }
}

/// Characters of a line that look alike.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideRunInfo {
    /// The offset of the first one in the paragraph.
    pub start: u32,
    /// The offset after the last one.
    pub end: u32,
    /// Their look.
    #[serde(flatten)]
    pub look: SlideLookInfo,
}

/// A shape of a slide.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideShapeInfo {
    /// Its id, which [`SlideTextInfo::shape`] names.
    pub id: String,
    /// Its name; it may be empty, or the name of several shapes.
    pub name: String,
    /// `picture` or `shape`.
    pub kind: String,
    /// What it is: `picture`, `table`, `chart`, `group`, `title`, `placeholder`, `text` and so on.
    pub element: String,
    /// The box around it as drawn.
    pub rect: PtRect,
    /// Its own box, not rotated.
    pub frame: Option<PtRect>,
    /// Its rotation, degrees clockwise.
    pub rot: f32,
}

/// A line of text on a slide.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SlideTextInfo {
    /// The slide.
    pub slide: u32,
    /// The id of the slide's shape that holds the text.
    pub shape: String,
    /// The paragraph, counted on the slide.
    pub paragraph: u32,
    /// The paragraph in its own text, as [`deck_text`](crate::deck_text) takes it; `None` for
    /// text that cannot be edited, such as the layout's.
    pub shape_para: Option<u32>,
    /// The id of the shape to edit when it is not `shape`: one inside a group, or the frame of a
    /// table.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_shape: Option<String>,
    /// The table cell (row, column) of the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<(u32, u32)>,
    /// The box of that cell when its text is turned, in a layout with [`DeckLayout::lines`]; they
    /// have the box of a cell with level text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_box: Option<PtRect>,
    /// The offset of its first character in the paragraph.
    pub start: u32,
    /// The text.
    pub text: String,
    /// Its place.
    pub rect: PtRect,
    /// Offsets in the paragraph with the x of a caret there; none for rotated text.
    pub carets: Vec<(u32, f32)>,
    /// The looks of its characters.
    pub runs: Vec<SlideRunInfo>,
}

/// What a viewer needs of a deck before it asks for slides.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct DeckLayout {
    /// The version that was read, for [`Session::deck_slide`].
    pub file_version: String,
    /// The width of a slide.
    pub width: f32,
    /// The height of a slide.
    pub height: f32,
    /// How many slides there are.
    pub slide_count: u32,
    /// The slides.
    pub slides: Vec<SlideInfo>,
    /// The lines of text of all slides.
    pub texts: Vec<SlideTextInfo>,
    /// The deck has more slides than are drawn.
    pub truncated: bool,
    /// From [`Session::deck_layout_first`] only: the rest is not drawn yet, and this is how many
    /// slides the whole deck is likely to have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<u32>,
    /// From [`Session::deck_layout_with_lines`] only: for each slide its text lines and the links
    /// between them, as base64 of the bytes of a document's page (`AMBK` and `AMBL`), without a
    /// drawing. Pieces name [`SlideTextInfo::paragraph`]. Empty for a slide without level text.
    /// The [`texts`](DeckLayout::texts) have the empty lines then, too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
}

impl DeckLayout {
    pub(crate) fn of(d: &DrawnDeck) -> DeckLayout {
        let slides = &d.deck.slides;
        let texts = slides.iter().flat_map(|s| {
            let line = |t| SlideTextInfo::of(s.index, t);
            s.texts.iter().map(line).collect::<Vec<_>>()
        });
        DeckLayout {
            file_version: d.version.to_string(),
            width: d.deck.width,
            height: d.deck.height,
            slide_count: slides.len() as u32,
            slides: slides
                .iter()
                .zip(&d.digests)
                .map(|(s, digest)| SlideInfo::of(s, digest))
                .collect(),
            texts: texts.collect(),
            truncated: d.deck.truncated,
            partial: d.first,
            lines: None,
        }
    }
}

impl DeckLayout {
    /// For somebody who reads the slides and does not edit them: the texts as they are drawn. The
    /// layout has the letters of the file, which text in capitals does not show; the offsets
    /// count the drawn ones then.
    pub fn as_drawn(mut self) -> DeckLayout {
        let mut paragraph = None;
        let mut more = 0;
        for t in &mut self.texts {
            let own = Some((t.slide, t.paragraph));
            if own != paragraph {
                (paragraph, more) = (own, 0);
            }
            more = t.show_capitals(more);
        }
        self
    }
}

impl SlideInfo {
    fn of(s: &Slide, digest: &str) -> SlideInfo {
        let shapes = s.shapes.iter().map(|p| SlideShapeInfo {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: p.kind.clone(),
            element: p.element.clone(),
            rect: p.rect.into(),
            frame: p.frame.map(PtRect::from),
            rot: p.rot,
        });
        let placeholders = s.placeholders.iter().map(|p| SlidePlaceholderInfo {
            shape: p.shape.clone(),
            ph_type: p.ph_type.clone(),
            idx: p.idx,
            role: p.role.clone(),
            rect: p.rect.into(),
            prompt: p.prompt.clone(),
            size: p.size,
            look: p.look.as_ref().map(SlideLookInfo::from),
        });
        SlideInfo {
            title: s.title.clone(),
            notes: s.notes.clone(),
            hidden: s.hidden,
            unreadable: s.unreadable,
            shapes: shapes.collect(),
            placeholders: placeholders.collect(),
            digest: digest.to_string(),
        }
    }
}

impl SlideTextInfo {
    /// Puts the text in the capitals it is drawn in. `more` says how many characters its paragraph
    /// has more by that before this line; the answer is the same for the line after it.
    fn show_capitals(&mut self, more: u32) -> u32 {
        if more == 0 && !self.runs.iter().any(|r| r.look.capitals) {
            return 0;
        }
        let start = self.start;
        let mut text = String::new();
        // For each character of the line, and for its end.
        let mut shown = Vec::new();
        let mut at = start + more;
        for (offset, c) in (start..).zip(self.text.chars()) {
            shown.push(at);
            let mut runs = self.runs.iter().filter(|r| r.look.capitals);
            if runs.any(|r| (r.start..r.end).contains(&offset)) {
                text.extend(c.to_uppercase());
                at += c.to_uppercase().len() as u32;
            } else {
                text.push(c);
                at += 1;
            }
        }
        shown.push(at);
        let of = |offset: u32| {
            let i = offset.saturating_sub(start) as usize;
            shown[i.min(shown.len() - 1)]
        };
        self.start = of(start);
        for c in &mut self.carets {
            c.0 = of(c.0);
        }
        for r in &mut self.runs {
            (r.start, r.end) = (of(r.start), of(r.end));
        }
        self.text = text;
        at - (start + shown.len() as u32 - 1)
    }

    pub(crate) fn of(slide: u32, t: &SlideText) -> SlideTextInfo {
        let runs = t.runs.iter().map(|r| SlideRunInfo {
            start: r.start,
            end: r.end,
            look: (&r.look).into(),
        });
        SlideTextInfo {
            slide,
            shape: t.shape.clone(),
            paragraph: t.paragraph,
            shape_para: t.shape_para,
            edit_shape: t.edit_shape.clone(),
            cell: t.cell,
            cell_box: None,
            start: t.start,
            text: t.text.clone(),
            rect: t.rect.into(),
            carets: t.carets.clone(),
            runs: runs.collect(),
        }
    }
}

impl Session {
    /// Draws a `.pptx`, `.pptm`, `.potx`, `.potm` or `.ppt` file with the fonts of
    /// [`Ports::fonts`](crate::Ports::fonts), and answers what stands where. `locale` is the
    /// language of the labels of what is drawn as a stand-in, such as `en` or `vi`. Slides are
    /// then asked for one by one with [`deck_slide`](Session::deck_slide).
    ///
    /// `locale` can carry the signs of the numbers in charts too ([`DeckLocale`]).
    /// The drawn deck is kept, so another call for the same version and locale does no work.
    pub fn deck_layout<'a>(
        &self,
        t: &Target,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<DeckLayout, SessionError> {
        let drawn = self.drawn_deck(t, locale)?;
        Ok(DeckLayout::of(&drawn))
    }

    /// The first `slides` slides (at least one), for a viewer that shows them while another thread
    /// draws the rest: [`DeckLayout::partial`] is set. [`deck_layout`](Session::deck_layout) then
    /// waits for the whole deck, whose first slides have the same digests, and
    /// [`deck_slide`](Session::deck_slide) gives the slides that are drawn meanwhile. A deck that is
    /// drawn already, or has no more slides, is answered whole. With `lines` as
    /// [`deck_layout_with_lines`](Session::deck_layout_with_lines) answers.
    pub fn deck_layout_first<'a>(
        &self,
        t: &Target,
        slides: u32,
        lines: bool,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<DeckLayout, SessionError> {
        let l = locale.into();
        let version = self.drawable_version(t)?;
        let drawn = self.reading(&t.path).run(|| {
            let drawn = self.decks().first(&t.path, &version, l, slides)?;
            if drawn.first.is_some() {
                self.draw_rest(t, version.clone(), l);
            }
            Ok(drawn)
        })?;
        Ok(match lines {
            true => with_lines(&drawn),
            false => DeckLayout::of(&drawn),
        })
    }

    /// Draws the whole deck while the viewer shows its first slides. Without a thread to be had,
    /// the viewer's next question does it.
    fn draw_rest(&self, t: &Target, version: Version, l: DeckLocale<'_>) {
        let (session, path, reading) = (self.clone(), t.path.clone(), self.reading(&t.path));
        let (language, numbers) = (l.language.to_string(), l.numbers);
        // Closed before that was noted: this read is given up too.
        if go_on().is_err() {
            return;
        }
        let thread = std::thread::Builder::new().name("deck-rest".into());
        let _ = thread.spawn(move || {
            let l = DeckLocale {
                language: &language,
                numbers,
            };
            let _ = reading.run(|| session.decks().get(&path, &version, l));
        });
    }

    /// Slide `slide` (from 0) of the version `held`, as [`amba_office::display::decode`] reads
    /// it. A file that is no longer at that version is a [`Conflict`](SessionError::Conflict), so
    /// a viewer does not mix slides of two versions.
    pub fn deck_slide<'a>(
        &self,
        t: &Target,
        slide: u32,
        held: &Version,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<Vec<u8>, SessionError> {
        let now = self.drawable_version(t)?;
        if now != *held {
            return Err(SessionError::conflict(
                Some(now),
                format!("the slide was asked for version {held}"),
            ));
        }
        let l = locale.into();
        let kept = self.decks().kept(&t.path, &now, l);
        let kept = kept.filter(|d| d.first.is_none() || d.deck.slides.len() > slide as usize);
        let drawn = match kept {
            Some(drawn) => drawn,
            None => {
                let read = || self.decks().get(&t.path, &now, l);
                self.reading(&t.path).run(read)?
            }
        };
        let slides = &drawn.deck.slides;
        let shown = slides.get(slide as usize).ok_or_else(|| {
            SessionError::invalid(
                "no_slide",
                format!("No slide {slide}: the deck has {} slides", slides.len()),
            )
        })?;
        Ok(encode(&shown.list))
    }

    /// The deck as a PDF, a page for each slide or for its notes. The labels have the language
    /// [`DeckPdfOptions::locale`]; a deck a viewer shows in that language is not drawn again.
    pub fn deck_pdf(&self, t: &Target, o: &DeckPdfOptions) -> Result<Vec<u8>, SessionError> {
        pdf::needed()?;
        let l = DeckLocale {
            language: &o.locale,
            numbers: o.numbers,
        };
        let drawn = self.drawn_deck(t, l)?;
        if drawn.deck.truncated {
            return Err(SessionError::invalid(
                "too_many_slides",
                format!("the deck has more than {} slides", drawn.deck.slides.len()),
            ));
        }
        slides_pdf(&drawn.deck, self.ports().fonts.fonts(), o)
            .map_err(|e| SessionError::invalid("pdf", e.to_string()))
    }

    /// The drawn deck itself, shared with its viewers.
    pub fn drawn_deck<'a>(
        &self,
        t: &Target,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<Arc<DrawnDeck>, SessionError> {
        let version = self.drawable_version(t)?;
        let read = || self.decks().get(&t.path, &version, locale);
        self.reading(&t.path).run(read)
    }

    /// The version of a deck the slide view draws.
    pub(crate) fn drawable_version(&self, t: &Target) -> Result<Version, SessionError> {
        check_drawable(&t.path, self.limits().deck_bytes)?;
        version_of(&t.path)
    }
}

#[cfg(test)]
#[path = "deck_view_tests.rs"]
mod tests;
