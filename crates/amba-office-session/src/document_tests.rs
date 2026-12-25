//! Text documents through the session: what an edit leaves on the disk and in the store, bursts
//! of typing as one revision, and what is left when something fails or the process dies halfway.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use amba_office::activity::intent_docx;
use amba_office::doc::test_writer::{sample, Pieces};
use amba_office::docx::ops::parse_ops;
use amba_office::docx::para_edit::{edit_paragraph_text, ParaError};
use amba_office::docx::test_support::{mini, part_text};
use amba_office::edit_docx::{edit_docx_bytes, edit_with, DocEdited};
use amba_office::text::FontLibrary;
use serde_json::{json, Value};

use crate::atomic::fault;
use crate::test_dir::TestDir;
use crate::test_store::{refusal, Desk};
use crate::{
    check_document_edit, lock, typing_burst, unlock, Actor, Amendment, DocKind, DocumentOptions,
    DocumentOutcome, Hash, Holder, Limits, NewRevision, OpenError, Ports, Precondition, Recorded,
    RevisionId, RevisionInfo, RevisionStore, Session, SessionError, SessionEvent, Stage,
    StoreError, Target, Version, WriteMeta,
};

const HELLO: &str = "<w:p><w:r><w:t>Hello</w:t></w:r></w:p>";
const CFB: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];

type Written = Result<DocumentOutcome, SessionError>;

fn page() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "page")
}

/// `new` typed over the first paragraph, which holds `old`.
fn type_over(input: &[u8], old: &str, new: &str) -> Result<DocEdited, SessionError> {
    match edit_paragraph_text(input, 0, old, new) {
        Ok(done) => Ok(done.edited),
        Err(ParaError::Refused(r)) => Err(SessionError::invalid(r.code(), r.message())),
        Err(ParaError::Failed(m)) => Err(SessionError::invalid("edit", m)),
    }
}

fn types_at(
    s: &Session,
    t: &Target,
    (old, new): (&str, &str),
    burst: Option<&str>,
    base: Version,
) -> Written {
    let o = DocumentOptions {
        burst,
        ..DocumentOptions::default()
    };
    let base = Precondition::Version(base);
    s.edit_document(t, &base, o, &page(), |input| type_over(input, old, new))
}

fn types(d: &Desk, old: &str, new: &str, burst: Option<&str>) -> Written {
    types_at(&d.session, &d.target, (old, new), burst, d.version())
}

/// The revision of a write that recorded one, or joined one.
fn revision(out: Written) -> RevisionId {
    let out = out.unwrap();
    out.write.recorded.revision().expect("a revision").clone()
}

fn undo(d: &Desk, rev: &RevisionId) -> Result<(), SessionError> {
    let done = d.session.undo(&d.target, rev, &d.version(), &page());
    done.map(|_| ())
}

fn ops(v: Value) -> impl Fn(&[u8]) -> Result<DocEdited, SessionError> {
    let ops = parse_ops(&v).unwrap();
    move |input| {
        edit_docx_bytes(input, &ops, false, None, false)
            .map_err(|m| SessionError::invalid("edit", m))
    }
}

/// The document's XML, of a `.doc` through its `.docx` form.
fn xml(bytes: &[u8]) -> String {
    match bytes.starts_with(&CFB) {
        true => part_text(
            &amba_office::doc::convert(bytes).unwrap().docx,
            "word/document.xml",
        ),
        false => part_text(bytes, "word/document.xml"),
    }
}

/// The text of all runs, one after the other.
fn text(bytes: &[u8]) -> String {
    let xml = xml(bytes);
    let runs = xml.split("<w:t").skip(1).filter_map(|r| r.split_once('>'));
    runs.map(|(_, r)| r.split('<').next().unwrap_or(""))
        .collect()
}

fn is_conflict<T: std::fmt::Debug>(r: Result<T, SessionError>) -> bool {
    matches!(r, Err(SessionError::Conflict { .. }))
}

/// `n` revisions that lead without a gap from the first content to the file, nothing left in the
/// folder, and an end to every announced write.
fn check(d: &Desk, n: usize) {
    let kept = d.host.kept.lock().unwrap();
    assert_eq!(kept.len(), n, "revisions");
    let mut at = Hash::of(&d.original);
    for k in &*kept {
        assert_eq!(k.info.kind, DocKind::Document);
        assert_eq!(k.info.before_hash, at);
        at = k.info.after_hash.unwrap();
    }
    assert_eq!(at, Hash::of(&d.bytes()), "the last revision is the file");
    let name = d.path.file_name().unwrap().to_str().unwrap();
    assert_eq!(d.names(), [name]);
    let told = d.host.told();
    let count = |what| told.iter().filter(|t| **t == what).count();
    assert_eq!(count("intent"), count("written") + count("dropped"));
}

