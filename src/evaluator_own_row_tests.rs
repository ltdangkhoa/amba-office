use super::super::super::{
    evaluate_workbook, is_certain_plain, is_other_as_array, stored_form, SheetGrid, StoredForm, Val,
};

/// `S`: A1 to A5 are 5, 1, 7, 3, 9, B1 to B5 ten times that, A7 to C7 are 1, 2, 3. `T`: the same in A
/// a hundred times.
fn grids() -> [SheetGrid; 2] {
    let (mut s, mut t) = (SheetGrid::named("S"), SheetGrid::named("T"));
    for (i, n) in [5.0, 1.0, 7.0, 3.0, 9.0].into_iter().enumerate() {
        s.set_number(i + 1, 1, n);
        s.set_number(i + 1, 2, n * 10.0);
        t.set_number(i + 1, 1, n * 100.0);
    }
    for c in 1..=3 {
        s.set_number(7, c, c as f64);
    }
    [s, t]
}

/// The value of a formula that is stored plain in row 3, column E.
fn plain(formula: &str) -> Option<Val> {
    at(formula, 3, 5)
}

fn at(formula: &str, row: usize, col: usize) -> Option<Val> {
    let mut g = grids();
    g[0].set_plain_formula(row, col, formula.into());
    evaluate_workbook(&mut g);
    assert!(g[0].spills.is_empty(), "{formula} fills other cells");
    g[0].formula_value(row, col)
}

#[test]
fn a_range_for_one_value_is_the_cell_of_the_own_row_or_column() {
    for (formula, value) in [
        ("=$A$1:$A$5*2", 14.0),
        ("=A1:A5", 7.0),
        ("=(A1:A5)+1", 8.0),
        ("=A:A*2", 14.0),
        ("=T!$A$1:$A$5*2", 1400.0),
        ("='T'!A:A+A1:A5", 707.0),
        ("=-A1:A5%", -0.07),
        ("=IF(A1:A5>6,B1:B5,0)", 70.0),
        ("=IFERROR(A1:A5/0,B1:B5)", 70.0),
        ("=ROUND(A1:A5/2,0)", 4.0),
        ("=ABS(-A1:A5)", 7.0),
        // Criteria and what is looked up.
        ("=VLOOKUP(A1:A5,A1:B5,2,0)", 70.0),
        ("=SUMIF(A1:A5,A1:A5,B1:B5)", 70.0),
        ("=COUNTIF(A1:A5,\">\"&A1:A5)", 1.0),
        ("=SUMIFS(B1:B5,A1:A5,A1:A5)", 70.0),
        ("=INDEX(B1:B5,MATCH(A1:A5,A1:A5,0))", 70.0),
        ("=XLOOKUP(A1:A5,A1:A5,B1:B5)", 70.0),
    ] {
        assert_eq!(plain(formula), Some(Val::Num(value)), "{formula}");
    }
    // A row, for a formula below or above it.
    assert_eq!(at("=A7:C7*2", 9, 2), Some(Val::Num(4.0)));
}

#[test]
fn functions_that_take_whole_ranges_do_so_in_a_plain_formula() {
    for (formula, value) in [
        ("=MEDIAN(A1:A5)", 5.0),
        ("=VAR.P(A1:A5)", 8.0),
        ("=LARGE(A1:A5,2)", 7.0),
        ("=SMALL(A1:A5,2)", 3.0),
        ("=RANK(A3,$A$1:$A$5)", 2.0),
        ("=RANK(A1:A5,A1:A5)", 2.0),
        ("=PERCENTILE(A1:A5,0.5)", 5.0),
        ("=QUARTILE(A1:A5,2)", 5.0),
        ("=NPV(0,A1:A5)", 25.0),
        ("=LEN(TEXTJOIN(\"-\",TRUE,A1:A5))", 9.0),
        ("=NETWORKDAYS.INTL(46020,46026,1,A1:A5)", 5.0),
        ("=WORKDAY(46020,1,A1:A5)", 46021.0),
        ("=LOOKUP(2,1/(A1:A5>6),B1:B5)", 90.0),
        ("=SUMPRODUCT((MOD(ROW(A1:A5),2)=0)*A1:A5)", 4.0),
        ("=SUMPRODUCT(--ISNUMBER(SEARCH(\"0\",B1:B5)))", 5.0),
        ("=SUMPRODUCT(--(A1:A5=LARGE(A1:A5,1)),B1:B5)", 90.0),
        // Of one value, that of the own row.
        ("=CEILING(A1:A5,5)", 10.0),
        ("=TRUNC(A1:A5/2)", 3.0),
        ("=ROUND(PMT(0,A1:A5,-70),2)", 10.0),
        ("=ROW()", 3.0),
        ("=COLUMN()", 5.0),
        ("=ROW()-ROW(A$1)", 2.0),
        ("=CHOOSE(A2,10,20)", 10.0),
        ("=IFS(A3>5,1,TRUE,2)", 1.0),
        ("=SWITCH(A3,1,10,7,20)", 20.0),
    ] {
        assert_eq!(plain(formula), Some(Val::Num(value)), "{formula}");
    }
    // An array for which a spreadsheet takes the own row, and a range that is not certain.
    for formula in [
        "=MEDIAN(A1:A5*2)",
        "=LARGE(IF(A1:A5>2,A1:A5),1)",
        "=IRR(A1:A5*-1)",
        "=ROW(A1:A5)",
        "=ISEVEN(A1:A5)",
        "=MROUND(A1:A5,2)",
        "=CHOOSE(1,A1:A5,B1:B5)",
        "=IFS(A1:A5>2,1)",
        "=SWITCH(A1:A5,7,1)",
        "=WORKDAY(A1:A5,1)",
    ] {
        assert_eq!(plain(formula), None, "{formula}");
    }
}

