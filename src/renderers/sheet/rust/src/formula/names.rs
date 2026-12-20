//! Names and sheets in formulas: what they stand for in this workbook.

use std::collections::HashMap;

use super::{parse, Expr, Val, NAME, REF};
use crate::book::Book;

/// Names within names are followed this far.
const MAX_DEPTH: u32 = 8;
/// A name that stands deeper in a formula than this is not followed, so that
/// working the formula out does not need too much memory.
const MAX_NEST: u32 = 250;
/// Names that are put in, for all formulas of a sheet; a few of them can be
/// made to stand for millions.
const MOST: u32 = 20_000;

pub struct Names<'a> {
    book: &'a Book,
    /// The sheet that the formulas are on.
    own: usize,
    /// By name in small letters, and the sheet it is valid on.
    names: HashMap<(String, Option<usize>), &'a str>,
    left: u32,
    /// The other sheets that the formulas look at.
    pub sheets: Vec<usize>,
}

impl<'a> Names<'a> {
    pub fn new(book: &'a Book, own: usize) -> Names<'a> {
        let names = book.names.iter().map(|n| ((n.name.to_lowercase(), n.sheet), &*n.place)).collect();
        Names { book, own, names, left: MOST, sheets: Vec::new() }
    }

    /// Put what names and sheets stand for in their place.
    pub fn resolve(&mut self, expr: &mut Expr) {
        self.walk(expr, 0, 0);
    }

    fn sheet(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.book.sheets.iter().position(|sheet| sheet.name.to_lowercase() == name)
    }

    fn walk(&mut self, expr: &mut Expr, depth: u32, nest: u32) {
        let nest = nest + 1;
        match expr {
            Expr::Value(_) | Expr::Area { .. } | Expr::On(..) => {}
            Expr::Negate(e) | Expr::Percent(e) => self.walk(e, depth, nest),
            Expr::Binary(_, a, b) => {
                self.walk(a, depth, nest);
                self.walk(b, depth, nest);
            }
            Expr::Call(_, args) => args.iter_mut().for_each(|arg| self.walk(arg, depth, nest)),
            Expr::OnNamed(sheet, cells) => {
                let cells = std::mem::replace(&mut **cells, Expr::Value(Val::Empty));
                *expr = match self.sheet(sheet) {
                    None => Expr::Value(Val::Error(REF)),
                    Some(at) if at == self.own => cells,
                    Some(at) => {
                        if !self.sheets.contains(&at) {
                            self.sheets.push(at);
                        }
                        Expr::On(at as u32, Box::new(cells))
                    }
                };
            }
            Expr::Name(sheet, name) => {
                let scope = match sheet {
                    Some(sheet) => self.sheet(sheet),
                    None => Some(self.own),
                };
                let name = name.to_lowercase();
                let found = self.names.get(&(name.clone(), scope)).or_else(|| self.names.get(&(name, None)));
                // References in names are written for the first cell of a sheet.
                let mut inner = found.filter(|_| depth < MAX_DEPTH && nest < MAX_NEST && self.left > 0).and_then(|text| parse(text, 0, 0));
                self.left = self.left.saturating_sub(1);
                if let Some(inner) = &mut inner {
                    self.walk(inner, depth + 1, nest);
                }
                *expr = inner.unwrap_or(Expr::Value(Val::Error(NAME)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Name;
    use crate::sheet::SheetInfo;

    fn book(names: &[(&str, &str, Option<usize>)]) -> Book {
        let sheet = |name: &str| SheetInfo { name: name.into(), ..SheetInfo::default() };
        let names = names.iter().map(|&(name, place, sheet)| Name { name: name.into(), place: place.into(), sheet }).collect();
        Book { sheets: vec![sheet("One"), sheet("It's two")], names, ..Book::default() }
    }

    fn resolved(text: &str, names: &[(&str, &str, Option<usize>)]) -> (Expr, Vec<usize>) {
        let book = book(names);
        let mut names = Names::new(&book, 0);
        let mut expr = parse(text, 4, 4).unwrap();
        names.resolve(&mut expr);
        (expr, names.sheets)
    }

    #[test]
    fn names_and_sheets_become_references() {
        let names = [("Limit", "One!$B$2", None), ("limit", "One!$C$2", Some(0)), ("List", "'It''s two'!$A$1:$A$9", None), ("Left", "One!A1", None)];
        assert_eq!(resolved("E5>LIMIT", &names).0, parse("E5>$C$2", 4, 4).unwrap());
        let (expr, sheets) = resolved("COUNTIF(List,E5)", &names);
        assert_eq!(sheets, [1]);
        assert!(matches!(&expr, Expr::Call(_, args) if matches!(args[0], Expr::On(1, _))));
        // A name without dollar signs moves with the cell.
        assert_eq!(resolved("Left", &names).0, parse("A1", 0, 0).unwrap());
        assert_eq!(resolved("Missing", &names).0, Expr::Value(Val::Error(NAME)));
        assert_eq!(resolved("Gone!A1", &names).0, Expr::Value(Val::Error(REF)));
        assert_eq!(resolved("one!E5", &names).0, parse("E5", 4, 4).unwrap());
    }

    #[test]
    fn names_that_contain_each_other_end() {
        resolved("a", &[("a", "a+a", None)]);
        let many = vec!["b"; 200].join("+");
        let more = vec!["a"; 200].join("+");
        resolved("a", &[("a", &many, None), ("b", &more, None)]);
    }
}