#[test]
fn an_edit_is_checked_recorded_and_undone_byte_for_byte() {
    let d = Desk::new("a.docx", mini(HELLO));
    let v = json!([{ "op": "set_text", "block": 1, "text": "Goodbye" }]);
    let o = DocumentOptions::default().with_places(intent_docx(&parse_ops(&v).unwrap()));
    let base = Precondition::Version(d.version());
    let out = d
        .session
        .edit_document(&d.target, &base, o, &page(), ops(v))
        .unwrap();
    assert!(xml(&d.bytes()).contains("Goodbye"));
    assert_eq!(out.write.version, Some(d.version()));
    assert_eq!(out.write.bytes_written, d.bytes().len());
    assert_eq!((out.report.blocks_before, out.report.blocks_after), (1, 1));
    assert_eq!(out.report.applied.len(), 1);
    assert!(out.report.gate.ok);
    let places = |e: &SessionEvent| match e {
        SessionEvent::Intent { places, .. } | SessionEvent::Written { places, .. } => {
            places.targets.len()
        }
        e => panic!("{e:?}"),
    };
    let events = d.host.events.lock().unwrap().clone();
    assert_eq!(events.iter().map(places).collect::<Vec<_>>(), [1, 1]);
    check(&d, 1);
    undo(&d, out.write.recorded.revision().unwrap()).unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
    check(&d, 2);
}

#[test]
fn a_doc_stays_a_doc_and_is_undone_byte_for_byte() {
    let d = Desk::new("a.doc", sample(Pieces::Unicode));
    let set = |v: Value| {
        let o = DocumentOptions::default();
        d.session
            .edit_document(&d.target, &Precondition::Any, o, &page(), ops(v))
    };
    let out = set(json!([{ "op": "set_text", "block": 3, "text": "Tóm tắt năm" }])).unwrap();
    let saved = d.bytes();
    assert!(saved.starts_with(&CFB) && xml(&saved).contains("Tóm tắt năm"));
    let (code, text) = refusal(set(json!([{ "op": "set_page", "size": "A5" }])));
    assert_eq!(code, "doc_section_unsupported");
    assert!(text.starts_with("doc_section_unsupported: "), "{text}");
    assert!(d.bytes() == saved);
    check(&d, 1);

    // Tracked changes have no place in a `.doc` yet.
    let o = DocumentOptions::default();
    let tracked = |input: &[u8]| {
        let ops =
            parse_ops(&json!([{ "op": "set_text", "block": 3, "text": "Theo dõi" }])).unwrap();
        edit_docx_bytes(input, &ops, true, None, false).map_err(|m| SessionError::invalid("e", m))
    };
    let refused = d
        .session
        .edit_document(&d.target, &Precondition::Any, o, &page(), tracked);
    assert_eq!(refusal(refused).0, "doc_revision_unsupported");
    assert!(d.bytes() == saved);
    undo(&d, out.write.recorded.revision().unwrap()).unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
    check(&d, 2);
}

#[test]
fn a_protected_doc_keeps_its_password() {
    use amba_office::offcrypto::{lock_new, Method};
    let password = "session-doc-1";
    let locked = lock_new(&sample(Pieces::Unicode), Method::CryptoApi, password).unwrap();
    let d = Desk::new("a.doc", locked);
    let v = json!([{ "op": "set_text", "block": 3, "text": "Tóm tắt năm" }]);
    let set = || {
        let (o, base) = (DocumentOptions::default(), Precondition::Any);
        d.session
            .edit_document(&d.target, &base, o, &page(), ops(v.clone()))
    };
    let refused = set();
    assert!(
        matches!(refused, Err(SessionError::Open(OpenError::Locked(_)))),
        "{refused:?}"
    );
    assert!(d.bytes() == d.original);
    unlock::try_password(&d.bytes(), password).unwrap();
    let rev = revision(set());
    assert!(unlock::is_protected(&d.bytes()));
    assert!(xml(&unlock::plain(&d.bytes()).unwrap()).contains("Tóm tắt năm"));
    undo(&d, &rev).unwrap();
    assert!(d.bytes() == d.original);
}

