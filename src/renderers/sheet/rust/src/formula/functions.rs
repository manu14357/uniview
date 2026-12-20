//! The functions that conditional formats are usually made of.

use super::{compare, to_number, to_text, Area, Context, Expr, Result, Val, DIV0, NA, NAME, NUM, VALUE};
use crate::numfmt::date;

fn flag(b: bool) -> Result<Val> {
    Ok(Val::Bool(b))
}

fn number(n: f64) -> Result<Val> {
    if n.is_finite() {
        Ok(Val::Number(n))
    } else {
        Err(NUM)
    }
}

/// Round half away from zero at a decimal place, as it looks in decimal.
fn round(n: f64, places: f64) -> f64 {
    let scale = 10f64.powi(places.clamp(-300.0, 300.0) as i32);
    let scaled = n * scale;
    let near = scaled.abs() + scaled.abs() * 1e-15;
    let result = (near + 0.5).floor().copysign(n) / scale;
    if result.is_finite() {
        result
    } else {
        n
    }
}

/// `?`, `*` and `~` in a search text.
fn matches_pattern(pattern: &[char], text: &[char]) -> bool {
    // The place to go back to: the last star, and where it was tried.
    let (mut p, mut t, mut star) = (0, 0, None);
    while t < text.len() {
        let literal = pattern.get(p) == Some(&'~') && p + 1 < pattern.len();
        let sign = pattern.get(p + usize::from(literal));
        if !literal && sign == Some(&'*') {
            star = Some((p, t));
            p += 1;
        } else if sign.is_some_and(|s| *s == text[t] || (!literal && *s == '?')) {
            p += 1 + usize::from(literal);
            t += 1;
        } else if let Some((at, from)) = star {
            p = at + 1;
            t = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

fn lower(s: &str) -> Vec<char> {
    s.to_lowercase().chars().collect()
}

/// A condition of COUNTIF and its relatives: `5`, `">=5"`, `"a*"`.
struct Criterion {
    sign: &'static str,
    value: Val,
    pattern: Vec<char>,
}

impl Criterion {
    fn new(v: Val) -> Criterion {
        let Val::Text(text) = v else { return Criterion { sign: "=", value: v, pattern: Vec::new() } };
        let sign = ["<=", ">=", "<>", "<", ">", "="].into_iter().find(|s| text.starts_with(s));
        let rest = &text[sign.map_or(0, str::len)..];
        let value = rest.trim().parse().map_or_else(|_| Val::Text(rest.to_string()), Val::Number);
        Criterion { sign: sign.unwrap_or("="), pattern: lower(rest), value }
    }

    fn holds(&self, v: &Val) -> bool {
        let same_kind = matches!((&self.value, v), (Val::Number(_), Val::Number(_)) | (Val::Text(_), Val::Text(_)) | (Val::Bool(_), Val::Bool(_)));
        let equal = || match (&self.value, v) {
            (Val::Text(wanted), Val::Empty) => wanted.is_empty(),
            (Val::Text(_), Val::Text(t)) => matches_pattern(&self.pattern, &lower(t)),
            _ => same_kind && compare(v, &self.value).is_eq(),
        };
        match self.sign {
            "=" => equal(),
            "<>" => !equal(),
            sign => {
                let order = compare(v, &self.value);
                same_kind
                    && match sign {
                        "<" => order.is_lt(),
                        "<=" => order.is_le(),
                        ">" => order.is_gt(),
                        _ => order.is_ge(),
                    }
            }
        }
    }
}

impl Context<'_> {
    /// The numbers among the arguments. Texts and flags in ranges do not count.
    fn numbers(&self, args: &[Expr]) -> Result<Vec<f64>> {
        let mut all = Vec::new();
        self.each(args, |v, in_range| {
            match v {
                Val::Number(n) => all.push(n),
                Val::Error(e) => return Err(e),
                v if !in_range => all.push(to_number(&v)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(all)
    }

    fn area(&self, expr: &Expr) -> Result<Area> {
        match self.run(expr) {
            Val::Area(a) => Ok(a),
            Val::Error(e) => Err(e),
            _ => Err(VALUE),
        }
    }

    /// The cells for which every range meets its condition, as offsets.
    fn matching(&self, pairs: &[Expr]) -> Result<Vec<(u32, u32)>> {
        let mut tests = Vec::new();
        for pair in pairs.chunks_exact(2) {
            tests.push((self.area(&pair[0])?, Criterion::new(self.eval(&pair[1]))));
        }
        let Some((first, _)) = tests.first() else { return Err(VALUE) };
        let (rows, cols) = self.cells.extent(first.sheet);
        let height = (first.r1 + 1).min(rows.max(first.r0)) - first.r0;
        let width = (first.c1 + 1).min(cols.max(first.c0)) - first.c0;
        let mut found = Vec::new();
        for r in 0..height {
            for c in 0..width {
                self.step()?;
                if tests.iter().all(|(range, test)| test.holds(&self.cells.value(range.sheet, range.r0 + r, range.c0 + c))) {
                    found.push((r, c));
                }
            }
        }
        Ok(found)
    }

    fn sum_at(&self, range: Area, cells: &[(u32, u32)]) -> (f64, u32) {
        let values = cells.iter().map(|(r, c)| self.cells.value(range.sheet, range.r0 + r, range.c0 + c));
        values.fold((0.0, 0), |(sum, n), v| if let Val::Number(x) = v { (sum + x, n + 1) } else { (sum, n) })
    }

    pub(super) fn call(&self, name: &str, args: &[Expr]) -> Result<Val> {
        let arg = |i: usize| args.get(i).ok_or(VALUE);
        let optional = |i: usize, usual: f64| args.get(i).map_or(Ok(usual), |a| self.number(a));
        let count = |i: usize, usual: f64| optional(i, usual).map(|n| n.clamp(0.0, 1e6) as usize);
        match name {
            "TRUE" => flag(true),
            "FALSE" => flag(false),
            "AND" | "OR" | "XOR" => {
                let (mut all, mut any, mut odd) = (true, false, false);
                self.each(args, |v, in_range| {
                    let on = match v {
                        Val::Error(e) => return Err(e),
                        Val::Text(_) | Val::Empty if in_range => return Ok(()),
                        Val::Text(t) if t.eq_ignore_ascii_case("true") => true,
                        Val::Text(t) if t.eq_ignore_ascii_case("false") => false,
                        v => to_number(&v)? != 0.0,
                    };
                    all &= on;
                    any |= on;
                    odd ^= on;
                    Ok(())
                })?;
                flag(match name {
                    "AND" => all,
                    "OR" => any,
                    _ => odd,
                })
            }
            "NOT" => flag(!self.flag(arg(0)?)?),
            "IF" => match self.flag(arg(0)?)? {
                true => Ok(self.eval(arg(1)?)),
                false => Ok(args.get(2).map_or(Val::Bool(false), |e| self.eval(e))),
            },
            "IFERROR" => Ok(match self.eval(arg(0)?) {
                Val::Error(_) => self.eval(arg(1)?),
                v => v,
            }),
            "IFNA" => Ok(match self.eval(arg(0)?) {
                Val::Error(NA) => self.eval(arg(1)?),
                v => v,
            }),
            "ISBLANK" => flag(self.eval(arg(0)?) == Val::Empty),
            "ISNUMBER" => flag(matches!(self.eval(arg(0)?), Val::Number(_))),
            "ISTEXT" => flag(matches!(self.eval(arg(0)?), Val::Text(_))),
            "ISNONTEXT" => flag(!matches!(self.eval(arg(0)?), Val::Text(_))),
            "ISLOGICAL" => flag(matches!(self.eval(arg(0)?), Val::Bool(_))),
            "ISERROR" => flag(matches!(self.eval(arg(0)?), Val::Error(_))),
            "ISERR" => flag(matches!(self.eval(arg(0)?), Val::Error(e) if e != NA)),
            "ISNA" => flag(self.eval(arg(0)?) == Val::Error(NA)),
            "ISEVEN" => flag((self.number(arg(0)?)?.trunc() / 2.0).fract() == 0.0),
            "ISODD" => flag((self.number(arg(0)?)?.trunc() / 2.0).fract() != 0.0),
            "NA" => Err(NA),
            "ROW" => number(f64::from(args.first().map_or(Ok(self.row), |e| self.area(e).map(|a| a.r0))? + 1)),
            "COLUMN" => number(f64::from(args.first().map_or(Ok(self.col), |e| self.area(e).map(|a| a.c0))? + 1)),
            "ROWS" => self.area(arg(0)?).and_then(|a| number(f64::from(a.r1 - a.r0 + 1))),
            "COLUMNS" => self.area(arg(0)?).and_then(|a| number(f64::from(a.c1 - a.c0 + 1))),
            "ABS" => number(self.number(arg(0)?)?.abs()),
            "SIGN" => {
                let n = self.number(arg(0)?)?;
                number(if n == 0.0 { 0.0 } else { n.signum() })
            }
            "INT" => number(self.number(arg(0)?)?.floor()),
            "SQRT" => number(self.number(arg(0)?)?.sqrt()),
            "TRUNC" => {
                let scale = 10f64.powi(optional(1, 0.0)?.clamp(-300.0, 300.0) as i32);
                number((self.number(arg(0)?)? * scale).trunc() / scale)
            }
            "ROUND" => number(round(self.number(arg(0)?)?, optional(1, 0.0)?)),
            "ROUNDDOWN" | "ROUNDUP" => {
                let scale = 10f64.powi(optional(1, 0.0)?.clamp(-300.0, 300.0) as i32);
                let n = self.number(arg(0)?)? * scale;
                number(if name == "ROUNDUP" { n.abs().ceil().copysign(n) } else { n.trunc() } / scale)
            }
            "MOD" => {
                let (n, d) = (self.number(arg(0)?)?, self.number(arg(1)?)?);
                if d == 0.0 {
                    return Err(DIV0);
                }
                number(n - d * (n / d).floor())
            }
            "CEILING" | "FLOOR" => {
                let (n, step) = (self.number(arg(0)?)?, optional(1, 1.0)?);
                if step == 0.0 {
                    return number(0.0);
                }
                number(if name == "FLOOR" { (n / step).floor() } else { (n / step).ceil() } * step)
            }
            "SUM" => number(self.numbers(args)?.iter().sum()),
            "PRODUCT" => number(self.numbers(args)?.iter().product()),
            "MIN" => number(self.numbers(args)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => number(self.numbers(args)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "AVERAGE" => {
                let all = self.numbers(args)?;
                if all.is_empty() {
                    return Err(DIV0);
                }
                number(all.iter().sum::<f64>() / all.len() as f64)
            }
            "MEDIAN" => {
                let mut all = self.numbers(args)?;
                all.sort_by(f64::total_cmp);
                let middle = all.len() / 2;
                match all.len() {
                    0 => Err(NUM),
                    n if n % 2 == 1 => number(all[middle]),
                    _ => number((all[middle - 1] + all[middle]) / 2.0),
                }
            }
            "STDEV" | "STDEV.S" | "STDEVP" | "STDEV.P" => {
                let all = self.numbers(args)?;
                let count = all.len() as f64 - if matches!(name, "STDEV" | "STDEV.S") { 1.0 } else { 0.0 };
                if count <= 0.0 {
                    return Err(DIV0);
                }
                let mean = all.iter().sum::<f64>() / all.len() as f64;
                number((all.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / count).sqrt())
            }
            "COUNT" => {
                let mut n = 0;
                self.each(args, |v, _| {
                    n += u32::from(matches!(v, Val::Number(_)));
                    Ok(())
                })?;
                number(f64::from(n))
            }
            "COUNTA" | "COUNTBLANK" => {
                let (mut filled, mut blank) = (0, 0.0);
                self.each(args, |v, _| {
                    filled += u32::from(v != Val::Empty);
                    blank += f64::from(u8::from(matches!(&v, Val::Text(t) if t.is_empty())));
                    Ok(())
                })?;
                if name == "COUNTA" {
                    return number(f64::from(filled));
                }
                let a = self.area(arg(0)?)?;
                number(f64::from(a.r1 - a.r0 + 1) * f64::from(a.c1 - a.c0 + 1) - f64::from(filled) + blank)
            }
            "COUNTIF" | "COUNTIFS" => number(self.matching(args)?.len() as f64),
            "SUMIF" | "AVERAGEIF" | "SUMIFS" | "AVERAGEIFS" => {
                let many = name.ends_with('S');
                let cells = self.matching(if many { args.get(1..).unwrap_or(&[]) } else { args.get(..2).ok_or(VALUE)? })?;
                let range = self.area(args.get(if many { 0 } else { 2 }).unwrap_or(arg(0)?))?;
                let (sum, n) = self.sum_at(range, &cells);
                match name.starts_with("SUM") {
                    true => number(sum),
                    false if n == 0 => Err(DIV0),
                    false => number(sum / f64::from(n)),
                }
            }
            "LARGE" | "SMALL" => {
                let mut all = self.numbers(&args[..args.len().min(1)])?;
                all.sort_by(f64::total_cmp);
                if name == "LARGE" {
                    all.reverse();
                }
                let k = self.number(arg(1)?)?;
                all.get((k - 1.0).max(-1.0) as usize).filter(|_| k >= 1.0).map_or(Err(NUM), |n| number(*n))
            }
            "RANK" | "RANK.EQ" => {
                let n = self.number(arg(0)?)?;
                let all = self.numbers(args.get(1..2).ok_or(VALUE)?)?;
                let up = optional(2, 0.0)? != 0.0;
                if !all.contains(&n) {
                    return Err(NA);
                }
                number(1.0 + all.iter().filter(|&&x| if up { x < n } else { x > n }).count() as f64)
            }
            "PERCENTILE" | "PERCENTILE.INC" => {
                let mut all = self.numbers(&args[..args.len().min(1)])?;
                all.sort_by(f64::total_cmp);
                percentile(&all, self.number(arg(1)?)?).map_or(Err(NUM), number)
            }
            "MATCH" => {
                let wanted = self.value(arg(0)?)?;
                let a = self.area(arg(1)?)?;
                let exact = optional(2, 1.0)? == 0.0;
                let pattern = if let Val::Text(t) = &wanted { lower(t) } else { Vec::new() };
                let (rows, cols) = self.cells.extent(a.sheet);
                let cells = match a.c0 == a.c1 {
                    true => (a.r1 + 1).min(rows.max(a.r0)) - a.r0,
                    false => (a.c1 + 1).min(cols.max(a.c0)) - a.c0,
                };
                let mut last = None;
                for i in 0..cells {
                    self.step()?;
                    let v = if a.c0 == a.c1 { self.cells.value(a.sheet, a.r0 + i, a.c0) } else { self.cells.value(a.sheet, a.r0, a.c0 + i) };
                    if std::mem::discriminant(&v) != std::mem::discriminant(&wanted) {
                        continue;
                    }
                    let found = match &v {
                        Val::Text(t) if exact => matches_pattern(&pattern, &lower(t)),
                        _ => compare(&v, &wanted).is_eq(),
                    };
                    if found && exact {
                        return number(f64::from(i + 1));
                    }
                    if !exact && compare(&v, &wanted).is_le() {
                        last = Some(i);
                    }
                }
                last.map_or(Err(NA), |i| number(f64::from(i + 1)))
            }
            "LEN" => number(self.text(arg(0)?)?.encode_utf16().count() as f64),
            "LEFT" => Ok(Val::Text(self.text(arg(0)?)?.chars().take(count(1, 1.0)?).collect())),
            "RIGHT" => {
                let s: Vec<char> = self.text(arg(0)?)?.chars().collect();
                Ok(Val::Text(s[s.len() - count(1, 1.0)?.min(s.len())..].iter().collect()))
            }
            "MID" => {
                let from = count(1, 1.0)?.checked_sub(1).ok_or(VALUE)?;
                Ok(Val::Text(self.text(arg(0)?)?.chars().skip(from).take(count(2, 0.0)?).collect()))
            }
            "TRIM" => Ok(Val::Text(self.text(arg(0)?)?.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))),
            "UPPER" => Ok(Val::Text(self.text(arg(0)?)?.to_uppercase())),
            "LOWER" => Ok(Val::Text(self.text(arg(0)?)?.to_lowercase())),
            "CONCATENATE" | "CONCAT" => {
                let mut all = String::new();
                self.each(args, |v, _| {
                    all.push_str(&to_text(&v));
                    Ok(())
                })?;
                Ok(Val::Text(all))
            }
            "EXACT" => flag(self.text(arg(0)?)? == self.text(arg(1)?)?),
            "T" => Ok(match self.value(arg(0)?)? {
                Val::Text(t) => Val::Text(t),
                _ => Val::Text(String::new()),
            }),
            "N" => Ok(Val::Number(match self.value(arg(0)?)? {
                Val::Text(_) => 0.0,
                v => to_number(&v)?,
            })),
            "FIND" | "SEARCH" => {
                let (what, within) = (self.text(arg(0)?)?, self.text(arg(1)?)?);
                let from = count(2, 1.0)?.checked_sub(1).ok_or(VALUE)?;
                let (what, within): (Vec<char>, Vec<char>) = match name {
                    "FIND" => (what.chars().collect(), within.chars().collect()),
                    _ => (lower(&what), lower(&within)),
                };
                if from > within.len() {
                    return Err(VALUE);
                }
                let found = if name == "FIND" || !what.iter().any(|c| matches!(c, '*' | '?' | '~')) {
                    (from..=within.len()).find(|&i| within[i..].starts_with(&what))
                } else {
                    let open: Vec<char> = what.iter().copied().chain(['*']).collect();
                    (from..=within.len()).find(|&i| matches_pattern(&open, &within[i..]))
                };
                found.map_or(Err(VALUE), |i| number(i as f64 + 1.0))
            }
            "VALUE" => number(self.number(arg(0)?)?),
            "TEXT" => {
                let code = self.text(arg(1)?)?;
                Ok(match self.value(arg(0)?)? {
                    Val::Text(t) => Val::Text(t),
                    v => Val::Text(self.cells.format(to_number(&v)?, &code)),
                })
            }
            "TODAY" => number(self.cells.now().floor()),
            "NOW" => number(self.cells.now()),
            "DATE" => {
                let (y, m, d) = (self.number(arg(0)?)?, self.number(arg(1)?)?, self.number(arg(2)?)?);
                if !(0.0..=9999.0).contains(&y) || m.abs() > 1e5 || d.abs() > 1e7 {
                    return Err(NUM);
                }
                let y = if y < 1900.0 { y + 1900.0 } else { y };
                let day = date::serial(y as i64, m.floor() as i64, d.floor() as i64);
                number((day - if self.cells.date1904() { 1462 } else { 0 }) as f64)
            }
            "EDATE" | "EOMONTH" => {
                let (n, months) = (self.number(arg(0)?)?, self.number(arg(1)?)?.trunc());
                if !(0.0..=date::LAST_DAY).contains(&n) || months.abs() > 1e5 {
                    return Err(NUM);
                }
                let shift = if self.cells.date1904() { 1462 } else { 0 };
                let (year, month, day) = date::civil(n as i64 + shift);
                let month = i64::from(month) + months as i64;
                let last = date::serial(year, month + 1, 0);
                let wanted = if name == "EDATE" { last.min(date::serial(year, month, i64::from(day))) } else { last };
                number((wanted - shift) as f64)
            }
            "YEAR" | "MONTH" | "DAY" | "WEEKDAY" | "HOUR" | "MINUTE" | "SECOND" => {
                let n = self.number(arg(0)?)?;
                if !(0.0..=date::LAST_DAY).contains(&n) {
                    return Err(NUM);
                }
                let m = date::Moment::new(n, self.cells.date1904(), 0);
                number(match name {
                    "YEAR" => m.year as f64,
                    "MONTH" => f64::from(m.month),
                    "DAY" => f64::from(m.date),
                    "HOUR" => f64::from(m.hour),
                    "MINUTE" => f64::from(m.minute),
                    "SECOND" => f64::from(m.second),
                    _ => {
                        // Which day is the first, and whether it counts as 0.
                        let (first, base) = match optional(1, 1.0)? as i64 {
                            1 => (0, 1),
                            2 => (1, 1),
                            3 => (1, 0),
                            n @ 11..=17 => ((n - 10) % 7, 1),
                            _ => return Err(NUM),
                        };
                        ((i64::from(m.weekday) - first).rem_euclid(7) + base) as f64
                    }
                })
            }
            _ => Err(NAME),
        }
    }
}

/// The value below which the part `p` of the sorted numbers lies.
pub fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() || !(0.0..=1.0).contains(&p) {
        return None;
    }
    let at = p * (sorted.len() - 1) as f64;
    let (low, part) = (at.floor() as usize, at.fract());
    let a = sorted[low];
    Some(sorted.get(low + 1).map_or(a, |b| a + (b - a) * part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let check = |p: &str, t: &str| matches_pattern(&lower(p), &lower(t));
        assert!(check("a*", "Abc") && check("*c", "abc") && check("a?c", "abc") && check("*b*", "abc") && check("", ""));
        assert!(!check("a", "abc") && !check("?", "") && !check("a?", "a"));
        assert!(check("5~*", "5*") && !check("5~*", "55"));
        assert!(check(&"*a".repeat(50), &"a".repeat(5000)));
    }

    #[test]
    fn rounding() {
        assert_eq!(round(2.5, 0.0), 3.0);
        assert_eq!(round(-2.5, 0.0), -3.0);
        assert_eq!(round(1.005, 2.0), 1.01);
        assert_eq!(round(1234.0, -2.0), 1200.0);
    }
}
