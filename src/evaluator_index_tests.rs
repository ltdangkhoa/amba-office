//! The indexes against the scan: the same workbooks calculated both ways have the same values, errors,
//! grades of errors, reasons and spills in every cell, and take no more steps with the indexes.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::super::{evaluate_workbook_until, CellEntry, SheetGrid, MAX_EVAL_DEPTH};
use super::{ASKED_BEFORE, MIN_ROWS};

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

fn evaluated(mut sheets: Vec<SheetGrid>, scan_only: bool) -> Vec<SheetGrid> {
    for g in &mut sheets {
        g.index.scan_only = scan_only;
    }
    // No test here is about the clock.
    evaluate_workbook_until(&mut sheets, Instant::now() + Duration::from_secs(3_600));
    sheets
}

/// Everything an evaluation leaves behind, in an order that can be compared.
fn outcome(g: &SheetGrid) -> Vec<String> {
    let mut cells = BTreeMap::new();
    for (at, cell) in &g.cells {
        let value = match cell {
            CellEntry::Number(n) => format!("{n} {:x}", n.to_bits()),
            CellEntry::Formula { raw, cached_result } => {
                format!(
                    "{raw} -> {cached_result:?} {:?}",
                    cached_result.map(f64::to_bits)
                )
            }
            other => format!("{other:?}"),
        };
        let more = (
            g.text_results.get(at),
            g.bool_results.get(at),
            g.errors.get(at),
            (g.sure_errors.contains(at), g.gap_errors.contains(at)),
            g.issues.get(at),
            g.spills.get(at),
            (g.blocked.contains(at), g.open.contains(at)),
        );
        cells.insert(*at, format!("{at:?} {value} {more:?}"));
    }
    let mut out: Vec<String> = cells.into_values().collect();
    out.push(format!("circular {} {:?}", g.circular, g.unsupported));
    out
}

/// Calculates `sheets` both ways and compares. How often the indexes gave an answer, by kind.
#[track_caller]
fn same(sheets: Vec<SheetGrid>, what: &str) -> [usize; 3] {
    let (scan, index) = (
        evaluated(sheets.clone(), true),
        evaluated(sheets.clone(), false),
    );
    let mut answers = [0; 3];
    for (a, b) in scan.iter().zip(&index) {
        assert!(!a.budget.exhausted && !b.budget.exhausted, "{what}");
        for (a, b) in outcome(a).iter().zip(&outcome(b)) {
            assert_eq!(a, b, "{what}: the scan first, then the index");
        }
        assert_eq!(a.cells.len(), b.cells.len(), "{what}");
        for (sum, n) in answers.iter_mut().zip(b.index.answers) {
            *sum += n;
        }
    }
    answers
}

const TEXTS: &[&str] = &[
    "abc",
    "ABC",
    "Abc",
    "abc ",
    "abcd",
    "",
    "111",
    "111.0",
    " 111",
    "1,110",
    "$111",
    "50%",
    "0.5",
    "straße",
    "STRASSE",
    "STRAßE",
    "ΟΔΟΣ",
    "οδος",
    "οδοσ",
    "İ",
    "i̇",
    "đường",
    "ĐƯỜNG",
    "a*c",
    "a?c",
    "a~*c",
    "~",
    "#N/A",
    "TRUE",
    "false",
    "2025-01-31",
    "1/2/2025",
    "=abc",
    ">5",
    "nan",
    "inf",
    "đươ\u{300}ng",
    "duong",
    "abc\u{200b}",
    "abc\u{a0}",
    "ab\u{ad}c",
    "111\r",
    "ＡＢＣ",
    "\u{200b}",
];

const NUMBERS: &[f64] = &[
    0.0,
    -0.0,
    1.0,
    2.0,
    111.0,
    0.5,
    0.3,
    0.1 + 0.2,
    0.3 - f64::EPSILON / 4.0,
    0.300_000_000_000_001,
    1110.0,
    45_688.0,
    1e15,
    1e15 + 1.0,
    123_456_789.123_456_7,
    123_456_789.123_456_7 + 2e-8,
    -7.25,
    1e-300,
    5.0,
];

