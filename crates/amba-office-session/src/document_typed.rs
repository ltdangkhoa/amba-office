//! The lines of a paragraph while someone types in it, before the file has the text:
//! [`Session::typed_lines`].

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use amba_office::docx::para_edit::text_diff;
use amba_office::docx::target::{current, within, ParaScope};
use amba_office::docx_layout::{
    TypedAsk, TypedBase, TypedError, TypedLines, TypedPlace, TypedRefusal,
};
use amba_office::text::FontLibrary;

use crate::document_cache::{extension, read_version};
use crate::{DocumentOutcome, Precondition, Session, SessionError, ShownLayout, Target, Version};

/// What [`Session::typed_lines`] answers.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedAnswer {
    /// The lines of the new texts. Whether the pages of the written file have the same is
    /// [`TypedLines::exact`].
    Lines(Box<TypedLines>),
    /// The edit refuses the text, or no page shows the paragraphs. The page waits for the layout of
    /// the written file.
    NotAlone(TypedRefusal),
}

/// Writes that are remembered while a question reads the document. A page writes some times a
/// second; after more than these the paragraphs are read again.
const MAX_STEPS: usize = 64;

/// The paragraphs someone types in.
#[derive(Default)]
enum Known {
    #[default]
    Nothing,
    /// The paragraphs, and the version of the file they are from.
    Ready(Version, Box<TypedBase>),
    /// A question reads them. These writes came meanwhile, the oldest first.
    Building(Vec<Step>),
}

/// A write that kept paragraphs can go on with.
#[derive(Clone)]
struct Step {
    from: Version,
    to: Version,
    /// What the replaced paragraphs read before it: all of them, or the first and the last one.
    expected: Vec<String>,
    ask: TypedAsk,
    /// What the paragraphs are numbered in.
    scope: ParaScope,
}

impl Step {
    /// Takes `base`, paragraphs of version `at`, over to the version it gave the file. When that is
    /// not possible, they are of no use any more.
    fn take(&self, at: &mut Version, base: &mut TypedBase, fonts: &FontLibrary) -> bool {
        let expected: Vec<&str> = self.expected.iter().map(String::as_str).collect();
        let follows = *at == self.from
            && within(&self.scope, || {
                base.reads(&self.ask, &expected) && base.follow(&self.ask, fonts).is_ok()
            });
        if follows {
            *at = self.to.clone();
        }
        follows
    }
}

/// The paragraphs one view of a document keeps for typing.
#[derive(Default)]
pub(crate) struct KeptTyped {
    /// Held for the time a paragraph takes, never while a document is read or laid out: a write
    /// waits for it. While a question reads the document, a write leaves its step here.
    known: Mutex<Known>,
    /// Held by a question from its first look to its answer, so questions that come together
    /// prepare the paragraphs once. A write never takes it.
    turn: Mutex<()>,
}