/// What the edit did not declare stops the write, as does an error of its own.
#[test]
fn refused_edits_change_nothing() {
    let d = Desk::new("a.docx", mini(HELLO));
    let sneaky = |input: &[u8]| {
        let two = mini(&format!("{HELLO}{HELLO}"));
        let mut e = type_over(input, "Hello", "Hello!")?;
        e.bytes = two;
        Ok(e)
    };
    let edit = |f: &dyn Fn(&[u8]) -> Result<DocEdited, SessionError>| {
        let o = DocumentOptions::default();
        d.session
            .edit_document(&d.target, &Precondition::Any, o, &page(), f)
    };
    let (code, text) = refusal(edit(&sneaky));
    assert_eq!(code, "verification");
    assert!(text.starts_with("verification failed, nothing was written: "));
    let own = edit(&|_| Err(SessionError::invalid("mine", "no")));
    assert_eq!(refusal(own), ("mine".into(), "no".into()));
    // An edit that writes would wait for the lock it holds.
    let nested = edit(&|input| {
        let t = Target::without_revisions(d.dir.path().join("b.docx"));
        d.session
            .replace(&t, input.to_vec(), &Precondition::MustNotExist, &page())?;
        type_over(input, "Hello", "Hello!")
    });
    assert!(matches!(
        nested,
        Err(SessionError::Failed {
            stage: Stage::Lock,
            ..
        })
    ));
    let bad = types(&d, "Hello", "Hello!", Some("../b"));
    assert_eq!(refusal(bad).0, "bad_burst");
    let other = Target::new(d.dir.path().join("a.txt"), "a.txt");
    let o = DocumentOptions::default();
    let bad = d
        .session
        .edit_document(&other, &Precondition::Any, o, &page(), |_| unreachable!());
    assert_eq!(refusal(bad).0, "unsupported_type");
    assert!(d.bytes() == d.original);
    check(&d, 0);

    let limits = Limits::default().with_document_bytes(10);
    let small = Desk::with("a.docx", mini(HELLO), limits);
    let refused = types(&small, "Hello", "Hello!", None);
    assert_eq!(refusal(refused).0, "too_large");
}

#[test]
fn a_change_from_outside_is_never_written_over() {
    let foreign = mini("<w:p><w:r><w:t>Theirs</w:t></w:r></w:p>");
    let d = Desk::new("a.docx", mini(HELLO));
    let seen = d.version();
    std::fs::write(&d.path, &foreign).unwrap();
    let old = types_at(&d.session, &d.target, ("Hello", "Hi"), None, seen);
    assert!(is_conflict(old));
    assert!(d.bytes() == foreign && d.host.kept.lock().unwrap().is_empty());

    // Between the check and the rename, in the middle of a burst.
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    let ours = Hash::of(&d.bytes());
    let (path, theirs) = (d.path.clone(), foreign.clone());
    fault::on_rename(move || std::fs::write(path, theirs).unwrap());
    assert!(is_conflict(types(&d, "Hello a", "Hello ab", Some("b1"))));
    assert!(d.bytes() == foreign);
    assert!(is_conflict(undo(&d, &rev)), "the undo would lose theirs");
    assert!(d.bytes() == foreign);
    {
        let kept = d.host.kept.lock().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].info.after_hash, Some(ours), "ends at our write");
    }
    // Typing goes on in their file, as a step of its own.
    let next = revision(types(&d, "Theirs", "Theirs!", Some("b1")));
    assert_ne!(next, rev);
    undo(&d, &next).unwrap();
    assert!(d.bytes() == foreign, "byte for byte");
}