#[test]
fn a_range_is_whole_where_the_function_takes_ranges_or_arrays() {
    for (formula, value) in [
        ("=SUM(A1:A5)", 25.0),
        ("=SUM((A1:A5))", 25.0),
        ("=SUM(A1:A5)*2", 50.0),
        ("=SUM(A1:A5,A7:C7)", 31.0),
        ("=ROUND(SUM(A1:A5)/2,0)", 13.0),
        ("=IF(SUM(A1:A5)>1,MAX(A1:A5),0)", 9.0),
        ("=SUMPRODUCT(A1:A5*B1:B5)", 1650.0),
        ("=SUMPRODUCT((A1:A5>4)*1,ROUND(B1:B5,0))", 210.0),
        ("=SUMPRODUCT(MAX((A1:A5<9)*B1:B5))", 70.0),
        ("=INDEX((A1:A5)*2,2)", 2.0),
        ("=SUMIF(A1:A5,\">4\",B1:B5)", 210.0),
        ("=COUNTIFS(A1:A5,\">1\",B1:B5,\"<90\")", 3.0),
        ("=SUBTOTAL(9,A1:A5)", 25.0),
        ("=ROWS(A1:A5)", 5.0),
        ("=SUM(FILTER(A1:A5,B1:B5>40))", 21.0),
        // The answer of `IF` with a test of one value is a range as it stands there.
        ("=SUM(IF(A3>1,A1:A5))", 25.0),
        ("=SUM(IF(A3>10,A1:A5,B1:B5))", 250.0),
        ("=SUM(IF($A$3=7,A1:A5,B1:B5),1)", 26.0),
        ("=MAX(IF(AND(A3>1,COUNTIF(A1:A5,7)=1),A1:A5,B1:B5))", 9.0),
        ("=SUM(IF(A3>10,A1:A5,IF(SUM(A1:A5)>1,B1:B5)))", 250.0),
    ] {
        assert_eq!(plain(formula), Some(Val::Num(value)), "{formula}");
    }
}

#[test]
fn a_formula_where_it_is_not_certain_has_no_value() {
    for formula in [
        // Beside the range, and a block.
        "=A1:A2*2",
        "=A1:B5*2",
        "=SUM(A1:A2*2)",
        "=IFERROR(A1:A2*2,0)",
        // One value of an array: a spreadsheet takes the own cell, the file may hold the whole total.
        "=SUM(A1:A5*2)",
        "=MAX(A1:A5*2)",
        "=SUM(A1:A5*B1:B5,1)",
        "=SUM(-A1:A5)",
        "=COUNT(1/A1:A5)",
        "=SUM(ROUND(A1:A5,0))",
        "=ROUND(SUM(A1:A5*2),0)",
        "=IF(A3>1,SUM(A1:A5*2),0)",
        "=AND(A1:A5>0)",
        // A test of several values, or of what is not known to be one.
        "=SUM(IF(A1:A5>6,1,0))",
        "=SUM(IF(A1:A5>1,A1:A5))",
        "=SUM(IF(A3>1,A1:A5*2))",
        "=SUM(IF(A3>1,A1:A5)*2)",
        "=SUM(IF(INDEX(A1:A5,0)>1,A1:A5))",
        "=SUM(IF(ROW(A1:A5)>1,A1:A5))",
        "=SUM(IF(3:3>1,A1:A5))",
        "=SUM(IF(A3>{1,9},A1:A5))",
        "=SUM(IF(RATE>1,A1:A5))",
        "=SUMPRODUCT(IF(A3>1,A1:A5*2))",
        // What `IFERROR` gives may be the range.
        "=MAX(IFERROR(A1:A5,0))",
        "=SUMPRODUCT(IF(A1:A5>4,B1:B5,0))",
        // An array for a function that looks something up in a range.
        "=MATCH(1,(A1:A5=7)*1,0)",
        "=XLOOKUP(1,(A1:A5=7)*1,B1:B5)",
        // Several values.
        "=SEQUENCE(3)",
        "=XLOOKUP(7,A1:A5,A1:B5)",
        "=SUM(SEQUENCE(3)*2)",
        "=SUM((A1:A5,B1:B5)*1)",
        "=SUM(A1:A5 A3:A4)",
    ] {
        assert_eq!(plain(formula), None, "{formula}");
    }
}