impl KeptTyped {
    fn lock(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What a question read is of no use, or it read nothing.
    fn forget(&self) {
        *self.lock() = Known::Nothing;
    }

    /// Ends the reading of a question: keeps `base`, paragraphs of version `at`, once they have gone
    /// on with the writes that came meanwhile. A write whose step comes later finds them here. After
    /// one that leaves no step they are of an older version, which the next question sees.
    fn keep(&self, mut at: Version, mut base: TypedBase, fonts: &FontLibrary) {
        loop {
            let mut known = self.lock();
            let Known::Building(steps) = &mut *known else {
                // There were too many writes.
                return;
            };
            let steps = std::mem::take(steps);
            if steps.is_empty() {
                *known = Known::Ready(at, Box::new(base));
                return;
            }
            // A write that comes now does not wait for these.
            drop(known);
            if !steps.iter().all(|s| s.take(&mut at, &mut base, fonts)) {
                return self.forget();
            }
        }
    }
}

/// A file and its view, with its kept paragraphs; the one used last first.
pub(crate) type TypedViews = Vec<((PathBuf, bool), Arc<KeptTyped>)>;

fn other_version(now: Version, asked: &Version) -> SessionError {
    SessionError::conflict(Some(now), format!("typed in version {asked}"))
}

/// The question for `texts` in place of `count` paragraphs, with the caret at `caret`: a text and
/// an offset.
pub(crate) fn typed(first: u32, count: usize, texts: &[&str], caret: (usize, usize)) -> TypedAsk {
    let place = TypedPlace {
        text: caret.0,
        offset: caret.1 as u32,
        before: false,
    };
    let texts = texts.iter().map(|t| t.to_string()).collect();
    TypedAsk::new(first, count as u32, texts, place)
}

/// Where the caret stands behind what makes `new` of `old`, when the writer of `new` did not say: with
/// this caret an edit is placed as it is without one.
pub(crate) fn typed_to(old: &str, new: &str) -> usize {
    let (from, _, typed) = text_diff(old, new);
    from + typed.chars().count()
}

/// Whether two answers for one text agree. Lines that are not exact depend on what the pages were
/// when the paragraphs were read, so those may differ.
fn agree(a: &Result<TypedLines, TypedError>, b: &Result<TypedLines, TypedError>) -> bool {
    match (a, b) {
        (Ok(a), Ok(b)) if !a.exact || !b.exact => true,
        _ => a == b,
    }
}

/// The lines of `ask`, when the paragraphs read as the page has them.
fn lines_of(
    base: &mut TypedBase,
    ask: &TypedAsk,
    fonts: &FontLibrary,
) -> Result<TypedLines, TypedError> {
    if let Some(expected) = &ask.expected {
        let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
        if !base.reads(ask, &expected) {
            return Err(TypedRefusal::Differs.into());
        }
    }
    base.type_lines(ask, fonts)
}

/// The answer to a page, or what went wrong.
fn answer(lines: Result<TypedLines, TypedError>) -> Result<TypedAnswer, SessionError> {
    match lines {
        Ok(lines) => Ok(TypedAnswer::Lines(Box::new(lines))),
        Err(TypedError::NotAlone(why)) => Ok(TypedAnswer::NotAlone(why)),
        Err(TypedError::Failed(what)) => Err(SessionError::invalid("typed_lines", what)),
    }
}

impl Session {
    /// The lines of the texts `ask` in the document of the layout `held`, for a page that shows a
    /// key before it is written. Nothing is written. A file that is no longer at that version is a
    /// [`Conflict`](SessionError::Conflict).
    ///
    /// The first question about a paragraph reads the document once, and its layout if that is not
    /// kept: asking with the text as it is, when the caret comes to a paragraph, gets that done.
    /// The questions after it take the time of the paragraph, also after this session wrote the
    /// text (typing, splits, joins, a deleted range or break, and the format of typed text).
    ///
    /// A page that says what the paragraphs read now ([`TypedAsk::expecting`]) gets no lines for
    /// others: the answer is [`TypedRefusal::Differs`].
    ///
    /// Paragraphs of a header, a footer, a text box or a note are asked about
    /// [`within`](amba_office::docx::target::within) their scope, as they are edited.
    ///
    /// Kept for this are, for each view of a document, a few paragraphs at most
    /// ([`MAX_TYPED_PARAGRAPHS`](amba_office::docx_layout::MAX_TYPED_PARAGRAPHS)), the styles and
    /// the list definitions, for as many views as documents are kept open
    /// ([`Limits::open_documents`](crate::Limits::open_documents)).
    pub fn typed_lines(
        &self,
        t: &Target,
        held: &ShownLayout,
        ask: &TypedAsk,
    ) -> Result<TypedAnswer, SessionError> {
        let fonts = self.ports().fonts.fonts();
        let kept = self.documents().typed(&t.path, held.markup);
        let _turn = kept.turn();
        let mut known = kept.lock();
        // Asked for only now: a question that waited may find paragraphs of a newer version, which
        // stay.
        let now = self.document_version(t)?;
        if now != held.version {
            return Err(other_version(now, &held.version));
        }
        let from_kept = match &mut *known {
            Known::Ready(version, base) if *version == now && base.covers(ask) => {
                Some(lines_of(base, ask, fonts))
            }
            known => {
                *known = Known::Building(Vec::new());
                None
            }
        };
        drop(known);
        if let Some(lines) = from_kept {
            if self.documents().verifies() {
                let mut new = self.typed_base(t, &now, held.markup, ask)?;
                let same = new.as_mut().map(|b| lines_of(b, ask, fonts));
                let same = same.unwrap_or_else(|why| Err((*why).into()));
                assert!(
                    agree(&lines, &same),
                    "typed lines from kept paragraphs differ in {}",
                    t.path.display()
                );
            }
            return answer(lines);
        }
        let mut base = match self.typed_base(t, &now, held.markup, ask) {
            Ok(Ok(base)) => base,
            Ok(Err(why)) => {
                kept.forget();
                return Ok(TypedAnswer::NotAlone(why));
            }
            Err(e) => {
                kept.forget();
                return Err(e);
            }
        };
        let lines = lines_of(&mut base, ask, fonts);
        kept.keep(now, base, fonts);
        answer(lines)
    }

