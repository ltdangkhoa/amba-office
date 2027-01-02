//! The synthetic files the scenarios work on. Made-up values only.

use std::path::Path;

use rust_xlsxwriter::XlsxError;

// Moved from the app, line breaks included.
#[rustfmt::skip]
pub mod big;
// Moved from the app, line breaks included.
#[rustfmt::skip]
pub mod big_books;
pub mod binary;
#[rustfmt::skip]
pub mod bloated;
#[rustfmt::skip]
pub mod compound;
#[rustfmt::skip]
mod contract_text;
pub mod contracts;
#[rustfmt::skip]
pub mod csv;
pub mod deck_capitals;
pub mod deck_charts;
#[rustfmt::skip]
pub mod deck_edit;
mod deck_edit_decks;
pub mod deck_lines;
pub mod deck_motion;
#[rustfmt::skip]
pub mod deck_roundtrip;
#[rustfmt::skip]
pub mod decks;
#[rustfmt::skip]
pub mod documents;
#[rustfmt::skip]
pub mod drawings;
pub mod edit_books;
mod edit_books_1;
mod edit_books_2;
#[rustfmt::skip]
pub mod filter_wide;
#[rustfmt::skip]
pub mod hide_lines;
pub mod linked;
#[rustfmt::skip]
pub mod number_text;
#[rustfmt::skip]
pub mod formats;
pub mod grid;
pub mod locked;
pub mod ods;
#[rustfmt::skip]
pub mod perf;
pub mod pictures;
pub mod pivots;
#[rustfmt::skip]
pub mod print;
#[rustfmt::skip]
pub mod ranges;
#[rustfmt::skip]
pub mod shape_links;
pub mod shapes_render;
#[rustfmt::skip]
pub mod sheets;
#[rustfmt::skip]
pub mod statements;
#[rustfmt::skip]
pub mod tables;
#[rustfmt::skip]
pub mod tabs;
#[rustfmt::skip]
pub mod uncached;
pub mod word_comments;
#[rustfmt::skip]
pub mod word_edit;
#[rustfmt::skip]
mod word_edit_docs;
#[rustfmt::skip]
mod word_edit_extra;
pub mod word_footer_frame;
pub mod word_hunt;
pub mod word_lists;
pub mod word_notes;
#[rustfmt::skip]
pub mod word_perf;
pub mod word_sweep;
pub mod word_tabs;
mod word_widths;
#[rustfmt::skip]
pub mod xls;