/// A write by the person waits a moment for another one. An agent's claim is an answer at once.
#[test]
fn a_write_waits_for_the_one_before_it() {
    let limits = Limits::default().with_owner_wait(Duration::from_secs(20));
    let d = Desk::with("a.docx", mini(HELLO), limits);
    let (path, (held, is_held)) = (d.path.clone(), channel());
    let other = std::thread::spawn(move || {
        let _lock = lock::lock(&path).unwrap();
        held.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(80));
    });
    is_held.recv().unwrap();
    types(&d, "Hello", "Hello a", None).unwrap();
    other.join().unwrap();
    check(&d, 1);

    let d = Desk::with(
        "a.docx",
        mini(HELLO),
        Limits::default().with_owner_wait(Duration::from_millis(10)),
    );
    let (path, (held, is_held)) = (d.path.clone(), channel());
    let (free, freed) = channel::<()>();
    let other = std::thread::spawn(move || {
        let _lock = lock::lock(&path).unwrap();
        held.send(()).unwrap();
        let _ = freed.recv();
    });
    is_held.recv().unwrap();
    let busy = types(&d, "Hello", "Hello a", None);
    assert!(matches!(busy, Err(SessionError::Busy { .. })), "{busy:?}");
    free.send(()).unwrap();
    other.join().unwrap();
    d.host.on_check(|_, _| Err(Holder::named("agent")));
    let busy = types(&d, "Hello", "Hello a", None);
    assert_eq!(
        busy.unwrap_err(),
        SessionError::busy(Holder::named("agent"))
    );
    assert!(d.bytes() == d.original);
}

// ── Bursts ───────────────────────────────────────────────────────────────────

/// Types `keys` one by one after `text`; the text then, and the revision of each write.
fn burst(d: &Desk, text: &str, keys: &str, id: &str) -> (String, Vec<RevisionId>) {
    let mut text = text.to_string();
    let mut ids = Vec::new();
    for c in keys.chars() {
        let next = format!("{text}{c}");
        ids.push(revision(types(d, &text, &next, Some(id))));
        text = next;
    }
    (text, ids)
}

#[test]
fn a_burst_is_one_step_to_undo() {
    for (name, original) in [("a.docx", mini(HELLO)), ("a.doc", sample(Pieces::Unicode))] {
        let first = if name == "a.doc" {
            "Báo cáo quý"
        } else {
            "Hello"
        };
        let d = Desk::new(name, original);
        let (text, one) = burst(&d, first, " world", "b1");
        assert!(one.iter().all(|id| *id == one[0]), "{name}: {one:?}");
        check(&d, 1);
        let middle = d.bytes();
        let (_, two) = burst(&d, &text, "!?", "b2");
        assert_ne!(one[0], two[0], "another burst is another step");
        check(&d, 2);
        assert!(is_conflict(undo(&d, &one[0])), "the later one goes first");
        undo(&d, &two[1]).unwrap();
        assert!(d.bytes() == middle, "{name}: byte for byte");
        undo(&d, &one[0]).unwrap();
        assert!(d.bytes() == d.original, "{name}: byte for byte");
        check(&d, 4);
    }
}

/// Every other write ends a burst, also one that leaves the bytes the burst wrote.
#[test]
fn other_writes_end_a_burst() {
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    let same = d.bytes();
    let base = Precondition::Hash(Hash::of(&same));
    d.session
        .replace(&d.target, same.clone(), &base, &page())
        .unwrap();
    assert!(d.bytes() == same);
    let next = revision(types(&d, "Hello a", "Hello ab", Some("b1")));
    assert_ne!(rev, next);
    undo(&d, &next).unwrap();
    assert!(d.bytes() == same);
    let after_undo = revision(types(&d, "Hello a", "Hello ab", Some("b1")));
    assert_ne!(next, after_undo);
    let no_burst = revision(types(&d, "Hello ab", "Hello abc", None));
    let last = revision(types(&d, "Hello abc", "Hello abcd", Some("b1")));
    assert!(no_burst != after_undo && last != after_undo);
}

/// The file first, the revision after it.
#[test]
fn the_file_is_written_before_the_revision_moves() {
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    let before = d.bytes();
    let (path, (send, seen)) = (d.path.clone(), channel());
    d.host.on_amend(move || {
        send.send(std::fs::read(&path).unwrap()).unwrap();
        Ok(())
    });
    let out = types(&d, "Hello a", "Hello ab", Some("b1")).unwrap();
    assert_eq!(out.write.recorded, Recorded::Amended(rev));
    let at_amend = seen.try_recv().expect("amended once");
    assert!(at_amend != before && at_amend == d.bytes());
    check(&d, 1);
}

