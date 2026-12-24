//! The sheets of a drawing with all that is on them.

use uniview_model::Scene;
use uniview_solidworks::container::Container;
use uniview_solidworks::shaded;

use crate::document::{Document, Layer, View, WITH_OUTLINES_APART};
use crate::keywords;
use crate::outlines::{self, Edge};
use crate::pictures::{self, Picture};
use crate::plot::Plot;
use crate::shading::{self, with, NOTHING};

pub struct Sheets {
    document: Document,
    /// The data the document was read from.
    display: Vec<u8>,
    /// The data with the edges, where that is another one.
    outlines: Option<Vec<u8>>,
    pictures: Vec<Option<Picture>>,
    /// Whether there is something to draw for every view.
    pub is_whole: bool,
    /// Those of the shaded views.
    models: Vec<Scene>,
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
        let views_on = |name: &str| document.views.iter().filter(|view| document.sheets.get(view.sheet).is_some_and(|sheet| sheet.name == name)).count();
        let keywords = file.stream("swXmlContents", "KeyWords").map(|data| keywords::sheets(&data)).unwrap_or_default();
        let is_sheet = |name: &str| document.sheets.iter().any(|sheet| sheet.name == name);
        let mut is_whole = keywords.iter().all(|(name, views)| !is_sheet(name) || views_on(name) >= *views);
        let (mut outlines, mut models_at) = (None, document.end);
        if version >= WITH_OUTLINES_APART {
            let data = file.stream("Contents", "VBLists").map(|data| data.into_owned()).unwrap_or_default();
            let read = outlines::read(&data, version, document.views.len());
            document.views.iter_mut().zip(read.views).for_each(|(view, pieces)| view.outlines = pieces);
            is_whole &= read.is_whole;
            (outlines, models_at) = (Some(data), read.end);
        }
        let pictures = file.stream("Contents", "OleItems").map(|data| pictures::embedded(&data)).unwrap_or_default();
        let mut models = Vec::new();
        if document.views.iter().any(|view| view.is_shaded) {
            let edges = outlines.as_ref().unwrap_or(&display);
            models = shaded::models(edges, models_at, version);
            for view in document.views.iter_mut().filter(|view| view.is_shaded) {
                let lines = size_of_lines(view, edges, version);
                view.model = shading::find(&models, view, lines);
                is_whole &= lines.is_some() || view.model.is_some();
            }
        }
        Some(Self { document, display, outlines, pictures, is_whole, models })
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
            if let Some(model) = view.model {
                plot.shade(shading::shade(&self.models[model], view));
            }
            for head in &view.outlines {
                plot.edges(edges, *head, version, view);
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

/// Left, bottom, right and top of the edges of the parts in a view, in
/// millimetres. `None` when there are none.
fn size_of_lines(view: &View, edges: &[u8], version: u32) -> Option<[f64; 4]> {
    let mut size = NOTHING;
    for head in &view.outlines {
        outlines::each_edge(edges, *head, version, |kind, line| {
            if matches!(kind, Edge::Visible | Edge::Tangent) {
                let place = |p| if head.is_flat { p } else { view.to_view.apply(p) };
                size = line.points().map(|p| view.to_sheet.apply(place(p)).map(|v| v * 1000.0)).fold(size, with);
            }
        });
    }
    (size != NOTHING).then_some(size)
}
