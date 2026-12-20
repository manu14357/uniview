//! Names, sheets and tables in formulas: what they stand for in this workbook.

use std::cell::OnceCell;
use std::collections::HashMap;

use super::{parse, At, Expr, TableRef, Val, NAME, REF};
use crate::book::Book;
use crate::table::Table;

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
    /// Every table with the number of its sheet: looked for when a formula has one.
    tables: OnceCell<Vec<(usize, Table)>>,
    find_tables: &'a dyn Fn() -> Vec<(usize, Table)>,
    left: u32,
    /// The other sheets that the formulas look at.
    pub sheets: Vec<usize>,
}

impl<'a> Names<'a> {
    pub fn new(book: &'a Book, own: usize, find_tables: &'a dyn Fn() -> Vec<(usize, Table)>) -> Names<'a> {
        let names = book.names.iter().map(|n| ((n.name.to_lowercase(), n.sheet), &*n.place)).collect();
        Names { book, own, names, tables: OnceCell::new(), find_tables, left: MOST, sheets: Vec::new() }
    }

    /// Put what names and sheets stand for in their place.
    pub fn resolve(&mut self, expr: &mut Expr) {
        self.walk(expr, 0, 0);
    }

    fn sheet(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.book.sheets.iter().position(|sheet| sheet.name.to_lowercase() == name)
    }

    /// `cells` of the sheet with the number `at`.
    fn on(&mut self, at: usize, cells: Expr) -> Expr {
        if at == self.own {
            return cells;
        }
        if !self.sheets.contains(&at) {
            self.sheets.push(at);
        }
        Expr::On(at as u32, Box::new(cells))
    }

    /// The sheet and cells of a part of a table.
    fn table(&self, wanted: &TableRef) -> Option<(usize, Expr)> {
        let same = |a: &str, b: &str| a == b || a.to_lowercase() == b.to_lowercase();
        let column = |table: &Table, name: &str| table.columns.iter().position(|known| same(known, name)).map(|at| at as u32);
        let tables = self.tables.get_or_init(self.find_tables);
        let (sheet, table) = tables.iter().find(|(sheet, table)| match &wanted.columns {
            _ if !wanted.table.is_empty() => same(&table.name, &wanted.table),
            // Its own table is not named: one of this sheet that has such a column.
            Some((name, _)) => *sheet == self.own && column(table, name).is_some(),
            None => *sheet == self.own,
        })?;
        let r = &table.range;
        let (first, last) = match &wanted.columns {
            Some((first, last)) => (column(table, first)?, column(table, last)?),
            None => (0, r.c1 - r.c0),
        };
        let (c0, c1) = (r.c0 + first.min(last), r.c0 + first.max(last));
        // The first row and the one after the last, for each of the three parts.
        let data = (r.r0 + table.header_rows, (r.r1 + 1).saturating_sub(table.total_rows));
        let parts = [(wanted.headers, (r.r0, data.0)), (wanted.data, data), (wanted.totals, (data.1, r.r1 + 1))];
        let mut rows = parts.into_iter().filter(|(is_wanted, (from, to))| *is_wanted && from < to).map(|(_, rows)| rows);
        let fixed = |value: u32| At { value: value as i32, relative: false };
        let (r0, r1) = if wanted.this_row {
            (At { value: 0, relative: true }, At { value: 0, relative: true })
        } else {
            let first = rows.next()?;
            (fixed(first.0), fixed(rows.last().unwrap_or(first).1 - 1))
        };
        (c1 <= r.c1).then(|| (*sheet, Expr::Area { r0, c0: fixed(c0), r1, c1: fixed(c1) }))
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
                    Some(at) => self.on(at, cells),
                };
            }
            Expr::Table(wanted) => {
                let found = if self.left > 0 { self.table(wanted) } else { None };
                self.left = self.left.saturating_sub(1);
                *expr = found.map_or(Expr::Value(Val::Error(REF)), |(sheet, cells)| self.on(sheet, cells));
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
    use crate::grid::Range;
    use crate::sheet::SheetInfo;

    fn book(names: &[(&str, &str, Option<usize>)]) -> Book {
        let sheet = |name: &str| SheetInfo { name: name.into(), ..SheetInfo::default() };
        let names = names.iter().map(|&(name, place, sheet)| Name { name: name.into(), place: place.into(), sheet }).collect();
        Book { sheets: vec![sheet("One"), sheet("It's two")], names, ..Book::default() }
    }

    fn resolved(text: &str, names: &[(&str, &str, Option<usize>)]) -> (Expr, Vec<usize>) {
        let book = book(names);
        let columns = ["Item", "Price [net]", "Tax"].map(String::from).to_vec();
        let table = |name: &str, r0, r1| Table { name: name.into(), columns: columns.clone(), range: Range { r0, c0: 1, r1, c1: 3 }, header_rows: 1, ..Table::default() };
        let tables = || vec![(0, Table { total_rows: 1, ..table("Sales", 2, 9) }), (1, table("Other", 0, 4)), (0, table("Empty", 20, 20))];
        let mut names = Names::new(&book, 0, &tables);
        let mut expr = parse(text, 4, 4).unwrap();
        names.resolve(&mut expr);
        (expr, names.sheets)
    }

    #[test]
    fn parts_of_tables_become_references() {
        for (text, cells) in [
            ("Sales[Item]", "$B$4:$B$9"),
            ("SALES[]", "$B$4:$D$9"),
            ("Sales[#All]", "$B$3:$D$10"),
            ("Sales[price '[net']]", "$C$4:$C$9"),
            ("Sales[[#Totals],[Tax]]", "$D$10:$D$10"),
            ("Sales[[#Headers],[#Data],[Item]:[Price '[net']]]", "$B$3:$C$9"),
            ("Sales[ [#Data] , [Tax]:[Item] ]", "$B$4:$D$9"),
            ("[@Tax]", "$D5:$D5"),
            ("Sales[@[Item]:[Tax]]", "$B5:$D5"),
            ("Sales[[#This Row],[Tax]]", "$D5:$D5"),
        ] {
            assert_eq!(resolved(text, &[]), (parse(cells, 4, 4).unwrap(), vec![]), "{text}");
        }
        let (expr, sheets) = resolved("SUM(Total)", &[("Total", "Other[Tax]", None)]);
        assert_eq!(sheets, [1]);
        let Expr::Call(_, args) = expr else { panic!() };
        assert_eq!(args, [Expr::On(1, Box::new(parse("$D$2:$D$5", 0, 0).unwrap()))]);
        for text in ["Gone[Tax]", "Sales[Gone]", "Empty[Tax]", "Other[#Totals]", "[@Gone]"] {
            assert_eq!(resolved(text, &[]).0, Expr::Value(Val::Error(REF)), "{text}");
        }
        for text in ["Sales[", "Sales[Tax", "Sales[[Tax]", "Sales[#Wrong]", "Sales['", "Sales[[Tax]:]", "Sales[[Tax],[Item]]", "Sales[[]]", "[1]Sheet!A1", "[2]!Name"] {
            assert_eq!(parse(text, 0, 0), None, "{text}");
        }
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