/// Writes the fixture of `kind`; `None` for a kind this crate does not have.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let x = |r: Result<(), XlsxError>| r.map_err(|e| e.to_string());
    Some(match kind {
        "grid-xlsx" => x(grid::grid_xlsx(path)),
        "perf-bctc-xlsx" => x(perf::perf_bctc_xlsx(path)),
        "perf-long-xlsx" => x(perf::perf_long_xlsx(path)),
        "perf-wide-xlsx" => x(perf::perf_wide_xlsx(path)),
        "rows-xlsx" => x(print::rows_xlsx(path)),
        "bctc-print-xlsx" => x(print::bctc_print_xlsx(path)),
        "bctc-xlsx" => x(sheets::bctc_xlsx(path)),
        "spill2-xlsx" => x(sheets::spill2_xlsx(path)),
        "dropdown-xlsx" => x(sheets::dropdown_xlsx(path)),
        "dropdown-x14-xlsx" => sheets::dropdown_x14_xlsx(path),
        "parity-list-xlsx" => x(sheets::parity_list_xlsx(path)),
        "parity-list-long-xlsx" => x(sheets::parity_list_long_xlsx(path)),
        "sheets-xlsx" => x(tabs::sheets_xlsx(path)),
        "sheets15-xlsx" => x(tabs::sheets15_xlsx(path)),
        "sheets-hidden-xlsx" => x(tabs::sheets_hidden_xlsx(path)),
        "old-today-xlsx" => x(tabs::old_today_xlsx(path)),
        "cut-refs-xlsx" => x(tabs::cut_refs_xlsx(path)),
        "own-good-xlsx" => formats::own_good_xlsx(path),
        "grid-styles-xlsx" => x(formats::grid_styles_xlsx(path)),
        "grid-text-xlsx" => x(formats::grid_text_xlsx(path)),
        "accounting-fit-xlsx" => formats::accounting_fit_xlsx(path),
        "grid-drawings-xlsx" => x(drawings::grid_drawings_xlsx(path)),
        "chart-edit-xlsx" => x(drawings::chart_edit_xlsx(path)),
        "shape-links-xlsx" => shape_links::shape_links_xlsx(path),
        "parity8-xlsx" => x(formats::parity8_xlsx(path)),
        "sort-filter-xlsx" => x(ranges::sort_filter_xlsx(path)),
        "filter-colors-xlsx" => x(ranges::filter_colors_xlsx(path)),
        "filter-icons-xlsx" => x(ranges::filter_icons_xlsx(path)),
        "filter-dates-xlsx" => x(ranges::filter_dates_xlsx(path)),
        "sort-filter2-xlsx" => x(ranges::sort_filter2_xlsx(path)),
        "filter-variants-xlsx" => x(ranges::filter_variants_xlsx(path)),
        "freeze-xlsx" => x(ranges::freeze_xlsx(path)),
        "replace-xlsx" => x(ranges::replace_xlsx(path)),
        "replace-100k-xlsx" => x(ranges::replace_100k_xlsx(path)),
        "kiemso-xlsx" => x(ranges::kiemso_xlsx(path)),
        "parity2-xlsx" => x(ranges::parity2_xlsx(path)),
        "parity4-xlsx" => x(tabs::parity4_xlsx(path)),
        "parity5-xlsx" => x(ranges::parity5_xlsx(path)),
        "parity9-xlsx" => x(tables::parity9_xlsx(path)),
        "parity10-xlsx" => tables::parity10_xlsx(path),
        "parity11-xlsx" => tables::parity11_xlsx(path),
        "table-design-xlsx" => tables::table_design_xlsx(path),
        "bctc-roundtrip-xlsx" => x(statements::bctc_roundtrip_xlsx(path)),
        "uncached-xlsx" => uncached::uncached_xlsx(path),
        "hide-lines-xlsx" => x(hide_lines::hide_lines_xlsx(path)),
        "number-text-xlsx" => x(number_text::number_text_xlsx(path)),
        "linked-xlsx" => linked::linked_xlsx(path),
        "linked-manual-xlsx" => linked::linked_manual_xlsx(path),
        "bloated-xlsx" => {
            let book = bloated::bloated_workbook(bloated::Bloat::FULL);
            std::fs::write(path, book).map_err(|e| e.to_string())
        }
        "big-xlsx-10" => big::long_xlsx(path, big::BIG_XLSX_10_ROWS),
        "big-xlsx-50" => big::long_xlsx(path, 1_000_000),
        "big-styled-blank" => {
            big::styled_blank_xlsx(path, big::STYLED_BLANK_ROWS, big::STYLED_BLANK_COLS)
        }
        "big-lists-xlsx" => big::long_lists_xlsx(path, big::BIG_XLSX_10_ROWS),
        k if k.starts_with("bin-") => match binary::book(k) {
            Some(book) => std::fs::write(path, book).map_err(|e| e.to_string()),
            None => return compound::write(k, path),
        },
        k if k.starts_with("pivot-") => return pivots::write(k, path),
        k if k.starts_with("filter-blanks-") => return filter_wide::write(k, path),
        k if k.starts_with("csv-") => return csv::write(k, path),
        k if k.starts_with("xlsx-edit-") => return edit_books::xlsx_edit(k, path),
        k if k.starts_with("locked-") => return locked::write(k, path),
        k if k.starts_with("ods-") => return ods::write(k, path),
        k if k.starts_with("xls-") => return xls::write(k, path),
        k if k.starts_with("xlsb-") => return xls::write_xlsb(k, path),
        _ => {
            return documents::write(kind, path)
                .or_else(|| decks::write(kind, path))
                .or_else(|| big_books::write(kind, path))
                .or_else(|| pictures::write(kind, path))
        }
    })
}

