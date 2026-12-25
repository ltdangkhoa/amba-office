//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column, eval};

/// `Việt` with its accents behind the letters: `e`, a dot below and a circumflex.
const APART: &str = "Vie\u{323}\u{302}t";

#[test]
fn substitute() {
    let cells = &[
        ("A1", "Sales Data"),
        ("A2", "Quarter 1, 2008"),
        ("A3", "Quarter 1, 2011"),
        ("B1", "!#N/A"),
        ("B2", "120.5"),
        ("C1", "Tiếng Việt, tiếng Việt"),
    ];
    check(
        cells,
        &[
            // SUBSTITUTE
            ("=SUBSTITUTE(A1,\"Sales\",\"Cost\")", "Cost Data"),
            ("=SUBSTITUTE(A2,\"1\",\"2\",1)", "Quarter 2, 2008"),
            ("=SUBSTITUTE(A3,\"1\",\"2\",3)", "Quarter 1, 2012"),
            ("=SUBSTITUTE(\"abc\",\"B\",\"x\")", "abc"),
            ("=SUBSTITUTE(\"aaaa\",\"aa\",\"b\")", "bb"),
            ("=SUBSTITUTE(\"abab\",\"b\",\"\")", "aa"),
            ("=SUBSTITUTE(\"abab\",\"b\",)", "aa"),
            ("=SUBSTITUTE(\"abab\",\"\",\"x\")", "abab"),
            ("=SUBSTITUTE(\"abab\",\"b\",\"x\",9)", "abab"),
            ("=SUBSTITUTE(\"abab\",\"b\",\"x\",2.9)", "abax"),
            ("=SUBSTITUTE(\"abab\",\"b\",\"x\",0)", "#VALUE! ?"),
            ("=SUBSTITUTE(B2,\".\",\",\")", "120,5"),
            ("=SUBSTITUTE(TRUE,\"T\",\"t\")", "tRUE"),
            ("=SUBSTITUTE(D9,\"a\",\"b\")&\"|\"", "|"),
            ("=SUBSTITUTE(B1,\"a\",\"b\")", "#N/A"),
            ("=IFERROR(SUBSTITUTE(B1,\"a\",\"b\"),\"-\")", "-"),
            (
                "=SUBSTITUTE(C1,\"Việt\",\"Anh\",2)",
                "Tiếng Việt, tiếng Anh",
            ),
            ("=SUBSTITUTE(\"a😀b\",\"😀\",\"-\")", "a-b"),
            // It overlaps itself; the third is not certain.
            ("=SUBSTITUTE(\"aaaa\",\"aa\",\"b\",2)", "-"),
            ("=SUBSTITUTE(\"aaaa\",\"aa\",\"b\",1)", "baa"),
            ("=SUBSTITUTE(A1,\"a\")", "-"),
            ("=SUBSTITUTE(,\"a\",\"b\")", "-"),
        ],
    );
}

#[test]
fn letters_composed_and_decomposed_are_not_guessed() {
    let cells = &[("A1", "Việt Nam"), ("A2", APART), ("A3", "resume\u{301}")];
    let apart = |f: &str| f.replace("VIET", APART);
    for (f, want) in [
        ("=SUBSTITUTE(A2,\"VIET\",\"x\")", "x"),
        ("=SUBSTITUTE(A1,\"VIET\",\"x\")", "-"),
        ("=SUBSTITUTE(A2,\"Việt\",\"x\")", "-"),
        ("=SUBSTITUTE(A2,\"t\",\"x\")", "Vie\u{323}\u{302}x"),
        // The `e` has accents behind it.
        ("=SUBSTITUTE(A2,\"e\",\"x\")", "-"),
        ("=SEARCH(\"viet\",A1)", "#VALUE!"),
        ("=SEARCH(\"VIỆT\",A1)", "1"),
        ("=SEARCH(\"T\",A2)", "6"),
        ("=SEARCH(\"VIET\",A2)", "1"),
        ("=FIND(\"e\",A2)", "-"),
        ("=FIND(\"e\",A3)", "2"),
        ("=FIND(\"Việt\",A2)", "-"),
        ("=FIND(\"VIET\",A1)", "-"),
        ("=REPLACE(A2,1,1,\"v\")", "vie\u{323}\u{302}t"),
        ("=PROPER(\"trần văn việt\")", "Trần Văn Việt"),
        ("=PROPER(\"ĐÀ NẴNG\")", "Đà Nẵng"),
        // A letter behind an accent of its own: its case is not certain.
        ("=PROPER(A2)", "-"),
        ("=PROPER(A3)", "Resume\u{301}"),
        ("=UNICODE(A2)", "86"),
        ("=SWITCH(A1,\"VIET\",1,2)", "-"),
        ("=SWITCH(A1,\"VIỆT NAM\",1,2)", "1"),
    ] {
        assert_eq!(eval(cells, &apart(f)), want, "{f}");
    }
}