/// What stands behind `=` in a cell that others look up; `{r}` is a row and `{o}` the other sheet.
const FORMULAS: &[&str] = &[
    "\"ab\"&\"c\"",
    "1+1",
    "0.1+0.2",
    "0.4-0.1",
    "1=1",
    "\"\"",
    "A{r}",
    "B{r}",
    "{o}!A{r}",
    "{o}!B{r}+1",
    "1/0",
    "VALUE(\"x\")",
    "VALUE(\"1/2/2025\")",
    "NOSUCH(1)",
    "NOSUCH(A{r})",
    "IFERROR(A{r},7)",
    "IF(A{r}=1,2,B{r})",
    "VLOOKUP(\"abc\",A2:C80,2,0)",
    "VLOOKUP(\"gone\",{o}!A2:C80,2,0)",
    "MATCH(\"gone\",A{r}:A{r}0,0)",
    "MATCH(111,{o}!A2:A80,0)",
    "SUMIF(A2:A80,\"abc\",C2:C80)",
    "COUNTIF({o}!A2:A80,A{r})",
];

/// Criteria that are no plain values.
const CRITERIA: &[&str] = &[
    "\">1\"",
    "\"<>abc\"",
    "\"<>\"",
    "\"=\"",
    "\"\"",
    "\"=abc\"",
    "\"=111\"",
    "\"a*\"",
    "\"a?c\"",
    "\"~\"",
    "\">=abc\"",
    "\">=\"",
    "\"#N/A\"",
    "\"<>#N/A\"",
    "\"TRUE\"",
    "\"<=TRUE\"",
    "\"1/2/2025\"",
    "\"2025-01-31\"",
    "\"50%\"",
    "\" 111 \"",
    "TRUE",
    "0.3",
    "0",
    "111",
];

/// Fills a cell. `mixed`: of 100 cells, how many are formulas, errors and the like.
fn fill(g: &mut SheetGrid, r: usize, c: usize, rng: &mut Rng, mixed: usize, other: &str) {
    if rng.below(100) < mixed {
        match rng.below(12) {
            0 => g.set_error(r, c, "#N/A"),
            1 => g.set_error(r, c, "#DIV/0!"),
            2 => g.set_unsure_error(r, c, "#VALUE!"),
            3 => g.set_error(r, c, "#UNKNOWN!"),
            4 => g.set_number(r, c, f64::NAN),
            5 => g.set_number(r, c, f64::INFINITY),
            _ => {
                let row = (2 + rng.below(90)).to_string();
                let f = rng.pick(FORMULAS).replace("{r}", &row);
                let f = format!("={}", f.replace("{o}", other));
                match rng.below(3) {
                    0 => g.set_plain_formula(r, c, f),
                    _ => g.set_formula(r, c, f, None),
                }
            }
        }
        return;
    }
    match rng.below(10) {
        0 => {}
        1 => g.set_bool(r, c, rng.below(2) == 1),
        2..=5 => g.set_text(r, c, rng.pick(TEXTS).into()),
        _ => g.set_number(r, c, NUMBERS[rng.below(NUMBERS.len())]),
    }
}

