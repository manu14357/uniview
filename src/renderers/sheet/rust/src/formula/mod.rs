//! Formulas of conditional formats: read from text (`.xlsx`) or tokens
//! (`.xls`, `.xlsb`) and worked out for one cell after the other. Formulas in
//! cells are not worked out: files keep their results.

mod functions;
mod names;
mod parse;
mod tokens;

#[cfg(test)]
mod tests;

pub use functions::percentile;
pub use names::Names;
pub use parse::parse;
pub use tokens::{from_tokens, Dialect};

use std::cell::Cell as Counter;
use std::cmp::Ordering;
use std::ops::Deref;

use crate::grid::{Range, MAX_COLS, MAX_ROWS};

pub const NULL: u8 = 0x00;
pub const DIV0: u8 = 0x07;
pub const VALUE: u8 = 0x0F;
pub const REF: u8 = 0x17;
pub const NAME: u8 = 0x1D;
pub const NUM: u8 = 0x24;
pub const NA: u8 = 0x2A;

/// How Excel writes an error, by its code in `.xls` files.
pub fn error_text(code: u8) -> &'static str {
    match code {
        NULL => "#NULL!",
        DIV0 => "#DIV/0!",
        REF => "#REF!",
        NAME => "#NAME?",
        NUM => "#NUM!",
        NA => "#N/A",
        0x2B => "#GETTING_DATA",
        0x2C => "#SPILL!",
        0x2D => "#CONNECT!",
        0x2E => "#BLOCKED!",
        0x2F => "#UNKNOWN!",
        0x30 => "#FIELD!",
        0x31 => "#CALC!",
        _ => "#VALUE!",
    }
}

pub fn error_code(text: &str) -> Option<u8> {
    let codes = [NULL, DIV0, VALUE, REF, NAME, NUM, NA, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31];
    codes.into_iter().find(|&code| error_text(code).eq_ignore_ascii_case(text))
}

/// Cells of the sheet that the formula is on, or of another one by its number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub sheet: Option<u32>,
    pub range: Range,
}

impl Deref for Area {
    type Target = Range;

    fn deref(&self) -> &Range {
        &self.range
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(u8),
    Area(Area),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
    NotEqual,
}

/// One coordinate: fixed, or counted from the cell that is worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub value: i32,
    pub relative: bool,
}

impl At {
    fn from(self, own: u32, limit: u32) -> u32 {
        let at = if self.relative { self.value.saturating_add(own as i32) } else { self.value };
        at.rem_euclid(limit as i32) as u32
    }
}

/// `Sales[[#Totals],[Price]]`: rows and columns of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableRef {
    /// Empty for the table that the cell itself is in.
    pub table: String,
    pub headers: bool,
    pub data: bool,
    pub totals: bool,
    /// Only the row of the cell that is worked out.
    pub this_row: bool,
    /// The first and last column; all of them when there are none.
    pub columns: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Value(Val),
    /// Rows and columns of both corners.
    Area { r0: At, c0: At, r1: At, c1: At },
    /// References to the sheet with this number.
    On(u32, Box<Expr>),
    /// A name, and the sheet that is written before it. [`Names::resolve`] puts
    /// what they stand for in their place.
    Name(Option<String>, String),
    OnNamed(String, Box<Expr>),
    /// Part of a table; [`Names::resolve`] finds the cells.
    Table(TableRef),
    Negate(Box<Expr>),
    Percent(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

/// The cells a formula looks at.
pub trait Cells {
    /// `sheet` is none for the sheet that the formula is on.
    fn value(&self, sheet: Option<u32>, row: u32, col: u32) -> Val;
    /// Rows and columns in use; nothing beyond is looked at.
    fn extent(&self, sheet: Option<u32>) -> (u32, u32);
    /// Text of a number in a format code.
    fn format(&self, v: f64, code: &str) -> String;
    /// The serial number of now.
    fn now(&self) -> f64;
    fn date1904(&self) -> bool;
}

/// Cells looked at for one request; a formula that needs more is given up.
pub const STEPS: u32 = 20_000_000;

pub struct Context<'a> {
    pub cells: &'a dyn Cells,
    pub row: u32,
    pub col: u32,
    /// How many more cells may be looked at.
    pub steps: &'a Counter<u32>,
}

type Result<T> = std::result::Result<T, u8>;

