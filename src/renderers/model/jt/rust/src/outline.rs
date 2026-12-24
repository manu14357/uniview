//! What to read of a large file for a small picture of it: the coarsest level
//! of detail, and none of the shapes that are too small to be seen.

use std::collections::HashMap;

use uniview_model::{Placement, IDENTITY};

use crate::bytes::{Guid, Result};
use crate::file::{Document, Entry};
use crate::graph::{Attribute, Graph, Kind};
use crate::tree::{apply, compose, MAX_DEPTH, MAX_VISITS, TOO_LARGE};
use crate::Outline;

/// A shape is seen if it is at least this large, as a part of the model: about two pixels.
const SEEN: f64 = 1.0 / 300.0;
/// Without a shape of this size, the picture would show another thing than the file is.
const NEEDED: f64 = 1.0 / 50.0;

struct Found {
    entry: Entry,
    /// Its size where it is placed. The largest, for one that is placed many times.
    size: f64,
}

struct Finder<'a> {
    document: &'a Document<'a>,
    graph: &'a Graph,
    /// Whether shapes of lines are looked for, or solid ones.
    lines: bool,
    found: HashMap<Guid, Found>,
    /// Shapes that were seen, each time that they are used.
    uses: usize,
    low: [f64; 3],
    high: [f64; 3],
    visits: usize,
}

pub fn of(start: &[u8], most: usize) -> Result<Option<Outline>> {
    let document = Document::open(start)?;
    let graph = Graph::read(&document.graph()?, document.generation)?;
    // Lines count only in a model that has nothing else, as in the viewer.
    for lines in [false, true] {
        let [low, high] = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        let mut finder = Finder { document: &document, graph: &graph, lines, found: HashMap::new(), uses: 0, low, high, visits: 0 };
        finder.visit(graph.root, &IDENTITY, 0)?;
        if !finder.found.is_empty() {
            return finder.choose(most);
        }
    }
    Ok(None)
}

fn length([x, y, z]: [f64; 3]) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

impl Finder<'_> {
    fn visit(&mut self, index: u32, above: &Placement, depth: u32) -> Result<()> {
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
            Kind::Shape if node.is_lines == self.lines => self.add(index, &placement),
            Kind::Shape | Kind::Points => {}
            Kind::Levels => {
                let before = self.uses;
                for child in node.children.iter().rev() {
                    self.visit(*child, &placement, depth + 1)?;
                    if self.uses > before {
                        break;
                    }
                }
            }
            _ => node.children.iter().try_for_each(|child| self.visit(*child, &placement, depth + 1))?,
        }
        Ok(())
    }

    fn add(&mut self, index: u32, placement: &Placement) {
        let node = &self.graph.nodes[index as usize];
        let Some((id, entry)) = node.shape.and_then(|id| Some((id, self.document.entry(&id)?))) else { return };
        self.uses += 1;
        let mut size = f64::INFINITY; // needed, if its box is not known
        if let Some([low, high]) = node.extent.filter(|[low, high]| (0..3).all(|k| low[k] <= high[k] && (high[k] - low[k]).is_finite())) {
            let center = apply(placement, std::array::from_fn(|k| f64::from(low[k] + high[k]) / 2.0));
            let half: [f64; 3] = std::array::from_fn(|k| f64::from(high[k] - low[k]) / 2.0);
            let reach = placement.map(|row| row[0].abs() * half[0] + row[1].abs() * half[1] + row[2].abs() * half[2]);
            size = 2.0 * length(reach);
            for k in 0..3 {
                self.low[k] = self.low[k].min(center[k] - reach[k]);
                self.high[k] = self.high[k].max(center[k] + reach[k]);
            }
        }
        let found = self.found.entry(id).or_insert(Found { entry, size });
        found.size = found.size.max(size);
    }

    /// The largest shapes first, as many as `most` bytes can hold.
    fn choose(self, most: usize) -> Result<Option<Outline>> {
        let whole = length(std::array::from_fn(|k| (self.high[k] - self.low[k]).max(0.0)));
        let mut shapes: Vec<_> = self.found.into_iter().filter(|(_, found)| found.size >= whole * SEEN).collect();
        shapes.sort_by(|(_, a), (_, b)| b.size.total_cmp(&a.size));
        let mut bytes = 0usize;
        let fitting = shapes.iter().take_while(|(_, found)| {
            bytes = bytes.saturating_add(found.entry.length);
            bytes <= most
        });
        let count = fitting.count();
        if shapes.get(count).is_some_and(|(_, found)| found.size >= whole * NEEDED) {
            return Ok(None);
        }
        shapes.truncate(count);
        // In the order of the file, so that neighbours can be read together.
        shapes.sort_by_key(|(_, found)| found.entry.offset);
        let chosen: Vec<_> = shapes.into_iter().map(|(id, found)| (id, found.entry)).collect();
        let segments = chosen.iter().map(|(_, entry)| (entry.offset, entry.length)).collect();
        Ok(Some(Outline { segments, start: self.document.start_with(&chosen)? }))
    }
}
