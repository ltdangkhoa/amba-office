use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::edits_tests::{book, Desk};
use crate::error::{Kind, OfficeError};
use crate::open_path::open;

/// A folder the app allows, with `a.xlsx` in it, beside one it does not, with `b.xlsx`.
struct Two {
    d: Desk,
    /// Every path the app was asked about.
    asked: Arc<Mutex<Vec<PathBuf>>>,
}

impl Two {
    fn new() -> Two {
        let mut d = Desk::new();
        for (folder, file) in [("mine", "a.xlsx"), ("other", "b.xlsx")] {
            std::fs::create_dir(d.dir.path().join(folder)).unwrap();
            d.put(&format!("{folder}/{file}"), &book(2, file));
        }
        let mine = d.dir.path().join("mine").canonicalize().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&asked);
        d.office.allow = Some(Box::new(move |path| {
            heard.lock().unwrap().push(path.into());
            path.starts_with(&mine)
        }));
        Two { d, asked }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.d.dir.path().join(path)
    }

    fn refusal(&self, path: &str) -> OfficeError {
        let e = open(&self.d.office, &self.at(path)).unwrap_err();
        assert!(self.d.office.files.paths().is_empty(), "{path}");
        e
    }
}

fn is_refused(e: &OfficeError) {
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "not_allowed"));
}

#[test]
fn nothing_opens_by_a_path_unless_the_app_allows_it() {
    let mut two = Two::new();
    two.d.office.allow = None;
    let there = two.refusal("mine/a.xlsx");
    is_refused(&there);
    assert_eq!(two.refusal("mine/none.xlsx"), there);
}

#[test]
fn a_file_in_an_allowed_folder_opens() {
    let two = Two::new();
    let info = open(&two.d.office, &two.at("mine/a.xlsx")).unwrap();
    assert_eq!((&*info.name, &*info.folder), ("a.xlsx", "mine"));
    let real = two.at("mine/a.xlsx").canonicalize().unwrap();
    assert_eq!(*two.asked.lock().unwrap(), [real]);
    // As by a dialog: once more is the same file.
    let again = two.d.office.open(&[two.at("mine/a.xlsx")]);
    assert_eq!(again.files, [info]);
}

/// The answer is the same to the letter, so the page cannot look around with it.
#[test]
fn a_file_outside_is_refused_as_one_that_does_not_exist() {
    let two = Two::new();
    let there = two.refusal("other/b.xlsx");
    is_refused(&there);
    for none in ["other/none.xlsx", "other/none/b.xlsx", "none/b.xlsx"] {
        assert_eq!(two.refusal(none), there, "{none}");
    }
    assert!(!format!("{there:?}").contains("b.xlsx"));
    // From where the app runs, wherever that is.
    let e = open(&two.d.office, Path::new("mine/a.xlsx")).unwrap_err();
    assert_eq!(e, there);
}

#[test]
fn two_dots_lead_out_of_no_allowed_folder() {
    let two = Two::new();
    for path in [
        "mine/../other/b.xlsx",
        "mine/../other/none.xlsx",
        "mine/none/../../other/b.xlsx",
        "mine/none/../../other/none.xlsx",
    ] {
        is_refused(&two.refusal(path));
    }
    // Back into it they may lead. The app is asked about the end of the way.
    two.asked.lock().unwrap().clear();
    open(&two.d.office, &two.at("other/../mine/a.xlsx")).unwrap();
    let real = two.at("mine/a.xlsx").canonicalize().unwrap();
    assert_eq!(*two.asked.lock().unwrap(), [real]);
}

#[cfg(unix)]
#[test]
fn a_link_leads_out_of_no_allowed_folder() {
    use std::os::unix::fs::symlink;
    let two = Two::new();
    symlink(two.at("other"), two.at("mine/folder")).unwrap();
    symlink(two.at("other/b.xlsx"), two.at("mine/there.xlsx")).unwrap();
    symlink(two.at("other/none.xlsx"), two.at("mine/not.xlsx")).unwrap();
    let there = two.refusal("mine/there.xlsx");
    is_refused(&there);
    for path in [
        "mine/not.xlsx",
        "mine/not.xlsx/b.xlsx",
        "mine/folder/b.xlsx",
        "mine/folder/none.xlsx",
    ] {
        assert_eq!(two.refusal(path), there, "{path}");
    }
    // One that leads into it opens the file it leads to.
    symlink(two.at("mine/a.xlsx"), two.at("other/in.xlsx")).unwrap();
    let info = open(&two.d.office, &two.at("other/in.xlsx")).unwrap();
    assert_eq!((&*info.name, &*info.folder), ("a.xlsx", "mine"));
}

#[test]
fn a_missing_file_in_an_allowed_folder_is_not_found() {
    let two = Two::new();
    for path in ["mine/none.xlsx", "mine/none/a.xlsx"] {
        assert_eq!(two.refusal(path).code, "not_found", "{path}");
    }
}