#[test]
fn what_a_plain_formula_takes_is_certain_or_not() {
    for (formula, certain) in [
        ("=A1:A5*2", true),
        ("=SUM(A1:A2)", true),
        ("=IFERROR(XLOOKUP(7,A1:A5,B1:B5),\"\")", true),
        ("=SUM(FILTER(A1:A5,B1:B5>40))", true),
        ("=A1:A2*2", false),
        ("=SUM(A1:A2*2)", false),
        ("=SUM(A1:A5*2)", false),
        ("=SUM(IF(A3>1,A1:A5))", true),
        ("=SUM(IF(A1:A5>1,A1:A5))", false),
        ("=SEQUENCE(3)", false),
    ] {
        assert_eq!(is_certain_plain(formula, (3, 5)), certain, "{formula}");
    }
}

/// Not stored plain, the same formulas are calculated over arrays as before.
#[test]
fn a_formula_of_an_array_takes_the_whole_range() {
    let mut g = grids();
    g[0].set_formula(3, 5, "=A1:A5*2".into(), None);
    g[0].set_formula(3, 6, "=SUM(A1:A5*2)".into(), None);
    evaluate_workbook(&mut g);
    assert_eq!(g[0].formula_value(3, 5), Some(Val::Num(10.0)));
    assert_eq!(g[0].spills.get(&(3, 5)), Some(&(5, 1)));
    assert_eq!(g[0].formula_value(3, 6), Some(Val::Num(50.0)));
}

#[test]
fn formulas_with_another_value_as_an_array() {
    for (formula, other) in [
        ("=SUM(A1:A5*2)", true),
        ("=COUNT(10/(A1:A5-1))", true),
        ("=MATCH(1,(A1:A5=7)*1,0)", true),
        ("=SUM(IF(A1:A5>1,A1:A5))", true),
        ("=SUM(IF(A3>1,A1:A5,B1:B5))", false),
        ("=SUM(A1:A5)", false),
        ("=SUMPRODUCT(A1:A5*2)", false),
        ("=XLOOKUP(7,A1:A5,B1:B5)", false),
        ("=SUM(A1#)", false),
        ("=A1*2", false),
        ("=SUM(\"A1:A5\")", false),
    ] {
        assert_eq!(is_other_as_array(formula), other, "{formula}");
    }
}

