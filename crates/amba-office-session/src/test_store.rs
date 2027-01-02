//! A revision store, guard and listener in memory for the write tests, and the checks that hold
//! after every one of them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use amba_office::text::FontLibrary;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::ViewWorkbook;

use crate::test_dir::TestDir;
use crate::{
    Actor, Amendment, BusyGuard, BusyPhase, DocKind, EventSink, Hash, Holder, Limits, NewRevision,
    OpsOptions, Ports, Precondition, RevisionId, RevisionInfo, RevisionStore, Session,
    SessionError, SessionEvent, StoreError, Target, Version, WriteMeta,
};

#[derive(Clone)]
pub(crate) struct Kept {
    pub id: RevisionId,
    key: String,
    before: Vec<u8>,
    pub info: RevisionInfo,
    pub summary: String,
    pub cells: usize,
    pub protected: bool,
}

type OnRecord = Box<dyn FnMut(&Actor) -> Result<(), StoreError> + Send>;
type OnAmend = Box<dyn FnMut() -> Result<(), StoreError> + Send>;
type OnCheck = Box<dyn FnMut(&Actor, BusyPhase) -> Result<(), Holder> + Send>;
type OnEvent = Box<dyn FnMut(&SessionEvent) + Send>;

/// The app's side of a session: what it was told, and what it does when it is told.
#[derive(Default)]
pub(crate) struct Host {
    pub kept: Mutex<Vec<Kept>>,
    pub abandoned: Mutex<Vec<RevisionId>>,
    pub events: Mutex<Vec<SessionEvent>>,
    on_record: Mutex<Option<OnRecord>>,
    on_amend: Mutex<Option<OnAmend>>,
    /// The store is one of those that cannot amend.
    pub no_amend: AtomicBool,
    /// It keeps its records in memory, so it takes text of files with a password.
    pub takes_protected: AtomicBool,
    on_check: Mutex<Option<OnCheck>>,
    on_event: Mutex<Option<OnEvent>>,
}

impl Host {
    pub fn on_record(&self, f: impl FnMut(&Actor) -> Result<(), StoreError> + Send + 'static) {
        *self.on_record.lock().unwrap() = Some(Box::new(f));
    }

    /// Before a revision is amended.
    pub fn on_amend(&self, f: impl FnMut() -> Result<(), StoreError> + Send + 'static) {
        *self.on_amend.lock().unwrap() = Some(Box::new(f));
    }

    pub fn on_check(
        &self,
        f: impl FnMut(&Actor, BusyPhase) -> Result<(), Holder> + Send + 'static,
    ) {
        *self.on_check.lock().unwrap() = Some(Box::new(f));
    }

    pub fn on_event(&self, f: impl FnMut(&SessionEvent) + Send + 'static) {
        *self.on_event.lock().unwrap() = Some(Box::new(f));
    }

    /// What happened, in short: `intent`, `written`, `dropped`.
    pub fn told(&self) -> Vec<&'static str> {
        let short = |e: &SessionEvent| match e {
            SessionEvent::Intent { .. } => Some("intent"),
            SessionEvent::Written { .. } => Some("written"),
            SessionEvent::Dropped { .. } => Some("dropped"),
            _ => None,
        };
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(short)
            .collect()
    }
}

impl RevisionStore for Host {
    fn record(&self, r: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError> {
        assert_eq!(Hash::of(r.before), r.before_hash);
        if let Some(f) = &mut *self.on_record.lock().unwrap() {
            f(r.meta.actor)?;
        }
        let mut kept = self.kept.lock().unwrap();
        let id = RevisionId::new(format!("r{}", uuid::Uuid::new_v4().simple()));
        kept.push(Kept {
            id: id.clone(),
            key: r.key.to_string(),
            before: r.before.to_vec(),
            info: RevisionInfo::new(
                r.meta.actor.clone(),
                r.before_hash,
                Some(r.after_hash),
                r.kind,
            ),
            summary: r.summary,
            cells: r.cells.len(),
            protected: r.protected,
        });
        Ok(Some(id))
    }

    fn abandon(&self, key: &str, id: &RevisionId) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        kept.retain(|k| !(k.key == key && k.id == *id));
        self.abandoned.lock().unwrap().push(id.clone());
        Ok(())
    }

    fn info(&self, key: &str, id: &RevisionId) -> Result<RevisionInfo, StoreError> {
        let kept = self.kept.lock().unwrap();
        let found = kept.iter().find(|k| k.key == key && k.id == *id);
        found.map(|k| k.info.clone()).ok_or(StoreError::NotFound)
    }

