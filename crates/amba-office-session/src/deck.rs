//! Edits of slide decks: [`Session::edit_deck`] and [`Session::write_deck_from`].
//!
//! The edit itself is the caller's: it gets a `.pptx` package and gives back an edited one with
//! what it declares to have changed. The session checks the result against that, saves it in the
//! file's own format and writes it like every other file. The edits a slide editor needs are in
//! [`deck_slides`](crate::deck_slides), [`deck_text`](crate::deck_text) and
//! [`deck_objects`](crate::deck_objects).

use std::borrow::Cow;
use std::path::Path;

use amba_office::activity::{applied_pptx, pptx_slide_ids, TargetSet};
use amba_office::core_props::set_new_file_properties;
use amba_office::edit_pptx::{check_ext, is_ppt, DeckEdited};
use amba_office::gate::GateReport;
use amba_office::gate_pptx::verify_pptx_edit;
use amba_office::pptx::ops::DeckScope;

use crate::error::read_error;
use crate::held::there;
use crate::older::{self, edit_locked_ppt_with, edit_ppt_with};
use crate::same_content::same_content;
use crate::write::{port, Made, Writing};
use crate::{
    unlock, DocKind, EditReport, OpenError, Precondition, Session, SessionError, Target, WriteMeta,
    WriteOutcome,
};

/// The program a new deck names when it does not keep that of the deck it starts from.
const PROGRAM: &str = "amba-office";

/// How a deck is written.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct DeckOptions {
    /// Where the change will land, for [`SessionEvent::Intent`](crate::SessionEvent::Intent), as
    /// [`amba_office::activity::intent_pptx`] tells it from operations.
    pub places: TargetSet,
    /// The title and author that [`Session::write_deck_from`] gives the file, each possibly empty,
    /// with `amba-office` as the program that made it; `None` keeps all three of the deck it starts
    /// from. Other writes do not look at it.
    pub title_and_author: Option<(String, String)>,
}

impl DeckOptions {
    /// With this title and author, and `amba-office` as the program, for a deck made from another
    /// one.
    pub fn with_title_and_author(
        mut self,
        title: impl Into<String>,
        author: impl Into<String>,
    ) -> Self {
        self.title_and_author = Some((title.into(), author.into()));
        self
    }

    /// With the places the change will land at.
    pub fn with_places(mut self, places: TargetSet) -> Self {
        self.places = places;
        self
    }
}

/// An edited package, not checked yet.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct EditedDeck {
    /// The package.
    pub bytes: Vec<u8>,
    /// What the edit declares to have changed.
    pub scope: DeckScope,
    /// One line per applied step, in order: the text of the revision.
    pub applied: Vec<String>,
}

impl EditedDeck {
    /// The package `bytes`, what the edit declares to have changed, and one line per applied step.
    pub fn new(bytes: Vec<u8>, scope: DeckScope, applied: Vec<String>) -> Self {
        Self {
            bytes,
            scope,
            applied,
        }
    }
}

impl From<DeckEdited> for EditedDeck {
    fn from(e: DeckEdited) -> EditedDeck {
        EditedDeck {
            bytes: e.bytes,
            scope: e.scope,
            applied: e.applied,
        }
    }
}

/// What an edit of a deck did.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct DeckReport {
    /// One line per applied step, in order.
    pub applied: Vec<String>,
    /// What the edit declared to change.
    pub scope: DeckScope,
    /// The check of the new deck against the old one. For a `.ppt` it only says that the checks
    /// of the edit and of the saved file passed.
    pub gate: GateReport,
}

/// A deck, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DeckOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// What changed.
    pub report: DeckReport,
}

fn check_type(path: &Path) -> Result<(), SessionError> {
    check_ext(path).map_err(|m| SessionError::invalid("unsupported_type", m))
}

fn unverified(why: impl std::fmt::Display) -> SessionError {
    SessionError::invalid(
        "verification",
        format!("verification failed, nothing was written: {why}"),
    )
}