#[test]
fn replace() {
    let cells = &[
        ("A2", "abcdefghijk"),
        ("A3", "2009"),
        ("A4", "123456"),
        ("B1", "!#DIV/0!"),
    ];
    check(
        cells,
        &[
            // REPLACE
            ("=REPLACE(A2,6,5,\"*\")", "abcde*k"),
            ("=REPLACE(A3,3,2,\"10\")", "2010"),
            ("=REPLACE(A4,1,3,\"@\")", "@456"),
            ("=REPLACE(\"abc\",2,0,\"-\")", "a-bc"),
            ("=REPLACE(\"abc\",9,2,\"-\")", "abc-"),
            ("=REPLACE(\"abc\",2,99,\"\")", "a"),
            ("=REPLACE(\"abc\",2,1,)", "ac"),
            ("=REPLACE(\"abc\",0,1,\"x\")", "#VALUE!"),
            ("=REPLACE(\"abc\",1,-1,\"x\")", "#VALUE!"),
            ("=REPLACE(\"abc\",\"x\",1,\"y\")", "#VALUE! ?"),
            ("=REPLACE(B1,1,1,\"y\")", "#DIV/0!"),
            // How many characters an emoji counts for is not the same in every workbook.
            ("=REPLACE(\"a😀b\",1,1,\"x\")", "-"),
            ("=REPLACE(\"a😀b\",1,2,\"x\")", "-"),
            ("=REPLACE(\"a😀b\",3,1,\"x\")", "-"),
            ("=REPLACE(\"abc\",1,1)", "-"),
        ],
    );
}

#[test]
fn search_and_find() {
    let cells = &[
        ("A2", "Statements"),
        ("A3", "Profit Margin"),
        ("A4", "margin"),
        ("A5", "The \"boss\" is here."),
        ("B1", "Miriam McGovern"),
        ("B2", "!#N/A"),
        ("B3", "2500"),
    ];
    check(
        cells,
        &[
            // SEARCH
            ("=SEARCH(\"e\",A2,6)", "7"),
            ("=SEARCH(A4,A3)", "8"),
            ("=REPLACE(A3,SEARCH(A4,A3),6,\"Amount\")", "Profit Amount"),
            ("=MID(A3,SEARCH(\" \",A3)+1,4)", "Marg"),
            ("=SEARCH(\"\"\"\",A5)", "5"),
            ("=SEARCH(\"Y\",\"AYF0093.YoungMensApparel\",8)", "9"),
            // FIND
            ("=FIND(\"M\",B1)", "1"),
            ("=FIND(\"m\",B1)", "6"),
            ("=FIND(\"M\",B1,3)", "8"),
            ("=SEARCH(\"5\",B3)", "2"),
            ("=FIND(\"zz\",A2)", "#VALUE!"),
            ("=FIND(\"statements\",A2)", "#VALUE!"),
            ("=SEARCH(\"e\",A2,0)", "#VALUE!"),
            ("=SEARCH(\"e\",A2,99)", "#VALUE!"),
            ("=ISNUMBER(SEARCH(\"zz\",A2))", "FALSE"),
            ("=IFERROR(SEARCH(\"zz\",A2),0)", "0"),
            ("=SEARCH(\"x\",B2)", "#N/A"),
            ("=SEARCH(B2,A2)", "#N/A"),
            // An empty cell has nothing in it.
            ("=SEARCH(\"x\",D9)", "#VALUE!"),
            ("=SEARCH(D9,A2)", "1"),
            ("=FIND(\"\",\"abc\",2)", "2"),
            ("=FIND(\"\",\"abc\",4)", "-"),
            ("=FIND(\"\",\"\")", "-"),
            // Signs that stand for others.
            ("=SEARCH(\"m*n\",A3)", "8"),
            ("=SEARCH(\"r?f\",A3)", "2"),
            ("=SEARCH(\"*g\",A3)", "1"),
            ("=SEARCH(\"i*zz\",A3)", "#VALUE!"),
            ("=SEARCH(\"~?\",\"a?b\")", "2"),
            ("=SEARCH(\"~*\",\"a*b\")", "2"),
            ("=SEARCH(\"~~\",\"a~b\")", "2"),
            ("=SEARCH(\"~a\",\"~a\")", "-"),
            ("=FIND(\"?\",\"a?b\")", "2"),
            ("=FIND(\"*\",\"ab\")", "#VALUE!"),
            ("=FIND(\"a\",\"a😀b\")", "-"),
            ("=FIND(\"😀\",\"a😀b\")", "-"),
            ("=FIND(\"😀\",\"ab\")", "#VALUE!"),
            ("=FIND(\"b\",\"a😀b\")", "-"),
            ("=FIND(\"z\",\"a😀b\")", "-"),
            ("=SEARCH(\"a?\",\"a😀b\")", "-"),
            ("=SEARCH(\"a\",\"a\",)", "-"),
            ("=SEARCH(\"a\")", "-"),
        ],
    );
    assert_eq!(
        column(
            &[("A1", "x1"), ("A2", "b"), ("A3", "ax")],
            "=SEARCH(\"x\",A1:A3)",
            3
        ),
        ["1", "#VALUE! ??", "2"]
    );
    assert_eq!(
        eval(
            &[("A1", "x1"), ("A2", "b"), ("A3", "ax")],
            "=SUMPRODUCT(--ISNUMBER(SEARCH(\"x\",A1:A3)))"
        ),
        "2"
    );
}

