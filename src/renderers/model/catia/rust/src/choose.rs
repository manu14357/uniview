//! Which of two possible paths an edge takes.
//!
//! Two points of a closed line, such as a circle, are joined by two arcs. The
//! file does not say which one is meant, but as a rule only one of them gives
//! faces whose boundary is closed, does not cross itself and does not turn
//! back on itself. That is tested in the flat parameter plane of each face.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, TAU};

use cadmpeg_ir::eval::admission::EvaluationAdmission;
use cadmpeg_ir::eval::{analytic_surface_parameters_solved, nurbs_surface_parameter_near_point};
use cadmpeg_ir::geometry::SolvedSurfaceGeometry;

use crate::borders::Ring;
use crate::support::{distance, dot, sub, unit, V3};

type Uv = [f64; 2];
type Turns = [i32; 2];

/// Most combinations of paths that are tried for one loop.
const MAX_WAYS: usize = 1024;
/// Gap between two edges of a boundary, as a share of its size.
const GAP: f64 = 0.02;
/// Cosine of the turn between two edges that counts as turning back.
const BACK: f64 = -0.96;

/// The possible paths of an edge, each as points from its start to its end.
/// No path: the edge could not be solved.
pub type Paths = Vec<Vec<V3>>;

pub struct Border<'a> {
    pub surface: &'a SolvedSurfaceGeometry,
    /// The edges of every loop, and whether the loop runs against them.
    pub loops: &'a [Ring],
}

/// How well a boundary suits its face.
#[derive(Clone, Copy, PartialEq, PartialOrd, Eq, Ord)]
enum Fit {
    Bad,
    /// It turns back on itself.
    Spike,
    /// It goes round a tip or pole, which is rare.
    Round,
    Good,
}

/// One path as a loop runs through it.
struct Strand {
    uv: Vec<Uv>,
    /// Smallest and largest of `uv`.
    low: Uv,
    high: Uv,
    /// Directions at its two ends, in space.
    ways: [Option<V3>; 2],
    /// Whether its ends lie in a tip or pole, where the angle means nothing.
    tips: [bool; 2],
}

/// A border whose paths have been laid out flat.
struct Sheet<'b, 'a> {
    border: &'b Border<'a>,
    periods: [Option<f64>; 2],
    /// By loop, place in the loop and path.
    strands: Vec<Vec<Vec<Strand>>>,
    crossed: HashMap<[(usize, usize, usize); 2], bool>,
}