impl Context<'_> {
    fn step(&self) -> Result<()> {
        let left = self.steps.get();
        if left == 0 {
            return Err(NUM);
        }
        self.steps.set(left - 1);
        Ok(())
    }

    /// The result, with a reference to one cell replaced by its value.
    pub fn eval(&self, expr: &Expr) -> Val {
        self.single(self.run(expr))
    }

    /// The formula holds: a number other than zero, or TRUE.
    pub fn holds(&self, expr: &Expr) -> bool {
        match self.eval(expr) {
            Val::Bool(b) => b,
            Val::Number(n) => n != 0.0,
            _ => false,
        }
    }

    fn single(&self, val: Val) -> Val {
        let Val::Area(a) = val else { return val };
        // A range where one value is wanted: the one in the same row or column.
        let r = if a.r0 == a.r1 { a.r0 } else { self.row };
        let c = if a.c0 == a.c1 { a.c0 } else { self.col };
        if a.contains(r, c) {
            self.cells.value(a.sheet, r, c)
        } else {
            Val::Error(VALUE)
        }
    }

    fn run(&self, expr: &Expr) -> Val {
        match expr {
            Expr::Value(v) => v.clone(),
            Expr::Area { r0, c0, r1, c1 } => {
                let rows = [r0.from(self.row, MAX_ROWS), r1.from(self.row, MAX_ROWS)];
                let cols = [c0.from(self.col, MAX_COLS), c1.from(self.col, MAX_COLS)];
                let range = Range {
                    r0: rows[0].min(rows[1]),
                    c0: cols[0].min(cols[1]),
                    r1: rows[0].max(rows[1]),
                    c1: cols[0].max(cols[1]),
                };
                Val::Area(Area { sheet: None, range })
            }
            Expr::On(sheet, e) => match self.run(e) {
                Val::Area(area) => Val::Area(Area { sheet: Some(*sheet), ..area }),
                other => other,
            },
            Expr::Name(..) => Val::Error(NAME),
            Expr::OnNamed(..) | Expr::Table(_) => Val::Error(REF),
            Expr::Negate(e) => self.number(e).map_or_else(Val::Error, |n| Val::Number(-n)),
            Expr::Percent(e) => self.number(e).map_or_else(Val::Error, |n| Val::Number(n / 100.0)),
            Expr::Binary(op, a, b) => self.binary(*op, a, b).unwrap_or_else(Val::Error),
            Expr::Call(name, args) => self.call(name, args).unwrap_or_else(Val::Error),
        }
    }

    fn binary(&self, op: Op, a: &Expr, b: &Expr) -> Result<Val> {
        if op == Op::Join {
            return Ok(Val::Text(self.text(a)? + &self.text(b)?));
        }
        if matches!(op, Op::Add | Op::Subtract | Op::Multiply | Op::Divide | Op::Power) {
            let (a, b) = (self.number(a)?, self.number(b)?);
            let n = match op {
                Op::Add => a + b,
                Op::Subtract => a - b,
                Op::Multiply => a * b,
                Op::Divide if b == 0.0 => return Err(DIV0),
                Op::Divide => a / b,
                _ => a.powf(b),
            };
            return if n.is_finite() { Ok(Val::Number(n)) } else { Err(NUM) };
        }
        let order = compare(&self.value(a)?, &self.value(b)?);
        Ok(Val::Bool(match op {
            Op::Less => order.is_lt(),
            Op::LessOrEqual => order.is_le(),
            Op::Equal => order.is_eq(),
            Op::GreaterOrEqual => order.is_ge(),
            Op::Greater => order.is_gt(),
            _ => order.is_ne(),
        }))
    }

    /// One value; an error in it is the result of all.
    fn value(&self, expr: &Expr) -> Result<Val> {
        match self.eval(expr) {
            Val::Error(e) => Err(e),
            v => Ok(v),
        }
    }

    fn number(&self, expr: &Expr) -> Result<f64> {
        to_number(&self.value(expr)?)
    }

    fn text(&self, expr: &Expr) -> Result<String> {
        Ok(to_text(&self.value(expr)?))
    }

    fn flag(&self, expr: &Expr) -> Result<bool> {
        match self.value(expr)? {
            Val::Bool(b) => Ok(b),
            Val::Text(t) if t.eq_ignore_ascii_case("true") => Ok(true),
            Val::Text(t) if t.eq_ignore_ascii_case("false") => Ok(false),
            v => Ok(to_number(&v)? != 0.0),
        }
    }

    /// Every value of the arguments, ranges cell by cell. The second value
    /// given is true for those out of a range.
    fn each(&self, args: &[Expr], mut take: impl FnMut(Val, bool) -> Result<()>) -> Result<()> {
        for arg in args {
            match self.run(arg) {
                Val::Area(a) => {
                    let (rows, cols) = self.cells.extent(a.sheet);
                    for r in a.r0..(a.r1 + 1).min(rows.max(a.r0)) {
                        for c in a.c0..(a.c1 + 1).min(cols.max(a.c0)) {
                            self.step()?;
                            take(self.cells.value(a.sheet, r, c), true)?;
                        }
                    }
                }
                v => take(v, false)?,
            }
        }
        Ok(())
    }
}

pub fn to_number(v: &Val) -> Result<f64> {
    match v {
        Val::Number(n) => Ok(*n),
        Val::Empty => Ok(0.0),
        Val::Bool(b) => Ok(f64::from(u8::from(*b))),
        Val::Text(t) => t.trim().parse::<f64>().ok().filter(|n| n.is_finite()).ok_or(VALUE),
        Val::Error(e) => Err(*e),
        Val::Area(_) => Err(VALUE),
    }
}

pub fn to_text(v: &Val) -> String {
    match v {
        Val::Number(n) => crate::numfmt::general(*n),
        Val::Text(t) => t.clone(),
        Val::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Val::Error(e) => error_text(*e).to_string(),
        Val::Empty | Val::Area(_) => String::new(),
    }
}

/// Excel's order: numbers, then texts without regard to case, then FALSE, TRUE.
pub fn compare(a: &Val, b: &Val) -> Ordering {
    let rank = |v: &Val| match v {
        Val::Number(_) => 0,
        Val::Text(_) => 1,
        Val::Bool(_) => 2,
        _ => 3,
    };
    match (a, b) {
        (Val::Number(a), Val::Number(b)) => {
            // Equal to 15 digits is equal.
            if (a - b).abs() <= a.abs().max(b.abs()) * 1e-15 {
                Ordering::Equal
            } else {
                a.partial_cmp(b).unwrap_or(Ordering::Equal)
            }
        }
        (Val::Text(a), Val::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Val::Bool(a), Val::Bool(b)) => a.cmp(b),
        (Val::Empty, Val::Empty) => Ordering::Equal,
        (Val::Empty, b) => compare(&empty_like(b), b),
        (a, Val::Empty) => compare(a, &empty_like(a)),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// An empty cell counts as whatever it is compared with.
fn empty_like(v: &Val) -> Val {
    match v {
        Val::Text(_) => Val::Text(String::new()),
        Val::Bool(_) => Val::Bool(false),
        _ => Val::Number(0.0),
    }
}
