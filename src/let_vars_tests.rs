use super::{mark_variables, written_out};
use crate::evaluator::{stored_form, StoredForm};

#[test]
fn a_let_is_written_out() {
    for (formula, out) in [
        ("LET(x,A1,x+1)", "(A1+1)"),
        ("LET(x,A1*2,x^2)", "((A1*2)^2)"),
        ("1+LET(x, 5 , x )", "1+5"),
        ("LET(x,A1:A3,SUM(x))", "SUM(A1:A3)"),
        ("LET(x,A1,y,x*2,x+y)", "(A1+(A1*2))"),
        ("_xlfn.LET(_xlpm.x,A1,_xlpm.X*2)", "(A1*2)"),
        (
            "let(Tax,SUM(A1:A3)*10%,IF(tax>5,tax,\"tax\"))",
            "IF((SUM(A1:A3)*10%)>5,(SUM(A1:A3)*10%),\"tax\")",
        ),
        // One in another, with a name that is there twice.
        ("LET(x,1,LET(x,x+1,x*2))", "((1+1)*2)"),
        ("LET(x,LET(y,A1,y+1),x*2)", "((A1+1)*2)"),
        ("LET(x,Data!A1,'My x'!B1+x)", "('My x'!B1+Data!A1)"),
        ("LET(x,-2,x^2)", "((-2)^2)"),
        ("LET(x,{1,2},SUM(x))", "SUM({1,2})"),
        ("LET(x,Sales[x],SUM(x))", "SUM(Sales[x])"),
        ("LET(á,2,á+1)", "(2+1)"),
        ("SUM(A1:A3)", "SUM(A1:A3)"),
        ("\"LET(x,1,x)\"", "\"LET(x,1,x)\""),
    ] {
        assert_eq!(written_out(formula), out, "{formula}");
    }
    // As they are.
    for formula in [
        "LET(x,1)",
        "LET(x,1,y,2)",
        "LET(x,,x)",
        "LET(x,1,x,2,x)",
        "LET(x,1,2)",
        "LET(x+1,1,x)",
        "LET(f,LAMBDA(a,a+1),f(2))",
        "LET(x,1,x",
        "LET(x,1,\"x)",
        "LET()",
        "OUTLET(x,1,x)",
    ] {
        assert_eq!(written_out(formula), formula);
    }
}

#[test]
fn one_that_grows_without_end_is_left() {
    let mut formula = String::from("LET(v0,A1");
    for i in 1..40 {
        formula += &format!(",v{i}x,v{0}x+v{0}x", i - 1).replace("v0x", "v0");
    }
    formula += ",v39x)";
    assert_eq!(written_out(&formula), formula);
}

#[test]
fn variables_have_a_prefix_in_a_file() {
    for (typed, file) in [
        ("LET(x,A1,x+1)", "LET(_xlpm.x,A1,_xlpm.x+1)"),
        ("LET(x,x,x)", "LET(_xlpm.x,x,_xlpm.x)"),
        ("LET(_xlpm.x,A1,_xlpm.x+1)", "LET(_xlpm.x,A1,_xlpm.x+1)"),
        (
            "LET(x,1,y,x,\"x\"&x&Data!x)",
            "LET(_xlpm.x,1,_xlpm.y,_xlpm.x,\"x\"&_xlpm.x&Data!x)",
        ),
        (
            "LAMBDA(a,b,a+b)(1,2)+a",
            "LAMBDA(_xlpm.a,_xlpm.b,_xlpm.a+_xlpm.b)(1,2)+a",
        ),
        (
            "LET(f,LAMBDA(a,a+1),f(2))",
            "LET(_xlpm.f,LAMBDA(_xlpm.a,_xlpm.a+1),_xlpm.f(2))",
        ),
        ("LET(x,1)", "LET(x,1)"),
        ("SUM(x)", "SUM(x)"),
    ] {
        assert_eq!(mark_variables(typed), file, "{typed}");
        assert_eq!(mark_variables(file), file, "{file} again");
    }
}

#[test]
fn values() {
    crate::evaluator::try_formula::check(
        &[("A1", "1"), ("A2", "2"), ("A3", "3"), ("B1", "!#N/A")],
        &[
            ("=LET(x,SUM(A1:A3),y,x*2,x+y)", "18"),
            ("=LET(r,A1:A3,SUM(r)/COUNT(r))", "2"),
            ("=LET(r,A1:A3,SUMPRODUCT(r*r))", "14"),
            ("=LET(x,B1,IFERROR(x,0))", "0"),
            ("=LET(x,A1,IF(x>0,\"more\",\"less\"))", "more"),
            ("=LET(f,LAMBDA(a,a+1),f(2))", "-"),
            ("=LET(x,1,y)", "-"),
        ],
    );
}

#[test]
fn stored_as_what_it_stands_for() {
    assert_eq!(stored_form("=LET(x,A1,x+1)"), StoredForm::Plain);
    assert_eq!(stored_form("=LET(r,A1:A3,SUM(r))"), StoredForm::Plain);
    assert_eq!(stored_form("=LET(r,A1:A3,SUM(r*2))"), StoredForm::Array);
    assert_eq!(stored_form("=LET(r,A1:A3,SORT(r))"), StoredForm::Array);
}
