//! The sheets of a drawing with all that is on them.

use uniview_model::Scene;
use uniview_solidworks::container::Container;
use uniview_solidworks::shaded;

use crate::commands::Command;
use crate::document::{Document, Layer, View, WITH_OUTLINES_APART};
use crate::keywords;
use crate::outlines::{self, Edge};
use crate::pictures::{self, Picture};
use crate::plot::Plot;
use crate::shading::{self, with, NOTHING};

/// Less than this many missing notes say nothing.
const FEW: usize = 3;

pub struct Sheets {
    version: u32,
    document: Document,
    /// The data the document was read from.
    display: Vec<u8>,
    /// The data with the edges, where that is another one.
    outlines: Option<Vec<u8>>,
    /// Those on every sheet, `None` for one that cannot be shown.
    pictures: Vec<Vec<Option<Picture>>>,
    /// Whether there is something to draw for every view.
    pub is_whole: bool,
    /// How many notes were not saved in a way that can be drawn.
    pub missing_notes: usize,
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
        let keywords = file.stream("swXmlContents", "KeyWords").unwrap_or_default();
        let (keywords, notes) = (keywords::sheets(&keywords), keywords::notes(&keywords));
        let is_sheet = |name: &str| document.sheets.iter().any(|sheet| sheet.name == name);
        let missing_notes = keywords::missing(&notes, &texts(&document, &display));
        // A few that are not drawn are only hidden. More than that were not saved,
        // and then the dimensions are not there either.
        let missing_notes = if missing_notes >= FEW && 2 * missing_notes > notes.len() { missing_notes } else { 0 };
        let mut is_whole = keywords.iter().all(|(name, views)| !is_sheet(name) || views_on(name) >= *views);
        let (mut outlines, mut models_at) = (None, document.end);
        if version >= WITH_OUTLINES_APART {
            let data = file.stream("Contents", "VBLists").map(|data| data.into_owned()).unwrap_or_default();
            let read = outlines::read(&data, version, document.views.len());
            document.views.iter_mut().zip(read.views).for_each(|(view, pieces)| view.outlines = pieces);
            is_whole &= read.is_whole;
            (outlines, models_at) = (Some(data), read.end);
        }
        let pictures = pictures_on(&document, pictures::embedded(file), pictures::sketched(file, &display, document.end, version));
        let mut models = Vec::new();
        if document.views.iter().any(|view| view.is_shaded) {
            let edges = outlines.as_ref().unwrap_or(&display);
            models = shaded::models(edges, models_at, version);
            for i in (0..document.views.len()).filter(|i| document.views[*i].is_shaded).collect::<Vec<_>>() {
                let view = &document.views[i];
                let lines = size_of_lines(view, edges, version);
                let model = shading::find(&models, view, lines).map(|model| (model, None));
                let detail = || shading::find_detail(&models, view, &shading::circles(&document.views, i, &display));
                let found = model.or_else(|| detail().map(|(model, circle)| (model, Some(circle))));
                is_whole &= lines.is_some() || found.is_some();
                if let Some((model, clip)) = found {
                    (document.views[i].model, document.views[i].clip) = (Some(model), clip);
                }
            }
        }
        Some(Self { version, document, display, outlines, pictures, is_whole, missing_notes, models })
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
            } else if view.is_shaded {
                plot.without_shading += 1;
            }
            for head in &view.outlines {
                plot.edges(edges, *head, version, view);
            }
            if let Some(commands) = view.commands {
                plot.draw(commands);
            }
            match view.sketches {
                Some(sketches) => plot.draw(sketches),
                None => plot.skipped += 1,
            }
        }
        plot
    }

    /// How many views of a sheet were saved without any line, and how many there are.
    pub fn without_lines(&self, sheet: usize) -> [usize; 2] {
        let data = self.outlines.as_ref().unwrap_or(&self.display);
        let is_empty = |view: &&View| {
            let mut count = 0;
            view.outlines.iter().for_each(|head| {
                outlines::each_edge(data, *head, self.version, |_, _| count += 1);
            });
            count == 0
        };
        let views = self.document.views.iter().filter(|view| view.sheet == sheet);
        [views.clone().filter(|view| !view.is_shaded).filter(is_empty).count(), views.count()]
    }

    pub fn pictures(&self, sheet: usize) -> &[Option<Picture>] {
        &self.pictures[sheet]
    }
}

/// The pictures of every sheet. Each has as many embedded ones as the others,
/// as they come from its template; when that does not fit they are all on the
/// sheet that was open.
pub fn pictures_on(document: &Document, embedded: Vec<Option<Picture>>, sketched: Vec<(u32, Option<Picture>)>) -> Vec<Vec<Option<Picture>>> {
    let count = document.sheets.len();
    let active = document.sheets.iter().position(|sheet| sheet.active).unwrap_or(0);
    let mut sheets: Vec<Vec<Option<Picture>>> = (0..count).map(|_| Vec::new()).collect();
    let each = embedded.len() / count;
    let is_even = embedded.len() % count == 0;
    for (i, picture) in embedded.into_iter().enumerate() {
        sheets[if is_even { i / each } else { active }].push(picture);
    }
    for (number, picture) in sketched {
        let sheet = (number as usize).checked_sub(1).filter(|sheet| *sheet < count);
        // One without a known sheet is not drawn on a wrong one.
        let placed = picture.zip(sheet).map(|(picture, sheet)| {
            let place = |x: f64, y: f64| document.sheets[sheet].to_sheet.apply([x, y, 0.0]);
            let [x0, y0, x1, y1] = picture.corners;
            let ([x0, y0, _], [x1, y1, _]) = (place(x0, y0), place(x1, y1));
            Picture { corners: [x0, y0, x1, y1], ..picture }
        });
        sheets[sheet.unwrap_or(active)].push(placed);
    }
    sheets
}

/// All texts that are drawn, on any sheet.
fn texts(document: &Document, display: &[u8]) -> Vec<String> {
    let views = document.views.iter().flat_map(|view| [view.commands, view.sketches]).flatten();
    let commands = document.sheets.iter().map(|sheet| sheet.commands).chain(views).flat_map(|list| list.commands(display));
    commands.filter_map(|command| if let Command::Text { text, .. } = command { Some(text) } else { None }).collect()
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