/// A formula that looks up or sums, in the row `r`.
fn question(rng: &mut Rng, r: usize, other: &str) -> String {
    let sheet = match rng.below(2) {
        0 => String::new(),
        _ => format!("{other}!"),
    };
    // Few ranges, so that each is asked often; the same start with several ends.
    let last = [60, 80, 80, 80, 90, 200][rng.below(6)];
    let first = [2, 2, 2, 5][rng.below(4)];
    let whole = rng.below(12) == 0;
    let range = |from: &str, to: &str| match whole {
        true => format!("{sheet}{from}:{to}"),
        false => format!("{sheet}${from}${first}:${to}${last}"),
    };
    let want = match rng.below(10) {
        // Hardly ever there.
        8 => rng
            .pick(&["\"gone\"", "\"göne\"", "77", "0.31", "TRUE"])
            .into(),
        0 => format!("\"{}\"", rng.pick(TEXTS)),
        1 => NUMBERS[rng.below(NUMBERS.len())].abs().to_string(),
        2 => format!("{other}!A{}", 2 + rng.below(90)),
        3 => format!("B{}", 2 + rng.below(90)),
        // Beyond the cells: an empty one.
        4 => "H500".into(),
        _ => format!("A{}", 2 + rng.below(90)),
    };
    let criterion = |rng: &mut Rng| match rng.below(3) {
        0 => rng.pick(CRITERIA).to_string(),
        // The same one again and again, too.
        1 => format!("A{}", 2 + rng.below(4)),
        _ => format!("A{}", 2 + rng.below(90)),
    };
    let (key, second, values) = (range("A", "A"), range("B", "B"), range("C", "C"));
    match rng.below(22) {
        0..=2 => format!(
            "=VLOOKUP({want},{},{},0)",
            range("A", "C"),
            1 + rng.below(4)
        ),
        3 => format!("=VLOOKUP({want},{},2)", range("A", "C")),
        4 => format!(
            "=MATCH({want},{key},{})",
            ["0", "0", "1", "-1"][rng.below(4)]
        ),
        5 => format!("=IFERROR(INDEX({values},MATCH({want},{second},0)),\"none\")"),
        6 => format!("=XLOOKUP({want},{key},{values},\"none\",{})", rng.below(3)),
        7 => format!("=XMATCH({want},{second},0,{})", ["1", "-1"][rng.below(2)]),
        8 => format!("=HLOOKUP({want},{},2,0)", range("A", "C")),
        9 | 10 => format!("=SUMIF({key},{},{values})", criterion(rng)),
        11 => format!("=SUMIF({second},{})", criterion(rng)),
        12 => format!("=COUNTIF({key},{})", criterion(rng)),
        13 => format!("=AVERAGEIF({key},{},{second})", criterion(rng)),
        14 => format!(
            "=SUMIFS({values},{key},{},{second},{})",
            criterion(rng),
            criterion(rng)
        ),
        15 => format!(
            "=COUNTIFS({second},{},{key},{},{values},{})",
            criterion(rng),
            criterion(rng),
            criterion(rng)
        ),
        16 => format!("=MAXIFS({values},{second},{})", criterion(rng)),
        17..=20 => block_question(rng, &sheet, first, last),
        // In a plain formula it is the cell of the own row that is looked for.
        _ => format!(
            "=VLOOKUP($A$2:$A$200,{},{},0)+0*{r}",
            range("A", "C"),
            1 + rng.below(3)
        ),
    }
}

/// A conditional sum over a block of 2 to 6 columns. The values are given as a block that is smaller, as
/// large or larger, and may reach into the columns of the formulas that ask.
fn block_question(rng: &mut Rng, sheet: &str, first: usize, last: usize) -> String {
    let name = |c: usize| ["A", "B", "C", "D", "E", "F", "G", "H"][c];
    let (from, cols) = ([0, 0, 1][rng.below(3)], 2 + rng.below(5));
    let to = (from + cols - 1).min(6);
    let block = format!("{sheet}${}${first}:${}${last}", name(from), name(to));
    let at = [0, 1, 3, 3, 5][rng.below(5)];
    let values = match rng.below(5) {
        0 => format!("{sheet}{}{first}", name(at)),
        1 => format!("{sheet}{}{first}:{}{last}", name(at), name(at)),
        2 => format!("{sheet}{}{first}:{}{}", name(at), name(at + 1), first + 7),
        3 => format!(
            "{sheet}{}3:{}{}",
            name(at),
            name((at + to - from).min(7)),
            last + 1
        ),
        _ => format!("{sheet}{}{first}:H400", name(at)),
    };
    let criterion = |rng: &mut Rng| match rng.below(4) {
        0 => rng.pick(CRITERIA).to_string(),
        1 => format!("A{}&\"\"", 2 + rng.below(90)),
        _ => format!("A{}", 2 + rng.below(12)),
    };
    // The block of the same shape two rows further down.
    let other = format!(
        "{sheet}{}{}:{}{}",
        name(from),
        first + 2,
        name(to),
        last + 2
    );
    let equal = format!("{sheet}{}{first}:{}{last}", name(1), name(1 + to - from));
    match rng.below(8) {
        0 => format!("=COUNTIF({block},{})", criterion(rng)),
        1 => format!("=AVERAGEIF({block},{},{values})", criterion(rng)),
        2 => format!("=SUMIF({block},{})", criterion(rng)),
        3 => format!(
            "=SUMIFS({equal},{block},{},{other},{})",
            criterion(rng),
            criterion(rng)
        ),
        4 => format!("=MINIFS({equal},{block},{})", criterion(rng)),
        _ => format!("=SUMIF({block},{},{values})", criterion(rng)),
    }
}

