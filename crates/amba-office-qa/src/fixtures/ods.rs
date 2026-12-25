//! OpenDocument `.ods` fixtures (`x-ods-open`): small packages made with the office
//! crate's synthetic writer. Kinds: `ods-values` (strings, a custom number format, a date, a
//! merge, two sheets), `ods-formulas` (a cross-sheet reference and a same-sheet formula),
//! `ods-locked` (a package that names encrypted entries) and `ods-flat` (flat XML, `.fods`).

use std::path::Path;

use amba_office::ods::test_writer::{content, encrypted_manifest, ods, package};

const STYLES: &str = r##"<number:number-style style:name="N3"><number:number number:decimal-places="3" number:min-integer-digits="1" number:grouping="true"/></number:number-style><number:date-style style:name="D1"><number:day number:style="long"/><number:text>/</number:text><number:month number:style="long"/><number:text>/</number:text><number:year number:style="long"/></number:date-style><style:style style:name="bold" style:family="table-cell"><style:text-properties fo:font-weight="bold"/></style:style><style:style style:name="thousands" style:family="table-cell" style:data-style-name="N3"/><style:style style:name="date" style:family="table-cell" style:data-style-name="D1"/>"##;

fn text(style: &str, s: &str) -> String {
    format!(
        r#"<table:table-cell table:style-name="{style}" office:value-type="string"><text:p>{s}</text:p></table:table-cell>"#
    )
}

fn float(style: &str, v: f64) -> String {
    format!(
        r#"<table:table-cell table:style-name="{style}" office:value-type="float" office:value="{v}"/>"#
    )
}

fn row(cells: &[String]) -> String {
    format!("<table:table-row>{}</table:table-row>", cells.concat())
}

/// `Số liệu`: header A1:B1 (bold), TM, 2.500 (custom format), the date 31/01/2024, 1234.5 and
/// A4:C4 merged ("Gộp"); `Ghi chú`: one string.
fn values() -> Vec<u8> {
    let merged = r#"<table:table-cell table:number-columns-spanned="3" office:value-type="string"><text:p>Gộp</text:p></table:table-cell><table:covered-table-cell table:number-columns-repeated="2"/>"#;
    let main = [
        row(&[text("bold", "Mã"), text("bold", "Số dư")]),
        row(&[text("Default", "TM"), float("thousands", 2.5)]),
        row(&[
            r#"<table:table-cell table:style-name="date" office:value-type="date" office:date-value="2024-01-31"/>"#.to_string(),
            float("Default", 1234.5),
        ]),
        format!("<table:table-row>{merged}</table:table-row>"),
    ]
    .concat();
    let tables = format!(
        r#"<table:table table:name="Số liệu"><table:table-column table:number-columns-repeated="3"/>{main}</table:table><table:table table:name="Ghi chú"><table:table-row>{}</table:table-row></table:table>"#,
        text("Default", "Ghi chú 1")
    );
    ods(&content(STYLES, &tables))
}

/// `Tổng`: A1:A3 = 1, 2, 3; B1:B3 = `A1*2`...; C1 = `Data!A2+1`. `Data`: A1:A3 = 10, 20, 30.
fn formulas() -> Vec<u8> {
    let cell = |f: &str, v: f64| {
        format!(
            r#"<table:table-cell table:formula="{f}" office:value-type="float" office:value="{v}"/>"#
        )
    };
    let total: String = (1..=3)
        .map(|r| {
            let mut cells = vec![
                float("Default", r as f64),
                cell(&format!("of:=[.A{r}]*2"), (r * 2) as f64),
            ];
            if r == 1 {
                cells.push(cell("of:=[$Data.A2]+1", 21.0));
            }
            row(&cells)
        })
        .collect();
    let data: String = [10.0, 20.0, 30.0]
        .iter()
        .map(|v| row(&[float("Default", *v)]))
        .collect();
    let tables = format!(
        r#"<table:table table:name="Tổng">{total}</table:table><table:table table:name="Data">{data}</table:table>"#
    );
    ods(&content(STYLES, &tables))
}

/// A package whose manifest names encrypted entries.
fn locked() -> Vec<u8> {
    let manifest = encrypted_manifest();
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", &manifest),
        (
            "content.xml",
            &content("", r#"<table:table table:name="Khóa"/>"#),
        ),
    ])
}

/// Writes the fixture of `kind`; `None` when the kind is not an `ods-` one.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let bytes = match kind {
        "ods-values" => values(),
        "ods-formulas" => formulas(),
        "ods-locked" => locked(),
        "ods-flat" => br#"<?xml version="1.0" encoding="UTF-8"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"/>"#.to_vec(),
        _ => return None,
    };
    Some((|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office::xlsx::read::{Formulas, Workbook};

    fn converted(kind: &str) -> Workbook {
        let path = std::env::temp_dir().join(format!("amba-qa-{kind}-{}.ods", std::process::id()));
        write(kind, &path).unwrap().unwrap();
        let book = amba_office::ods::to_xlsx(&std::fs::read(&path).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        Workbook::from_bytes(book).unwrap()
    }

    #[test]
    fn values_book_converts_with_its_sheets_formats_and_merge() {
        let wb = converted("ods-values");
        assert_eq!(wb.sheet_names(), ["Số liệu", "Ghi chú"]);
        let s = wb.sheet_at(0, Formulas::Cached).unwrap();
        assert_eq!(s.merges().len(), 1);
        assert_eq!(s.display_text(&s.cell(1, 1).unwrap()), "2.500");
        assert_eq!(s.display_text(&s.cell(2, 0).unwrap()), "31/01/2024");
    }

    #[test]
    fn formulas_book_keeps_the_cross_sheet_and_same_sheet_formulas() {
        let wb = converted("ods-formulas");
        let s = wb.sheet_at(0, Formulas::Cached).unwrap();
        let f = |r, c| s.cell(r, c).unwrap().formula.map(|f| f.into_owned());
        assert_eq!(f(0, 2).as_deref(), Some("Data!A2+1"));
        for r in 0..3 {
            assert_eq!(f(r, 1), Some(format!("A{}*2", r + 1)));
        }
    }

    #[test]
    fn locked_and_flat_books_are_refused_by_code() {
        let code = |kind: &str| {
            let path =
                std::env::temp_dir().join(format!("amba-qa-{kind}-{}.ods", std::process::id()));
            write(kind, &path).unwrap().unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            amba_office::ods::convert(&bytes).err().map(|e| e.code())
        };
        assert_eq!(code("ods-locked"), Some("ods_encrypted"));
        assert_eq!(code("ods-flat"), Some("ods_flat_xml"));
    }

    #[test]
    fn unknown_kind_is_not_ours() {
        assert!(write("nope", Path::new("x")).is_none());
    }
}