/// The revision of a burst is touched only once its write has happened.
#[test]
fn a_full_disk_leaves_the_file_and_the_burst_as_they_were() {
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    let before = d.bytes();
    fault::fill_disk();
    let failed = types(&d, "Hello a", "Hello ab", Some("b1"));
    assert!(
        matches!(
            failed,
            Err(SessionError::Failed {
                stage: Stage::Write,
                ..
            })
        ),
        "{failed:?}"
    );
    assert!(d.bytes() == before);
    assert!(d.host.abandoned.lock().unwrap().is_empty(), "kept");
    check(&d, 1);
    // The next write is a step of its own, and both can be undone.
    let next = revision(types(&d, "Hello a", "Hello ab", Some("b1")));
    assert_ne!(rev, next);
    undo(&d, &next).unwrap();
    undo(&d, &rev).unwrap();
    assert!(d.bytes() == d.original);
}

#[test]
fn a_store_that_cannot_amend_gets_a_revision_for_every_write() {
    let d = Desk::new("a.docx", mini(HELLO));
    d.host.no_amend.store(true, Ordering::Relaxed);
    let (_, ids) = burst(&d, "Hello", "abc", "b1");
    check(&d, 3);
    for id in ids.iter().rev() {
        undo(&d, id).unwrap();
    }
    assert!(d.bytes() == d.original);
}

/// The write has happened, so it is no error. It gets a revision of its own.
#[test]
fn a_store_that_fails_to_amend_loses_no_step() {
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    d.host.on_amend(|| Err(StoreError::Failed("no".into())));
    let own = revision(types(&d, "Hello a", "Hello ab", Some("b1")));
    assert_ne!(rev, own);
    check(&d, 2);
    undo(&d, &own).unwrap();
    undo(&d, &rev).unwrap();
    assert!(d.bytes() == d.original);

    // Nothing can be stored any more: the text stays, and the answer says that it has no undo.
    let d = Desk::new("a.docx", mini(HELLO));
    let rev = revision(types(&d, "Hello", "Hello a", Some("b1")));
    d.host.on_amend(|| Err(StoreError::Failed("no".into())));
    d.host.on_record(|_| Err(StoreError::Failed("no".into())));
    let out = types(&d, "Hello a", "Hello ab", Some("b1")).unwrap();
    assert_eq!(out.write.recorded, Recorded::No);
    let kept = d.bytes();
    assert!(text(&kept).contains("Hello ab"));
    assert!(is_conflict(undo(&d, &rev)));
    // The next one is refused before it is written.
    let refused = types(&d, "Hello ab", "Hello abc", Some("b1"));
    assert!(matches!(
        refused,
        Err(SessionError::Failed {
            stage: Stage::Record,
            ..
        })
    ));
    assert!(d.bytes() == kept);
}

// ── A process that dies ──────────────────────────────────────────────────────

/// A store of one file on disk, so that a second process finds what a killed one left.
struct DiskStore {
    dir: PathBuf,
    /// Runs before a revision is amended.
    on_amend: fn(),
}

impl DiskStore {
    fn read(&self, id: &RevisionId, what: &str) -> Result<Vec<u8>, StoreError> {
        std::fs::read(self.dir.join(format!("{id}.{what}"))).map_err(|_| StoreError::NotFound)
    }

    fn end(&self, id: &RevisionId) -> Result<Hash, StoreError> {
        let text = String::from_utf8(self.read(id, "end")?).unwrap();
        text.parse().map_err(|_| StoreError::Damaged)
    }
}

impl RevisionStore for DiskStore {
    fn record(&self, r: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError> {
        let id = RevisionId::new(uuid::Uuid::new_v4().simple().to_string());
        std::fs::write(self.dir.join(format!("{id}.old")), r.before).unwrap();
        std::fs::write(self.dir.join(format!("{id}.end")), r.after_hash.to_string()).unwrap();
        Ok(Some(id))
    }

    fn abandon(&self, _: &str, _: &RevisionId) -> Result<(), StoreError> {
        unreachable!("no write fails here")
    }

    fn info(&self, _: &str, id: &RevisionId) -> Result<RevisionInfo, StoreError> {
        let before = Hash::of(&self.read(id, "old")?);
        let (actor, kind) = (Actor::Owner, DocKind::Document);
        Ok(RevisionInfo::new(actor, before, Some(self.end(id)?), kind))
    }

    fn snapshot(&self, _: &str, id: &RevisionId) -> Result<Vec<u8>, StoreError> {
        self.read(id, "old")
    }

    fn bytes_with_hash(&self, _: &str, hash: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        let files = std::fs::read_dir(&self.dir).unwrap();
        let mut old = files
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "old"))
            .map(|p| std::fs::read(p).unwrap());
        Ok(old.find(|b| Hash::of(b) == *hash))
    }

    fn can_amend(&self) -> bool {
        true
    }

    fn amend(&self, a: Amendment<'_>) -> Result<(), StoreError> {
        (self.on_amend)();
        assert_eq!(self.end(a.id)?, a.from);
        let end = self.dir.join(format!("{}.end", a.id));
        std::fs::write(end, a.after_hash.to_string()).unwrap();
        Ok(())
    }
}

