//! Formulas of rules over ranges, with and without the store of a sheet.

use std::collections::HashMap;

use super::*;

/// A few cells, by row and column; `kept`: with a store.
#[derive(Default)]
struct Cells {
    of: HashMap<(u32, u32), Val>,
    unknown: Option<(u32, u32)>,
    clock: Option<LocalTime>,
    kept: Option<RuleCells>,
}

impl Cells {
    fn new(columns: &[&[&str]]) -> Self {
        let mut of = HashMap::new();
        for (c, column) in columns.iter().enumerate() {
            for (r, text) in column.iter().enumerate() {
                let v = match (*text, text.parse()) {
                    ("", _) => continue,
                    ("TRUE", _) => Val::Bool(true),
                    (_, Ok(n)) => Val::Num(n),
                    _ => Val::Text(text.to_string()),
                };
                of.insert((r as u32 + 1, c as u32 + 1), v);
            }
        }
        Cells {
            of,
            ..Default::default()
        }
    }
}

impl CellLookup for Cells {
    fn value(&self, row: u32, col: u32) -> Val {
        self.of.get(&(row, col)).cloned().unwrap_or(Val::Empty)
    }

    fn clock(&self) -> Option<LocalTime> {
        self.clock
    }

    fn for_each_cell(&self, r: &CellRange, f: &mut dyn FnMut(u32, u32, RuleCell)) {
        for ((row, col), v) in &self.of {
            if r.contains(*row, *col) {
                let cell = match Some((*row, *col)) == self.unknown {
                    true => Some(RuleCell::Unknown),
                    false => RuleCell::of(v.clone()),
                };
                f(*row, *col, cell.unwrap());
            }
        }
    }

    fn rule_cells(&self) -> Option<&RuleCells> {
        self.kept.as_ref()
    }
}

/// The rows from `first` in which `formula`, written for the first of them, holds in column `col`. Asked with
/// and without a store.
fn rows(cells: &mut Cells, formula: &str, (first, last): (u32, u32), col: u32) -> Vec<u32> {
    assert!(is_read(formula, false), "{formula} is not read");
    let ask = |cells: &Cells| -> Vec<u32> {
        (first..=last)
            .filter(|row| {
                let v = eval(formula, (first, 1), *row, col, cells);
                matches!(v, Some(Val::Bool(true))) || matches!(v, Some(Val::Num(n)) if n != 0.0)
            })
            .collect()
    };
    cells.kept = None;
    let alone = ask(cells);
    cells.kept = Some(RuleCells::default());
    assert_eq!(ask(cells), alone, "{formula} with a store");
    assert_eq!(ask(cells), alone, "{formula} asked again");
    alone
}

#[test]
fn ranges_and_functions() {
    let mut c = Cells::new(&[
        &["Name", "An", "Binh", "an", "", "Chi", "Binh"],
        &["Sum", "5", "9", "1", "7", "#N/A", "9"],
        &["An", "Chi"],
    ]);
    let all = (2, 7);
    let mut of = |f: &str| rows(&mut c, f, all, 1);
    assert_eq!(of("COUNTIF($A$2:$A$7,$A2)>1"), [2, 3, 4, 7]);
    assert_eq!(of("COUNTIF($A:$A,$A2)>1"), [2, 3, 4, 7]);
    // The second of two, and no comparison.
    assert_eq!(of("COUNTIF($A$2:$A2,$A2)>1"), [4, 7]);
    assert_eq!(of("COUNTIF($C$1:$C$2,$A2)"), [2, 4, 6]);
    assert_eq!(of("ISNUMBER(MATCH($A2,$C$1:$C$2,0))"), [2, 4, 6]);
    assert_eq!(of("$B2=MAX($B$2:$B$5)"), [3, 7]);
    assert_eq!(of("$B2>AVERAGE($B$2:$B$5)"), [3, 5, 7]);
    // An error in the range has no greatest number.
    assert_eq!(of("$B2=MAX($B$2:$B$7)"), [] as [u32; 0]);
    assert_eq!(of("ISERROR($B2)"), [6]);
    // Totals that are the same in every row, in a text too.
    assert_eq!(of("$B2>=LARGE($B$2:$B$5,2)"), [3, 5, 7]);
    assert_eq!(
        of("$B2>SUM($B$2:$B$5)/COUNT($B$2:$B$5)+0*MIN($B$2:$B2)"),
        [3, 5]
    );
    assert_eq!(
        of("AND($B2=max($B$2:$B$5),\"MAX($B$2:$B$5)\"<>\"9\")"),
        [3, 7]
    );
    assert_eq!(of("ISBLANK($A2)"), [5]);
    assert_eq!(of("LEFT($A2,1)=\"b\""), [3, 7]);
    assert_eq!(of("ISNUMBER(SEARCH(\"h\",$A2))"), [3, 6, 7]);
    assert_eq!(of("MOD(ROW(),2)=0"), [2, 4, 6]);
    assert_eq!(of("SUMPRODUCT(($A$2:$A$7=$A2)*1)>1"), [2, 3, 4, 7]);
    assert_eq!(of("OR($A2=$C$1:$C$2)"), [2, 4, 6]);
    assert_eq!(of("IF($B2=\"\",FALSE,$B2<6)"), [2, 4]);
}

