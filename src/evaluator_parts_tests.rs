//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column};

#[test]
fn before_and_after() {
    check(
        &[
            ("A1", "Little Red Riding Hood's red hood"),
            ("A2", "HD-2027-015"),
            ("A3", "!#N/A"),
            ("A4", "aXbxc"),
        ],
        &[
            ("=TEXTBEFORE(A1,\"red\")", "Little Red Riding Hood's "),
            ("=TEXTBEFORE(A1,\"Red\")", "Little "),
            ("=TEXTAFTER(A1,\"red\",2)", "#N/A ?"),
            ("=TEXTAFTER(A2,\"-\")", "2027-015"),
            ("=TEXTAFTER(A2,\"-\",2)", "015"),
            ("=TEXTAFTER(A2,\"-\",-1)", "015"),
            ("=TEXTBEFORE(A2,\"-\",-1)", "HD-2027"),
            ("=TEXTBEFORE(A2,\"-\",3)", "#N/A ?"),
            ("=TEXTBEFORE(A2,\"/\",,,,\"none\")", "none"),
            ("=TEXTBEFORE(A2,\"/\",,,,)", ""),
            ("=TEXTBEFORE(A2,\"-\",0)", "#VALUE! ?"),
            ("=TEXTBEFORE(A2,\"-\",99)", "#VALUE! ?"),
            ("=TEXTAFTER(A4,\"x\",1,1)", "bxc"),
            ("=TEXTAFTER(A4,\"x\")", "c"),
            ("=TEXTAFTER(A2,\"/\",1,0,1)", "-"),
            ("=TEXTBEFORE(A2,\"\")", "-"),
            ("=TEXTBEFORE(A3,\"-\")", "#N/A ?"),
            ("=TEXTAFTER(\"Đường Lê Lợi, Quận 1\",\", \")", "Quận 1"),
        ],
    );
    assert_eq!(
        column(
            &[("A1", "a-1"), ("A2", "b-2")],
            "=TEXTAFTER(A1:A2,\"-\")",
            2
        ),
        ["1", "2"]
    );
}

#[test]
fn texts_of_numbers() {
    check(
        &[
            ("A1", "1234.567"),
            ("A2", "-1234.567"),
            ("A3", "word"),
            ("A4", "TRUE"),
        ],
        &[
            ("=FIXED(A1,1)", "1,234.6"),
            ("=FIXED(A1,-1)", "1,230"),
            ("=FIXED(A2,-1,TRUE)", "-1230"),
            ("=FIXED(44.332)", "44.33"),
            ("=FIXED(A1,99)", "-"),
            ("=T(A3)", "word"),
            ("=T(A1)", ""),
            ("=T(A4)", ""),
            ("=NUMBERVALUE(\"2.500,27\",\",\",\".\")", "2500.27"),
            ("=NUMBERVALUE(\"3.5%\",\".\",\",\")", "0.035"),
            ("=NUMBERVALUE(\" 1 000 \")", "1000"),
            ("=NUMBERVALUE(\"\")", "0"),
            ("=NUMBERVALUE(\"1.5\")", "-"),
            ("=NUMBERVALUE(\"1,5,0\",\",\",\".\")", "#VALUE! ?"),
            ("=NUMBERVALUE(\"1,5.0\",\",\",\".\")", "#VALUE! ?"),
            ("=NUMBERVALUE(\"abc\",\",\",\".\")", "#VALUE! ?"),
            ("=ADDRESS(2,3)", "$C$2"),
            ("=ADDRESS(2,3,2)", "C$2"),
            ("=ADDRESS(2,3,4)", "C2"),
            ("=ADDRESS(2,3,2,FALSE)", "R2C[3]"),
            (
                "=ADDRESS(2,3,1,FALSE,\"EXCEL SHEET\")",
                "'EXCEL SHEET'!R2C3",
            ),
            ("=ADDRESS(2,3,1,TRUE,\"Data\")", "Data!$C$2"),
            ("=ADDRESS(1,30,,TRUE)", "$AD$1"),
            ("=ADDRESS(0,3)", "#VALUE! ?"),
        ],
    );
}

#[test]
fn dates_and_times_of_texts() {
    check(
        &[("A1", "'2011-02-23"), ("A2", "40000")],
        &[
            ("=DATEVALUE(A1)", "40597"),
            ("=DATEVALUE(\"8/22/2011\")", "#VALUE! ??"),
            ("=DATEVALUE(\"word\")", "#VALUE! ?"),
            ("=DATEVALUE(A2)", "#VALUE! ?"),
            ("=TIMEVALUE(\"12:00\")", "0.5"),
            ("=ROUND(TIMEVALUE(\"6:35 AM\"),6)", "0.274306"),
            ("=ROUND(TIMEVALUE(\"2:24 PM\"),9)", "0.6"),
            ("=TIMEVALUE(\"12:00 AM\")", "0"),
            ("=ROUND(TIMEVALUE(\"18:30:36\"),6)", "0.77125"),
            ("=TIMEVALUE(\"25:00\")", "#VALUE! ??"),
            ("=TIMEVALUE(\"13:00 PM\")", "#VALUE! ??"),
        ],
    );
}