#[test]
fn proper_rept_and_clean() {
    let cells = &[("B1", "!#N/A"), ("B2", "a\nb\u{1}c"), ("B3", "a\u{81}b")];
    check(
        cells,
        &[
            // PROPER
            ("=PROPER(\"this is a TITLE\")", "This Is A Title"),
            ("=PROPER(\"2-way street\")", "2-Way Street"),
            ("=PROPER(\"76BudGet\")", "76Budget"),
            ("=PROPER(12)", "12"),
            ("=PROPER(TRUE)", "True"),
            ("=PROPER(\"straße\")", "-"),
            ("=PROPER(B1)", "#N/A"),
            // REPT
            ("=REPT(\"*-\",3)", "*-*-*-"),
            ("=REPT(\"-\",10)", "----------"),
            ("=REPT(\"ab\",2.9)", "abab"),
            ("=REPT(\"ab\",0)&\"|\"", "|"),
            ("=REPT(\"ab\",D9)&\"|\"", "|"),
            ("=REPT(\"ab\",-1)", "#VALUE! ?"),
            ("=LEN(REPT(\"a\",32767))", "32767"),
            ("=REPT(\"a\",32768)", "#VALUE!"),
            ("=REPT(\"a\",1E+300)", "#VALUE!"),
            ("=REPT(\"a\",)", "-"),
            ("=REPT(4,3)", "444"),
            ("=REPT(\"a\",\"x\")", "#VALUE! ?"),
            ("=REPT(\"a\",\"1/2/2025\")", "#VALUE! ??"),
            // CLEAN
            (
                "=CLEAN(CHAR(9)&\"Monthly report\"&CHAR(10))",
                "Monthly report",
            ),
            ("=CLEAN(B2)", "abc"),
            ("=CLEAN(\"a\"&CHAR(160)&\"b\")", "a\u{a0}b"),
            ("=CLEAN(B3)", "-"),
        ],
    );
}

