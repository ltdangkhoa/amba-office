use super::*;

#[test]
fn test_evaluator_basic_arithmetic() {
    let mut grid = SheetGrid::new();
    assert_eq!(evaluate_formula("=1+2", &mut grid), Some(3.0));
    assert_eq!(evaluate_formula("=10 - 4", &mut grid), Some(6.0));
    assert_eq!(evaluate_formula("=3 * 5", &mut grid), Some(15.0));
    assert_eq!(evaluate_formula("=20 / 4", &mut grid), Some(5.0));
    assert_eq!(evaluate_formula("=2 ^ 3", &mut grid), Some(8.0));
    assert_eq!(evaluate_formula("=(2 + 3) * 4", &mut grid), Some(20.0));
    assert_eq!(evaluate_formula("=100 * 50%", &mut grid), Some(50.0));
}

#[test]
fn test_evaluator_cell_references() {
    let mut grid = SheetGrid::new();
    // A1 is (row: 1, col: 1)
    grid.set_number(1, 1, 1000.0);
    // B1 is (row: 1, col: 2)
    grid.set_number(1, 2, 400.0);

    // =A1 - B1
    assert_eq!(evaluate_formula("=A1 - B1", &mut grid), Some(600.0));
    // =A1 * 0.1
    assert_eq!(evaluate_formula("=A1 * 0.1", &mut grid), Some(100.0));
    // =$A$1 / $B$1
    assert_eq!(evaluate_formula("=$A$1 / $B$1", &mut grid), Some(2.5));
}

#[test]
fn test_evaluator_range_functions() {
    let mut grid = SheetGrid::new();
    // Row 2: B2=10, C2=20, D2=30, E2=40
    grid.set_number(2, 2, 10.0);
    grid.set_number(2, 3, 20.0);
    grid.set_number(2, 4, 30.0);
    grid.set_number(2, 5, 40.0);

    assert_eq!(evaluate_formula("=SUM(B2:E2)", &mut grid), Some(100.0));
    assert_eq!(evaluate_formula("=AVERAGE(B2:E2)", &mut grid), Some(25.0));
    assert_eq!(evaluate_formula("=COUNT(B2:E2)", &mut grid), Some(4.0));
    assert_eq!(evaluate_formula("=MAX(B2:E2)", &mut grid), Some(40.0));
    assert_eq!(evaluate_formula("=MIN(B2:E2)", &mut grid), Some(10.0));
}

#[test]
fn test_evaluator_dependency_chain() {
    let mut grid = SheetGrid::new();
    // A1 = 100, B1 = 200
    grid.set_number(1, 1, 100.0);
    grid.set_number(1, 2, 200.0);
    // C1 = =A1+B1 (300)
    grid.set_formula(1, 3, "=A1+B1".to_string(), None);
    // D1 = =C1*0.1 (30)
    grid.set_formula(1, 4, "=C1*0.1".to_string(), None);
    // E1 = =C1+D1 (330)
    grid.set_formula(1, 5, "=C1+D1".to_string(), None);

    grid.evaluate_all();

    assert_eq!(grid.evaluate_cell(1, 3, &mut HashSet::new()), Some(300.0));
    assert_eq!(grid.evaluate_cell(1, 4, &mut HashSet::new()), Some(30.0));
    assert_eq!(grid.evaluate_cell(1, 5, &mut HashSet::new()), Some(330.0));
}

#[test]
fn test_evaluator_circular_reference() {
    let mut grid = SheetGrid::new();
    // A1 = =B1
    grid.set_formula(1, 1, "=B1".to_string(), None);
    // B1 = =A1
    grid.set_formula(1, 2, "=A1".to_string(), None);

    // Circular reference must return None without infinite recursion or panic
    assert_eq!(evaluate_formula("=A1", &mut grid), None);
}

#[test]
fn test_format_formula_result() {
    assert_eq!(format_formula_result(1234.0), "1234");
    assert_eq!(format_formula_result(1234.5), "1234.5");
    assert_eq!(format_formula_result(0.4), "0.4");
    assert_eq!(format_formula_result(0.0), "0");
    assert_eq!(format_formula_result(-0.0), "0");
    assert_eq!(format_formula_result(0.1 + 0.2), "0.3");
    assert_eq!(format_formula_result(1.0 / 3.0), "0.333333333333333");
    assert_eq!(format_formula_result(-1_234_567.891), "-1234567.891");
    assert_eq!(
        format_formula_result(1.0 / 25_400.0),
        "3.93700787401575E-05"
    );
    assert_eq!(format_formula_result(0.0001), "0.0001");
    assert_eq!(format_formula_result(1e-8), "1E-08");
    assert_eq!(format_formula_result(1e-120), "1E-120");
    assert_eq!(
        format_formula_result(123_456_789_012_345_680.0),
        "123456789012345680"
    );
    assert_eq!(format_formula_result(1e20), "100000000000000000000");
    assert_eq!(format_formula_result(6.02214076e23), "6.02214076E+23");
}