    fn snapshot(&self, key: &str, id: &RevisionId) -> Result<Vec<u8>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let found = kept.iter().find(|k| k.key == key && k.id == *id);
        found.map(|k| k.before.clone()).ok_or(StoreError::NotFound)
    }

    fn bytes_with_hash(&self, key: &str, hash: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let found = kept
            .iter()
            .find(|k| k.key == key && k.info.before_hash == *hash);
        Ok(found.map(|k| k.before.clone()))
    }

    fn takes_protected_content(&self) -> bool {
        self.takes_protected.load(Ordering::Relaxed)
    }

    fn can_amend(&self) -> bool {
        !self.no_amend.load(Ordering::Relaxed)
    }

    fn amend(&self, a: Amendment<'_>) -> Result<(), StoreError> {
        assert!(self.can_amend(), "never asked");
        assert_eq!(Hash::of(a.after), a.after_hash);
        if let Some(f) = &mut *self.on_amend.lock().unwrap() {
            f()?;
        }
        let mut kept = self.kept.lock().unwrap();
        let found = kept.iter_mut().find(|k| k.key == a.key && k.id == *a.id);
        let kept = found.ok_or(StoreError::NotFound)?;
        assert_eq!(kept.info.after_hash, Some(a.from));
        kept.info.after_hash = Some(a.after_hash);
        Ok(())
    }
}

impl BusyGuard for Host {
    fn check(&self, _: &Path, actor: &Actor, phase: BusyPhase) -> Result<(), Holder> {
        match &mut *self.on_check.lock().unwrap() {
            Some(f) => f(actor, phase),
            None => Ok(()),
        }
    }
}

impl EventSink for Host {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event.clone());
        if let Some(f) = &mut *self.on_event.lock().unwrap() {
            f(&event);
        }
    }
}

pub(crate) fn host_session(limits: Limits) -> (Session, Arc<Host>) {
    let host = Arc::new(Host::default());
    let ports = Ports::new(FontLibrary::bundled())
        .with_events(host.clone())
        .with_revisions(host.clone())
        .with_busy(host.clone());
    (Session::new(ports, limits), host)
}

/// The workbook of the test writer with the number of a spreadsheet that calculates. The writer's own
/// says that no formula was calculated, and then the first edit calculates all of them.
pub(crate) fn as_saved(book: Vec<u8>) -> Vec<u8> {
    let mut p = amba_office::verifier::package::Package::open(book).unwrap();
    let xml = p.read_str("xl/workbook.xml").unwrap();
    assert!(xml.contains("124519"), "{xml}");
    p.write(
        "xl/workbook.xml",
        xml.replace("124519", "191029").into_bytes(),
    );
    p.save().unwrap()
}

/// A file of a scratch folder under a session that records everything.
pub(crate) struct Desk {
    pub dir: TestDir,
    pub session: Session,
    pub host: Arc<Host>,
    pub target: Target,
    pub path: PathBuf,
    pub original: Vec<u8>,
}

impl Desk {
    pub fn new(name: &str, bytes: Vec<u8>) -> Desk {
        Desk::with(name, bytes, Limits::default())
    }

    pub fn with(name: &str, bytes: Vec<u8>, limits: Limits) -> Desk {
        let dir = TestDir::new();
        let path = dir.file(name, &bytes);
        let (session, host) = host_session(limits);
        Desk {
            target: Target::new(&*path, name),
            dir,
            session,
            host,
            path,
            original: bytes,
        }
    }

    pub fn version(&self) -> Version {
        Version::of_file(&self.path).unwrap()
    }

