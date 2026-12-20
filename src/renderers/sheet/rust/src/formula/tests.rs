use super::*;

/// A small sheet: A1:A5 = 1, 2, 3, 2, "x"; B1:B5 = "Apple", "pear", "", -, TRUE.
struct Small;

impl Cells for Small {
    fn value(&self, _: Option<u32>, row: u32, col: u32) -> Val {
        match (row, col) {
            (0, 0) => Val::Number(1.0),
            (1 | 3, 0) => Val::Number(2.0),
            (2, 0) => Val::Number(3.0),
            (4, 0) => Val::Text("x".into()),
            (0, 1) => Val::Text("Apple".into()),
            (1, 1) => Val::Text("pear".into()),
            (2, 1) => Val::Text(String::new()),
            (4, 1) => Val::Bool(true),
            (0, 2) => Val::Error(DIV0),
            _ => Val::Empty,
        }
    }

    fn extent(&self, _: Option<u32>) -> (u32, u32) {
        (5, 3)
    }

    fn format(&self, v: f64, code: &str) -> String {
        crate::numfmt::Format::new(code).number(v, false).copied()
    }

    fn now(&self) -> f64 {
        45_000.5
    }

    fn date1904(&self) -> bool {
        false
    }
}

fn run_at(formula: &str, row: u32, col: u32) -> Val {
    let steps = Counter::new(100_000);
    // Written for the first cell, as in a conditional format.
    let expr = parse(formula, 0, 0).unwrap_or_else(|| panic!("cannot read {formula}"));
    Context { cells: &Small, row, col, steps: &steps }.eval(&expr)
}

#[track_caller]
fn check(cases: &[(&str, Val)]) {
    for (formula, expected) in cases {
        assert_eq!(run_at(formula, 0, 0), *expected, "{formula}");
    }
}

fn num(n: f64) -> Val {
    Val::Number(n)
}

#[test]
fn arithmetic_and_order() {
    check(&[
        ("1+2*3", num(7.0)),
        ("=(1+2)*3", num(9.0)),
        ("-2^2", num(4.0)),
        ("2^3^2", num(64.0)),
        ("50%", num(0.5)),
        ("10-3-2", num(5.0)),
        ("\"a\"&1&TRUE", Val::Text("a1TRUE".into())),
        ("1/0", Val::Error(DIV0)),
        ("\"a\"=\"A\"", Val::Bool(true)),
        ("1<\"a\"", Val::Bool(true)),
        ("0.1+0.2=0.3", Val::Bool(true)),
        ("1.5e2", num(150.0)),
        ("\"say \"\"hi\"\"\"", Val::Text("say \"hi\"".into())),
        ("#N/A", Val::Error(NA)),
        ("C1+1", Val::Error(DIV0)),
        ("D9=0", Val::Bool(true)),
        ("D9=\"\"", Val::Bool(true)),
    ]);
}

#[test]
fn references_move_with_the_cell() {
    assert_eq!(run_at("A1", 2, 0), num(3.0));
    assert_eq!(run_at("$A$1", 2, 0), num(1.0));
    assert_eq!(run_at("$A1>1", 1, 2), Val::Bool(true));
    assert_eq!(run_at("SUM(A$1:A1)", 2, 0), num(6.0));
    assert_eq!(run_at("ROW()&COLUMN()", 4, 2), Val::Text("53".into()));
}

