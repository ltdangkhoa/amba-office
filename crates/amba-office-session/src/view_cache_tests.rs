use super::*;
use crate::test_dir::TestDir;

fn book(dir: &Path, name: &str, v: f64) -> PathBuf {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().write_number(0, 0, v).unwrap();
    let p = dir.join(name);
    wb.save(&p).unwrap();
    p
}

fn a1(cache: &ViewCache, p: &Path) -> f64 {
    let wb = cache.get(p).unwrap();
    match wb.sheet_at(0).unwrap().cell(0, 0).unwrap().value {
        amba_office::xlsx::view::CellValue::Number(n) => n,
        v => panic!("{v:?}"),
    }
}

#[test]
fn reuses_unchanged_files_rereads_changed_ones_and_evicts_the_oldest() {
    let dir = TestDir::new();
    let cache = ViewCache::new(Limits::default().with_open_files(2));
    let a = book(dir.path(), "a.xlsx", 1.0);
    let first = cache.get(&a).unwrap();
    assert!(Arc::ptr_eq(&first, &cache.get(&a).unwrap()));

    // Same path, new content (size differs): read again, one entry for the path.
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_number(0, 0, 2.0).unwrap();
    ws.write_string(5, 5, "thêm dữ liệu cho kích thước khác")
        .unwrap();
    wb.save(&a).unwrap();
    assert_eq!(a1(&cache, &a), 2.0);
    assert_eq!(cache.len(), 1);

    let b = book(dir.path(), "b.xlsx", 3.0);
    let c = book(dir.path(), "c.xlsx", 4.0);
    assert_eq!(a1(&cache, &b), 3.0);
    assert_eq!(a1(&cache, &c), 4.0);
    assert_eq!(cache.len(), 2);
    assert!(cache.get(&dir.path().join("missing.xlsx")).is_err());
}

#[test]
fn a_file_over_its_limit_is_refused() {
    let dir = TestDir::new();
    let a = book(dir.path(), "a.xlsx", 1.0);
    let c = dir.file("c.csv", b"a,b\n1,2\n");
    let cache = ViewCache::new(Limits::default().with_workbook_bytes(10).with_csv_bytes(7));
    for e in [cache.get(&a).err(), cache.get_csv(&c).err()] {
        assert!(
            matches!(e, Some(SessionError::Invalid { ref code, .. }) if code == "too_large"),
            "{e:?}"
        );
    }
    assert!(cache.is_empty());
}
