//! Reads the text of a formula, such as `AND($B2>5,MOD(ROW(),2)=0)`.

use super::{error_code, At, Expr, Op, TableRef, Val};
use crate::grid::{MAX_COLS, MAX_ROWS};

/// Brackets within brackets; Excel allows 64.
const MAX_DEPTH: u32 = 80;

/// Operators in one formula: a long chain of them is a deep tree as well.
const MAX_OPERATORS: u32 = 250;

/// Read a formula. `row` and `col` are the cell it is written for: references
/// without `$` move with the cell. `None` when it uses something that is not
/// known here, such as another file.
pub fn parse(text: &str, row: u32, col: u32) -> Option<Expr> {
    let text = text.trim();
    let mut parser = Parser { text: text.strip_prefix('=').unwrap_or(text), at: 0, depth: 0, operators: 0, row, col };
    let expr = parser.expression(0)?;
    parser.space();
    (parser.at == parser.text.len()).then_some(expr)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    depth: u32,
    operators: u32,
    row: u32,
    col: u32,
}

/// The operators by how strongly they bind, the weakest first.
const LEVELS: [&[(&str, Op)]; 5] = [
    &[
        ("<=", Op::LessOrEqual),
        (">=", Op::GreaterOrEqual),
        ("<>", Op::NotEqual),
        ("<", Op::Less),
        (">", Op::Greater),
        ("=", Op::Equal),
    ],
    &[("&", Op::Join)],
    &[("+", Op::Add), ("-", Op::Subtract)],
    &[("*", Op::Multiply), ("/", Op::Divide)],
    &[("^", Op::Power)],
];

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn space(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len();
    }

    fn eat(&mut self, sign: &str) -> bool {
        self.space();
        let found = self.rest().starts_with(sign);
        if found {
            self.at += sign.len();
        }
        found
    }

    fn expression(&mut self, level: usize) -> Option<Expr> {
        let Some(operators) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.expression(level + 1)?;
        while let Some((_, op)) = operators.iter().find(|(sign, _)| self.eat(sign)) {
            self.operators += 1;
            if self.operators > MAX_OPERATORS {
                return None;
            }
            let right = self.expression(level + 1)?;
            left = Expr::Binary(*op, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    /// Signs bind stronger than `^` in Excel: `-2^2` is 4.
    fn unary(&mut self) -> Option<Expr> {
        let mut negative = false;
        loop {
            if self.eat("-") {
                negative = !negative;
            } else if !self.eat("+") {
                break;
            }
        }
        let mut expr = self.primary()?;
        while self.eat("%") {
            expr = Expr::Percent(Box::new(expr));
        }
        Some(if negative { Expr::Negate(Box::new(expr)) } else { expr })
    }

    fn primary(&mut self) -> Option<Expr> {
        self.depth += 1;
        let expr = if self.depth > MAX_DEPTH { None } else { self.inner() };
        self.depth -= 1;
        expr
    }

    fn inner(&mut self) -> Option<Expr> {
        self.space();
        match self.rest().bytes().next()? {
            b'(' => {
                self.at += 1;
                let expr = self.expression(0)?;
                self.eat(")").then_some(expr)
            }
            b'"' => self.quoted('"').map(|s| Expr::Value(Val::Text(s))),
            b'#' => {
                let end = self.rest().find(['!', '?', 'A']).map(|i| i + 1)?;
                let end = if self.rest()[..end].ends_with("/A") { end } else { self.rest().find(['!', '?'])? + 1 };
                let code = error_code(&self.rest()[..end])?;
                self.at += end;
                Some(Expr::Value(Val::Error(code)))
            }
            b'0'..=b'9' | b'.' => self.number().or_else(|| self.reference()),
            b'[' => self.table(""),
            b'\'' => {
                let sheet = self.quoted('\'')?;
                self.on_sheet(sheet)
            }
            _ => self.reference().or_else(|| self.word()),
        }
    }

    /// A text in quotes; two of them stand for one within it.
    fn quoted(&mut self, quote: char) -> Option<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let end = self.rest().find(quote)?;
            out.push_str(&self.rest()[..end]);
            self.at += end + 1;
            if !self.rest().starts_with(quote) {
                return Some(out);
            }
            out.push(quote);
            self.at += 1;
        }
    }

    fn number(&mut self) -> Option<Expr> {
        let bytes = self.rest().as_bytes();
        let digits = |from: usize| from + bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
        let mut end = digits(0);
        if bytes.get(end) == Some(&b':') {
            return None; // rows: 3:5
        }
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if digits(sign) > sign {
                end = digits(sign);
            }
        }
        let n = self.rest()[..end].parse().ok()?;
        self.at += end;
        Some(Expr::Value(Val::Number(n)))
    }

    /// `A1`, `$A$1:B2`, `A:C` or `2:4`.
    fn reference(&mut self) -> Option<Expr> {
        let start = self.at;
        let found = self.corner().and_then(|(row, col)| {
            if self.rest().starts_with(':') {
                self.at += 1;
                let (row1, col1) = self.corner()?;
                if row.is_some() != row1.is_some() || col.is_some() != col1.is_some() {
                    return None;
                }
                let all = |value: u32| At { value: value as i32, relative: false };
                Some(Expr::Area {
                    r0: row.unwrap_or(all(0)),
                    c0: col.unwrap_or(all(0)),
                    r1: row1.unwrap_or(all(MAX_ROWS - 1)),
                    c1: col1.unwrap_or(all(MAX_COLS - 1)),
                })
            } else {
                let (r, c) = (row?, col?);
                Some(Expr::Area { r0: r, c0: c, r1: r, c1: c })
            }
        });
        // A name may start like a reference, as LOG10( does.
        let ends = !self.rest().starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '(' | '!' | '.'));
        if found.is_none() || !ends {
            self.at = start;
            return None;
        }
        found
    }

    fn corner(&mut self) -> Option<(Option<At>, Option<At>)> {
        let bytes = self.rest().as_bytes();
        let dollar = |at: usize| bytes.get(at) == Some(&b'$');
        let mut at = usize::from(dollar(0));
        let letters = bytes[at..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
        if letters > 3 {
            return None;
        }
        let mut col = None;
        let mut fixed_row = dollar(0);
        if letters > 0 {
            let n = bytes[at..at + letters].iter().fold(0, |n, b| n * 26 + i32::from(b.to_ascii_uppercase() - b'A') + 1) - 1;
            if n >= MAX_COLS as i32 {
                return None;
            }
            col = Some(if dollar(0) { At { value: n, relative: false } } else { At { value: n - self.col as i32, relative: true } });
            at += letters;
            fixed_row = dollar(at);
            at += usize::from(fixed_row);
        }
        let digits = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        let mut row = None;
        if digits > 0 {
            let n = self.rest()[at..at + digits].parse::<u32>().ok().filter(|n| (1..=MAX_ROWS).contains(n))? as i32 - 1;
            row = Some(if fixed_row { At { value: n, relative: false } } else { At { value: n - self.row as i32, relative: true } });
        } else if letters == 0 || fixed_row {
            return None;
        }
        self.at += at + digits;
        Some((row, col))
    }

    /// What follows the name of a sheet.
    fn on_sheet(&mut self, sheet: String) -> Option<Expr> {
        // Names in brackets are those of other files.
        if sheet.contains('[') || !self.eat("!") {
            return None;
        }
        if let Some(cells) = self.reference() {
            return Some(Expr::OnNamed(sheet, Box::new(cells)));
        }
        let name = self.plain_word();
        (!name.is_empty() && !self.rest().starts_with(['(', '[', '!'])).then(|| Expr::Name(Some(sheet), name.into()))
    }

    /// What stands in brackets behind the name of a table: `[Price]`, `[@Price]`,
    /// `[#All]` or `[[#Headers],[#Data],[Price]:[Tax]]`.
    fn table(&mut self, table: &str) -> Option<Expr> {
        let mut found = TableRef { table: table.into(), ..TableRef::default() };
        self.at += 1;
        found.this_row = self.eat("@");
        let many = self.eat("[");
        while many || !self.eat("]") {
            let (name, is_rows) = self.table_item()?;
            if is_rows {
                match name.to_ascii_lowercase().as_str() {
                    "#all" => (found.headers, found.data, found.totals) = (true, true, true),
                    "#headers" => found.headers = true,
                    "#data" => found.data = true,
                    "#totals" => found.totals = true,
                    "#this row" => found.this_row = true,
                    _ => return None,
                }
            } else {
                let last = if many && self.eat(":") {
                    self.eat("[").then_some(())?;
                    self.table_item()?.0
                } else {
                    name.clone()
                };
                if found.columns.replace((name, last)).is_some() {
                    return None;
                }
            }
            if !many || self.eat("]") {
                break;
            }
            if !(self.eat(",") && self.eat("[")) {
                return None;
            }
        }
        // Without any rows named, it is those between header and totals.
        found.data |= !found.headers && !found.totals && !found.this_row;
        Some(Expr::Table(found))
    }

    /// A name up to its closing bracket, and whether it stands for rows, as
    /// `#Totals` does. `'` is written before signs that mean something.
    fn table_item(&mut self) -> Option<(String, bool)> {
        let is_rows = self.rest().starts_with('#');
        let mut name = String::new();
        let mut signs = self.rest().char_indices();
        while let Some((at, sign)) = signs.next() {
            match sign {
                ']' => {
                    self.at += at + 1;
                    return (!name.is_empty()).then_some((name, is_rows));
                }
                '[' => return None,
                '\'' => name.push(signs.next()?.1),
                _ => name.push(sign),
            }
        }
        None
    }

    fn plain_word(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.' | '\\' | '?')).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// TRUE, FALSE, a name or a function.
    fn word(&mut self) -> Option<Expr> {
        let word = self.plain_word();
        let name = word.to_ascii_uppercase();
        if name.is_empty() {
            return None;
        }
        if self.rest().starts_with('[') {
            return self.table(word);
        }
        if self.rest().starts_with('!') {
            return self.on_sheet(word.into());
        }
        if !self.rest().starts_with('(') {
            return match name.as_str() {
                "TRUE" => Some(Expr::Value(Val::Bool(true))),
                "FALSE" => Some(Expr::Value(Val::Bool(false))),
                _ => Some(Expr::Name(None, word.into())),
            };
        }
        self.at += 1;
        let mut args = Vec::new();
        if self.eat(")") {
            return Some(Expr::Call(name, args));
        }
        loop {
            self.space();
            let empty = self.rest().starts_with([',', ')']);
            args.push(if empty { Expr::Value(Val::Empty) } else { self.expression(0)? });
            if self.eat(")") {
                break;
            }
            if !self.eat(",") || args.len() > 255 {
                return None;
            }
        }
        let name = name.strip_prefix("_XLFN.").unwrap_or(&name).to_string();
        Some(Expr::Call(name, args))
    }
}
