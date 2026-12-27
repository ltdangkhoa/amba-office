use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::edits_tests::{book, Desk};
use crate::error::{Kind, OfficeError};
use crate::open_path::{either, open};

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

    /// The app allows these folders in place of a function of its own.
    fn folders(folders: &[&str]) -> Two {
        let mut two = Two::new();
        let folders = folders.iter().map(|f| two.at(f)).collect();
        two.d.office.allow = either(folders, None);
        two
    }

    fn at(&self, path: &str) -> PathBuf {
        written(self.d.dir.path()).join(path)
    }

    fn refusal(&self, path: &str) -> OfficeError {
        let e = open(&self.d.office, &self.at(path)).unwrap_err();
        assert!(self.d.office.files.paths().is_empty(), "{path}");
        e
    }
}

/// A resolved path as a person writes it: on Windows without `\\?\`, after which `..` is a name like any
/// other.
fn written(path: &Path) -> PathBuf {
    let text = path.to_str().unwrap();
    text.strip_prefix(r"\\?\").unwrap_or(text).into()
}

/// Makes `link` a link to `to`. False where this account may not, which Windows can say; then the log of
/// the test says so, whether it passes or not.
fn link(to: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    {
        use std::io::Write as _;
        use std::os::windows::fs::{symlink_dir, symlink_file};
        // Where a link leads is not read with `/`.
        let to: PathBuf = to.components().collect();
        let made = if to.is_dir() {
            symlink_dir(&to, link)
        } else {
            symlink_file(&to, link)
        };
        // The privilege is missing.
        if made.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
            let _ = writeln!(std::io::stderr(), "SKIPPED: no right to make {link:?}");
            return false;
        }
        made.unwrap();
    }
    true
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

#[test]
fn a_link_leads_out_of_no_allowed_folder() {
    links_lead_out_of_no_allowed_folder(&Two::new());
    links_lead_out_of_no_allowed_folder(&Two::folders(&["mine"]));
}

fn links_lead_out_of_no_allowed_folder(two: &Two) {
    let linked = [
        ("other", "mine/folder"),
        ("other/b.xlsx", "mine/there.xlsx"),
        ("other/none.xlsx", "mine/not.xlsx"),
        ("mine/a.xlsx", "other/in.xlsx"),
    ];
    if !linked
        .iter()
        .all(|(to, from)| link(&two.at(to), &two.at(from)))
    {
        return;
    }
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

#[test]
fn an_allowed_folder_opens_what_is_in_it_at_any_depth() {
    let two = Two::folders(&["mine"]);
    std::fs::create_dir_all(two.at("mine/2026/may")).unwrap();
    std::fs::copy(two.at("mine/a.xlsx"), two.at("mine/2026/may/c.xlsx")).unwrap();
    for (path, folder) in [("mine/a.xlsx", "mine"), ("mine/2026/may/c.xlsx", "may")] {
        let info = open(&two.d.office, &two.at(path)).unwrap();
        assert_eq!(info.folder, folder);
    }
    let e = open(&two.d.office, &two.at("mine/none.xlsx")).unwrap_err();
    assert_eq!(e.code, "not_found");
}

/// A sibling whose name begins with the same letters, the folder above, and the ways there.
#[test]
fn an_allowed_folder_opens_nothing_beside_it() {
    let two = Two::folders(&["mine"]);
    std::fs::create_dir(two.at("mine2")).unwrap();
    std::fs::copy(two.at("mine/a.xlsx"), two.at("mine2/a.xlsx")).unwrap();
    std::fs::copy(two.at("mine/a.xlsx"), two.at("mine.xlsx")).unwrap();
    let there = two.refusal("mine2/a.xlsx");
    is_refused(&there);
    for path in [
        "mine.xlsx",
        "mine2/none.xlsx",
        "other/b.xlsx",
        "other/none.xlsx",
        "mine/../mine2/a.xlsx",
        "mine/../other/b.xlsx",
        "mine/none/../../other/b.xlsx",
        "mine/none/../../other/none.xlsx",
    ] {
        assert_eq!(two.refusal(path), there, "{path}");
    }
}

#[test]
fn several_folders_and_a_function_each_open_their_own() {
    let mut two = Two::folders(&["none", "other"]);
    open(&two.d.office, &two.at("other/b.xlsx")).unwrap();
    is_refused(&open(&two.d.office, &two.at("mine/a.xlsx")).unwrap_err());
    let a = two.at("mine/a.xlsx").canonicalize().unwrap();
    let only_a = Box::new(move |path: &Path| path == a);
    two.d.office.allow = either(vec![two.at("none"), two.at("other")], Some(only_a));
    for path in ["mine/a.xlsx", "other/b.xlsx"] {
        open(&two.d.office, &two.at(path)).unwrap();
    }
    is_refused(&open(&two.d.office, &two.at("mine/b.xlsx")).unwrap_err());
}

/// It is looked up when a path is asked for, not when the app starts.
#[test]
fn an_allowed_folder_may_be_made_later() {
    let two = Two::folders(&["later"]);
    is_refused(&two.refusal("later/c.xlsx"));
    std::fs::create_dir(two.at("later")).unwrap();
    assert_eq!(two.refusal("later/c.xlsx").code, "not_found");
    std::fs::copy(two.at("mine/a.xlsx"), two.at("later/c.xlsx")).unwrap();
    open(&two.d.office, &two.at("later/c.xlsx")).unwrap();
}

#[test]
fn an_allowed_folder_may_be_a_link() {
    let two = Two::folders(&["linked"]);
    if !link(&two.at("mine"), &two.at("linked")) {
        return;
    }
    // By the link and by its own name: it is one folder.
    let info = open(&two.d.office, &two.at("linked/a.xlsx")).unwrap();
    assert_eq!(info.folder, "mine");
    open(&two.d.office, &two.at("mine/a.xlsx")).unwrap();
    is_refused(&open(&two.d.office, &two.at("other/b.xlsx")).unwrap_err());
}

#[test]
fn a_relative_folder_opens_nothing() {
    let mut two = Two::new();
    let here = std::env::current_dir().unwrap().canonicalize().unwrap();
    for folder in ["", ".", "src"] {
        two.d.office.allow = either(vec![folder.into()], None);
        let e = open(&two.d.office, &here.join("src/none.xlsx")).unwrap_err();
        is_refused(&e);
    }
}

/// The ways to write the path `path`, which is there.
fn spellings(path: &Path) -> Vec<PathBuf> {
    let real = path.canonicalize().unwrap();
    let text = path.to_str().unwrap();
    let mut all = vec![path.into(), real, path.join("../mine")];
    if cfg!(windows) {
        let (drive, rest) = text.split_at(1);
        all.push(format!("{}{rest}", drive.to_lowercase()).into());
        all.push(format!("{}{rest}", drive.to_uppercase()).into());
        all.push(text.replace('\\', "/").into());
        all.push(format!(r"\\?\{}", text.replace('/', r"\")).into());
    }
    // Another case is the same folder on most Macs and on Windows, and none at all elsewhere.
    let other_case: PathBuf = text.to_uppercase().into();
    if other_case.exists() {
        all.push(other_case);
    }
    all
}

#[test]
fn an_allowed_folder_is_the_same_however_it_is_written() {
    let mut two = Two::new();
    let mine = spellings(&two.at("mine"));
    for folder in &mine {
        two.d.office.allow = either(vec![folder.clone()], None);
        for asked in &mine {
            let e = open(&two.d.office, &asked.join("none.xlsx")).unwrap_err();
            assert_eq!(e.code, "not_found", "{asked:?} in {folder:?}");
            open(&two.d.office, &asked.join("a.xlsx"))
                .unwrap_or_else(|e| panic!("{asked:?} in {folder:?}: {e:?}"));
        }
        is_refused(&open(&two.d.office, &two.at("other/b.xlsx")).unwrap_err());
    }
    // All of them are one file.
    assert_eq!(two.d.office.files.paths().len(), 1);
}