/// Writes what a scenario compares the fixture of `kind` with, when there is something, to
/// `qa-ref/<kind>.json` in the work folder: outside of the folder the app opens files from.
pub fn write_reference(kind: &str, work_dir: &Path) -> Result<(), String> {
    if kind != "uncached-xlsx" {
        return Ok(());
    }
    let folder = work_dir.join("qa-ref");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(&uncached::reference_json()).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(format!("{kind}.json")), json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use amba_office::xlsx::view::ViewWorkbook;

    use super::*;

    #[test]
    fn a_locked_kind_opens_with_its_password_only() {
        let dir = std::env::temp_dir().join(format!("amba-qa-locked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("file");
        let default = amba_office::encrypted::DEFAULT_WORKBOOK_PASSWORD;
        for (kind, password, part) in [
            ("locked-grid-xlsx", locked::QA_PASSWORD, "xl/workbook.xml"),
            (
                "locked-standard-edit-docx",
                locked::QA_PASSWORD,
                "word/document.xml",
            ),
            (
                "locked-deck-pptx",
                locked::QA_PASSWORD,
                "ppt/presentation.xml",
            ),
            ("locked-default-grid-xlsx", default, "xl/workbook.xml"),
        ] {
            write(kind, &path).unwrap().unwrap();
            let open = locked::open(&path, password, part).unwrap();
            assert!(open.encrypted && open.part.is_some(), "{kind}");
            let wrong = locked::open(&path, "other", part).unwrap();
            assert_eq!(wrong.refused, Some("crypto_wrong_password"), "{kind}");
        }
        write("grid-xlsx", &path).unwrap().unwrap();
        let plain = locked::open(&path, "any", "xl/workbook.xml").unwrap();
        assert!(!plain.encrypted);
        assert!(write("locked-nope", &path).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_small_kinds_are_written_and_others_are_not_ours() {
        let dir = std::env::temp_dir().join(format!("amba-qa-slice1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for kind in [
            "grid-xlsx",
            "old-today-xlsx",
            "csv-comma",
            "csv-tab",
            "csv-old",
            "xls-values",
            "ods-values",
            "xlsb-sample",
        ] {
            let path = dir.join(kind);
            write(kind, &path).unwrap().unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() > 0, "{kind}");
        }
        for kind in [
            "csv-nope",
            "xls-nope",
            "ods-nope",
            "xlsb-nope",
            "xlsx-edit-nope",
            "big-xlsx-51",
            "bctc-book-xlsx",
            "bin-xls-nope",
            "bin-doc-nope",
            "bin-ppt-nope",
            "pptx-edit-nope",
            "hunt-nope",
            "word-edit-nope",
            "corpus-nope-docx",
            "pivot-nope",
            "",
        ] {
            assert!(write(kind, &dir.join("no")).is_none(), "{kind}");
        }
        assert!(!dir.join("no").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_workbooks_for_entry_and_formulas_open_with_their_sheets() {
        let dir = std::env::temp_dir().join(format!("amba-qa-entry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (kind, sheets) in [
            ("rows-xlsx", vec!["Rows"]),
            ("bctc-print-xlsx", vec!["BCTC"]),
            ("bctc-xlsx", vec!["CĐKT"]),
            ("spill2-xlsx", vec!["Grid", "Sheet2"]),
            ("dropdown-xlsx", vec!["Nhập", "Danh mục"]),
            ("dropdown-x14-xlsx", vec!["Nhập", "Lists"]),
            ("parity-list-xlsx", vec!["Sheet1"]),
            ("parity-list-long-xlsx", vec!["Input", "Codes"]),
            ("sheets-xlsx", vec!["Sheet1", "Sheet2", "Sheet3"]),
            (
                "sheets-hidden-xlsx",
                vec!["Sheet1", "Sheet2", "Ẩn", "Macro"],
            ),
            ("cut-refs-xlsx", vec!["Data", "Tổng"]),
            ("own-good-xlsx", vec!["Data"]),
            ("grid-styles-xlsx", vec!["Kiểu"]),
            ("grid-text-xlsx", vec!["Chữ"]),
            ("accounting-fit-xlsx", vec!["Pivot"]),
            ("grid-drawings-xlsx", vec!["Hình"]),
            ("chart-edit-xlsx", vec!["Biểu đồ"]),
            (
                "shape-links-xlsx",
                vec!["Menu", "GRAND TOTALS", "Báo cáo", "Ẩn"],
            ),
            ("parity8-xlsx", vec!["Fmt", "Data", "Refs"]),
            ("sort-filter-xlsx", vec!["BCTC"]),
            ("filter-colors-xlsx", vec!["Công nợ"]),
            ("filter-icons-xlsx", vec!["Điểm"]),
            ("filter-dates-xlsx", vec!["Nhật ký"]),
            ("sort-filter2-xlsx", vec!["Sổ chi"]),
            ("filter-variants-xlsx", vec!["Hãng"]),
            ("freeze-xlsx", vec!["Lưới"]),
            ("replace-xlsx", vec!["Bảng"]),
            ("parity2-xlsx", vec!["Dữ liệu"]),
            ("parity4-xlsx", vec!["Dữ liệu"]),
            ("pivot-xlsx", vec!["Data", "Pivot"]),
            ("pivot-calc-xlsx", vec!["Data", "Pivot"]),
            ("pivot-dated-xlsx", vec!["Data", "Pivot"]),
            ("pivot-ranked-xlsx", vec!["Data", "Pivot"]),
            ("pivot-source-xlsx", vec!["Data"]),
            ("parity5-xlsx", vec!["Ledger", "Analysis", "Bare"]),
            ("replace-100k-xlsx", vec!["Bảng"]),
            ("kiemso-xlsx", vec!["BCĐKT"]),
            ("parity9-xlsx", vec!["Tables", "Calc"]),
            ("parity10-xlsx", vec!["Tables", "Loc"]),
            ("parity11-xlsx", vec!["Menu", "Fill"]),
            ("table-design-xlsx", vec!["Opts", "Plain"]),
            ("bctc-roundtrip-xlsx", vec!["CĐKT", "KQKD", "LCTT", "Data"]),
            ("uncached-xlsx", vec![uncached::SHEET, "Hoá đơn", "Tờ khai"]),
            ("hide-lines-xlsx", vec!["Bảng", "Đầu ẩn", "Lọc"]),
            ("number-text-xlsx", vec!["Mã"]),
            ("linked-xlsx", vec!["Nhập", "Tồn", "Giá"]),
            ("linked-manual-xlsx", vec!["Nhập", "Tồn", "Giá"]),
        ] {
            let path = dir.join(kind);
            write(kind, &path).unwrap().unwrap();
            let book = ViewWorkbook::from_bytes(std::fs::read(&path).unwrap()).unwrap();
            let names: Vec<_> = book.sheets().iter().map(|s| s.name.clone()).collect();
            assert_eq!(names, sheets, "{kind}");
            write_reference(kind, &dir).unwrap();
        }
        let references: Vec<_> = std::fs::read_dir(dir.join("qa-ref")).unwrap().collect();
        assert_eq!(references.len(), 1);
        let text = std::fs::read_to_string(dir.join("qa-ref/uncached-xlsx.json")).unwrap();
        let reference: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(reference["cells"]["B2"], 11_975_000.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_binary_books_open_with_their_sheets() {
        let dir = std::env::temp_dir().join(format!("amba-qa-binary-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for kind in [
            "pictures",
            "noted",
            "interleaved",
            "chart",
            "ranges",
            "scales",
            "cf",
            "pivot",
            "text-box",
            "column-chart",
            "shape-group",
            "pie-chart",
        ] {
            let path = dir.join(kind);
            let kind = format!("bin-xls-{kind}");
            write(&kind, &path).unwrap().unwrap();
            let book = amba_office::xls::to_xlsx(&std::fs::read(&path).unwrap()).unwrap();
            let book = ViewWorkbook::from_bytes(book).unwrap();
            assert!(!book.sheets().is_empty(), "{kind}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sheet_of_styled_blank_cells_reaches_its_last_column() {
        let path = std::env::temp_dir().join(format!("amba-qa-blank-{}.xlsx", std::process::id()));
        big::styled_blank_xlsx(&path, 20, 40).unwrap();
        let book = ViewWorkbook::from_bytes(std::fs::read(&path).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        let names: Vec<_> = book.sheets().iter().map(|s| s.name.clone()).collect();
        assert_eq!(names, ["Tóm tắt", "Chi tiết"]);
        let used = book.sheet_at(1).unwrap().used_range().unwrap();
        assert_eq!((used.last_row, used.last_col), (19, 39));
    }

    #[test]
    fn every_book_of_the_editing_sweep_opens() {
        let dir = std::env::temp_dir().join(format!("amba-qa-books-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let books = edit_books::books();
        assert_eq!(books.len(), 15);
        for (name, _) in books {
            let path = dir.join(name);
            write(&format!("xlsx-edit-{name}"), &path).unwrap().unwrap();
            let book = ViewWorkbook::from_bytes(std::fs::read(&path).unwrap()).unwrap();
            assert!(!book.sheets().is_empty(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_word_document_opens() {
        let dir = std::env::temp_dir().join(format!("amba-qa-word-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kinds: Vec<String> = [
            "cjk-docx",
            "capitals-docx",
            "edit-docx",
            "busy-keys-docx",
            "format-select-docx",
            "word-sweep-docx",
            "word-notes-docx",
            "word-comments-docx",
            "word-lists-docx",
            "word-tabs-docx",
            "word-widths-docx",
            "word-footer-frame-docx",
            "word-header-frames-docx",
            "hunt-blank-docx",
            "hunt-contract-docx",
            "hunt-long-docx",
            "hunt-hf-docx",
            "hunt-pic-docx",
            "hunt-table-docx",
            "hunt-30-docx",
            "hdr-txbx-docx",
            "hdr-first-docx",
            "watermark-docx",
            "review-docx",
            "table-docx",
            "headings-docx",
            "toc-docx",
            "styles-docx",
            "corpus-nda-docx",
            "corpus-psa-docx",
            "corpus-contract-docx",
            "perf-docx-2",
        ]
        .map(String::from)
        .to_vec();
        let corpus = word_edit::word_edit_kinds();
        assert!(corpus.len() >= 23, "{}", corpus.len());
        kinds.extend(corpus);
        let fonts = amba_office::text::FontLibrary::bundled();
        for kind in kinds {
            let path = dir.join(&kind);
            write(&kind, &path).unwrap().unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let laid =
                amba_office::docx_layout::layout_docx(&bytes, &fonts, &Default::default()).unwrap();
            assert!(!laid.pages.is_empty(), "{kind}");
        }
        assert!(write("perf-docx-401", &dir.join("no")).unwrap().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_word_97_documents_and_pictures_are_written() {
        let dir = std::env::temp_dir().join(format!("amba-qa-word97-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for kind in [
            "pages",
            "unknown-font",
            "toc",
            "positioned",
            "padded",
            "stories",
            "word-layout",
            "tables",
            "notes",
            "revisions",
            "comments",
            "pictures",
            "pictures-fields",
            "group",
            "unsorted",
        ] {
            let path = dir.join(kind);
            write(&format!("bin-doc-{kind}"), &path).unwrap().unwrap();
            amba_office::doc::convert(&std::fs::read(&path).unwrap()).unwrap();
        }
        for kind in [
            "bin-doc-lenient",
            "bin-doc-props",
            "bin-doc-crypto",
            "bin-xls-props",
            "bin-metafile-doc",
            "bin-metafile-xls",
            "pic-png",
            "pic-png-wide",
        ] {
            let path = dir.join(kind);
            write(kind, &path).unwrap().unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() > 0, "{kind}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_deck_opens_with_its_slides() {
        let dir = std::env::temp_dir().join(format!("amba-qa-decks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let slides = |kind: &str| {
            let path = dir.join(kind);
            write(kind, &path).unwrap().unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            amba_office::pptx::Deck::open(bytes)
                .unwrap()
                .slides()
                .unwrap()
                .len()
        };
        for (kind, count) in [
            ("deck-pptx", 6),
            ("deck43-pptx", 3),
            ("deck-themefont-pptx", 1),
            ("deck-empty-ph-pptx", 1),
            ("deck-pic-pptx", 6),
            ("deck-notes-pptx", 2),
            ("deck-roundtrip-pptx", 7),
            ("deck-capitals-pptx", 1),
            ("deck-charts-pptx", 5),
            ("deck-lines-pptx", 2),
            ("deck-motion-pptx", 3),
            ("shapes-render-pptx", 1),
            ("perf-pptx", 80),
            ("strip-pptx", 300),
        ] {
            assert_eq!(slides(kind), count, "{kind}");
        }
        let corpus = deck_edit::pptx_edit_kinds();
        assert!(corpus.len() >= 12, "{}", corpus.len());
        for kind in corpus {
            assert!(slides(&kind) > 0, "{kind}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_powerpoint_97_decks_are_written() {
        let dir = std::env::temp_dir().join(format!("amba-qa-ppt97-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for kind in ["slides", "nonotes", "damaged", "unsorted"] {
            let path = dir.join(kind);
            write(&format!("bin-ppt-{kind}"), &path).unwrap().unwrap();
            amba_office::ppt::convert(&std::fs::read(&path).unwrap()).unwrap();
        }
        for kind in [
            "bin-ppt-lenient",
            "bin-ppt-props",
            "bin-ppt-pp95",
            "bin-ppt-crypto",
            "bin-metafile-ppt",
        ] {
            let path = dir.join(kind);
            write(kind, &path).unwrap().unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() > 0, "{kind}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
