//! The sheets of a drawing with all that is on them.

use crate::container::Container;
use crate::document::{Document, Layer, View};
use crate::keywords;
use crate::outlines::{self, Head};
use crate::pictures::{self, Picture};
use crate::plot::Plot;

pub struct Sheets {
    document: Document,
    /// The data the document was read from.
    display: Vec<u8>,
    outlines: Vec<u8>,
    /// Where the outlines of each view are.
    heads: Vec<Head>,
    /// The views on each sheet.
    views: Vec<Vec<usize>>,
    pictures: Vec<Option<Picture>>,
}

impl Sheets {
    pub fn read(file: &Container, version: u32) -> Option<Self> {
        let display = file.stream("Contents", "DisplayLists")?.into_owned();
        let mut document = Document::read(&display, version)?;
        if document.sheets.is_empty() {
            return None;
        }
        // Views that wait beside a sheet have nothing to draw, and nothing in the other lists.
        document.views.retain(|view| view.commands.is_some());
        let keywords = file.stream("swXmlContents", "KeyWords").map(|data| keywords::sheets(&data)).unwrap_or_default();
        let names: Vec<&str> = document.sheets.iter().map(|sheet| &*sheet.name).collect();
        let active = document.sheets.iter().position(|sheet| sheet.active).unwrap_or(0);
        let views = views_of_sheets(&names, active, &document.views, &keywords);
        let outlines = file.stream("Contents", "VBLists").map(|data| data.into_owned()).unwrap_or_default();
        let heads = outlines::heads(&outlines, version, document.views.len());
        let pictures = file.stream("Contents", "OleItems").map(|data| pictures::embedded(&data)).unwrap_or_default();
        Some(Self { document, display, outlines, heads, views, pictures })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.document.sheets.iter().map(|sheet| &*sheet.name)
    }

    pub fn layers(&self) -> impl Iterator<Item = &Layer> {
        self.document.layers.iter()
    }

    /// Width and height in metres.
    pub fn size(&self, sheet: usize) -> [f64; 2] {
        let sheet = &self.document.sheets[sheet];
        [sheet.width, sheet.height]
    }

    pub fn command_count(&self) -> usize {
        let on_sheets = self.document.sheets.iter().map(|sheet| sheet.commands.len());
        on_sheets.chain(self.document.views.iter().filter_map(|view| Some(view.commands?.len()))).sum()
    }

    pub fn plot(&self, sheet: usize, version: u32) -> Plot<'_> {
        let [width, height] = self.size(sheet);
        let mut plot = Plot::new(&self.document, &self.display, width, height);
        plot.draw(self.document.sheets[sheet].commands);
        for &i in &self.views[sheet] {
            let view = &self.document.views[i];
            if let Some(head) = self.heads.get(i) {
                plot.edges(&self.outlines, *head, version, &view.to_view, &view.to_sheet);
            }
            if let Some(commands) = view.commands {
                plot.draw(commands);
            }
        }
        plot
    }

    /// The pictures on a sheet, `None` for those that cannot be shown. Every
    /// sheet has as many, as they come from its template; when that does not
    /// fit they are all on the sheet that was open.
    pub fn pictures(&self, sheet: usize) -> &[Option<Picture>] {
        let sheets = self.document.sheets.len();
        let each = self.pictures.len() / sheets;
        if self.pictures.len() % sheets == 0 {
            &self.pictures[sheet * each..][..each]
        } else if self.document.sheets[sheet].active {
            &self.pictures
        } else {
            &[]
        }
    }
}

/// Which views are on which sheet. Without a list of them that fits, only the
/// ones on the sheet that was open are known. The views before and after these
/// go to the sheets next to it.
fn views_of_sheets(sheets: &[&str], active: usize, views: &[View], keywords: &[(String, usize)]) -> Vec<Vec<usize>> {
    let count_of = |sheet: &&str| keywords.iter().find(|(name, _)| name == sheet).map(|(_, count)| *count);
    let counts: Option<Vec<usize>> = sheets.iter().map(count_of).collect();
    if let Some(counts) = counts.filter(|counts| counts.iter().sum::<usize>() == views.len()) {
        let mut next = 0..views.len();
        return counts.into_iter().map(|count| next.by_ref().take(count).collect()).collect();
    }
    let mut of_sheets = vec![Vec::new(); sheets.len()];
    let mut beside = active.checked_sub(1);
    for (i, view) in views.iter().enumerate() {
        let sheet = if view.on_active_sheet {
            beside = Some(active + 1);
            Some(active)
        } else {
            beside
        };
        if let Some(views) = sheet.and_then(|sheet| of_sheets.get_mut(sheet)) {
            views.push(i);
        }
    }
    of_sheets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Transform;

    fn view(on_active_sheet: bool) -> View {
        let transform = Transform { axes: Transform::UPRIGHT, offset: [0.0; 3], scale: 1.0 };
        View { commands: None, to_view: transform.clone(), to_sheet: transform, on_active_sheet }
    }

    #[test]
    fn views_go_to_their_sheets() {
        let views = [view(false), view(true), view(true), view(false)];
        let keywords = |counts: [usize; 3]| ["A", "C", "B"].map(String::from).into_iter().zip(counts).collect::<Vec<_>>();
        let sheets = ["A", "B", "C"];
        assert_eq!(views_of_sheets(&sheets, 1, &views, &keywords([0, 1, 3])), [vec![], vec![0, 1, 2], vec![3]]);
        // The list does not fit.
        assert_eq!(views_of_sheets(&sheets, 1, &views, &keywords([1, 1, 1])), [vec![0], vec![1, 2], vec![3]]);
        assert_eq!(views_of_sheets(&["A"], 0, &views, &[]), [vec![1, 2]]);
    }
}