/// The `.pptx` form of the deck `bytes` at `path`: a `.ppt` converted (a protected one needs its
/// key, see [`unlock`]), an encrypted package decrypted, any other file as it is.
pub(crate) fn package_of(path: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, SessionError> {
    if !is_ppt(path) {
        return Ok(unlock::package(bytes)?);
    }
    let plain = unlock::plain(&bytes)?;
    let converted = older::ppt::convert(&plain);
    Ok(converted
        .map_err(|e| OpenError::refused(e.code(), &e))?
        .pptx)
}

/// Refuses to put `what` into a `.ppt`, which cannot hold it.
pub(crate) fn refuse_on_ppt(path: &Path, what: &str) -> Result<(), SessionError> {
    if !is_ppt(path) {
        return Ok(());
    }
    Err(SessionError::invalid(
        "ppt_shape_unsupported",
        format!(
            "ppt_shape_unsupported: {what} cannot be saved into a .ppt; save a .pptx copy first"
        ),
    ))
}

/// A change of a deck that its checks have passed.
struct Checked {
    bytes: Vec<u8>,
    report: DeckReport,
    /// The deck holds what it held before.
    unchanged: bool,
}

/// Edits the deck `input` and checks the result. `ppt`: it is a `.ppt`, edited in its `.pptx`
/// form and saved back into the binary, under the password it has. `compare`: find out whether
/// the edit changed anything.
fn checked(
    input: &[u8],
    ppt: bool,
    compare: bool,
    edit: impl FnOnce(&[u8]) -> Result<EditedDeck, SessionError>,
) -> Result<Checked, SessionError> {
    if !ppt {
        let edited = edit(input)?;
        let gate = verify_pptx_edit(input, &edited.bytes, &edited.scope);
        if !gate.ok {
            return Err(unverified(gate.problems.join("; ")));
        }
        return Ok(Checked {
            unchanged: compare && same_content(input, &edited.bytes),
            bytes: edited.bytes,
            report: DeckReport {
                applied: edited.applied,
                scope: edited.scope,
                gate,
            },
        });
    }
    let mut applied = Vec::new();
    let mut unchanged = false;
    let mut refused = None;
    let apply = |package: &[u8]| match edit(package) {
        Ok(e) => {
            applied = e.applied;
            unchanged = compare && same_content(package, &e.bytes);
            Ok((e.bytes, e.scope))
        }
        Err(e) => {
            let text = e.to_string();
            refused = Some(e);
            Err(text)
        }
    };
    let saved = match unlock::key_for(input)? {
        Some(key) => edit_locked_ppt_with(input, &key, apply),
        None => edit_ppt_with(input, apply, |_| {}),
    };
    match saved {
        Ok(saved) => Ok(Checked {
            bytes: saved.bytes,
            report: DeckReport {
                applied,
                scope: saved.scope,
                gate: GateReport {
                    ok: true,
                    ..GateReport::default()
                },
            },
            unchanged,
        }),
        Err(e) => Err(refused.unwrap_or_else(|| {
            if e.code.ends_with("_unsupported") {
                SessionError::invalid(e.code, e.to_string())
            } else {
                unverified(e)
            }
        })),
    }
}

/// Refuses to make a file from `from` that would be, or start from, a `.ppt`.
fn check_start(dst: &Path, from: &[u8]) -> Result<(), SessionError> {
    if !is_ppt(dst) && !from.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Ok(());
    }
    Err(SessionError::invalid(
        "unsupported_type",
        "a .ppt is edited in place only; save a .pptx copy to build from it",
    ))
}

/// Runs `edit` on the deck `from`, the content of a file named `path`, and checks the result as
/// a write would, without writing anything: a rehearsal.
pub fn check_deck_edit(
    path: &Path,
    from: &[u8],
    edit: impl FnOnce(&[u8]) -> Result<EditedDeck, SessionError>,
) -> Result<DeckReport, SessionError> {
    check_type(path)?;
    let from = unlock::package_in(from)?;
    Ok(checked(&from, is_ppt(path), false, edit)?.report)
}

