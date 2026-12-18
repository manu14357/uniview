//! Walks the tree of segments as eDrawings shows it and places the bodies.

use std::collections::HashMap;

use hsf_core::HsfDocument;
use uniview_model::{Mesh, Node, Placement, Scene, DEFAULT_COLOR, IDENTITY};

use crate::outline::{edges, Side};
use crate::shell::{unit, Decoder};
use crate::tree::{Item, Paint, Segment, Tree};

/// Parts and bodies inside each other that are followed.
const MAX_DEPTH: u32 = 250;
const MAX_VISITS: u32 = 1_000_000;
/// SolidWorks writes metres.
const DEFAULT_UNIT: f64 = 1000.0;
/// Grey of a surface that states how clear it is, but no colour.
const PLAIN: [u8; 3] = [160, 160, 160];
/// Segments that hold no shape the model shows by itself.
const ASIDE: [&str; 9] = [
    "include library",
    "shared",
    "reviews",
    "sheetreviews",
    "model_root",
    "model_include",
    "annotviews",
    "displaystates",
    "style library",
];

/// What the segments below a segment hold, without those they include.
#[derive(Clone, Copy, Default)]
struct Below {
    shapes: bool,
    includes: bool,
    /// Names below the segment, and the last of them.
    labels: u32,
    label: Option<u32>,
    /// Some shape takes its colour, or how clear it is, from above.
    open_color: bool,
    open_alpha: bool,
}

/// What a segment passes on to those below it.
#[derive(Clone, Copy)]
struct Context {
    /// Relative to the last part, in units of the file.
    placement: Placement,
    paint: Paint,
    /// Colours from above that hold over those of the bodies.
    lock: Option<Paint>,
    shown: bool,
    depth: u32,
}

/// A body in a part.
struct Body {
    mesh: u32,
    placement: Placement,
    name: Option<String>,
    color: Option<[u8; 4]>,
    shown: bool,
}

/// A part while its contents are read.
struct Part {
    node: u32,
    bodies: Vec<Body>,
    children: Vec<u32>,
}

impl Part {
    fn new(node: u32) -> Self {
        Self { node, bodies: Vec::new(), children: Vec::new() }
    }
}

struct Builder<'a> {
    stream: &'a HsfDocument,
    tree: &'a Tree,
    below: Vec<Below>,
    decoder: Decoder,
    /// The mesh of a segment with the colours it takes from above, and how
    /// clear it is if that is the same everywhere.
    meshes: HashMap<(u32, Paint), Option<(u32, Option<u8>)>>,
    scene: Scene,
    unit: f64,
    /// Includes on the way to the current segment.
    path: Vec<u32>,
    visits: u32,
    stopped: bool,
    has_curves: bool,
}

pub fn build(stream: &HsfDocument, tree: &Tree) -> Scene {
    let mut builder = Builder {
        stream,
        tree,
        below: below(tree),
        decoder: Decoder::default(),
        meshes: HashMap::new(),
        scene: Scene { y_up: is_y_up(tree), ..Scene::default() },
        unit: tree.unit.unwrap_or(DEFAULT_UNIT),
        path: Vec::new(),
        visits: 0,
        stopped: false,
        has_curves: false,
    };
    builder.scene.pack_early();
    let top = tree.segment(tree.top);
    let mut configurations = numbered(tree, tree.top, "config");
    let count = configurations.len();
    let chosen = configurations.iter().position(|c| tree.segment(*c).visible != Some(false)).unwrap_or(0);
    let start = if count > 0 { configurations.swap_remove(chosen) } else { tree.top };

    let root = builder.scene.add_node(Node::new(title(tree), None));
    let mut part = Part::new(root);
    let mut context = Context { placement: IDENTITY, paint: top.paint, lock: None, shown: true, depth: 0 };
    if start == tree.top {
        builder.contents(start, &context, &mut part);
    } else {
        if let Some(matrix) = &top.matrix {
            context.placement = *matrix;
        }
        builder.visit(start, &context, &mut part, true);
    }
    builder.close(part);
    // A model that is hidden as a whole shows nothing a user could turn on.
    builder.scene.nodes[root as usize].visible = true;

    if count > 1 {
        let name = tree.segment(start).label.as_ref().map(|(_, name)| format!(", \"{name}\"")).unwrap_or_default();
        builder.scene.notes.push(format!("The file holds {count} configurations. The first that is not hidden{name} is shown."));
    }
    builder.add_notes();
    builder.scene
}