#[test]
fn the_cells_of_a_formula_move_with_it() {
    let mut c = Cells::new(&[&["1", "2", "3", "4"], &["4", "3", "2", "1"]]);
    assert_eq!(rows(&mut c, "SUM(A1:B1)=5", (1, 4), 1), [1, 2, 3, 4]);
    assert_eq!(rows(&mut c, "SUM(A1:A2)>4", (1, 4), 1), [2, 3]);
    // One column to the right, A became B.
    assert_eq!(rows(&mut c, "SUM(A1:A2)>4", (1, 4), 2), [1, 2]);
    // Past the edge of the sheet there is no such cell.
    assert_eq!(eval("SUM(A1:A2)", (5, 1), 1, 1, &c), None);
}

#[test]
fn the_day_is_the_one_of_the_view() {
    let mut c = Cells::new(&[&["46095", "46096", "46097"]]);
    c.clock = LocalTime::new(2026, 3, 15, 12, 0, 0);
    assert_eq!(rows(&mut c, "A1=TODAY()", (1, 3), 1), [2]);
    assert_eq!(rows(&mut c, "A1>NOW()", (1, 3), 1), [3]);
}

/// A range with a formula that has no value has no certain sum, and the rule formats nothing.
#[test]
fn a_formula_without_a_value() {
    let mut c = Cells::new(&[&["1", "2", "3"]]);
    assert_eq!(rows(&mut c, "SUM($A$1:$A$3)=6", (1, 3), 1), [1, 2, 3]);
    c.unknown = Some((2, 1));
    for f in [
        "SUM($A$1:$A$3)>0",
        "COUNTIF($A$1:$A$3,1)=1",
        "$A$2<5",
        "IFERROR($A$2,1)=1",
    ] {
        assert_eq!(rows(&mut c, f, (1, 3), 1), [] as [u32; 0], "{f}");
    }
}

#[test]
fn what_is_not_read() {
    for f in [
        "",
        "Rate>1",
        "Other!A1>1",
        "SUBTOTAL(103,A1)=1",
        "OFFSET(A1,1,0)>1",
        "INDIRECT(\"A1\")>1",
        "RAND()>0.5",
        "RANDBETWEEN(1,2)+TODAY()>1",
        "Z.TEST(A1:A9,1)>1",
        "MAP(A1:A3,1)>1",
        "CELL(\"row\",A1)>1",
        "A1:A3:A5>1",
        "T[Sum]>1",
        "A1#>1",
        "(A1>1",
    ] {
        assert!(!is_read(f, false), "{f}");
    }
    assert!(is_read("COUNTIF(Other!A1:A9,A1)>1", true));
    assert!(is_read("= A1 > 1", false));
}

/// An array is no answer.
#[test]
fn several_values() {
    let c = Cells::new(&[&["1", "2", "3"]]);
    assert_eq!(eval("A1:A3>1", (1, 1), 1, 1, &c), None);
}

/// A rule over thousands of rows that counts in the whole column reads the column once.
#[test]
fn long_columns_are_read_once() {
    let texts: Vec<String> = (0..20_000).map(|i| format!("v{}", i % 15_000)).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let mut c = Cells::new(&[&texts]);
    c.kept = Some(RuleCells::default());
    let start = Instant::now();
    let twice = (1..=20_000)
        .filter(|r| eval("COUNTIF($A:$A,$A1)>1", (1, 1), *r, 1, &c) == Some(Val::Bool(true)));
    assert_eq!(twice.count(), 10_000);
    assert!(start.elapsed() < Duration::from_secs(20), "too slow");
    let kept = c.kept.as_ref().unwrap().0.lock().unwrap();
    assert_eq!(kept.as_ref().unwrap().grid.cells.len(), 20_000);
}