#[test]
fn characters_and_their_numbers() {
    check(
        &[("B1", "!#N/A"), ("B2", "A1:B2")],
        &[
            // CHAR, CODE, UNICHAR, UNICODE
            ("=CHAR(65)", "A"),
            ("=CHAR(33)", "!"),
            ("=CODE(\"A\")", "65"),
            ("=CODE(\"!\")", "33"),
            ("=UNICHAR(66)", "B"),
            ("=UNICHAR(32)&\"|\"", " |"),
            ("=UNICHAR(0)", "#VALUE!"),
            ("=UNICODE(\" \")", "32"),
            ("=UNICODE(\"B\")", "66"),
            ("=\"a\"&CHAR(10)&\"b\"", "a\nb"),
            ("=CHAR(65.9)", "A"),
            ("=CHAR(0)", "#VALUE!"),
            ("=CHAR(256)", "#VALUE!"),
            ("=CHAR(-1)", "#VALUE!"),
            ("=CHAR(D9)", "#VALUE!"),
            ("=CHAR(160)", "\u{a0}"),
            // By the code page of the system.
            ("=CHAR(200)", "-"),
            ("=CODE(\"é\")", "-"),
            ("=CODE(\"\")", "#VALUE!"),
            ("=UNICODE(\"\")", "#VALUE!"),
            ("=UNICODE(D9)", "#VALUE!"),
            ("=UNICODE(\"ệ\")", "7879"),
            ("=UNICODE(\"😀b\")", "128512"),
            ("=UNICHAR(128512)", "😀"),
            ("=UNICHAR(7879)", "ệ"),
            ("=UNICHAR(55357)", "-"),
            ("=UNICHAR(1)", "-"),
            ("=UNICHAR(1114112)", "#VALUE!"),
            ("=CODE(B1)", "#N/A"),
            ("=CHAR(\"x\")", "#VALUE! ?"),
            ("=CHAR()", "-"),
            ("=NA()", "#N/A"),
            ("=NA()+1", "#N/A"),
            ("=IFNA(NA(),\"none\")", "none"),
            ("=NA(1)", "-"),
        ],
    );
}

#[test]
fn a_long_text_is_searched_in_time() {
    let begin = std::time::Instant::now();
    let cells = &[("A1", "=REPT(\"a\",32000)")];
    assert_eq!(eval(cells, "=SEARCH(\"a*a*a*a*b\",A1)"), "#VALUE!");
    assert_eq!(eval(cells, "=LEN(SUBSTITUTE(A1,\"aa\",\"b\"))"), "16000");
    assert_eq!(eval(cells, "=SUBSTITUTE(A1,\"a\",A1)"), "#VALUE! ?");
    assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
}

/// Some workbooks count an emoji as two characters and others as one; every other text has one length.
#[test]
fn only_a_text_with_an_emoji_has_no_length() {
    let none = [
        "=LEN(\"a😀\")",
        "=LEFT(\"a😀\",1)",
        "=RIGHT(\"😀a\",1)",
        "=MID(\"a😀b\",1,1)",
        "=SEARCH(\"a\",\"a😀\")",
        "=LEN(\"𠀀\")",
        "=LEN(A1)",
        "=IF(LEN(A1)>1,1,2)",
        "=SUMPRODUCT(LEN(A1:A2))",
    ];
    // The text of A2 has its accents in the letters, that of A3 behind them.
    let cells = &[
        ("A1", "hi 👋"),
        ("A2", "Nguyễn Thị Ánh"),
        ("A3", "Nguye\u{302}\u{303}n"),
        ("A4", "数量€"),
    ];
    let shown: Vec<String> = none.iter().map(|f| eval(cells, f)).collect();
    assert!(shown.iter().all(|v| v == "-"), "{shown:?}");
    check(
        cells,
        &[
            ("=LEN(A2)", "14"),
            ("=LEFT(A2,6)", "Nguyễn"),
            ("=RIGHT(A2,3)", "Ánh"),
            ("=MID(A2,8,3)", "Thị"),
            ("=FIND(\"Ánh\",A2)", "12"),
            ("=SEARCH(\"thị\",A2)", "8"),
            ("=REPLACE(A2,12,3,\"Đức\")", "Nguyễn Thị Đức"),
            ("=LEN(A3)", "8"),
            ("=LEN(A4)", "3"),
            ("=LEFT(A4,2)", "数量"),
            // What does not count characters is not touched.
            ("=SUBSTITUTE(A1,\"hi\",\"ho\")", "ho 👋"),
            ("=A1&\"!\"", "hi 👋!"),
            ("=TRIM(A1)", "hi 👋"),
        ],
    );
}
