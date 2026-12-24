//! What to read of a large file for a small picture of it: the coarsest level
//! of detail, and none of the shapes that are too small to be seen.

use std::collections::HashMap;

use uniview_model::{Placement, IDENTITY};

use crate::bytes::{Guid, Result};
use crate::file::{Document, Entry};
use crate::graph::{Attribute, Extent, Graph, Kind};
use crate::tree::{apply, compose, MAX_DEPTH, MAX_VISITS, TOO_LARGE};
use crate::Outline;

/// A shape is seen if it is at least this large, as a part of the model: about two pixels.
const SEEN: f64 = 1.0 / 300.0;
/// Without a shape of this size, the picture would show another thing than the file is.
const NEEDED: f64 = 1.0 / 50.0;

/// A coarse level is only taken if it has about the area and the extent of
/// the finest: some leave out whole parts.
const SAME: f64 = 0.85;

/// A shape where it is placed.
struct Use {
    id: Guid,
    entry: Entry,
    /// The box around it, and its area, if the file tells.
    place: Option<Place>,
}

#[derive(Clone, Copy)]
struct Place {
    low: [f64; 3],
    high: [f64; 3],
    area: f64,
}

impl Place {
    const NOTHING: Self = Self { low: [f64::INFINITY; 3], high: [f64::NEG_INFINITY; 3], area: 0.0 };

    fn add(&mut self, other: &Self) {
        for k in 0..3 {
            self.low[k] = self.low[k].min(other.low[k]);
            self.high[k] = self.high[k].max(other.high[k]);
        }
        self.area += other.area;
    }

    fn size(&self) -> f64 {
        let [x, y, z]: [f64; 3] = std::array::from_fn(|k| (self.high[k] - self.low[k]).max(0.0));
        (x * x + y * y + z * z).sqrt()
    }

    fn of(uses: &[Use]) -> Self {
        let mut all = Self::NOTHING;
        uses.iter().filter_map(|item| item.place.as_ref()).for_each(|place| all.add(place));
        all
    }
}

struct Finder<'a> {
    document: &'a Document<'a>,
    graph: &'a Graph,
    /// Whether shapes of lines are looked for, or solid ones.
    lines: bool,
    visits: usize,
}

pub fn of(start: &[u8], most: usize) -> Result<Option<Outline>> {
    let document = Document::open(start)?;
    let graph = Graph::read(&document.graph()?, document.generation)?;
    // Lines count only in a model that has nothing else, as in the viewer.
    for lines in [false, true] {
        let mut uses = Vec::new();
        Finder { document: &document, graph: &graph, lines, visits: 0 }.visit(graph.root, &IDENTITY, 0, &mut uses)?;
        if !uses.is_empty() {
            return choose(&document, &uses, most);
        }
    }
    Ok(None)
}

impl Finder<'_> {
    fn visit(&mut self, index: u32, above: &Placement, depth: u32, uses: &mut Vec<Use>) -> Result<()> {
        let node = &self.graph.nodes[index as usize];
        self.visits += 1;
        if depth > MAX_DEPTH || self.visits > MAX_VISITS {
            return Err(TOO_LARGE);
        }
        if node.hidden {
            return Ok(());
        }
        let mut placement = *above;
        for attribute in &node.attributes {
            if let Attribute::Transform(inner) = &self.graph.attributes[*attribute as usize] {
                placement = compose(&placement, inner);
            }
        }
        match node.kind {
            Kind::Shape if node.is_lines == self.lines => uses.extend(self.shape(index, &placement)),
            Kind::Shape | Kind::Points => {}
            Kind::Levels => {
                let mut levels = Vec::new();
                for child in &node.children {
                    let mut level = Vec::new();
                    self.visit(*child, &placement, depth + 1, &mut level)?;
                    if !level.is_empty() {
                        levels.push((Place::of(&level), level));
                    }
                }
                let finest = levels.first().map_or(Place::NOTHING, |(place, _)| *place);
                let is_same = |place: &Place| place.area >= finest.area * SAME && place.size() >= finest.size() * SAME;
                uses.extend(levels.into_iter().rev().find(|(place, _)| is_same(place)).map(|(_, level)| level).unwrap_or_default());
            }
            _ => node.children.iter().try_for_each(|child| self.visit(*child, &placement, depth + 1, uses))?,
        }
        Ok(())
    }

    fn shape(&self, index: u32, placement: &Placement) -> Option<Use> {
        let node = &self.graph.nodes[index as usize];
        let id = node.shape?;
        let entry = self.document.entry(&id)?;
        let is_box = |extent: &Extent| (0..3).all(|k| extent.low[k] <= extent.high[k] && (extent.high[k] - extent.low[k]).is_finite());
        let place = node.extent.filter(|extent| is_box(extent) && extent.area.is_finite()).map(|Extent { low, high, area }| {
            let center = apply(placement, std::array::from_fn(|k| f64::from(low[k] + high[k]) / 2.0));
            let half: [f64; 3] = std::array::from_fn(|k| f64::from(high[k] - low[k]) / 2.0);
            let reach = placement.map(|row| row[0].abs() * half[0] + row[1].abs() * half[1] + row[2].abs() * half[2]);
            Place { low: std::array::from_fn(|k| center[k] - reach[k]), high: std::array::from_fn(|k| center[k] + reach[k]), area: f64::from(area) }
        });
        Some(Use { id, entry, place })
    }
}

/// The largest shapes first, as many as `most` bytes can hold.
fn choose(document: &Document, uses: &[Use], most: usize) -> Result<Option<Outline>> {
    let whole = Place::of(uses).size();
    // The size of each. The largest, for one that is placed many times.
    let mut sizes: HashMap<Guid, (Entry, f64)> = HashMap::new();
    for item in uses {
        let size = item.place.map_or(f64::INFINITY, |place| place.size()); // needed, if it is not known
        let known = &mut sizes.entry(item.id).or_insert((item.entry, size)).1;
        *known = known.max(size);
    }
    let mut shapes: Vec<_> = sizes.into_iter().filter(|(_, (_, size))| *size >= whole * SEEN).collect();
    shapes.sort_by(|(_, (_, a)), (_, (_, b))| b.total_cmp(a));
    let mut bytes = 0usize;
    let fits = |(_, (entry, _)): &&(Guid, (Entry, f64))| {
        bytes = bytes.saturating_add(entry.length);
        bytes <= most
    };
    let count = shapes.iter().take_while(fits).count();
    if shapes.get(count).is_some_and(|(_, (_, size))| *size >= whole * NEEDED) {
        return Ok(None);
    }
    shapes.truncate(count);
    // In the order of the file, so that neighbours can be read together.
    shapes.sort_by_key(|(_, (entry, _))| entry.offset);
    let chosen: Vec<_> = shapes.into_iter().map(|(id, (entry, _))| (id, entry)).collect();
    let segments = chosen.iter().map(|(_, entry)| (entry.offset, entry.length)).collect();
    Ok(Some(Outline { segments, start: document.start_with(&chosen)? }))
}