/// Writes the checked change `c` of the file `t`.
fn write(s: &Session, w: Writing<'_>, t: &Target, c: Checked) -> Result<DeckOutcome, SessionError> {
    let Checked {
        bytes,
        report,
        unchanged,
    } = c;
    let write = if unchanged {
        w.finish_unchanged(EditReport::default())?
    } else {
        // The ids of a `.ppt` are not known without its `.pptx` form.
        let ids = pptx_slide_ids(&bytes).unwrap_or_default();
        let made = Made {
            bytes,
            kind: DocKind::Deck,
            summary: report.applied.join("; "),
            places: applied_pptx(&report.scope, &ids),
            whole_file: false,
            stamp: !is_ppt(&t.path),
            report: EditReport::default(),
            patch: None,
        };
        let write = w.finish(made, |_, _, _, _| {})?;
        s.decks().invalidate(&t.path);
        write
    };
    Ok(DeckOutcome { write, report })
}

impl Session {
    /// Edits a `.pptx`, `.pptm`, `.potx` or `.ppt` file and saves it in its own format.
    ///
    /// `edit` gets the deck as a `.pptx` package, also for a `.ppt`, and answers the edited
    /// package, as the functions of [`amba_office::pptx`] and [`amba_office::edit_pptx`] do. Its
    /// result is checked against what it declares to have changed. An error of `edit` is the
    /// error of the call, and nothing is written; give a refusal a code of your own with
    /// [`SessionError::invalid`]. A change a `.ppt` cannot hold is refused with a code that starts
    /// with `ppt_` and ends with `_unsupported`.
    ///
    /// An edit by the owner that leaves the content as it was is not written and keeps no
    /// revision ([`Recorded::Unchanged`](crate::Recorded::Unchanged)), so it is no step to undo.
    ///
    /// `edit` runs with the file's lock held. Keep it short, and do not write through the session
    /// in it: such a write is refused.
    pub fn edit_deck(
        &self,
        t: &Target,
        base: &Precondition,
        o: DeckOptions,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<EditedDeck, SessionError>,
    ) -> Result<DeckOutcome, SessionError> {
        check_type(&t.path)?;
        self.check_deck_size(&t.path)?;
        let mut w = self.begin(t, base, m)?;
        w.intent(o.places);
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let c = port(|| checked(now, is_ppt(&t.path), w.by_owner(), edit))?;
        write(self, w, t, c)
    }

    /// Writes the deck `from`, such as a template or another file, with `edit` applied, as the
    /// file `t`. When `t` exists, `base` must allow to write over it; its own content is not part
    /// of the result. A `.ppt` can be neither `from` nor `t`. An encrypted package as `from` gives
    /// the file its password.
    pub fn write_deck_from(
        &self,
        t: &Target,
        from: &[u8],
        base: &Precondition,
        o: DeckOptions,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<EditedDeck, SessionError>,
    ) -> Result<DeckOutcome, SessionError> {
        check_type(&t.path)?;
        let package = unlock::package_in(from)?;
        check_start(&t.path, &package)?;
        let mut w = self.begin_from(t, base, m, from)?;
        w.intent(o.places.clone());
        let named = match &o.title_and_author {
            Some((title, author)) => Cow::Owned(
                set_new_file_properties(&package, title, author, PROGRAM)
                    .map_err(|m| SessionError::invalid("not_a_deck", m))?,
            ),
            None => package,
        };
        let c = port(|| checked(&named, false, false, edit))?;
        write(self, w, t, c)
    }

    /// The file `t` as a `.pptx` package, for reading.
    pub(crate) fn deck_package(&self, t: &Target) -> Result<Vec<u8>, SessionError> {
        check_type(&t.path)?;
        package_of(&t.path, self.deck_file(t)?)
    }

    /// The bytes of the deck file `t`, decrypted when it is an encrypted package.
    pub(crate) fn deck_file(&self, t: &Target) -> Result<Vec<u8>, SessionError> {
        self.check_deck_size(&t.path)?;
        Ok(unlock::package(
            there(|| std::fs::read(&t.path)).map_err(read_error)?,
        )?)
    }

    fn check_deck_size(&self, path: &Path) -> Result<(), SessionError> {
        let size = there(|| std::fs::metadata(path)).map_err(read_error)?.len();
        let max = self.limits().deck_bytes;
        if size <= max {
            return Ok(());
        }
        Err(SessionError::over(
            "too_large",
            format!("{} is larger than {} MB", path.display(), max / 1024 / 1024),
            max,
            Some(size),
        ))
    }
}