/// What is right as a plain formula stays one: a file gets an array only for a reason.
#[test]
fn the_form_a_new_formula_is_stored_in() {
    use StoredForm::{Array, Plain, Several};
    for (form, formulas) in [
        (
            Plain,
            &[
                "=A1*2",
                "=SUM(A1:A5)",
                "=SUM(B:B)",
                "=SUM(A1:A5,B1:B5)/COUNT(A1:A5)",
                "=SUMPRODUCT(A1:A5*B1:B5)",
                "=SUMPRODUCT(--(A1:A5=\"x\"),B1:B5)",
                "=SUMPRODUCT(MAX((A1:A5>2)*B1:B5))",
                "=SUMPRODUCT(1/COUNTIF(A1:A5,A1:A5))",
                "=SUMIF(A1:A5,\">4\",B1:B5)",
                "=SUMIFS(C:C,A:A,E2,B:B,\">\"&F2)",
                "=INDEX(B1:B5,MATCH(E2,A1:A5,0))",
                "=VLOOKUP(E2,Data!A:C,3,0)",
                "=XLOOKUP(7,A1:A5,B1:B5)",
                "=LOOKUP(2,1/(A1:A5=7),B1:B5)",
                "=IFERROR(B2/SUM(B1:B5),0)",
                "=IF(SUM(A1:A5)>2,\"a\",\"b\")",
                "=\"A1:A5\"&A1",
                "=MEDIAN(A1:A5)",
                // Functions that are not calculated here, with ranges as they are.
                "=FTEST(A1:A5)",
                "=ROUND(STDEV(A1:A5)/SUM(A1:A5),2)",
                "=RANK(A2,$A$1:$A$5)",
                "=LARGE((A1:A5,B1:B5),1)",
                "=SUM(A1:INDEX(A:A,5))",
                "=N(A1:A5)",
                // `SUMPRODUCT` calculates with arrays, whatever the function.
                "=SUMPRODUCT(N(A1:A5>2),B1:B5)",
                "=SUMPRODUCT(--ISNUMBER(SEARCH(\"x\",UPPER(A1:A5))))",
                "=SUMPRODUCT((MONTH(A1:A5)=1)*(YEAR(A1:A5)=2025)*B1:B5)",
                "=SUMPRODUCT(LARGE((A1:A5=\"x\")*B1:B5,{1,2}))",
                // So does `AGGREGATE` with a function that takes arrays.
                "=AGGREGATE(14,6,B2:B10/(A2:A10=\"x\"),1)",
                "=IFERROR(AGGREGATE(15,6,B2:B10/(A2:A10=E1),ROWS(A$1:A1)),\"\")",
                "=INDEX(B:B,AGGREGATE(15,6,ROW(A2:A10)/(A2:A10=\"x\"),ROWS($1:1)))",
                "=AGGREGATE(9,6,B2:B10)",
                "=AGGREGATE(9,6,B2:B10,C2:C10)",
                "=AGGREGATE(14,6,B2:B10,2)",
                "=A2/AGGREGATE(9,5,$A$2:$A$10)",
                // The usual ways without an array.
                "=INDEX(C2:C9,MATCH(1,INDEX((A2:A9=\"x\")*(B2:B9=\"y\"),0),0))",
                "=LOOKUP(2,1/((A1:A5=E1)*(B1:B5=F1)),C1:C5)",
                "=SUM(COUNTIF(A1:A5,{\"a\",\"b\"}))",
                "=SUM(SUMIFS(C:C,A:A,{\"a\",\"b\"}))",
                "=SUM(LARGE(A1:A5,{1,2,3}))",
                "=SUM(IF($E$1=\"plan\",C2:C10,D2:D10))",
                "=VLOOKUP(E1,CHOOSE({1,2},B2:B9,A2:A9),2,0)",
                "=NPV(E1,B2:B9)+B1",
            ][..],
        ),
        (
            Array,
            &[
                "=SUM(A1:A5*B1:B5)",
                "=SUM(A1:A5*B1:B5)/SUM(B1:B5)",
                "=A2/SUM($A$1:$A$5*$B$1:$B$5)",
                "=ROUND(SUM(A:A*B:B),0)",
                "=MAX(IF(A1:A5=\"x\",B1:B5))",
                "=SUMPRODUCT(IF(A1:A5>4,B1:B5,0))",
                "=SUM(SUMIF(A1:A5,E1:E3,B1:B5))",
                "=INDEX(C1:C5,MATCH(1,(A1:A5=7)*(B1:B5=2),0))",
                "=SUM(A1:INDEX(A:A,5)*2)",
                "=MIN(IF(A1:A5=\"x\",B1:B5))",
                "=AVERAGE(IF(A1:A5=\"x\",B1:B5))",
                "=INDEX(C2:C9,MATCH(1,(A2:A9=\"x\")*(B2:B9=\"y\"),0))",
                "=RANK(SUM(A1:A5*B1:B5),C1:C5)",
                // One value for certain, also of those that are not calculated here.
                "=FTEST(IF(A1:A5=\"x\",B1:B5))",
                "=MEDIAN(IF(A1:A5=\"x\",B1:B5))",
                "=ROUND(STDEV.S(IF(A1:A5>2,B1:B5)),2)",
                "=LARGE(A1:A5*B1:B5,1)",
                "=SMALL(IF(A1:A5=\"x\",B1:B5),E1)",
                "=PERCENTILE.INC(IF(A1:A5>2,B1:B5),0.9)",
                "=TEXTJOIN(\", \",TRUE,IF(A1:A5=\"x\",B1:B5,\"\"))",
                "=SUM(A1:A5*B1:B5)/MEDIAN(A1:A5)",
                "=INDEX(B2:B9,SMALL(IF(A2:A9=\"x\",ROW(A2:A9)-ROW(A2)+1),ROWS(A$1:A1)))",
                "=IFERROR(INDEX(B:B,SMALL(IF(A2:A9=E1,ROW(A2:A9)),ROW(A1))),\"\")",
                "=INDEX(B:B,SMALL(IF(A2:A9=E1,ROW(A2:A9)),ROW()-1))",
                "=LARGE(IF(A2:A9=\"x\",B2:B9),COUNTIF(A2:A9,\"x\"))",
                "=AVERAGE(LARGE(IF(A2:A9=\"x\",B2:B9),{1,2,3}))",
                "=INDEX(B:B,MATCH(TRUE,A1:A5>2,0))",
                "=VLOOKUP(E1&F1,CHOOSE({1,2},A2:A9&B2:B9,C2:C9),2,0)",
                "=SUM(--(TEXT(A2:A9,\"yyyy-mm\")=E1),0)",
                "=SUM(1/COUNTIF(A2:A9,A2:A9))",
                "=NPV(E1,B2:B9*C2:C9)-B1",
                // What an array function gives.
                "=FILTER(A1:A5,B1:B5>2)",
                "=TRANSPOSE(A1:A5)",
                "=COUNTA(UNIQUE(A1:A5))",
            ][..],
        ),
        (
            Several,
            &[
                "=A1:A5",
                "=A1:A5*2",
                "=ROUND(A1:A5,0)",
                "=IF(A1:A5>2,1,0)",
                "=A1:A5*2+SUM(A1:A5*2)",
                "=VLOOKUP(A1:A5,D:E,2,0)",
                "=SUMIF(A1:A5,E1:E3,B1:B5)",
                "=INDEX(B1:B5,MATCH(E1:E3,A1:A5,0))",
                // Not certain: the function is not known here.
                "=PROB(A1:A5*2,B1:B5,C1:C5)",
                // One value for each place asked for.
                "=LARGE(A1:A5*B1:B5,E1:E3)",
                "=LARGE(A1:A5*B1:B5,{1,2})",
                "=LARGE(A1:A5*B1:B5,ROW(A1:A2))",
                "=AGGREGATE(14,6,A1:A5*B1:B5,E1:E3)",
                "=AGGREGATE(14,6,A1:A5*B1:B5,{1,2})",
                "=AGGREGATE(14,6,A1:A5,E1:E3)",
                "=NPV(E1:E3*2,B1:B5)",
            ][..],
        ),
    ] {
        for formula in formulas {
            assert_eq!(stored_form(formula), form, "{formula}");
        }
    }
}

