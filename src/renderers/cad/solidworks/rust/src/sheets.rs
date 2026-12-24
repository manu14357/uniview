//! The sheets of a drawing with all that is on them.

use crate::container::Container;
use crate::document::{Document, Layer, WITH_OUTLINES_APART};
use crate::outlines;
use crate::pictures::{self, Picture};
use crate::plot::Plot;

pub struct Sheets {
    document: Document,
    /// The data the document was read from.
    display: Vec<u8>,
    /// The data with the edges, where that is another one.
    outlines: Option<Vec<u8>>,
    pictures: Vec<Option<Picture>>,
    /// Whether the edges of all views were read.
    pub is_whole: bool,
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
        let (mut outlines, mut is_whole) = (None, true);
        if version >= WITH_OUTLINES_APART {
            let data = file.stream("Contents", "VBLists").map(|data| data.into_owned()).unwrap_or_default();
            let read = outlines::read(&data, version, document.views.len());
            document.views.iter_mut().zip(read.views).for_each(|(view, pieces)| view.outlines = pieces);
            (outlines, is_whole) = (Some(data), read.is_whole);
        }
        let pictures = file.stream("Contents", "OleItems").map(|data| pictures::embedded(&data)).unwrap_or_default();
        Some(Self { document, display, outlines, pictures, is_whole })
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
        let edges = self.outlines.as_ref().unwrap_or(&self.display);
        for view in self.document.views.iter().filter(|view| view.sheet == sheet) {
            for head in &view.outlines {
                plot.edges(edges, *head, version, &view.to_view, &view.to_sheet);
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