fn workbook(seed: u64) -> Vec<SheetGrid> {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    // From columns of constants only to those that are half formulas.
    let mixed = [0, 0, 2, 10, 50][rng.below(5)];
    ["One", "Two"]
        .into_iter()
        .zip(["Two", "One"])
        .map(|(name, other)| {
            let mut g = SheetGrid::named(name);
            for r in 1..=90 {
                for c in 1..=6 {
                    fill(&mut g, r, c, &mut rng, mixed, other);
                }
            }
            for r in 1..=90 {
                for c in 8..=9 {
                    let f = question(&mut rng, r, other);
                    match rng.below(2) {
                        0 => g.set_plain_formula(r, c, f),
                        _ => g.set_formula(r, c, f, None),
                    }
                }
            }
            for r in 10..20 {
                g.hidden_rows.insert(r);
            }
            g.filter_rows(12, 15);
            // Arrays that fill cells of the columns, and one whose cells are not known.
            if rng.below(3) == 0 {
                for r in 91..=97 {
                    g.cells.remove(&(r, 1));
                }
                g.set_formula(91, 1, "=SEQUENCE(4)".into(), None);
                g.set_formula(96, 2, "=TRANSPOSE(A2:B3)".into(), None);
            }
            if rng.below(6) == 0 {
                g.set_formula(70, 2, "=TAKE(SORT(C2:C9),3)".into(), None);
                g.dynamic.insert((70, 2));
            }
            g
        })
        .collect()
}

#[test]
fn generated_workbooks_have_the_same_values_by_index_and_by_scan() {
    let mut answers = [0; 3];
    let mut misses = [0; 2];
    for seed in 1..=400 {
        let more = same(workbook(seed), &format!("workbook {seed}"));
        answers = std::array::from_fn(|i| answers[i] + more[i]);
        for g in evaluated(workbook(seed), false) {
            for (at, why) in &g.issues {
                if why.ends_with(": no match") && g.errors.get(at) == Some(&"#N/A") {
                    misses[usize::from(g.sure_errors.contains(at))] += 1;
                }
            }
        }
    }
    assert!(
        misses.iter().all(|n| *n > 500),
        "lookups that find nothing, not sure and sure: {misses:?}"
    );
    assert!(
        answers.iter().all(|n| *n > 500),
        "the indexes are hardly used: {answers:?}"
    );
}

/// A sheet with `rows` cells of a column made by `cell`, and `ask` below one another in column E.
fn asked(rows: usize, cell: impl Fn(&mut SheetGrid, usize), ask: &[&str]) -> Vec<SheetGrid> {
    let mut g = SheetGrid::named("S");
    for r in 1..=rows {
        cell(&mut g, r);
        g.set_number(r, 2, r as f64);
    }
    let times = ASKED_BEFORE + 3;
    for (i, f) in ask.iter().cycle().take(ask.len() * times).enumerate() {
        g.set_formula(i + 1, 5, f.to_string(), None);
    }
    vec![g]
}