impl Builder<'_> {
    fn visit(&mut self, at: u32, above: &Context, part: &mut Part, is_start: bool) {
        let tree = self.tree;
        let segment = tree.segment(at);
        if segment.flat || (ASIDE.contains(&&*segment.name) && !is_start) {
            return;
        }
        self.visits += 1;
        if above.depth >= MAX_DEPTH || self.visits > MAX_VISITS {
            self.stopped = true;
            return;
        }
        let context = Self::enter(segment, above);
        let below = self.below[at as usize];
        if below.shapes && !below.includes && below.labels <= 1 {
            let name = segment.label.as_ref().or_else(|| tree.segment(below.label?).label.as_ref());
            self.add_body(at, false, name.map(|(_, name)| name.clone()), &context, part);
            return;
        }
        self.has_curves |= segment.has_curves && !below.shapes && !below.includes;
        match &segment.label {
            // A name from the writer's own tree often repeats the component's.
            Some((rank, name)) if !is_start && (*rank < 2 || *name != self.scene.nodes[part.node as usize].name) => {
                let mut node = Node::new(name.clone(), Some(part.node));
                node.placement = self.in_millimetres(&context.placement);
                let mut inner = Part::new(self.scene.add_node(node));
                self.contents(at, &Context { placement: IDENTITY, ..context }, &mut inner);
                let node = inner.node;
                if self.close(inner) {
                    part.children.push(node);
                    // The parts around it hold something now, and stay as they are.
                    self.scene.look();
                } else {
                    self.scene.nodes.truncate(node as usize);
                }
            }
            _ => self.contents(at, &context, part),
        }
    }

    fn contents(&mut self, at: u32, context: &Context, part: &mut Part) {
        let tree = self.tree;
        let items = &tree.segment(at).items;
        if items.iter().any(|item| matches!(item, Item::Shape(_))) {
            self.add_body(at, true, None, context, part);
        }
        for item in items {
            let Item::Include(target) = item else { continue };
            if !self.path.contains(target) {
                self.path.push(*target);
                self.visit(*target, context, part, false);
                self.path.pop();
            }
        }
        // HOOPS writes the newest segment first.
        for item in items.iter().rev() {
            if let Item::Segment(child) = item {
                self.visit(*child, context, part, false);
            }
        }
    }

    fn enter(segment: &Segment, above: &Context) -> Context {
        let mut context = Context { depth: above.depth + 1, paint: segment.paint.over(above.paint), ..*above };
        if let Some(matrix) = &segment.matrix {
            context.placement = compose(&above.placement, matrix);
        }
        if segment.locked && context.lock.is_none() {
            context.lock = Some(context.paint);
        }
        context.shown = segment.visible.unwrap_or(above.shown);
        context
    }

    fn add_body(&mut self, at: u32, own_only: bool, name: Option<String>, context: &Context, part: &mut Part) {
        let below = self.below[at as usize];
        let mut paint = context.paint;
        if !own_only {
            paint.color = paint.color.filter(|_| below.open_color);
            paint.alpha = paint.alpha.filter(|_| below.open_alpha);
        }
        let found = match self.meshes.get(&(at, paint)) {
            Some(found) => *found,
            None => {
                let made = self.mesh(at, own_only, paint);
                self.meshes.insert((at, paint), made);
                made
            }
        };
        let Some((mesh, alpha)) = found else { return };
        let color = context.lock.and_then(|lock| {
            let [r, g, b] = lock.color?;
            Some([r, g, b, lock.alpha.or(alpha).unwrap_or(255).max(1)])
        });
        part.bodies.push(Body { mesh, placement: self.in_millimetres(&context.placement), name, color, shown: context.shown });
    }

    /// The triangles of a segment and those below it.
    fn mesh(&mut self, at: u32, own_only: bool, paint: Paint) -> Option<(u32, Option<u8>)> {
        let tree = self.tree;
        let mut mesh = Mesh::default();
        let mut sides: Vec<Side> = Vec::new();
        let mut faces = 0;
        let mut stack = vec![(at, None::<Placement>, tree.segment(at).paint.over(paint))];
        while let Some((index, placement, paint)) = stack.pop() {
            let segment = tree.segment(index);
            let color = paint.rgba();
            for item in &segment.items {
                match item {
                    Item::Shape(shape) => {
                        let Some((record, moved)) = tree.resolve(*shape) else { continue };
                        let moved = chain(placement, moved);
                        let outline = self.decoder.add(self.stream, record, moved.as_ref(), self.unit, &mut mesh);
                        mesh.colors.resize(mesh.positions.len(), color);
                        sides.extend(outline.into_iter().map(|side| (side, faces)));
                        faces += 1;
                    }
                    Item::Segment(child) if !own_only => {
                        let below = tree.segment(*child);
                        if below.visible != Some(false) && self.below[*child as usize].shapes && !below.flat {
                            stack.push((*child, chain(placement, below.matrix), below.paint.over(paint)));
                        }
                    }
                    _ => {}
                }
            }
        }
        if mesh.triangles.is_empty() {
            return None;
        }
        let alpha = mesh.colors[0][3];
        let alpha = (alpha > 0 && mesh.colors.iter().all(|c| c[3] == alpha)).then_some(alpha);
        mesh.edges = Some(edges(&mesh.positions, &sides));
        Some((self.scene.add_mesh(mesh), alpha))
    }

    /// Ends a part: gives its node the bodies. Says whether it shows anything.
    fn close(&mut self, part: Part) -> bool {
        let Part { node, mut bodies, mut children } = part;
        let name = &self.scene.nodes[node as usize].name;
        if bodies.len() == 1 && children.is_empty() {
            let body = bodies.remove(0);
            let node = &mut self.scene.nodes[node as usize];
            node.placement = compose(&node.placement, &body.placement);
            node.meshes = vec![body.mesh];
            node.color = body.color;
            node.visible = body.shown;
            return true;
        }
        let single = bodies.len() == 1;
        let name = name.clone();
        for (i, body) in bodies.into_iter().enumerate() {
            let name = body.name.unwrap_or_else(|| if single { name.clone() } else { format!("Body {}", i + 1) });
            let mut child = Node::new(name, Some(node));
            child.placement = body.placement;
            child.meshes = vec![body.mesh];
            child.color = body.color;
            child.visible = body.shown;
            children.push(self.scene.add_node(child));
        }
        // A part with nothing to see is hidden itself, so that showing it
        // brings its contents back.
        if !children.iter().any(|child| self.scene.nodes[*child as usize].visible) {
            children.iter().for_each(|child| self.scene.nodes[*child as usize].visible = true);
            self.scene.nodes[node as usize].visible = false;
        }
        !children.is_empty()
    }

    fn in_millimetres(&self, placement: &Placement) -> Placement {
        placement.map(|[a, b, c, shift]| [a, b, c, shift * self.unit])
    }

    fn add_notes(&mut self) {
        let notes = &mut self.scene.notes;
        let mut note = |text: &str| notes.push(text.to_owned());
        if self.stopped {
            note("The file holds more parts than can be shown, so some are missing.");
        }
        match self.decoder.unread {
            0 => {}
            1 => note("One face could not be read, so a body may have a gap."),
            count => note(&format!("{count} faces could not be read, so some bodies may have gaps.")),
        }
        if self.decoder.has_holes {
            note("Holes in some flat faces are drawn filled.");
        }
        if self.tree.has_textures {
            note("Textures are shown as plain colours.");
        }
        if self.tree.has_notes {
            note("Dimensions and notes are not shown.");
        }
        if self.has_curves {
            note("Curves and sketches are not shown.");
        }
    }
}

