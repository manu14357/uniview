//! A workbook: what its sheets have in common, and the file they come from.

use uniview_drawing::media::PictureFile;
use uniview_drawing::List;
use uniview_text::Fonts;

use crate::chart_cells::Answers;
use crate::drawing::Drawing;
use crate::grid::Range;
use crate::sheet::{RowReader, Sheet, SheetInfo, Visibility};
use crate::strings::SharedStrings;
use crate::style::Styles;
use crate::table::Table;

#[derive(Default)]
pub struct Book {
    pub sheets: Vec<SheetInfo>,
    pub styles: Styles,
    pub shared: SharedStrings,
    /// Days are counted from 1904, as old Excel for Mac did.
    pub date1904: bool,
    /// The sheet that was open when the file was saved.
    pub active: usize,
    /// Names for places of the workbook, which links can lead to.
    pub names: Vec<Name>,
    /// The cells that another document shows which the workbook is embedded in.
    pub shown: Option<Range>,
}

/// A name that a workbook gives to cells or to a formula.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub name: String,
    /// Such as `'Sheet 1'!$A$1:$B$2`.
    pub place: String,
    /// The only sheet it is valid on.
    pub sheet: Option<usize>,
}

impl Book {
    /// Give a name to a range of a sheet.
    pub fn name_place(&mut self, name: String, sheet: usize, r: Range) {
        let Some(info) = self.sheets.get(sheet) else { return };
        let quoted = info.name.replace('\'', "''");
        let place = format!("'{quoted}'!{}", r.a1());
        self.names.push(Name { name, place, sheet: None });
    }

    /// The sheet to start with: the one asked for unless it is hidden.
    pub fn first_visible(&self, wanted: usize) -> usize {
        let visible = |sheet: &SheetInfo| sheet.visibility == Visibility::Visible;
        match self.sheets.get(wanted) {
            Some(sheet) if visible(sheet) => wanted,
            _ => self.sheets.iter().position(visible).unwrap_or(0),
        }
    }
}

/// A sheet, and who reads the rest of its rows.
pub type Opened = (Sheet, Option<Box<dyn RowReader>>);

/// The file behind a workbook. Sheets are read when they are asked for.
pub trait Source {
    fn sheet(&mut self, index: usize, book: &mut Book) -> Opened;

    /// All tables and the number of their sheet, which formulas may refer to.
    fn tables(&self) -> Vec<(usize, Table)> {
        Vec::new()
    }

    /// The display list of a drawing in a box of `size`, in pixels at 100 %.
    fn draw(&self, _drawing: &Drawing, _size: (f32, f32), _book: &Book, _fonts: &mut Fonts) -> List {
        List::new()
    }

    /// References to cells whose values a drawing needs and its file does not
    /// repeat, such as `Sheet1!$A$1:$A$9`.
    fn asks(&self, _drawing: &Drawing, _book: &Book) -> Vec<String> {
        Vec::new()
    }

    /// The answers to all of them.
    fn tell(&self, _drawing: &Drawing, _answers: &Answers) {}

    /// A picture by the number that display lists have for it.
    fn picture(&self, _number: u32) -> Option<PictureFile<'_>> {
        None
    }
}

/// Why a file was refused, with the code that the viewer knows in front.
pub mod refused {
    pub const EMPTY: &str = "[empty] This file is empty.";
    pub const PASSWORD: &str = "[password] This file is protected with a password.";
    pub const WRONG_PASSWORD: &str = "[password] The password is not correct.";
    pub const OLD_PASSWORD: &str =
        "[unsupported] This file has a password of an old kind that only Excel itself can open. Save it without the password in Excel, and open it again.";
    pub const ODS_PASSWORD: &str =
        "[unsupported] This OpenDocument file has a password, which only LibreOffice can open. Save it without the password in LibreOffice, and open it again.";
    pub const RIGHTS: &str =
        "[unsupported] This file can only be opened by the people its owner has chosen, in Excel.";
    pub const DAMAGED: &str = "[damaged] This file is damaged or incomplete. Try to get a fresh copy of it.";
    pub const NO_SHEETS: &str = "[damaged] This workbook has no sheets. It may be damaged.";
    pub const NOT_A_SHEET: &str = "[unsupported] This is not a spreadsheet. Its name may have the wrong ending.";

    /// Why a file stays closed with `password`, or without one.
    pub fn password(password: Option<&str>) -> &'static str {
        if password.is_some() { WRONG_PASSWORD } else { PASSWORD }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_a_visible_sheet() {
        let sheet = |visibility| SheetInfo { visibility, ..SheetInfo::default() };
        let mut book = Book { sheets: vec![sheet(Visibility::Hidden), sheet(Visibility::Visible), sheet(Visibility::Visible)], ..Book::default() };
        assert_eq!([0, 1, 2, 9].map(|n| book.first_visible(n)), [1, 1, 2, 1]);
        book.sheets.truncate(1);
        assert_eq!(book.first_visible(0), 0);
    }
}
