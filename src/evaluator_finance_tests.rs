//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column, eval};

#[test]
fn payments_and_values() {
    let cells = &[("A1", "!#N/A"), ("A2", "word"), ("A3", "=(0.1+0.2-0.3)")];
    check(
        cells,
        &[
            // PMT
            ("=ROUND(PMT(8%/12,10,10000),2)", "-1037.03"),
            ("=ROUND(PMT(8%/12,10,10000,0,1),2)", "-1030.16"),
            ("=ROUND(PMT(6%/12,18*12,0,50000),2)", "-129.08"),
            ("=PMT(0,10,1000)", "-100"),
            ("=PMT(0,10,1000,-500)", "-50"),
            ("=ROUND(PMT(8%/12,10,10000,,1),2)", "-1030.16"),
            ("=PMT(1%,0,1000)", "#NUM! ?"),
            ("=PMT(1%,10,1000,0,2)", "-"),
            ("=PMT(-1,10,1000)", "-"),
            ("=PMT(A3,10,1000)", "-"),
            ("=PMT(A1,10,1000)", "#N/A"),
            ("=PMT(A2,10,1000)", "#VALUE! ?"),
            ("=PMT(1%,10)", "-"),
            ("=PMT(1%,,1000)", "-"),
            // PV
            ("=ROUND(PV(0.08/12,12*20,500,,0),2)", "-59777.15"),
            ("=PV(0,10,5)", "-50"),
            ("=ROUND(PV(10%,1,0,110),8)", "-100"),
            // FV
            ("=ROUND(FV(0.06/12,10,-200,-500,1),2)", "2581.4"),
            ("=ROUND(FV(0.12/12,12,-1000),2)", "12682.5"),
            ("=ROUND(FV(0.11/12,35,-2000,,1),2)", "82846.25"),
            ("=ROUND(FV(0.06/12,12,-100,-1000,1),2)", "2301.4"),
            ("=FV(0,3,-10)", "30"),
            // NPER
            ("=ROUND(NPER(12%/12,-100,-1000,10000,1),6)", "59.673866"),
            ("=ROUND(NPER(12%/12,-100,-1000,10000),6)", "60.082123"),
            ("=ROUND(NPER(12%/12,-100,-1000),6)", "-9.578594"),
            ("=NPER(0,-100,1000)", "10"),
            ("=NPER(0,0,1000)", "-"),
            ("=NPER(10%,-50,1000)", "#NUM! ?"),
            ("=NPER(10%,-100,1000)", "-"),
            // SLN
            ("=SLN(30000,7500,10)", "2250"),
            ("=SLN(1,1,0)", "#DIV/0! ?"),
        ],
    );
}

#[test]
fn interest_and_principal() {
    check(
        &[],
        &[
            // IPMT
            ("=ROUND(IPMT(0.1/12,1,3*12,8000),2)", "-66.67"),
            ("=ROUND(IPMT(0.1,3,3,8000),2)", "-292.45"),
            // PPMT
            ("=ROUND(PPMT(0.1/12,1,2*12,2000),2)", "-75.62"),
            ("=ROUND(PPMT(8%,10,10,200000),2)", "-27598.05"),
            ("=IPMT(1%,1,12,1000,0,1)", "0"),
            ("=IPMT(0,2,12,1200)", "0"),
            ("=PPMT(0,2,12,1200)", "-100"),
            ("=IPMT(1%,0,12,1000)", "#NUM! ?"),
            ("=IPMT(1%,13,12,1000)", "#NUM! ?"),
            ("=IPMT(1%,1.5,12,1000)", "-"),
            ("=PPMT(1%,1,12)", "-"),
            // The two make the payment.
            (
                "=ROUND(IPMT(1%,5,12,1000,50,1)+PPMT(1%,5,12,1000,50,1)-PMT(1%,12,1000,50,1),9)",
                "0",
            ),
        ],
    );
    // With payments at the beginning, the interest of each period is that of what is owed after the
    // payment before.
    let mut owed = 1000.0;
    let pay: f64 = eval(&[], "=PMT(1%,3,1000,0,1)").parse().unwrap();
    owed += pay;
    for period in 2..=3 {
        let f = format!("=IPMT(1%,{period},3,1000,0,1)");
        let interest: f64 = eval(&[], &f).parse().unwrap();
        // Paid at the beginning of the period, the interest of the period before.
        assert!(
            (interest + owed * 0.01).abs() < 1e-6,
            "{period}: {interest}"
        );
        owed = owed * 1.01 + pay;
    }
    assert!(owed.abs() < 1e-6, "{owed}");
    let cells = &[("A1", "0"), ("A2", "1%"), ("A3", "0.01")];
    assert_eq!(
        column(cells, "=ROUND(PMT(A1:A3,10,1000),2)", 3),
        ["-100", "-105.58", "-105.58"]
    );
}