impl Paint {
    fn over(self, above: Self) -> Self {
        Self { color: self.color.or(above.color), alpha: self.alpha.or(above.alpha) }
    }

    fn rgba(self) -> [u8; 4] {
        match (self.color, self.alpha) {
            (None, None | Some(255)) => DEFAULT_COLOR,
            // The viewer takes zero for "no colour".
            (color, alpha) => {
                let [r, g, b] = color.unwrap_or(PLAIN);
                [r, g, b, alpha.unwrap_or(255).max(1)]
            }
        }
    }
}

/// Sums up the segments from the last to the first: each comes after the one
/// it is in.
fn below(tree: &Tree) -> Vec<Below> {
    let mut sums = vec![Below::default(); tree.segments.len()];
    for index in (0..tree.segments.len()).rev() {
        let segment = &tree.segments[index];
        let mut sum = sums[index];
        let own = segment.items.iter().any(|item| matches!(item, Item::Shape(_)));
        sum.shapes |= own;
        sum.includes |= segment.items.iter().any(|item| matches!(item, Item::Include(_)));
        sum.open_color = (sum.open_color || own) && segment.paint.color.is_none();
        sum.open_alpha = (sum.open_alpha || own) && segment.paint.alpha.is_none();
        sums[index] = sum;
        if index > 0 && !segment.flat {
            let above = &mut sums[segment.parent as usize];
            above.shapes |= sum.shapes;
            above.includes |= sum.includes;
            above.open_color |= sum.open_color;
            above.open_alpha |= sum.open_alpha;
            above.labels = above.labels.saturating_add(sum.labels + u32::from(segment.label.is_some()));
            above.label = segment.label.as_ref().map(|_| index as u32).or(sum.label).or(above.label);
        }
    }
    sums
}

