//! Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::check;

#[test]
fn large_and_small() {
    check(
        &[
            ("A2", "3"),
            ("A3", "5"),
            ("A4", "3"),
            ("A5", "5"),
            ("A6", "4"),
            ("B2", "4"),
            ("B3", "2"),
            ("B4", "4"),
            ("B5", "6"),
            ("B6", "7"),
            ("C1", "word"),
            ("C2", "TRUE"),
            ("C3", "8"),
            ("D1", "!#N/A"),
            ("D2", "2"),
            ("E1", "=SEQUENCE(5)"),
            ("F2", "3"),
            ("F3", "4"),
            ("F4", "5"),
            ("F5", "2"),
            ("F6", "3"),
            ("F7", "4"),
            ("F8", "6"),
            ("F9", "4"),
            ("F10", "7"),
            ("G2", "1"),
            ("G3", "4"),
            ("G4", "8"),
            ("G5", "3"),
            ("G6", "7"),
            ("G7", "12"),
            ("G8", "54"),
            ("G9", "8"),
            ("G10", "23"),
        ],
        &[
            // LARGE
            ("=LARGE(A2:B6,3)", "5"),
            ("=LARGE(A2:B6,7)", "4"),
            // SMALL
            ("=SMALL(F2:F10,4)", "4"),
            ("=SMALL(G2:G10,2)", "3"),
            ("=LARGE(A2:B6,0)", "#NUM!"),
            ("=LARGE(A2:B6,11)", "#NUM!"),
            ("=SMALL(H1:H9,1)", "#NUM!"),
            ("=IFERROR(LARGE(A2:B6,11),\"\")&\"|\"", "|"),
            ("=LARGE(A2:B6,1.5)", "-"),
            ("=LARGE(A2:B6,\"1\")", "7"),
            ("=LARGE(A2:B6,\"x\")", "#VALUE! ?"),
            ("=LARGE(A2:B6,)", "-"),
            ("=LARGE(A2:B6)", "-"),
            ("=LARGE(C1:C3,1)", "8"),
            ("=LARGE(C1:C3,2)", "#NUM!"),
            ("=LARGE(D1:D2,1)", "#N/A"),
            ("=LARGE(A2:A6,D1)", "#N/A ?"),
            ("=LARGE(E1#,2)", "4"),
            ("=LARGE(E1:E5,E2)", "4"),
            ("=LARGE(5,1)", "5"),
            ("=LARGE(\"5\",1)", "-"),
            ("=LARGE(A2:B6,1)+SMALL(A2:B6,1)", "9"),
            ("=SUMPRODUCT(--(A2:A6=LARGE(A2:A6,1)))", "2"),
        ],
    );
}

#[test]
fn percentiles_and_quartiles() {
    check(
        &[
            ("A2", "1"),
            ("A3", "3"),
            ("A4", "2"),
            ("A5", "4"),
            ("B1", "1"),
            ("B2", "2"),
            ("B3", "3"),
            ("B4", "6"),
            ("B5", "6"),
            ("B6", "6"),
            ("B7", "7"),
            ("B8", "8"),
            ("B9", "9"),
            ("C1", "1"),
            ("C2", "2"),
            ("C3", "4"),
            ("C4", "7"),
            ("C5", "8"),
            ("C6", "9"),
            ("C7", "10"),
            ("C8", "12"),
            ("D1", "6"),
            ("D2", "7"),
            ("D3", "15"),
            ("D4", "36"),
            ("D5", "39"),
            ("D6", "40"),
            ("D7", "41"),
            ("D8", "42"),
            ("D9", "43"),
            ("D10", "47"),
            ("D11", "49"),
        ],
        &[
            // PERCENTILE, PERCENTILE.INC
            ("=PERCENTILE(A2:A5,0.3)", "1.9"),
            ("=PERCENTILE.INC(A2:A5,0.3)", "1.9"),
            ("=PERCENTILE(A2:A5,0)", "1"),
            ("=PERCENTILE(A2:A5,1)", "4"),
            ("=PERCENTILE(A2:A5,1.1)", "#NUM!"),
            ("=PERCENTILE(A2:A5,-0.1)", "#NUM!"),
            ("=PERCENTILE(H1:H5,0.5)", "#NUM!"),
            ("=PERCENTILE(A2,0.5)", "1"),
            // PERCENTILE.EXC
            ("=PERCENTILE.EXC(B1:B9,0.25)", "2.5"),
            ("=PERCENTILE.EXC(B1:B9,0)", "#NUM!"),
            ("=PERCENTILE.EXC(B1:B9,0.01)", "#NUM!"),
            ("=PERCENTILE.EXC(B1:B9,2)", "#NUM!"),
            ("=PERCENTILE.EXC(B1:B9,0.1)", "1"),
            // QUARTILE, QUARTILE.INC
            ("=QUARTILE(C1:C8,1)", "3.5"),
            ("=QUARTILE.INC(C1:C8,1)", "3.5"),
            ("=QUARTILE(C1:C8,1.9)", "3.5"),
            ("=QUARTILE(C1:C8,0)", "1"),
            ("=QUARTILE(C1:C8,2)=MEDIAN(C1:C8)", "TRUE"),
            ("=QUARTILE(C1:C8,4)", "12"),
            ("=QUARTILE(C1:C8,5)", "#NUM!"),
            ("=QUARTILE(C1:C8,-1)", "#NUM!"),
            // QUARTILE.EXC
            ("=QUARTILE.EXC(D1:D11,1)", "15"),
            ("=QUARTILE.EXC(D1:D11,3)", "43"),
            ("=QUARTILE.EXC(D1:D11,0)", "#NUM!"),
            ("=QUARTILE.EXC(D1:D11,4)", "#NUM!"),
            ("=QUARTILE.EXC(D1:D2,1)", "#NUM!"),
        ],
    );
}

