//! The sheets of a drawing with all that is on them.

use uniview_model::Scene;
use uniview_solidworks::container::Container;
use uniview_solidworks::shaded;

use crate::commands::{Command, Point};
use crate::document::{Document, Layer, Sheet, View, WITH_OUTLINES_APART};
use crate::grey;
use crate::keywords;
use crate::outlines::{self, Edge};
use crate::pictures::{self, Object};
use crate::plot::Plot;
use crate::shading::{self, with, NOTHING};
use crate::tables::Table;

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
    objects: Vec<Vec<Object>>,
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
        let objects = objects_on(file, &document, &display, version);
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
        Some(Self { version, document, display, outlines, objects, is_whole, missing_notes, models })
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
        for object in &self.objects[sheet] {
            if let Object::Table(corners, table) = object {
                plot.table(table, *corners);
            }
        }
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

    pub fn objects(&self, sheet: usize) -> &[Object] {
        &self.objects[sheet]
    }
}

/// The objects on every sheet.
fn objects_on(file: &Container, document: &Document, display: &[u8], version: u32) -> Vec<Vec<Object>> {
    let (embedded, sketched) = (pictures::embedded(file), pictures::sketched(file, display, document.end, version));
    let count = document.sheets.len();
    let active = document.sheets.iter().position(|sheet| sheet.active).unwrap_or(0);
    let mut sheets: Vec<Vec<Object>> = (0..count).map(|_| Vec::new()).collect();
    let places: Vec<_> = embedded.iter().map(Object::corners).collect();
    // Those of the template are on every sheet, at the same place.
    let each = embedded.len() / count;
    let is_template = each > 0 && embedded.len() % count == 0 && places.chunks(each).all(|chunk| chunk == &places[..each]);
    for (i, object) in embedded.into_iter().enumerate() {
        let sheet = match places[i] {
            _ if count == 1 => Some(0),
            _ if is_template => Some(i / each),
            None => None,
            Some(corners) => find_sheet(file, document, display, &sheets, &object, corners),
        };
        match sheet {
            Some(sheet) => sheets[sheet].push(object),
            // One without a known sheet is not drawn on a wrong one.
            None => sheets[active].push(Object::Unknown(None)),
        }
    }
    for (number, picture) in sketched {
        let sheet = (number as usize).checked_sub(1).filter(|sheet| *sheet < count);
        let picture = picture.filter(|_| sheet.is_some());
        sheets[sheet.unwrap_or(active)].push(picture.map_or(Object::Unknown(None), Object::Picture));
    }
    sheets
}

/// The sheet that an object is on. The file does not say it, but nothing else is
/// drawn there. Where that is so on several sheets, the small pictures of them
/// show which one has the lines of the table.
fn find_sheet(file: &Container, document: &Document, display: &[u8], sheets: &[Vec<Object>], object: &Object, corners: [f64; 4]) -> Option<usize> {
    /// Compared with the sheet where the least is drawn, which has the frame.
    const FEW: usize = 8;
    const VIEW: usize = 1000;
    const FITS: f64 = 0.05;
    let has = |p: &Point| p[0] > corners[0] && p[0] < corners[2] && p[1] > corners[1] && p[1] < corners[3];
    let meets = |other: &[f64; 4]| {
        // A little of it does not count.
        let [width, height] = [0, 1].map(|i| corners[i + 2].min(other[i + 2]) - corners[i].max(other[i]));
        width > 0.05 * (other[2] - other[0]) && height > 0.05 * (other[3] - other[1])
    };
    let drawn = |sheet: usize| {
        let points = document.sheets[sheet].commands.commands(display).filter(|command| match command {
            Command::Line(a, b) => has(a) || has(b),
            Command::Text { at, .. } => has(at),
            Command::Lines(points) | Command::Polygon { points, .. } => points.iter().any(has),
            _ => false,
        });
        let views = document.views.iter().filter(|view| view.sheet == sheet && meets(&view.corners));
        points.count() + VIEW * views.count()
    };
    let drawn: Vec<usize> = (0..sheets.len()).map(drawn).collect();
    let least = drawn.iter().min().copied().unwrap_or(0);
    let is_free = |sheet: &usize| {
        let is_covered = sheets[*sheet].iter().filter_map(Object::corners).any(|other| meets(&other));
        drawn[*sheet] <= least + FEW && drawn[*sheet] < VIEW && !is_covered
    };
    let free: Vec<usize> = (0..sheets.len()).filter(is_free).collect();
    if let (Object::Table(_, table), true) = (object, free.len() > 1) {
        let fits = free.iter().map(|&sheet| (sheet, fit(file, document, sheet, table, corners).unwrap_or(0.0)));
        if let Some((sheet, _)) = fits.filter(|(_, fit)| *fit > FITS).max_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(sheet);
        }
    }
    // Tables are mostly on sheets without views.
    let has_views = |sheet: usize| document.views.iter().any(|view| view.sheet == sheet);
    free.iter().copied().find(|&sheet| !has_views(sheet)).or(free.first().copied())
}

/// How well a table fits to the picture that SolidWorks saved of a sheet.
fn fit(file: &Container, document: &Document, sheet: usize, table: &Table, corners: [f64; 4]) -> Option<f64> {
    let picture = grey::read(&file.stream("Images", &format!("Sheet_{sheet}"))?)?;
    let Sheet { width, height, .. } = document.sheets[sheet];
    let scale = (picture.width as f64 / width).min(picture.height as f64 / height);
    let across = [(corners[2] - corners[0]) / table.width, (corners[3] - corners[1]) / table.height];
    Some(table.fit(&picture, |[x, y]| {
        let (x, y) = (corners[0] + x * across[0] - width / 2.0, height / 2.0 - corners[3] + y * across[1]);
        [picture.width as f64 / 2.0 + scale * x, picture.height as f64 / 2.0 + scale * y]
    }))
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