#[test]
fn a_chain_of_formulas_that_is_too_deep_ends_in_the_same_cell() {
    let rows = MAX_EVAL_DEPTH * 3;
    let chain = |g: &mut SheetGrid, r: usize| match r == rows {
        true => g.set_number(r, 1, 1.0),
        false => g.set_formula(r, 1, format!("=A{}+1", r + 1), None),
    };
    let mut sheets = asked(
        rows,
        chain,
        &[
            "=MATCH(3,A1:A768,0)",
            "=COUNTIF(A1:A768,3)",
            "=SUMIF(A500:A768,3,B500:B768)",
        ],
    );
    // Lookups as deep in the chain as a formula can be.
    for r in 1..=rows {
        let f = format!(
            "=IF(D{}>0,MATCH(5,$B$1:$B$768,0)+VLOOKUP(9,$A$700:$B$768,2,0),0)",
            r + 1
        );
        sheets[0].set_formula(r, 4, f, None);
    }
    sheets[0].set_number(rows + 1, 4, 1.0);
    same(sheets, "chain");
}

#[test]
fn a_lookup_too_deep_to_read_formulas_has_no_value() {
    let mut g = asked(
        100,
        |g, r| g.set_formula(r, 1, format!("=B{r}*1"), None),
        &["=MATCH(90,A1:A100,0)", "=COUNTIF(A1:A100,90)"],
    )
    .remove(0);
    // Two chains whose last formula is as deep as one can be. It reads no other formula there.
    for (col, last) in [(7, "=MATCH(90,A1:A100,0)"), (8, "=COUNTIF(A1:A100,90)")] {
        let name = ["G", "H"][col - 7];
        for i in 1..MAX_EVAL_DEPTH {
            g.set_formula(100 + i, col, format!("={name}{}+1", 101 + i), None);
        }
        g.set_formula(100 + MAX_EVAL_DEPTH, col, last.into(), None);
    }
    let run = |scan_only: bool| {
        let mut g = g.clone();
        g.index.scan_only = scan_only;
        g.evaluate_all_until(Instant::now() + Duration::from_secs(3_600));
        g
    };
    let (scan, index) = (run(true), run(false));
    assert!(index.index.answers[0] > 0 && index.index.answers[2] > 0);
    assert_eq!(scan.formula_value(101, 7), None);
    assert_eq!(outcome(&scan), outcome(&index));
}

#[test]
fn a_sum_that_adds_its_own_cell_is_not_the_sum_of_others() {
    let mut sheets = asked(60, |g, r| g.set_number(r, 1, (r % 3) as f64), &["=1"]);
    for (r, c) in [(7, 2), (10, 5), (11, 5)] {
        sheets[0].set_formula(r, c, "=SUMIF(A1:A60,1,B1:B60)".into(), None);
    }
    same(sheets.clone(), "a circle");
    let done = evaluated(sheets, false);
    // 1 + 4 + … + 58 without the 7, and that sum again in its place.
    assert_eq!(done[0].formula_value(7, 2), Some(super::Val::Num(583.0)));
    assert_eq!(done[0].formula_value(10, 5), Some(super::Val::Num(1_166.0)));
}

#[test]
fn a_range_with_the_formula_itself_and_circles_are_the_same() {
    let cell = |g: &mut SheetGrid, r: usize| match r % 9 {
        3 => g.set_formula(
            r,
            1,
            format!("=COUNTIF(A1:A80,{})+SUMIF(A1:A80,2)", r % 4),
            None,
        ),
        7 => g.set_formula(r, 1, "=VLOOKUP(5,A1:B80,2,0)".into(), None),
        n => g.set_number(r, 1, n as f64),
    };
    let ask = [
        "=COUNTIF(A1:A80,2)",
        "=MATCH(8,A1:A80,0)",
        "=SUMIF(A:A,1,E:E)",
        "=MATCH(77,A1:A80,0)",
    ];
    same(asked(80, cell, &ask), "circles");
}