    /// Reads what typing in these paragraphs of version `now` needs.
    fn typed_base(
        &self,
        t: &Target,
        now: &Version,
        markup: bool,
        ask: &TypedAsk,
    ) -> Result<Result<TypedBase, TypedRefusal>, SessionError> {
        // Read before anything is waited for: a write that comes later leaves a step.
        let (package, read) = read_version(&t.path)?;
        if read != *now {
            return Err(other_version(read, now));
        }
        // Where the text stands comes with the lines of the layout.
        self.documents().note_lines(&t.path);
        let laid = self
            .documents()
            .get_read(&t.path, now, markup, Some(&package))?;
        let fonts = self.ports().fonts.fonts();
        let lines = laid.lines.places();
        match TypedBase::new(&package, (&laid.doc, &lines[..]), ask, markup, fonts) {
            Ok(base) => Ok(Ok(base)),
            Err(TypedError::NotAlone(why)) => Ok(Err(why)),
            Err(TypedError::Failed(what)) => Err(SessionError::invalid("typed_lines", what)),
        }
    }

    /// Paragraphs kept for typing go on with the version a write of `ask` gave the file. Its texts
    /// took the place of `expected`: all paragraphs it replaces, or the first and the last one. What
    /// does not fit is dropped and read again when it is asked for.
    pub(crate) fn follow_typed(
        &self,
        t: &Target,
        base: &Precondition,
        expected: &[&str],
        ask: &TypedAsk,
        written: &DocumentOutcome,
    ) {
        let (Precondition::Version(base), Some(version)) = (base, &written.write.version) else {
            return;
        };
        // A `.doc` is converted again after each write, which may move its paragraphs.
        if extension(&t.path) == "doc" {
            return;
        }
        let views = self.documents().typed_views(&t.path);
        if views.is_empty() {
            return;
        }
        let step = Step {
            from: base.file(),
            to: version.clone(),
            expected: expected.iter().map(|e| e.to_string()).collect(),
            ask: ask.clone(),
            scope: current(),
        };
        for kept in views {
            let mut known = kept.lock();
            let goes_on = match &mut *known {
                Known::Nothing => true,
                Known::Ready(at, base) => step.take(at, base, self.ports().fonts.fonts()),
                Known::Building(steps) => {
                    steps.push(step.clone());
                    steps.len() <= MAX_STEPS
                }
            };
            if !goes_on {
                *known = Known::Nothing;
            }
        }
    }
}

#[cfg(test)]
#[path = "document_typed_tests.rs"]
mod tests;