#[test]
fn counting() {
    check(&[
        ("COUNTIF($A$1:$A$5,2)", num(2.0)),
        ("COUNTIF(A:A,\">=2\")", num(3.0)),
        ("COUNTIF(B:B,\"*p*\")", num(2.0)),
        ("COUNTIFS(A1:A5,2,B1:B5,\"pear\")", num(1.0)),
        ("COUNTA(A1:B5)", num(9.0)),
        ("COUNT(A1:B5)", num(4.0)),
        ("COUNTBLANK(B1:B5)", num(2.0)),
        ("SUMIF(A1:A5,\">1\")", num(7.0)),
        ("SUM(A1:A5,10,TRUE)", num(19.0)),
        ("AVERAGE(A1:A4)", num(2.0)),
        ("MAX(A:A)", num(3.0)),
        ("LARGE(A1:A4,2)", num(2.0)),
        ("SMALL(A1:A4,9)", Val::Error(NUM)),
        ("RANK(3,A1:A4)", num(1.0)),
        ("MEDIAN(1,2,3,4)", num(2.5)),
        ("MATCH(\"PEAR\",B1:B5,0)", num(2.0)),
        ("ISNA(MATCH(9,A1:A5,0))", Val::Bool(true)),
        ("SUM(C1:C2)", Val::Error(DIV0)),
    ]);
}

#[test]
fn texts_and_dates() {
    check(&[
        ("LEN(B1)", num(5.0)),
        ("LEFT(B1,2)&RIGHT(B1)&MID(B1,2,3)", Val::Text("Apeppl".into())),
        ("ISNUMBER(SEARCH(\"PP\",B1))", Val::Bool(true)),
        ("ISNUMBER(FIND(\"PP\",B1))", Val::Bool(false)),
        ("SEARCH(\"a*e\",B1)", num(1.0)),
        ("TRIM(\" a  b \")", Val::Text("a b".into())),
        ("TEXT(0.256,\"0.0%\")", Val::Text("25.6%".into())),
        ("TODAY()", num(45_000.0)),
        ("DATE(2023,3,15)", num(45_000.0)),
        ("DATE(2023,14,1)", num(45_323.0)),
        ("YEAR(A1+45000)", num(2023.0)),
        ("WEEKDAY(45000)", num(4.0)),
        ("WEEKDAY(45000,2)", num(3.0)),
        ("HOUR(NOW())", num(12.0)),
        ("DAY(EDATE(DATE(2023,1,31),1))", num(28.0)),
        ("DAY(EOMONTH(DATE(2024,1,5),1))", num(29.0)),
        ("ROUNDDOWN(1.29,1)+ROUNDUP(1.21,1)", num(2.5)),
    ]);
}

#[test]
fn logic() {
    check(&[
        ("AND(A1=1,OR(A2=5,A2=2))", Val::Bool(true)),
        ("IF(A1>5,\"big\",\"small\")", Val::Text("small".into())),
        ("IF(A1>5,1)", Val::Bool(false)),
        ("IFERROR(C1,\"-\")", Val::Text("-".into())),
        ("ISERROR(C1)", Val::Bool(true)),
        ("NOT(ISBLANK(D1))", Val::Bool(false)),
        ("MOD(ROW(),2)=1", Val::Bool(true)),
        ("MOD(-1,3)", num(2.0)),
        ("_xlfn.IFNA(#N/A,1)", num(1.0)),
        ("UNKNOWN(1)", Val::Error(NAME)),
    ]);
}

#[test]
fn what_is_not_known_is_refused() {
    for bad in ["[1]Sheet2!A1", "'[1]Two'!A1", "Sheet2!", "'Two", "1+", "(1", "A1:", "\"open", "SUM(1", "{1,2}", "Table1[x]", ""] {
        assert_eq!(parse(bad, 0, 0), None, "{bad}");
    }
    assert_eq!(parse(&"(".repeat(10_000), 0, 0), None);
    assert_eq!(parse(&vec!["1"; 100_000].join("+"), 0, 0), None);
    assert!(parse(&format!("{}1{}", "(".repeat(50), ")".repeat(50)), 0, 0).is_some());
}

#[test]
fn a_greedy_formula_is_given_up() {
    let steps = Counter::new(3);
    let expr = parse("SUM(A1:B5)", 0, 0).unwrap();
    assert_eq!(Context { cells: &Small, row: 0, col: 0, steps: &steps }.eval(&expr), Val::Error(NUM));
}