#[test]
fn each_way_an_error_or_a_gap_stands_in_the_range_is_the_same() {
    type Put = fn(&mut SheetGrid, usize);
    let cells: &[(&str, Put)] = &[
        ("sure", |g, r| g.set_error(r, 1, "#N/A")),
        ("a miss", |g, r| {
            g.set_formula(r, 1, "=MATCH(0,B1:B60,0)".into(), None)
        }),
        ("a miss that is not sure", |g, r| {
            g.set_formula(r, 1, "=MATCH(0,B1:B60)".into(), None)
        }),
        ("another number", |g, r| {
            g.set_number(r, 1, 77.000_000_000_1)
        }),
        ("another text", |g, r| {
            g.set_text(r, 1, "none\u{200b}".into())
        }),
        ("a zero", |g, r| g.set_number(r, 1, 0.0)),
        ("unsure", |g, r| g.set_unsure_error(r, 1, "#VALUE!")),
        ("no value", |g, r| {
            g.set_formula(r, 1, "=NOSUCH(1)".into(), None)
        }),
        ("later", |g, r| g.set_formula(r, 1, "=B1+4".into(), None)),
        ("nan", |g, r| g.set_number(r, 1, f64::NAN)),
        ("empty", |g, r| drop(g.cells.remove(&(r, 1)))),
        ("value beside", |g, r| {
            g.set_number(r, 1, 5.0);
            g.set_formula(r, 2, "=NOSUCH(2)".into(), None);
        }),
    ];
    let ask = [
        "=MATCH(5,A1:A60,0)",
        "=MATCH(55,A1:A60,0)",
        "=MATCH(\"none\",A1:A60,0)",
        "=MATCH(\"none\",A1:A59,0)",
        "=MATCH(77,A1:A60,0)",
        "=MATCH(77,A1:A59,0)",
        "=XMATCH(H1,A1:A60)",
        "=VLOOKUP(H1,A1:B60,2,0)",
        "=XLOOKUP(\"nöne\",A1:A60,B1:B60)",
        "=SUM(XMATCH(TRUE,A1:A60),1)",
        "=XLOOKUP(5,A1:A60,B1:B60)",
        "=SUMIF(A1:A60,5,B1:B60)",
        "=SUMIF(A1:A60,50,B1:B60)",
        "=COUNTIF(A1:A60,\"#N/A\")",
        "=COUNTIFS(A1:A60,\">3\",B1:B60,7)",
        "=COUNTIFS(B1:B60,7,A1:A60,\">3\")",
        "=COUNTIFS(B1:B60,7,A1:A60,\"1/2/2025\")",
        "=COUNTIFS(A1:A60,\"1/2/2025\",B1:B60,7)",
    ];
    for (name, put) in cells {
        for at in [1, 5, 6, 33, 60] {
            let cell = |g: &mut SheetGrid, r: usize| g.set_number(r, 1, r as f64);
            let mut sheets = asked(60, cell, &ask);
            put(&mut sheets[0], at);
            same(sheets, &format!("{name} in row {at}"));
        }
    }
}

#[test]
fn a_sheet_that_is_changed_between_evaluations_is_read_again() {
    let mut g = asked(
        50,
        |g, r| g.set_number(r, 1, r as f64),
        &["=MATCH(40,A1:A50,0)"],
    )
    .remove(0);
    g.evaluate_all();
    assert_eq!(g.formula_value(5, 5), Some(super::Val::Num(40.0)));
    g.set_number(2, 1, 40.0);
    g.set_formula(9, 5, "=MATCH(40,A1:A50,0)+COUNTIF(A1:A50,40)".into(), None);
    let mut visited = Default::default();
    let v = g.evaluate_value(9, 5, &mut visited);
    assert_eq!(
        v,
        Some(super::Val::Num(4.0)),
        "without an evaluation around it"
    );
}

#[test]
fn a_column_is_read_once_however_often_it_is_asked() {
    let (rows, asks) = (2_000, 1_000);
    let mut data = SheetGrid::named("Data");
    for r in 1..=rows {
        data.set_text(r, 1, format!("Key{r}"));
        data.set_number(r, 2, r as f64);
        data.set_number(r, 3, (r % 4) as f64);
    }
    let mut g = SheetGrid::named("S");
    for r in 1..=asks {
        g.set_text(r, 1, format!("kEY{}", rows - r));
        g.set_formula(r, 2, format!("=VLOOKUP(A{r},Data!$A$1:$B$2000,2,0)"), None);
        g.set_formula(r, 3, format!("=SUMIF(Data!A:A,A{r},Data!B:B)"), None);
        // Every fourth row has the number: found once for each of the four.
        g.set_formula(r, 4, format!("=SUMIF(Data!C:C,{},Data!B:B)", r % 4), None);
    }
    let done = evaluated(vec![data, g], false);
    let steps = done[1].budget.steps;
    for r in 1..=asks {
        assert_eq!(done[1].formula_value(r, 2), done[1].formula_value(r, 3));
    }
    // Three columns, each scanned twice and read once more; the four sums; a few steps for a formula.
    let most = 3 * (ASKED_BEFORE + 1) * rows + 4 * 2 * rows + asks * 20;
    assert!(steps < most, "{steps} steps, more than {most}");
}