fn disk_session(dir: PathBuf, on_amend: fn()) -> Session {
    let store = Arc::new(DiskStore { dir, on_amend });
    let ports = Ports::new(FontLibrary::bundled()).with_revisions(store);
    Session::new(ports, Limits::default())
}

fn hold() {
    println!("\nheld");
    loop {
        std::thread::park();
    }
}

/// The second write of a burst, held and killed by the test below.
#[test]
#[ignore = "run by a_burst_killed_halfway_is_undone_right_or_not_at_all"]
fn killed_burst() {
    let Ok(dir) = std::env::var("AMBA_SESSION_KILL_BURST") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let path = dir.join("a.docx");
    let written = std::env::var("AMBA_SESSION_KILL_AFTER").is_ok();
    let s = disk_session(dir.join("old"), if written { hold } else { || () });
    let t = Target::new(&*path, "a.docx");
    let version = || Version::of_file(&path).unwrap();
    let one = ("Hello", "Hello a");
    types_at(&s, &t, one, Some("b1"), version()).unwrap();
    std::fs::copy(&path, dir.join("one.docx")).unwrap();
    if !written {
        fault::on_rename(hold);
    }
    let _ = types_at(&s, &t, ("Hello a", "Hello ab"), Some("b1"), version());
    unreachable!("held before");
}

/// The process dies before the file is replaced, or after it and before the revision of the burst
/// is moved. In the first case the undo gives the original back. In the second the file is newer
/// than the revision says: the undo refuses and touches nothing. Never are wrong bytes written.
#[test]
fn a_burst_killed_halfway_is_undone_right_or_not_at_all() {
    for written in [false, true] {
        let dir = TestDir::new();
        let original = mini(HELLO);
        let path = dir.file("a.docx", &original);
        let old = dir.path().join("old");
        std::fs::create_dir(&old).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "document_tests::killed_burst"])
            .args(["--ignored", "--nocapture"])
            .env("AMBA_SESSION_KILL_BURST", dir.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if written {
            child.env("AMBA_SESSION_KILL_AFTER", "1");
        }
        let mut child = child.spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|l| l.unwrap() == "held"), "the write got there");
        child.kill().unwrap();
        child.wait().unwrap();

        let bytes = || std::fs::read(&path).unwrap();
        let version = || Version::of_file(&path).unwrap();
        let one = std::fs::read(dir.path().join("one.docx")).unwrap();
        let s = disk_session(old.clone(), || ());
        let t = Target::new(&*path, "a.docx");
        let ids: Vec<RevisionId> = std::fs::read_dir(&old)
            .unwrap()
            .filter_map(|f| {
                let name = f.unwrap().file_name().into_string().unwrap();
                name.strip_suffix(".end").map(RevisionId::new)
            })
            .collect();
        assert_eq!(ids.len(), 1, "one revision for the burst");
        let store = DiskStore {
            dir: old.clone(),
            on_amend: || (),
        };
        assert_eq!(store.end(&ids[0]).unwrap(), Hash::of(&one), "not moved yet");
        let left = bytes();
        if !written {
            assert!(left == one, "wholly the old file");
            s.undo(&t, &ids[0], &version(), &page()).unwrap();
            assert!(bytes() == original, "byte for byte");
            continue;
        }
        assert!(text(&left).contains("Hello ab"), "wholly the new file");
        assert!(is_conflict(s.undo(&t, &ids[0], &version(), &page())));
        assert!(bytes() == left, "nothing was written");
        // Typing goes on as a new step, whose undo stops where the crash was.
        let more = ("Hello ab", "Hello abc");
        let next = revision(types_at(&s, &t, more, Some("b1"), version()));
        assert_ne!(next, ids[0]);
        s.undo(&t, &next, &version(), &page()).unwrap();
        assert!(bytes() == left);
        assert!(is_conflict(s.undo(&t, &ids[0], &version(), &page())));
        // What was there before the burst is still kept.
        assert!(store.snapshot("a.docx", &ids[0]).unwrap() == original);
    }
}

