//! Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::{check, eval};

#[test]
fn ifs() {
    let grade = "=IFS(A1>89,\"A\",A1>79,\"B\",A1>69,\"C\",A1>59,\"D\",TRUE,\"F\")";
    // IFS
    for (score, want) in [
        ("93", "A"),
        ("89", "B"),
        ("71", "C"),
        ("60", "D"),
        ("58", "F"),
    ] {
        assert_eq!(eval(&[("A1", score)], grade), want);
    }
    check(
        &[("A1", "5"), ("B1", "!#N/A"), ("C1", "x")],
        &[
            // Only what is needed is evaluated.
            ("=IFS(A1>1,\"yes\",1/0,\"no\")", "yes"),
            ("=IFS(A1>9,1/0,A1>1,2)", "2"),
            ("=IFS(A1>1,A1*2,TRUE,NOSUCH(1))", "10"),
            ("=IFS(A1>1,A1*2,TRUE,SUM({1,2}*3))+1", "11"),
            ("=IFS(A1>9,1,A1>8,2)", "#N/A"),
            ("=IFNA(IFS(A1>9,1),\"none\")", "none"),
            ("=IFS(1/0,1,TRUE,2)", "#DIV/0!"),
            ("=IFS(B1>1,1,TRUE,2)", "#N/A"),
            ("=IFS(A1>1,B1)", "#N/A"),
            ("=IFS(\"x\",1)", "#VALUE! ?"),
            // A test that is no logical.
            ("=IFS(1,2)", "-"),
            ("=IFS(D9,2)", "-"),
            ("=IFS(A1>1,)", "-"),
            ("=IFS(A1>1,2,3)", "-"),
            ("=IFS(A1>1)", "-"),
            ("=IFS()", "-"),
            ("=IFS(A1>1,A1:A3)", "-"),
            ("=IFS(A1>1,C1)", "x"),
            ("=IFS(A1>1,IF(A1>2,\"in\",0),TRUE,(1))", "in"),
        ],
    );
}

#[test]
fn switch() {
    check(
        &[
            ("A2", "2"),
            ("A3", "99"),
            ("A6", "3"),
            ("B1", "!#DIV/0!"),
            ("B2", "Yes"),
            ("B3", "0.3"),
            ("B4", "=0.1+0.2"),
            ("B5", "TRUE"),
        ],
        &[
            // SWITCH
            (
                "=SWITCH(WEEKDAY(A2),1,\"Sunday\",2,\"Monday\",3,\"Tuesday\",\"No match\")",
                "Monday",
            ),
            (
                "=SWITCH(A3,1,\"Sunday\",2,\"Monday\",3,\"Tuesday\")",
                "#N/A",
            ),
            (
                "=SWITCH(A3,1,\"Sunday\",2,\"Monday\",3,\"Tuesday\",\"No match\")",
                "No match",
            ),
            (
                "=SWITCH(A2,1,\"Sunday\",7,\"Saturday\",\"weekday\")",
                "weekday",
            ),
            (
                "=SWITCH(A6,1,\"Sunday\",2,\"Monday\",3,\"Tuesday\",\"No match\")",
                "Tuesday",
            ),
            ("=SWITCH(B2,\"yes\",1,0)", "1"),
            ("=SWITCH(\"1\",1,\"a\",\"b\")", "b"),
            ("=SWITCH(B5,1,\"a\",TRUE,\"b\")", "b"),
            ("=SWITCH(TRUE,A2>5,\"big\",A2>1,\"some\",\"few\")", "some"),
            ("=SWITCH(A2,1,1/0,2,5,1/0)", "5"),
            ("=SWITCH(A2,1/0,1,2,5)", "#DIV/0!"),
            ("=SWITCH(B1,1,2,3)", "#DIV/0!"),
            // The two differ in the last digit; an empty cell may be 0 or a text.
            ("=SWITCH(B4,B3,1,2)", "-"),
            ("=SWITCH(D9,0,1,2)", "-"),
            ("=SWITCH(A2,2,)", "-"),
            ("=SWITCH(A2,2)", "-"),
            ("=SWITCH(A2:A3,2,1,0)", "-"),
        ],
    );
}

