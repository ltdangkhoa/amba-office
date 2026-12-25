use std::path::Path;
use std::time::{Duration, Instant};

use amba_office_session::Version;

use crate::watch::{Report, Watch, GONE_AFTER};

const FILE: &str = "/a.xlsx";

/// A watched file, a disk and a clock, all moved by the test.
struct Desk {
    watch: Watch,
    disk: Option<&'static str>,
    now: Instant,
}

impl Desk {
    fn new() -> Desk {
        let watch = Watch::default();
        watch.start(Path::new(FILE), Version::from("1:10"));
        Desk {
            watch,
            disk: Some("1:10"),
            now: Instant::now(),
        }
    }

    fn turn(&self) -> u64 {
        self.watch.turns()[0].1
    }

    fn answer(&self, turn: u64) -> Option<Report> {
        let there = self.disk.map(Version::from);
        self.watch.check(Path::new(FILE), turn, there, self.now)
    }

    /// One look, a second after the last.
    fn look(&mut self) -> Option<Report> {
        self.now += Duration::from_secs(1);
        self.answer(self.turn())
    }

    fn intent(&self, seq: u64) {
        self.watch.intent(Path::new(FILE), seq);
    }

    fn written(&mut self, seq: u64, version: &'static str) {
        self.disk = Some(version);
        self.watch
            .written(Path::new(FILE), seq, Some(Version::from(version)));
    }
}

fn changed(v: &str) -> Option<Report> {
    Some(Report::Changed(Version::from(v)))
}

#[test]
fn the_studios_own_write_is_not_reported() {
    let mut d = Desk::new();
    assert_eq!(d.look(), None);
    d.intent(1);
    // Replaced on the disk, the session has not said so yet.
    d.disk = Some("2:11");
    assert_eq!(d.look(), None);
    d.written(1, "2:11");
    assert_eq!(d.look(), None);
}

#[test]
fn an_answer_from_before_an_own_write_is_not_used() {
    let mut d = Desk::new();
    let before = d.turn();
    d.intent(1);
    d.written(1, "2:11");
    d.disk = Some("1:10");
    assert_eq!(d.answer(before), None);
    d.disk = Some("2:11");
    assert_eq!(d.look(), None);
}

#[test]
fn an_outside_write_is_reported_once() {
    let mut d = Desk::new();
    d.disk = Some("5:10");
    assert_eq!(d.look(), changed("5:10"));
    assert_eq!(d.look(), None);
}

#[test]
fn an_outside_write_right_after_an_own_one_is_reported() {
    let mut d = Desk::new();
    d.intent(1);
    d.written(1, "2:11");
    d.disk = Some("3:12");
    assert_eq!(d.look(), changed("3:12"));
    // So quick that the session could not tell its version.
    d.intent(2);
    d.disk = Some("5:14");
    d.watch.written(Path::new(FILE), 2, None);
    assert_eq!(d.look(), changed("5:14"));
}

#[test]
fn an_outside_write_that_refused_an_own_one_is_reported() {
    let mut d = Desk::new();
    d.intent(1);
    d.disk = Some("4:10");
    assert_eq!(d.look(), None);
    d.watch.dropped(Path::new(FILE), 1);
    assert_eq!(d.look(), changed("4:10"));
}

#[test]
fn the_same_size_with_another_time_is_a_change() {
    let mut d = Desk::new();
    d.disk = Some("2:10");
    assert_eq!(d.look(), changed("2:10"));
}

#[test]
fn a_file_that_goes_and_comes_back() {
    let mut d = Desk::new();
    d.disk = None;
    assert_eq!(d.look(), None);
    // Asked again at once, when the window gets the focus.
    assert_eq!(d.answer(d.turn()), None);
    assert_eq!(d.look(), Some(Report::Gone));
    assert_eq!(d.look(), None);
    d.disk = Some("1:10");
    assert_eq!(d.look(), changed("1:10"));
    assert_eq!(d.look(), None);
}

#[test]
fn a_save_by_delete_and_rename_is_one_change() {
    let mut d = Desk::new();
    d.disk = None;
    assert_eq!(d.look(), None);
    d.disk = Some("7:10");
    d.now += GONE_AFTER / 2;
    assert_eq!(d.answer(d.turn()), changed("7:10"));
    // The time missing starts anew.
    d.disk = None;
    assert_eq!(d.look(), None);
}

#[test]
fn a_second_write_that_waits_keeps_the_watcher_quiet() {
    let mut d = Desk::new();
    d.intent(1);
    d.written(1, "2:10");
    d.intent(2);
    // A late word about the first write does not end the second.
    d.watch.dropped(Path::new(FILE), 1);
    d.disk = Some("3:10");
    assert_eq!(d.look(), None);
    d.written(2, "3:10");
    assert_eq!(d.look(), None);
}

#[test]
fn a_file_shown_again_does_not_hide_a_change() {
    let mut d = Desk::new();
    d.disk = Some("2:10");
    d.watch.start(Path::new(FILE), Version::from("2:10"));
    assert!(!d.watch.knows(Path::new(FILE), &Version::from("2:10")));
    assert_eq!(d.look(), changed("2:10"));
    assert!(d.watch.knows(Path::new(FILE), &Version::from("2:10")));
}

#[test]
fn a_write_that_ends_after_the_file_was_opened_again_is_reported() {
    let mut d = Desk::new();
    d.intent(1);
    d.watch.stop(Path::new(FILE));
    d.watch.start(Path::new(FILE), Version::from("1:10"));
    d.written(1, "2:11");
    assert_eq!(d.look(), changed("2:11"));
}

#[test]
fn a_forgotten_version_is_reported_and_a_closed_file_is_not() {
    let mut d = Desk::new();
    d.intent(1);
    d.watch.forget(Path::new(FILE));
    assert_eq!(d.look(), changed("1:10"));
    let turn = d.turn();
    d.watch.stop(Path::new(FILE));
    d.disk = Some("9:9");
    assert_eq!(d.answer(turn), None);
}

#[test]
fn a_base_that_names_a_layout_is_the_version_of_its_file() {
    let mut d = Desk::new();
    let knows = |d: &Desk, base: &str| d.watch.knows(Path::new(FILE), &Version::from(base));
    assert!(knows(&d, "1:10@7"));
    d.disk = Some("2:10");
    assert!(!knows(&d, "2:10@8"));
    assert_eq!(d.look(), changed("2:10"));
    assert!(knows(&d, "2:10@8") && !knows(&d, "1:10@7"));
}