    pub fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap()
    }

    /// The names in the folder: a temporary file would show here.
    pub fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.dir.path()).unwrap();
        let mut n: Vec<String> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        n.sort();
        n
    }

    /// The open view of the file, as the planners take it.
    pub fn view(&self) -> Arc<ViewWorkbook> {
        self.session.views().get(&self.path).unwrap()
    }

    /// Applies planned operations as the owner, then undoes them in one step: the file is the
    /// original again, byte for byte. Answers what was saved in between.
    pub fn apply_and_undo(&self, ops: &[Op]) -> ViewWorkbook {
        let meta = WriteMeta::new(&Actor::Owner, "grid");
        let base = Precondition::Version(self.version());
        let options = OpsOptions::default();
        let out = self
            .session
            .apply_ops(&self.target, ops, &base, options, &meta)
            .unwrap();
        let saved = self.bytes();
        assert!(saved != self.original);
        self.check(1);
        let rev = out.recorded.revision().unwrap();
        self.session
            .undo(&self.target, rev, &self.version(), &meta)
            .unwrap();
        assert!(self.bytes() == self.original, "byte for byte");
        self.check(2);
        ViewWorkbook::from_bytes(saved).unwrap()
    }

    /// Nothing of a write is left: the bytes, the folder, the revisions.
    pub fn assert_untouched(&self) {
        assert!(self.bytes() == self.original, "the file is as it was");
        self.check(0);
    }

    /// What must hold after any history of writes, of which `writes` changed the file:
    ///
    /// 1. each revision starts where the one before it ended, the last ends at the file;
    /// 2. a revision names the actor that wrote, so none of the owner's names a run;
    /// 3. the listener heard of the writes in the order of the revisions;
    /// 4. the file opens, and the package is sound;
    /// 5. no temporary file is left, and every announced write ended.
    pub fn check(&self, writes: usize) {
        let kept = self.host.kept.lock().unwrap().clone();
        assert_eq!(kept.len(), writes, "revisions");
        let mut at = Hash::of(&self.original);
        for k in &kept {
            assert_eq!(
                k.info.before_hash, at,
                "{} follows the last write",
                k.summary
            );
            at = k.info.after_hash.unwrap();
        }
        assert_eq!(at, Hash::of(&self.bytes()), "the last revision is the file");

        let events = self.host.events.lock().unwrap().clone();
        let mut open = None;
        let mut last = 0;
        let mut written = Vec::new();
        for e in &events {
            match e {
                SessionEvent::Intent { seq, .. } => {
                    assert!(open.is_none(), "one write at a time: {seq} in {open:?}");
                    assert!(*seq > last, "{seq} after {last}");
                    (open, last) = (Some(*seq), *seq);
                }
                SessionEvent::Dropped { seq, .. } => assert_eq!(open.take(), Some(*seq)),
                SessionEvent::Written {
                    seq,
                    actor,
                    after_hash,
                    revision,
                    ..
                } => {
                    assert_eq!(open.take(), Some(*seq));
                    written.push((revision.clone().unwrap(), actor.clone(), Some(*after_hash)));
                }
                _ => {}
            }
        }
        assert!(open.is_none(), "every announced write ended");
        let recorded: Vec<_> = kept
            .iter()
            .map(|k| (k.id.clone(), k.info.actor.clone(), k.info.after_hash))
            .collect();
        assert_eq!(written, recorded, "events and revisions agree");

        assert_sound(&self.path);
        let name = self.path.file_name().unwrap().to_str().unwrap();
        assert_eq!(self.names(), [name], "nothing else in the folder");
        assert!(kept.iter().all(|k| k.info.kind == DocKind::Workbook));
    }
}

/// Writes over the file at `path` as another program does, and gives it a later time. Written
/// within one step of the file system's clock, two files of one size have the same version, which
/// some systems make likely in a test.
pub(crate) fn write_outside(path: &Path, bytes: impl AsRef<[u8]>) {
    let time = std::fs::metadata(path).unwrap().modified().unwrap();
    std::fs::write(path, bytes).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time + Duration::from_secs(2)).unwrap();
}

/// The workbook opens with every sheet, and its package passes the checks of the verifier.
pub(crate) fn assert_sound(path: &Path) {
    let bytes = std::fs::read(path).unwrap();
    let xlsx = match path.extension().unwrap().to_str().unwrap() {
        "xlsx" | "xlsm" => bytes,
        ext => crate::legacy_sheet::to_xlsx(ext, &bytes).unwrap(),
    };
    let parts = amba_office::verifier::package::read_all(&xlsx).unwrap();
    let issues = amba_office::verifier::checks::package_issues(&parts);
    assert!(issues.is_empty(), "{issues:?}");
    let wb = ViewWorkbook::from_bytes(xlsx).unwrap();
    for i in 0..wb.sheet_names().len() {
        wb.sheet_at(i).unwrap();
    }
}

/// The code and the text of a refusal, the text alone (after `-`) of a failure.
pub(crate) fn refusal<T: std::fmt::Debug>(r: Result<T, SessionError>) -> (String, String) {
    match r {
        Err(SessionError::Invalid { code, message, .. }) => (code, message),
        Err(SessionError::Failed { message, .. }) => ("-".into(), message),
        other => panic!("{other:?}"),
    }
}

/// `S`: A1 to A9 are 1 to 9. `=$A$1:$A$9*2` in C2 is stored plain, `=SUM($A$1:$A$9*2)` in D2 as an array.
/// The value of the plain total in C5 is that of the whole ranges, which another program saved.
pub(crate) fn formulas_book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..9u32 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    let result = |f: &str, v: &str| rust_xlsxwriter::Formula::new(f).set_result(v);
    s.write_formula(1, 2, result("=$A$1:$A$9*2", "4")).unwrap();
    s.write_dynamic_formula(1, 3, result("=SUM($A$1:$A$9*2)", "90"))
        .unwrap();
    s.write_formula(4, 2, result("=SUM($A$1:$A$9*$A$1:$A$9)", "285"))
        .unwrap();
    wb.save_to_buffer().unwrap()
}
