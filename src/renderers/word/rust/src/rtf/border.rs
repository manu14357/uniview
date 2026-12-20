//! Lines around text, cells and pages: one word says where, the next ones how
//! the line looks.

use super::look::{twips, Tables};
use crate::props::{Border, LineStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Left,
    Bottom,
    Right,
    /// Between paragraphs, or between the rows of a table.
    Between,
    BetweenColumns,
    Falling,
    Rising,
}

/// What the words for lines are about at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Nowhere,
    Text,
    /// All sides of a paragraph.
    Box,
    Paragraph(Side),
    Row(Side),
    Cell(Side),
    Page(Side),
}

/// The place that a word names.
pub fn place(name: &str) -> Option<Place> {
    match name {
        "chbrdr" => return Some(Place::Text),
        "box" => return Some(Place::Box),
        "brdrbtw" => return Some(Place::Paragraph(Side::Between)),
        "cldglu" => return Some(Place::Cell(Side::Falling)),
        "cldgll" => return Some(Place::Cell(Side::Rising)),
        // A line beside the paragraph, which Word does not show any more.
        "brdrbar" => return Some(Place::Nowhere),
        _ => {}
    }
    let places: [(&str, fn(Side) -> Place); 4] =
        [("clbrdr", Place::Cell), ("trbrdr", Place::Row), ("pgbrdr", Place::Page), ("brdr", Place::Paragraph)];
    let (letter, place) = places.iter().find_map(|(start, place)| Some((name.strip_prefix(start)?, place)))?;
    Some(place(match letter {
        "t" => Side::Top,
        "l" => Side::Left,
        "b" => Side::Bottom,
        "r" => Side::Right,
        "h" => Side::Between,
        "v" => Side::BetweenColumns,
        _ => return None,
    }))
}

/// A line that is being described.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    border: Border,
    is_drawn: bool,
}

impl Default for Line {
    fn default() -> Self {
        Line { border: Border { style: LineStyle::Single, width: 0.5, space: 0.0, color: None }, is_drawn: false }
    }
}

impl Line {
    pub fn word(&mut self, name: &str, number: Option<i32>, tables: &Tables) -> bool {
        let border = &mut self.border;
        let style = match name {
            "brdrw" => {
                border.width = twips(number).clamp(0.25, 31.0);
                return true;
            }
            "brsp" => {
                border.space = twips(number).clamp(0.0, 31.0);
                return true;
            }
            "brdrcf" => {
                border.color = tables.color(number.unwrap_or(0));
                return true;
            }
            "brdrnone" | "brdrnil" | "brdrtbl" => {
                self.is_drawn = false;
                return true;
            }
            "brdrs" | "brdrsh" | "brdrhair" | "brdrframe" | "brdremboss" | "brdrengrave" => LineStyle::Single,
            "brdrth" => {
                border.width = border.width.max(1.5);
                LineStyle::Thick
            }
            "brdrdb" | "brdroutset" | "brdrinset" => LineStyle::Double,
            "brdrdot" => LineStyle::Dotted,
            "brdrdash" | "brdrdashsm" => LineStyle::Dashed,
            "brdrdashd" | "brdrdashdot" | "brdrdashdotstr" => LineStyle::DotDash,
            "brdrdashdd" | "brdrdashdotdot" => LineStyle::DotDotDash,
            "brdrtriple" | "brdrtnthtnsg" | "brdrtnthtnmg" | "brdrtnthtnlg" => LineStyle::Triple,
            "brdrtnthsg" | "brdrtnthmg" | "brdrtnthlg" => LineStyle::ThinThick,
            "brdrthtnsg" | "brdrthtnmg" | "brdrthtnlg" => LineStyle::ThickThin,
            "brdrwavy" => LineStyle::Wave,
            "brdrwavydb" => LineStyle::DoubleWave,
            _ => return false,
        };
        border.style = style;
        self.is_drawn = true;
        true
    }

    pub fn border(&self) -> Option<Border> {
        self.is_drawn.then_some(self.border)
    }
}