/// The usual conditions over ranges have the value of the whole ranges.
#[test]
fn conditions_over_ranges_are_calculated_as_arrays() {
    let mut g = SheetGrid::named("S");
    let rows = [
        ("x", "n", 40.0),
        ("x", "y", 10.0),
        ("z", "y", 5.0),
        ("x", "y", 25.0),
    ];
    for (i, (a, b, n)) in rows.into_iter().enumerate() {
        g.set_text(i + 2, 1, a.into());
        g.set_text(i + 2, 2, b.into());
        g.set_number(i + 2, 3, n);
    }
    let cases = [
        ("=INDEX(C2:C5,MATCH(1,(A2:A5=\"x\")*(B2:B5=\"y\"),0))", 10.0),
        ("=MAX(IF(A2:A5=\"x\",C2:C5))", 40.0),
        ("=MIN(IF(A2:A5=\"x\",C2:C5))", 10.0),
        ("=AVERAGE(IF(A2:A5=\"x\",C2:C5))", 25.0),
    ];
    for (i, (formula, _)) in cases.iter().enumerate() {
        g.set_formula(i + 2, 5, formula.to_string(), None);
    }
    let mut grids = [g];
    evaluate_workbook(&mut grids);
    for (i, (formula, value)) in cases.iter().enumerate() {
        assert_eq!(stored_form(formula), StoredForm::Array, "{formula}");
        let seen = grids[0].formula_value(i + 2, 5);
        assert_eq!(seen, Some(Val::Num(*value)), "{formula}");
    }
}

/// Functions within functions, whose last argument is looked at, are read in time.
#[test]
fn nested_functions_are_read_once() {
    let mut formula = "A1:A5".to_string();
    for _ in 0..60 {
        formula = format!("ROUND(1,LARGE({formula}*2,ROWS(A1:A3)))");
    }
    let begin = std::time::Instant::now();
    assert_eq!(stored_form(&format!("={formula}")), StoredForm::Array);
    assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
}