// ── From another file, and without writing ───────────────────────────────────

#[test]
fn a_document_from_another_one() {
    let d = Desk::new("a.docx", mini(HELLO));
    let from = mini("<w:p><w:r><w:t>Template</w:t></w:r></w:p>");
    let write = |name: &str, from: &[u8], base: Precondition, text: &str| {
        let t = Target::new(d.dir.path().join(name), name);
        let v = json!([{ "op": "set_text", "block": 1, "text": text }]);
        let o = DocumentOptions::default();
        d.session
            .write_document_from(&t, from, &base, o, &page(), ops(v))
    };
    let new = || Precondition::MustNotExist;
    let out = write("new.docx", &from, new(), "Letter").unwrap();
    assert_eq!(out.write.recorded, Recorded::NewFile);
    let made = std::fs::read(d.dir.path().join("new.docx")).unwrap();
    assert!(xml(&made).contains("Letter"));
    assert!(is_conflict(write("new.docx", &from, new(), "Again")));
    std::fs::remove_file(d.dir.path().join("new.docx")).unwrap();

    // Over a file: that one's bytes are kept.
    let rev = revision(write("a.docx", &from, Precondition::Any, "Letter"));
    undo(&d, &rev).unwrap();
    assert!(d.bytes() == d.original);
    check(&d, 2);

    // The older format becomes the newer one, not the other way round.
    let doc = sample(Pieces::Unicode);
    write("b.docx", &doc, new(), "Thư").unwrap();
    let made = std::fs::read(d.dir.path().join("b.docx")).unwrap();
    assert!(made.starts_with(b"PK") && xml(&made).contains("Thư"));
    write("c.doc", &doc, new(), "Thư").unwrap();
    let made = std::fs::read(d.dir.path().join("c.doc")).unwrap();
    assert!(made.starts_with(&CFB) && xml(&made).contains("Thư"));
    let refused = write("d.doc", &from, new(), "Letter");
    assert_eq!(refusal(refused).0, "unsupported_type");
    assert!(!d.dir.path().join("d.doc").exists());
}

#[test]
fn a_rehearsal_refuses_what_the_write_refuses() {
    let d = Desk::new("a.docx", mini(HELLO));
    let good = json!([{ "op": "set_text", "block": 1, "text": "Bye" }]);
    let report = check_document_edit(&d.path, &d.bytes(), ops(good.clone())).unwrap();
    assert_eq!((report.applied.len(), report.blocks_after), (1, 1));
    let refused = check_document_edit(&d.path, &d.bytes(), |input| {
        let parsed = parse_ops(&good).unwrap();
        // A change that no operation declared.
        let hook = |doc: &mut amba_office::docx::Document| doc.clear_body().map(|_| ());
        edit_with(input, &parsed, false, None, false, hook)
            .map_err(|m| SessionError::invalid("edit", m))
    });
    assert_eq!(refusal(refused).0, "verification");
    let doc = d.dir.path().join("b.doc");
    let page_size = json!([{ "op": "set_page", "size": "A5" }]);
    let refused = check_document_edit(&doc, &sample(Pieces::Unicode), ops(page_size));
    assert_eq!(refusal(refused).0, "doc_section_unsupported");
    assert!(d.bytes() == d.original);
    check(&d, 0);
}

#[test]
fn ids_of_bursts() {
    let longest = "x".repeat(typing_burst::MAX_BURST_ID);
    for good in ["b1", "a-b_c.9", longest.as_str()] {
        assert!(typing_burst::valid_id(good), "{good}");
    }
    let long = format!("{longest}x");
    for bad in ["", "../b", "a b", "é", long.as_str()] {
        assert!(!typing_burst::valid_id(bad), "{bad}");
    }
}

/// Only the person's own burst goes on: an agent with the same id starts its own revision.
#[test]
fn a_burst_belongs_to_who_types_it() {
    let d = Desk::new("a.docx", mini(HELLO));
    let mine = revision(types(&d, "Hello", "Hello a", Some("b1")));
    let actor = Actor::agent("agent", None);
    let meta = WriteMeta::new(&actor, "edit");
    let o = DocumentOptions::default().with_burst("b1");
    let out = d
        .session
        .edit_document(&d.target, &Precondition::Any, o, &meta, |input| {
            type_over(input, "Hello a", "Hello ab")
        });
    assert_ne!(revision(out), mine);
    check(&d, 2);
}
