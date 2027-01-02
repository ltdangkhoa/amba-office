//! Lists that depend on other cells or grow with their values.

use rust_xlsxwriter::*;

use super::super::ViewWorkbook;
use crate::numfmt::Locale;

/// `S`: A2:A5 the kind (Fruit, Tools, nothing, "Old tools"), B2:B5 a list with `source`. `My lists`: A the fruits
/// Apple, Pear, Plum from row 2, B the tools Saw, Axe, C1:E1 Red, Green, Blue, and the table `Sizes` in G1:G3.
fn book(source: &str) -> ViewWorkbook {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for (r, kind) in [(1, "Fruit"), (2, "Tools"), (4, "Old tools")] {
        s.write(r, 0, kind).unwrap();
    }
    s.write(1, 3, 2).unwrap();
    let list = DataValidation::new().allow_list_formula(format!("={source}").as_str().into());
    s.add_data_validation(1, 1, 4, 1, &list).unwrap();
    let l = wb.add_worksheet().set_name("My lists").unwrap();
    for (c, column) in [
        &["Fruits", "Apple", "Pear", "Plum"][..],
        &["Tools", "Saw", "Axe"],
        &["Red"],
        &["Green"],
        &["Blue"],
    ]
    .iter()
    .enumerate()
    {
        for (r, text) in column.iter().enumerate() {
            l.write(r as u32, c as u16, *text).unwrap();
        }
    }
    l.write(1, 6, "S").unwrap();
    l.write(2, 6, "M").unwrap();
    let size = TableColumn::new().set_header("Size");
    let table = Table::new().set_name("Sizes").set_columns(&[size]);
    l.add_table(0, 6, 2, 6, &table).unwrap();
    for (name, value) in [
        ("Fruit", "='My lists'!$A$2:$A$4"),
        ("Tools", "='My lists'!$B$2:$B$3"),
        ("Old_tools", "='My lists'!$B$3:$B$3"),
        (
            "Growing",
            "=OFFSET('My lists'!$A$2,0,0,COUNTA('My lists'!$A:$A)-1,1)",
        ),
    ] {
        wb.define_name(name, value).unwrap();
    }
    ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap()
}

/// The list of B2 to B5, `-` for none.
fn lists(source: &str) -> [String; 4] {
    let wb = book(source);
    [1, 2, 3, 4].map(|row| {
        let list = wb.validation_list("S", row, 1).unwrap();
        list.map_or("-".into(), |l| l.items.join(" "))
    })
}

#[test]
fn a_list_by_the_cell_beside_it() {
    const FRUIT: &str = "Apple Pear Plum";
    assert_eq!(lists("INDIRECT($A2)"), [FRUIT, "Saw Axe", "-", "-"]);
    assert_eq!(
        lists("INDIRECT(SUBSTITUTE($A2,\" \",\"_\"))"),
        [FRUIT, "Saw Axe", "-", "Axe"]
    );
    assert_eq!(
        lists("IF($A2=\"Fruit\",Fruit,'My lists'!$B$2:$B$3)"),
        [FRUIT, "Saw Axe", "Saw Axe", "Saw Axe"]
    );
    assert_eq!(
        lists("CHOOSE(MATCH($A2,{\"x\"},0),Fruit,Tools)"),
        ["-", "-", "-", "-"]
    );
    assert_eq!(
        lists("CHOOSE(LEN($A2)-4,Tools,Fruit)"),
        ["Saw Axe", "Saw Axe", "-", "-"]
    );
    let by_column = "OFFSET('My lists'!$A$1,1,MATCH($A2&\"*\",'My lists'!$A$1:$B$1,0)-1,2,1)";
    assert_eq!(
        lists(by_column),
        ["Apple Pear", "Saw Axe", "Apple Pear", "-"]
    );
    let wb = book("INDIRECT($A2)");
    let says = |row, v| wb.data_rule_allows("S", row, 1, v, Locale::ViVn).unwrap();
    assert_eq!(says(1, "pear"), Some(true));
    assert_eq!(says(1, "Saw"), Some(false));
    assert_eq!(says(2, "Saw"), Some(true));
    // Without a list nothing is refused.
    assert_eq!(says(3, "Saw"), None);
}

#[test]
fn a_list_that_grows() {
    for source in [
        "Growing",
        "OFFSET('My lists'!$A$1,1,0,COUNTA('My lists'!$A:$A)-1)",
        "'My lists'!$A$2:INDEX('My lists'!$A:$A,COUNTA('My lists'!$A:$A))",
        "'My lists'!$A$2:OFFSET('My lists'!$A$2,2,0)",
        "OFFSET('My lists'!$A$4,0,0,-3)",
        "(INDIRECT(\"'My lists'!A2:A4\"))",
    ] {
        assert_eq!(lists(source)[0], "Apple Pear Plum", "{source}");
    }
    assert_eq!(lists("INDEX('My lists'!$A$2:$B$3,0,2)")[0], "Saw Axe");
    assert_eq!(lists("INDEX('My lists'!$A$2:$B$3,D$2,0)")[0], "Pear Axe");
}

#[test]
fn a_table() {
    assert_eq!(lists("INDIRECT(\"Sizes[Size]\")")[0], "S M");
    assert_eq!(lists("INDIRECT(\"Sizes\")")[0], "S M");
}

/// The cells of a list move with the cell that has it.
#[test]
fn a_range_that_is_not_fixed() {
    assert_eq!(
        lists("'My lists'!$A2:$A3"),
        ["Apple Pear", "Pear Plum", "Plum", ""]
    );
    assert_eq!(lists("'My lists'!C$1:E$1")[3], "Red Green Blue");
}

#[test]
fn what_is_not_certain_offers_nothing() {
    for source in [
        "OFFSET($A$1,-1,0)",
        "OFFSET($A$1,0,0,0)",
        "INDIRECT(\"Nothing\")",
        "INDIRECT(\"R1C1\",FALSE)",
        "INDEX('My lists'!$A$2:$A$4,9)",
        "INDEX('My lists'!$A$2:$B$4,1)",
        "OFFSET($A$1,RAND()*3,0)",
        "IF($A2,Fruit,Tools)",
        "UNIQUE('My lists'!$A$2:$A$4)",
        "INDIRECT(INDIRECT(\"A2\"))",
    ] {
        assert_eq!(lists(source)[0], "-", "{source}");
    }
}