#[test]
fn ranks() {
    check(
        &[
            ("A2", "7"),
            ("A3", "3.5"),
            ("A4", "3.5"),
            ("A5", "1"),
            ("A6", "2"),
            ("B2", "89"),
            ("B3", "88"),
            ("B4", "92"),
            ("B5", "101"),
            ("B6", "94"),
            ("B7", "97"),
            ("B8", "95"),
            ("C1", "word"),
            ("C2", "TRUE"),
            ("C3", "!#N/A"),
            ("C4", "=0.1+0.2"),
            ("C5", "0.3"),
        ],
        &[
            // RANK, RANK.EQ
            ("=RANK(A3,A2:A6,1)", "3"),
            ("=RANK(A2,A2:A6,1)", "5"),
            ("=RANK.EQ(A2,A2:A6,1)", "5"),
            ("=RANK.EQ(A6,A2:A6)", "4"),
            ("=RANK.EQ(A3,A2:A6,1)", "3"),
            // RANK.AVG
            ("=RANK.AVG(94,B2:B8)", "4"),
            ("=RANK.AVG(A3,A2:A6)", "2.5"),
            ("=RANK(A2,A2:A6,)", "1"),
            ("=RANK(6,A2:A6)", "#N/A"),
            ("=RANK(\"7\",A2:A6)", "1"),
            ("=RANK(C1,A2:A6)", "#VALUE! ?"),
            ("=RANK(C2,A2:A6)", "-"),
            ("=RANK(D9,A2:A6)", "-"),
            ("=RANK(C3,A2:A6)", "#N/A"),
            ("=RANK(A2,A2:C6)", "#N/A ??"),
            ("=RANK(C5,C4:C5)", "-"),
            ("=RANK(A2,5)", "-"),
            ("=RANK(A2)", "-"),
            ("=RANK(A2:A6,A2:A6)", "#VALUE! ??"),
        ],
    );
}

#[test]
fn large_numbers_that_differ_are_not_the_same() {
    let cells = &[
        ("A1", "10000000001"),
        ("A2", "10000000002"),
        ("A3", "0.0000000001"),
    ];
    check(cells, &[("=RANK(A1,A1:A3)", "2"), ("=RANK(A3,A1:A3)", "3")]);
}

#[test]
fn a_mean_without_the_ends() {
    let cells: Vec<(String, &str)> = (1..)
        .zip(["4", "5", "6", "7", "2", "3", "4", "5", "1", "2", "3"])
        .map(|(r, v)| (format!("A{r}"), v))
        .collect();
    let cells: Vec<(&str, &str)> = cells.iter().map(|(a, v)| (a.as_str(), *v)).collect();
    check(
        &cells,
        &[
            ("=ROUND(TRIMMEAN(A1:A11,0.2),3)", "3.778"),
            ("=TRIMMEAN(A1:A10,0)", "3.9"),
            ("=TRIMMEAN(A1:A4,0.5)", "5.5"),
            ("=TRIMMEAN(A1:A11,1)", "-"),
            ("=TRIMMEAN(A1:A11,1.5)", "#NUM! ?"),
            ("=TRIMMEAN(A1:A11,-0.1)", "#NUM! ?"),
            ("=TRIMMEAN(B1:B3,0.2)", "#NUM! ?"),
            ("=TRIMMEAN(A1:A11)", "-"),
        ],
    );
}

#[test]
fn ranks_as_a_share() {
    let lists = [
        (
            "A",
            &["13", "12", "11", "8", "4", "3", "2", "1", "1", "1"][..],
        ),
        ("B", &["1", "2", "3", "6", "6", "6", "7", "8", "9"][..]),
    ];
    let cells: Vec<(String, &str)> = lists
        .iter()
        .flat_map(|(c, v)| (1..).zip(*v).map(move |(r, v)| (format!("{c}{r}"), *v)))
        .collect();
    let cells: Vec<(&str, &str)> = cells.iter().map(|(a, v)| (a.as_str(), *v)).collect();
    check(
        &cells,
        &[
            ("=PERCENTRANK(A1:A10,2)", "0.333"),
            ("=PERCENTRANK.INC(A1:A10,4)", "0.555"),
            ("=PERCENTRANK.INC(A1:A10,8)", "0.666"),
            ("=PERCENTRANK.INC(A1:A10,5)", "0.583"),
            ("=PERCENTRANK.INC(A1:A10,1)", "0"),
            ("=PERCENTRANK.INC(A1:A10,13)", "1"),
            ("=PERCENTRANK.INC(A1:A10,8,1)", "0.6"),
            ("=PERCENTRANK.EXC(B1:B9,7)", "0.7"),
            ("=PERCENTRANK.EXC(B1:B9,5.43)", "0.381"),
            ("=PERCENTRANK.EXC(B1:B9,5.43,1)", "0.3"),
            ("=PERCENTRANK.EXC(B1:B9,10)", "#N/A ?"),
            ("=PERCENTRANK(A1:A10,1.5)", "-"),
            ("=PERCENTRANK(A1:A10,2,0)", "#NUM! ?"),
            ("=PERCENTRANK(C1:C3,2)", "#NUM! ?"),
        ],
    );
}