/// Children with a name such as `config0`, in the order of their numbers.
fn numbered(tree: &Tree, of: u32, name: &str) -> Vec<u32> {
    let number = |child: &u32| tree.segment(*child).name.strip_prefix(name)?.parse::<u32>().ok();
    let children = tree.segment(of).items.iter().filter_map(|item| match item {
        Item::Segment(child) => Some(*child),
        _ => None,
    });
    let mut found: Vec<u32> = children.filter(|child| number(child).is_some()).collect();
    found.sort_by_key(number);
    found
}

fn title(tree: &Tree) -> String {
    let file = tree.find(tree.top, "reference").and_then(|reference| tree.segment(reference).file.as_ref());
    let model = tree.find(tree.top, "model_root").and_then(|root| tree.segment(root).label.as_ref());
    let name = file.or(model.map(|(_, name)| name)).map_or("Model", |name| name.as_str());
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = name.rsplit_once('.').filter(|(stem, ending)| !stem.is_empty() && ending.to_ascii_lowercase().starts_with("sld"));
    stem.map_or(name, |(stem, _)| stem).to_owned()
}

/// SolidWorks has Y up. A file can state a turn of the model to have Z up;
/// otherwise Z counts as up if it is in the view the file opens with. A view
/// from above says nothing about that.
fn is_y_up(tree: &Tree) -> bool {
    if let Some(turn) = tree.find(tree.top, "reorient").and_then(|reorient| tree.segment(reorient).matrix) {
        return turn[1][1].abs() >= turn[1][2].abs();
    }
    tree.view.is_none_or(|[ahead, up]| up[2] < 0.8 || ahead[1].abs() > 0.8)
}

/// [`compose`] where either may leave things where they are.
pub fn chain(outer: Option<Placement>, inner: Option<Placement>) -> Option<Placement> {
    match (outer, inner) {
        (Some(outer), Some(inner)) => Some(compose(&outer, &inner)),
        (outer, inner) => outer.or(inner),
    }
}

/// `outer` after `inner`.
fn compose(outer: &Placement, inner: &Placement) -> Placement {
    let mut result = [[0.0; 4]; 3];
    for (row, target) in outer.iter().zip(&mut result) {
        for (column, value) in target.iter_mut().enumerate() {
            *value = row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column];
        }
        target[3] += row[3];
    }
    result
}

pub fn apply(placement: &Placement, point: [f64; 3]) -> [f64; 3] {
    placement.map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3])
}

/// A direction, turned by a placement.
pub fn turn(placement: &Placement, v: [f32; 3]) -> [f32; 3] {
    let v = v.map(f64::from);
    unit(placement.map(|row| (row[0] * v[0] + row[1] * v[1] + row[2] * v[2]) as f32))
}

/// Whether a placement turns triangles inside out.
pub fn mirrors(placement: &Placement) -> bool {
    let [[a, b, c, _], [d, e, f, _], [g, h, i, _]] = placement;
    a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g) < 0.0
}