#[test]
fn choose() {
    check(
        &[
            ("A2", "1st"),
            ("A3", "2nd"),
            ("A4", "3rd"),
            ("A5", "Finished"),
            ("B2", "Nails"),
            ("B3", "Screws"),
            ("B4", "Nuts"),
            ("B5", "Bolts"),
            ("C1", "!#N/A"),
            ("C2", "7"),
        ],
        &[
            // CHOOSE
            ("=CHOOSE(2,A2,A3,A4,A5)", "2nd"),
            ("=CHOOSE(4,B2,B3,B4,B5)", "Bolts"),
            ("=CHOOSE(3,\"Wide\",115,\"world\",8)", "world"),
            ("=CHOOSE(1.9,\"a\",\"b\")", "a"),
            ("=CHOOSE(\"2\",\"a\",\"b\")", "b"),
            ("=CHOOSE(TRUE,\"a\",\"b\")", "a"),
            ("=CHOOSE(0,\"a\",\"b\")", "#VALUE!"),
            ("=CHOOSE(3,\"a\",\"b\")", "#VALUE!"),
            ("=CHOOSE(D9,\"a\",\"b\")", "#VALUE!"),
            ("=CHOOSE(\"x\",\"a\",\"b\")", "#VALUE! ?"),
            ("=CHOOSE(C1,\"a\",\"b\")", "#N/A"),
            ("=CHOOSE(2,1/0,5)", "5"),
            ("=CHOOSE(1,1/0,5)", "#DIV/0!"),
            ("=CHOOSE(2,A1:A3,5)", "5"),
            ("=CHOOSE(1,C2,5)*2", "14"),
            ("=SUM(CHOOSE(1,C2,5),1)", "8"),
            // A range that is chosen, and an argument left empty.
            ("=SUM(CHOOSE(2,A1:A3,C2:C3))", "-"),
            ("=CHOOSE(1,,2)", "-"),
            ("=CHOOSE(1)", "-"),
            ("=CHOOSE()", "-"),
        ],
    );
}

#[test]
fn textjoin() {
    let cells = &[
        ("A2", "a1"),
        ("B2", "b1"),
        ("A3", "a2"),
        ("B3", "b2"),
        ("A5", "a4"),
        ("B5", "b4"),
        ("C1", "!#N/A"),
        ("C2", "1.5"),
        ("C3", "TRUE"),
        ("C4", "="),
        ("D1", "=SEQUENCE(3)"),
        ("E1", "=\"\""),
    ];
    check(
        cells,
        &[
            // TEXTJOIN
            ("=TEXTJOIN(\", \",TRUE,A2:B5)", "a1, b1, a2, b2, a4, b4"),
            (
                "=TEXTJOIN(\", \",FALSE,A2:B5)",
                "a1, b1, a2, b2, , , a4, b4",
            ),
            (
                "=TEXTJOIN(\" \",TRUE,\"The\",\"sun\",\"will\",\"come\",\"up\",\"tomorrow.\")",
                "The sun will come up tomorrow.",
            ),
            ("=TEXTJOIN(\"-\",,A2:A5)", "a1-a2-a4"),
            ("=TEXTJOIN(,1,A2:A5)", "a1a2a4"),
            ("=TEXTJOIN(\"-\",TRUE,C2:C3,\"\",7)", "1.5-TRUE-7"),
            ("=TEXTJOIN(\"-\",TRUE,E1,\"x\")", "x"),
            ("=TEXTJOIN(\"-\",FALSE,E1,\"x\")", "-x"),
            ("=TEXTJOIN(\"-\",TRUE,D1#)", "1-2-3"),
            ("=TEXTJOIN(\"-\",TRUE,D1:D3*2)", "2-4-6"),
            ("=TEXTJOIN(\"-\",TRUE,IF(D1:D3>1,D1:D3,\"\"))", "2-3"),
            // The empty cells below the last used row count.
            (
                "=TEXTJOIN(\"-\",FALSE,D2:D53)",
                "2-3--------------------------------------------------",
            ),
            ("=TEXTJOIN(\"-\",FALSE,A:A)", "#VALUE! ?"),
            ("=LEN(TEXTJOIN(\"\",FALSE,A:A))", "6"),
            ("=TEXTJOIN(\"-\",TRUE,C1,1)", "#N/A ?"),
            ("=IFERROR(TEXTJOIN(\"-\",TRUE,C1:C2),\"e\")", "e"),
            ("=TEXTJOIN(\"-\",\"x\",1)", "-"),
            ("=TEXTJOIN(\"-\",TRUE)", "-"),
            ("=TEXTJOIN(\"-\",TRUE,1,)", "-"),
            ("=TEXTJOIN(A2:A3,TRUE,1,2)", "#VALUE! ??"),
        ],
    );
}