/// Says which paths suit all faces, and which borders have no possible
/// boundary. `edges` are indexed as in the borders. The first path of an edge
/// in `firm` stays unless it is impossible, even if another looks better.
pub fn choose(borders: &[Border<'_>], edges: &[Paths], firm: &[bool]) -> (Vec<Vec<bool>>, Vec<bool>) {
    let mut uses: HashMap<usize, Vec<usize>> = HashMap::new();
    for (at, border) in borders.iter().enumerate() {
        for (edge, _) in border.loops.iter().flatten() {
            uses.entry(*edge).or_default().push(at);
        }
    }
    let mut choice = Choice {
        sheets: borders.iter().map(|border| Sheet::new(border, edges)).collect(),
        uses,
        firm,
        allowed: edges.iter().map(|paths| vec![true; paths.len()]).collect(),
        poor: vec![false; borders.len()],
    };
    choice.narrow((0..borders.len()).collect());
    for edge in (0..edges.len()).filter(|edge| firm[*edge]) {
        if choice.allowed[edge][0] && choice.open(edge) {
            choice.take(edge, 0);
        }
    }
    choice.twins(edges);
    (choice.allowed, choice.poor)
}

struct Choice<'b, 'a> {
    sheets: Vec<Option<Sheet<'b, 'a>>>,
    /// Borders by edge.
    uses: HashMap<usize, Vec<usize>>,
    firm: &'b [bool],
    allowed: Vec<Vec<bool>>,
    poor: Vec<bool>,
}

impl Choice<'_, '_> {
    fn open(&self, edge: usize) -> bool {
        self.allowed[edge].iter().filter(|path| **path).count() > 1
    }

    /// Looks at borders until no choice made for one helps to decide another.
    /// Returns the edges with fewer paths than before.
    fn narrow(&mut self, mut waiting: BTreeSet<usize>) -> BTreeSet<usize> {
        let mut changed = BTreeSet::new();
        while let Some(at) = waiting.pop_first() {
            let Some(sheet) = &mut self.sheets[at] else { continue };
            let (decided, fit) = sheet.narrow(&mut self.allowed, self.firm);
            self.poor[at] = fit == Fit::Bad;
            for edge in decided {
                waiting.extend(self.uses[&edge].iter().copied().filter(|other| *other != at));
                changed.insert(edge);
            }
        }
        changed
    }

    fn take(&mut self, edge: usize, path: usize) -> BTreeSet<usize> {
        for (at, allowed) in self.allowed[edge].iter_mut().enumerate() {
            *allowed = at == path;
        }
        let mut changed = self.narrow(self.uses.get(&edge).into_iter().flatten().copied().collect());
        changed.insert(edge);
        changed
    }

    /// Two edges may share their end points and their two paths, as where a
    /// hole cut in two halves goes through a cylinder. One is the upper edge
    /// and one the lower. Which is which makes no difference to the shape.
    fn twins(&mut self, edges: &[Paths]) {
        let middle = |edge: usize, path: usize| {
            let points = &edges[edge][path];
            points[points.len() / 2]
        };
        let pair = |allowed: &[Vec<bool>], edge: usize| -> Option<[usize; 2]> {
            let mut left = (0..allowed[edge].len()).filter(|path| allowed[edge][*path]);
            let pair = [left.next()?, left.next()?];
            left.next().is_none().then_some(pair)
        };
        let open: Vec<(usize, [V3; 2])> = (0..edges.len())
            .filter_map(|edge| Some((edge, pair(&self.allowed, edge)?.map(|path| middle(edge, path)))))
            .collect();
        let same = |a: &[V3; 2], b: &[V3; 2]| {
            let near = distance(a[0], a[1]) * 0.05;
            let flat = distance(a[0], b[0]).max(distance(a[1], b[1])) < near;
            flat || distance(a[0], b[1]).max(distance(a[1], b[0])) < near
        };
        let mut other: HashMap<usize, usize> = HashMap::new();
        for (at, (edge, paths)) in open.iter().enumerate() {
            let mut like = open[at + 1..].iter().filter(|(_, others)| same(paths, others));
            if let (Some((twin, _)), None) = (like.next(), like.next()) {
                other.insert(*edge, *twin);
                other.insert(*twin, *edge);
            }
        }
        for (edge, _) in &open {
            let Some([first, _]) = pair(&self.allowed, *edge).filter(|_| other.contains_key(edge)) else { continue };
            let before = (self.allowed.clone(), self.poor.clone());
            let changed = self.take(*edge, first);
            let only = |edge: usize| self.allowed[edge].iter().position(|path| *path).filter(|_| !self.open(edge));
            let right = changed.iter().all(|edge| {
                let Some(twin) = other.get(edge) else { return false };
                let (Some(mine), Some(its)) = (only(*edge), only(*twin)) else { return false };
                let [a, b] = pair(&before.0, *edge).map_or([mine; 2], |pair| pair);
                let far = distance(middle(*edge, a), middle(*edge, b));
                distance(middle(*edge, mine), middle(*twin, its)) > far * 0.5
            });
            if !right || self.poor != before.1 {
                (self.allowed, self.poor) = before;
            }
        }
    }
}

impl<'b, 'a> Sheet<'b, 'a> {
    /// `None` if the face cannot be judged.
    fn new(border: &'b Border<'a>, edges: &[Paths]) -> Option<Self> {
        let periods = periods(border.surface);
        let strand = |(edge, reversed): &(usize, bool)| {
            let paths = &edges[*edge];
            if paths.is_empty() {
                return None;
            }
            paths.iter().map(|path| Strand::new(border.surface, periods, path, *reversed)).collect::<Option<Vec<_>>>()
        };
        let strands = border.loops.iter().map(|ring| ring.iter().map(strand).collect()).collect::<Option<_>>()?;
        Some(Self { border, periods, strands, crossed: HashMap::new() })
    }

    /// Rules out the paths that are part of no good boundary of this face.
    /// Returns the edges with fewer paths than before and how good it is.
    fn narrow(&mut self, allowed: &mut [Vec<bool>], firm: &[bool]) -> (Vec<usize>, Fit) {
        let loops: Vec<_> = (0..self.border.loops.len()).map(|ring| self.ways_round(ring, allowed)).collect();
        // A loop around a cylinder needs another that runs the opposite way.
        // Around a cone or a sphere there may be a tip instead.
        let tipped = matches!(self.border.surface, SolvedSurfaceGeometry::Cone(_) | SolvedSurfaceGeometry::Sphere(_));
        let alone = if tipped { Fit::Round } else { Fit::Bad };
        let mut decided = Vec::new();
        let mut worst = Fit::Good;
        for (ring, ways) in loops.iter().enumerate() {
            let Some(ways) = ways else { continue };
            let mut others = BTreeSet::from([[0, 0]]);
            for other in loops.iter().enumerate().filter(|(i, _)| *i != ring).map(|(_, l)| l) {
                let turns: BTreeSet<Turns> = match other {
                    Some(ways) => ways.iter().filter(|w| w.fit > Fit::Bad).map(|w| w.turns).collect(),
                    None => [-1, 0, 1].map(|t| [t, 0]).into(),
                };
                others = others.iter().flat_map(|a| turns.iter().map(|b| [a[0] + b[0], a[1] + b[1]])).collect();
            }
            // One loop of a flat face must lie around all others.
            let inside = loops.iter().enumerate().filter(|(other, _)| *other != ring).any(|(_, ways)| match ways {
                Some(ways) => ways.iter().any(|way| way.fit > Fit::Bad && way.holds.get(ring) == Some(&true)),
                None => true,
            });
            let fit = |way: &Way| {
                if !inside && way.holds.contains(&false) {
                    return Fit::Bad;
                }
                let level = others.contains(&[-way.turns[0], -way.turns[1]]);
                way.fit.min(if level { Fit::Good } else { alone })
            };
            let best = ways.iter().map(fit).max().unwrap_or(Fit::Bad);
            worst = worst.min(best);
            // With no good boundary at all, something else is wrong here.
            if best == Fit::Bad {
                continue;
            }
            for edge in ways.iter().flat_map(|w| w.picks.keys()).copied().collect::<BTreeSet<_>>() {
                let least = if firm[edge] { Fit::Spike } else { best };
                let fits: BTreeSet<usize> = ways.iter().filter(|w| fit(w) >= least).map(|w| w.picks[&edge]).collect();
                let mut fewer = false;
                for (path, allowed) in allowed[edge].iter_mut().enumerate() {
                    fewer |= *allowed && !fits.contains(&path);
                    *allowed &= fits.contains(&path);
                }
                if fewer {
                    decided.push(edge);
                }
            }
        }
        (decided, worst)
    }

    /// Every combination of paths around one loop; `None` if there are too
    /// many.
    fn ways_round(&mut self, ring: usize, allowed: &[Vec<bool>]) -> Option<Vec<Way>> {
        let places = &self.border.loops[ring];
        let options = |edge: usize| -> Vec<usize> { (0..allowed[edge].len()).filter(|p| allowed[edge][*p]).collect() };
        let open: BTreeSet<usize> = places.iter().map(|(edge, _)| *edge).filter(|e| options(*e).len() > 1).collect();
        let open: Vec<(usize, Vec<usize>)> = open.into_iter().map(|edge| (edge, options(edge))).collect();
        let fixed: Vec<usize> = places.iter().map(|(edge, _)| options(*edge).first().copied().unwrap_or(0)).collect();
        let total = open.iter().try_fold(1usize, |total, (_, options)| {
            total.checked_mul(options.len()).filter(|total| *total <= MAX_WAYS)
        })?;
        let mut ways = Vec::with_capacity(total);
        for code in 0..total {
            let mut rest = code;
            let mut picks = HashMap::new();
            for (edge, options) in &open {
                picks.insert(*edge, options[rest % options.len()]);
                rest /= options.len();
            }
            let path: Vec<usize> =
                places.iter().zip(&fixed).map(|((edge, _), fixed)| *picks.get(edge).unwrap_or(fixed)).collect();
            let (mut fit, turns, holds) = self.judge(ring, &path);
            if fit > Fit::Bad && self.crosses(ring, &path, allowed) {
                fit = Fit::Bad;
            }
            ways.push(Way { picks, fit, turns, holds });
        }
        Some(ways)
    }

    /// Lays the paths of a loop one after the other.
    fn judge(&self, ring: usize, path: &[usize]) -> (Fit, Turns, Vec<bool>) {
        let strands: Vec<&Strand> = self.strands[ring].iter().zip(path).map(|(s, p)| &s[*p]).collect();
        let count = strands.len();
        if count == 0 {
            return (Fit::Bad, [0, 0], Vec::new());
        }
        let Line { points, joints, turns } = lay(&strands, self.periods);
        let spread = |axis: usize| {
            let values = points.iter().map(|p| p[axis]);
            values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
        };
        let size = [spread(0), spread(1)];
        let wide = size[0].max(size[1]);
        if joints.iter().any(|(a, b)| (0..2).any(|axis| (a[axis] - b[axis]).abs() > GAP * wide)) {
            return (Fit::Bad, turns, Vec::new());
        }
        if turns == [0, 0] {
            if doubled_area(&points).abs() < 1e-5 * size[0] * size[1] {
                return (Fit::Bad, turns, Vec::new());
            }
        }
        let back = (0..count).any(|at| {
            match (strands[at].ways[1], strands[(at + 1) % count].ways[0]) {
                (Some(a), Some(b)) => count > 1 && dot(a, b) < BACK,
                _ => false,
            }
        });
        (if back { Fit::Spike } else { Fit::Good }, turns, self.holds(ring, &points))
    }

    /// Which loops lie within `points`, the line of the loop `ring`. Judged by
    /// the ends of their edges, which are the same for every path.
    fn holds(&self, ring: usize, points: &[Uv]) -> Vec<bool> {
        if self.periods != [None, None] || self.strands.len() < 2 {
            return Vec::new();
        }
        let within = |p: Uv| {
            let cuts = points.windows(2).filter(|w| {
                (w[0][1] > p[1]) != (w[1][1] > p[1])
                    && p[0] < w[0][0] + (p[1] - w[0][1]) * (w[1][0] - w[0][0]) / (w[1][1] - w[0][1])
            });
            cuts.count() % 2 == 1
        };
        let held = |(at, places): (usize, &Vec<Vec<Strand>>)| {
            at == ring || places.iter().filter(|paths| within(paths[0].uv[0])).count() * 2 > places.len()
        };
        self.strands.iter().enumerate().map(held).collect()
    }

    /// Whether the loop crosses itself or a decided part of another loop.
    fn crosses(&mut self, ring: usize, path: &[usize], allowed: &[Vec<bool>]) -> bool {
        for at in 0..path.len() {
            for other in at + 1..path.len() {
                // A face may have a seam, where one edge is used twice.
                let seam = self.border.loops[ring][at].0 == self.border.loops[ring][other].0;
                if !seam && self.crossed((ring, at, path[at]), (ring, other, path[other])) {
                    return true;
                }
            }
        }
        for other in (0..self.border.loops.len()).filter(|other| *other != ring) {
            for place in 0..self.border.loops[other].len() {
                let options = &allowed[self.border.loops[other][place].0];
                let mut left = (0..options.len()).filter(|p| options[*p]);
                let (Some(only), None) = (left.next(), left.next()) else { continue };
                if (0..path.len()).any(|at| self.crossed((ring, at, path[at]), (other, place, only))) {
                    return true;
                }
            }
        }
        false
    }

    fn crossed(&mut self, a: (usize, usize, usize), b: (usize, usize, usize)) -> bool {
        let strand = |(ring, place, path): (usize, usize, usize)| &self.strands[ring][place][path];
        let (first, second) = (strand(a), strand(b));
        // Most edges of a face are nowhere near each other.
        let slack = 1e-4 * (first.high[0] - first.low[0]).hypot(first.high[1] - first.low[1]);
        if (0..2).any(|axis| shifts(first, second, axis, self.periods[axis], slack).is_empty()) {
            return false;
        }
        let key = if a < b { [a, b] } else { [b, a] };
        if let Some(known) = self.crossed.get(&key) {
            return *known;
        }
        let crossed = crossing(first, second, self.periods);
        self.crossed.insert(key, crossed);
        crossed
    }
}

/// One choice of paths for the undecided edges of a loop.
struct Way {
    picks: HashMap<usize, usize>,
    fit: Fit,
    turns: Turns,
    /// Whether each loop of a flat face lies in this one. Empty if the face
    /// is not flat or has no other loop.
    holds: Vec<bool>,
}

impl Strand {
    fn new(surface: &SolvedSurfaceGeometry, periods: [Option<f64>; 2], path: &[V3], reversed: bool) -> Option<Self> {
        let mut seed = None;
        let mut uv: Vec<Uv> = Vec::with_capacity(path.len());
        let mut tips = [false; 2];
        for (at, point) in path.iter().enumerate() {
            let point = (*point).into();
            let found = match surface {
                SolvedSurfaceGeometry::Nurbs(nurbs) => Some(
                    nurbs_surface_parameter_near_point(EvaluationAdmission::Standard, nurbs, point, seed).ok()??.get(),
                ),
                analytic => analytic_surface_parameters_solved(analytic, point).map(|uv| uv.get()),
            };
            seed = found;
            let mut place = found.map_or([f64::NAN; 2], |uv| [uv.u, uv.v]);
            let tip = match surface {
                SolvedSurfaceGeometry::Sphere(_) => place[1].abs() > FRAC_PI_2 - 1e-4,
                SolvedSurfaceGeometry::Cone(cone) => {
                    let from = sub(point.into(), cone.origin().get().into());
                    let slope = cone.half_angle().get().tan();
                    place[1] = dot(from, (*cone.frame().axis().as_raw()).into());
                    let radius = cone.radius().get();
                    (radius + place[1] * slope).abs() < 1e-4 * (1.0 + radius)
                }
                _ => false,
            };
            if tip {
                // Only an end can be given the angle of its neighbour.
                if at == 0 {
                    tips[0] = true;
                } else if at + 1 == path.len() {
                    tips[1] = true;
                } else {
                    return None;
                }
                place[0] = f64::NAN;
            } else if !(place[0].is_finite() && place[1].is_finite()) {
                return None;
            }
            if let Some(last) = uv.last().filter(|last| last[0].is_finite()) {
                for axis in 0..2 {
                    if let Some(period) = periods[axis].filter(|_| place[axis].is_finite()) {
                        place[axis] -= ((place[axis] - last[axis]) / period).round() * period;
                    }
                }
            }
            uv.push(place);
        }
        let count = uv.len();
        if count < 2 {
            return None;
        }
        if tips[0] {
            uv[0][0] = uv[1][0];
        }
        if tips[1] {
            uv[count - 1][0] = uv[count - 2][0];
        }
        if !uv.iter().all(|uv| uv[0].is_finite()) {
            return None;
        }
        let mut ways = [unit(sub(path[1], path[0])), unit(sub(path[count - 1], path[count - 2]))];
        if reversed {
            uv.reverse();
            tips.reverse();
            ways = [ways[1], ways[0]].map(|way| way.map(|w| w.map(|v| -v)));
        }
        let (mut low, mut high) = (uv[0], uv[0]);
        for uv in &uv {
            for axis in 0..2 {
                low[axis] = low[axis].min(uv[axis]);
                high[axis] = high[axis].max(uv[axis]);
            }
        }
        Some(Self { uv, low, high, ways, tips })
    }
}

/// A loop in one piece.
struct Line {
    points: Vec<Uv>,
    /// The places where one edge ends and the next begins.
    joints: Vec<(Uv, Uv)>,
    /// How often it goes around the surface.
    turns: Turns,
}

/// Lays the paths of a loop one after the other. `strands` is not empty.
fn lay(strands: &[&Strand], periods: [Option<f64>; 2]) -> Line {
    let count = strands.len();
    // A tip is passed at the end, where the way round it does not matter.
    let first = (0..count).find(|at| strands[*at].tips[0]).unwrap_or(0);
    let tip = strands[first].tips[0];
    let mut points: Vec<Uv> = Vec::new();
    let mut joints = Vec::new();
    for step in 0..count {
        let strand = strands[(first + step) % count];
        let mut shift = [0.0; 2];
        if let Some(last) = points.last() {
            for axis in 0..2 {
                if let Some(period) = periods[axis] {
                    shift[axis] = ((last[axis] - strand.uv[0][axis]) / period).round() * period;
                }
            }
            // The angle may jump where the loop passes another tip.
            let last = if strand.tips[0] { [strand.uv[0][0] + shift[0], last[1]] } else { *last };
            joints.push((last, [strand.uv[0][0] + shift[0], strand.uv[0][1] + shift[1]]));
        }
        points.extend(strand.uv.iter().map(|uv| [uv[0] + shift[0], uv[1] + shift[1]]));
    }
    let (start, end) = (points[0], points[points.len() - 1]);
    let mut turns = [0, 0];
    let mut close = start;
    if !tip {
        for axis in 0..2 {
            if let Some(period) = periods[axis] {
                let whole = ((end[axis] - start[axis]) / period).round();
                turns[axis] = whole as i32;
                close[axis] += whole * period;
            }
        }
        joints.push((end, close));
    }
    points.push(close);
    Line { points, joints, turns }
}

/// Twice the area within a closed line, negative if it runs clockwise.
fn doubled_area(points: &[Uv]) -> f64 {
    points.windows(2).map(|w| (w[0][0] - w[1][0]) * (w[0][1] + w[1][1])).sum()
}

fn periods(surface: &SolvedSurfaceGeometry) -> [Option<f64>; 2] {
    match surface {
        SolvedSurfaceGeometry::Cylinder(_) | SolvedSurfaceGeometry::Cone(_) | SolvedSurfaceGeometry::Sphere(_) => {
            [Some(TAU), None]
        }
        SolvedSurfaceGeometry::Torus(_) => [Some(TAU), Some(TAU)],
        _ => [None, None],
    }
}

/// Whether the face lies to the left of its loops, as seen with the angle or
/// `u` to the right and the height or `v` upwards. Each loop is given by its
/// edges and whether it runs against them. `None` where that does not follow
/// from the loops.
pub fn lies_left(surface: &SolvedSurfaceGeometry, loops: &[Vec<(Vec<V3>, bool)>]) -> Option<bool> {
    let periods = periods(surface);
    let lines = loops
        .iter()
        .map(|ring| {
            let strands = ring
                .iter()
                .map(|(path, reversed)| Strand::new(surface, periods, path, *reversed))
                .collect::<Option<Vec<_>>>()?;
            (!strands.is_empty()).then(|| lay(&strands.iter().collect::<Vec<_>>(), periods))
        })
        .collect::<Option<Vec<_>>>()?;
    if lines.iter().all(|line| line.turns == [0, 0]) {
        let widest = lines.iter().map(|line| doubled_area(&line.points)).max_by(|a, b| a.abs().total_cmp(&b.abs()))?;
        return Some(widest > 0.0);
    }
    if !matches!(surface, SolvedSurfaceGeometry::Cylinder(_) | SolvedSurfaceGeometry::Cone(_)) {
        return None;
    }
    let height = |line: &Line| line.points.iter().map(|p| p[1]).sum::<f64>() / line.points.len() as f64;
    let mut around: Vec<(f64, bool)> =
        lines.iter().filter(|line| line.turns[0] != 0).map(|line| (height(line), line.turns[0] > 0)).collect();
    around.sort_by(|a, b| a.0.total_cmp(&b.0));
    match (&around[..], surface) {
        ([lower, _], _) => Some(lower.1),
        // The face goes to the tip.
        ([(height, rises)], SolvedSurfaceGeometry::Cone(cone)) => {
            let tip = -cone.radius().get() / cone.half_angle().get().tan();
            Some(*rises == (tip > *height))
        }
        _ => None,
    }
}

/// Whether two straight pieces lie on one line and cover part of each other.
fn overlap(a: [Uv; 2], b: [Uv; 2]) -> bool {
    let way = [a[1][0] - a[0][0], a[1][1] - a[0][1]];
    let length = way[0].hypot(way[1]);
    let square = length * length;
    let shorter = length.min((b[1][0] - b[0][0]).hypot(b[1][1] - b[0][1]));
    let off = |p: Uv| (way[0] * (p[1] - a[0][1]) - way[1] * (p[0] - a[0][0])).abs() > 1e-4 * shorter * length;
    if shorter == 0.0 || off(b[0]) || off(b[1]) {
        return false;
    }
    let place = |p: Uv| (way[0] * (p[0] - a[0][0]) + way[1] * (p[1] - a[0][1])) / square;
    let (from, to) = (place(b[0]).min(place(b[1])), place(b[0]).max(place(b[1])));
    to.min(1.0) - from.max(0.0) > 0.01 * (to - from).min(1.0)
}

/// The whole periods by which `b` can be moved along one axis so that it
/// comes to lie beside `a`.
fn shifts(a: &Strand, b: &Strand, axis: usize, period: Option<f64>, slack: f64) -> std::ops::RangeInclusive<i32> {
    let (least, most) = (a.low[axis] - b.high[axis] - slack, a.high[axis] - b.low[axis] + slack);
    match period {
        Some(period) => (least / period).ceil() as i32..=(most / period).floor() as i32,
        None if least <= 0.0 && most >= 0.0 => 0..=0,
        None => 1..=0,
    }
}

/// Whether two lines clearly cross or cover each other, also whole turns
/// further round.
fn crossing(a: &Strand, b: &Strand, periods: [Option<f64>; 2]) -> bool {
    let area = |a: Uv, b: Uv, c: Uv| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let length = |a: Uv, b: Uv| (b[0] - a[0]).hypot(b[1] - a[1]);
    // Flat boxes side by side may still lie on one line.
    let slack = 1e-4 * length(a.low, a.high);
    let apart = |a: [Uv; 2], b: [Uv; 2]| {
        (0..2).any(|axis| {
            a[0][axis].max(a[1][axis]) + slack < b[0][axis].min(b[1][axis])
                || b[0][axis].max(b[1][axis]) + slack < a[0][axis].min(a[1][axis])
        })
    };
    let across = shifts(a, b, 1, periods[1], slack);
    for du in shifts(a, b, 0, periods[0], slack) {
        for dv in across.clone() {
            let shift = [du, dv].map(f64::from);
            let moved = |p: Uv| [0, 1].map(|axis| p[axis] + shift[axis] * periods[axis].unwrap_or(0.0));
            for a in a.uv.windows(2) {
                let a = [a[0], a[1]];
                for b in b.uv.windows(2) {
                    let b = [moved(b[0]), moved(b[1])];
                    if apart(a, b) {
                        continue;
                    }
                    // Neighbours touch at their ends; only more than that counts.
                    let least = 1e-3 * length(a[0], a[1]) * length(b[0], b[1]);
                    let opposite = |x: f64, y: f64| (x > least && y < -least) || (x < -least && y > least);
                    let cross = opposite(area(a[0], a[1], b[0]), area(a[0], a[1], b[1]))
                        && opposite(area(b[0], b[1], a[0]), area(b[0], b[1], a[1]));
                    if cross || overlap(a, b) {
                        return true;
                    }
                }
            }
        }
    }
    false
}