#[test]
fn a_block_is_read_once_and_added_up_in_the_order_of_the_scan() {
    let (rows, cols, asks) = (400, 5, 500);
    let mut g = SheetGrid::named("S");
    for r in 1..=rows {
        for c in 1..=cols {
            g.set_text(r, c, format!("k{}", (r * 3 + c) % 40));
            // Numbers whose sum depends on the order.
            let n = 10f64.powi((r * 7 + c * 5) as i32 % 17) / 3.0;
            g.set_number(r, c + cols, if (r + c) % 2 == 0 { n } else { -n });
        }
    }
    for r in 1..=asks {
        let f = format!("=SUMIF($A$1:$E$400,\"K{}\",$F$1:$F$400)", r % 40);
        g.set_formula(r, 12, f, None);
    }
    let by_scan = evaluated(vec![g.clone()], true);
    let by_index = evaluated(vec![g], false);
    assert_eq!(outcome(&by_scan[0]), outcome(&by_index[0]));
    let steps = by_index[0].budget.steps;
    // The block is scanned twice and read once; each of 40 sums takes 50 cells, a criterion and a value.
    let most = (ASKED_BEFORE + 1) * rows * cols + 40 * 50 * 2 + asks * 3;
    assert!(steps <= most, "{steps} steps, more than {most}");
}

/// A summary over a sheet with a formula that has no value: none of its sums has one, and each finds
/// that out without reading what comes before.
#[test]
fn sums_over_a_cell_without_a_value_do_not_scan_up_to_it() {
    let (rows, asks) = (1_000, 1_000);
    for put in [
        |g: &mut SheetGrid| g.set_formula(990, 3, "=NOSUCH(1)".into(), None),
        |g: &mut SheetGrid| g.set_unsure_error(990, 3, "#VALUE!"),
    ] {
        let mut data = SheetGrid::named("Data");
        for r in 1..=rows {
            for c in 1..=4 {
                data.set_number(r, c, (r * 4 + c) as f64);
            }
        }
        put(&mut data);
        let mut g = SheetGrid::named("S");
        for r in 1..=asks {
            let f = format!("=SUMIF(Data!A$1:D$1000,{},Data!B$1)", r * 3);
            g.set_formula(r, 1, f, None);
        }
        let sheets = vec![data, g];
        same(sheets.clone(), "a cell without a value");
        let done = evaluated(sheets, false);
        assert_eq!(done[1].formula_value(7, 1), None);
        let steps = done[1].budget.steps;
        let most = (ASKED_BEFORE + 1) * rows * 4 + asks * 6;
        assert!(steps <= most, "{steps} steps, more than {most}");
    }
}

#[test]
fn short_ranges_and_ranges_that_move_get_no_index() {
    let mut g = SheetGrid::named("S");
    for r in 1..=300 {
        g.set_number(r, 1, r as f64);
        g.set_formula(r, 2, format!("=MATCH(290,A{r}:A$300,0)"), None);
        g.set_formula(r, 3, format!("=MATCH(5,A$1:A${MIN_ROWS},0)"), None);
    }
    g.begin_budget(Instant::now() + Duration::from_secs(3_600));
    let mut visited = Default::default();
    for r in 1..=300 {
        g.evaluate_value(r, 2, &mut visited);
        g.evaluate_value(r, 3, &mut visited);
    }
    assert!(g.index.here.columns.is_empty());
    let starts: BTreeSet<_> = g.index.here.asked.keys().copied().collect();
    assert_eq!(starts.len(), 300 - MIN_ROWS);
}
