//! Rebuilds the polygons of a mesh from the symbols JT stores for them.
//!
//! The mesh grows polygon by polygon around a point that is not yet closed.
//! The file only tells how many corners each new polygon has and how many
//! polygons meet in each new point; nearly everything else follows from that.
//! JT describes it on the dual mesh: its vertices are polygons here, and its
//! faces are points.

use std::cmp::Ordering;

use crate::bytes::{Fault, Result};

const BAD_MESH: Fault = "the triangles of a shape are damaged";
/// How many of the latest open points compete to be the next one.
const WINDOW: usize = 16;
const NONE: u32 = u32::MAX;
/// Points with more polygons keep their attribute masks elsewhere.
const LONG_MASK: usize = 64;

/// The symbols of a mesh as they are in the file.
#[derive(Default)]
pub struct Symbols {
    /// Polygons per point, by context.
    pub degrees: [Vec<i32>; 8],
    /// Corners per polygon.
    pub valences: Vec<i32>,
    /// Where around a point the attribute (the normal) changes, by context.
    pub masks: [Vec<i32>; 7],
    pub long_masks: Vec<u64>,
    /// Masks of more than 64 bits, in 32-bit words.
    pub huge_masks: Vec<i32>,
    /// For a corner that closes onto a point met before: which and where.
    pub split_points: Vec<i32>,
    pub split_positions: Vec<i32>,
}

/// Polygons as lists of points and attributes.
pub struct Polygons {
    /// First corner of each polygon, and the end of the last.
    pub starts: Vec<u32>,
    pub points: Vec<u32>,
    /// One per corner; only meaningful when there are attributes.
    pub attributes: Vec<u32>,
    pub point_count: usize,
    pub attribute_count: usize,
    /// The point each attribute belongs to.
    pub attribute_points: Vec<u32>,
}

struct Symbol<'a>(std::slice::Iter<'a, i32>);

impl Symbol<'_> {
    #[inline]
    fn next(&mut self) -> Result<usize> {
        let value = self.0.next().ok_or(BAD_MESH)?;
        usize::try_from(*value).map_err(|_| BAD_MESH)
    }
}

struct Point {
    start: u32,
    size: u32,
    /// Polygons around it that are not known yet.
    open: u32,
    /// Bit by bit whether the attribute changes; or for a huge mask its place.
    mask: u64,
    attributes: u32,
    attribute_count: u32,
}

struct Builder<'a> {
    symbols: &'a Symbols,
    degrees: [Symbol<'a>; 8],
    valences: Symbol<'a>,
    masks: [Symbol<'a>; 7],
    long_masks: std::slice::Iter<'a, u64>,
    huge_masks_used: usize,
    split_points: Symbol<'a>,
    split_positions: Symbol<'a>,

    polygon_starts: Vec<u32>,
    /// Per corner its point, and its place around that point.
    corners: Vec<(u32, u32)>,
    points: Vec<Point>,
    /// Per place around a point the polygon there, and the corner.
    places: Vec<(u32, u32)>,
    /// Points that may still be open, the latest at the end.
    active: Vec<u32>,
    attribute_count: u32,
}

/// The neighbour of `i` in a ring.
#[inline]
fn step(i: u32, size: u32, forward: bool) -> u32 {
    match (forward, i) {
        (true, _) if i + 1 == size => 0,
        (true, _) => i + 1,
        (false, 0) => size - 1,
        (false, _) => i - 1,
    }
}

fn symbol(list: &Vec<i32>) -> Symbol<'_> {
    Symbol(list.iter())
}

pub fn polygons(symbols: &Symbols) -> Result<Polygons> {
    // Every corner meets exactly one place around a point.
    let sum = |list: &[i32]| list.iter().map(|v| i64::from(*v)).sum::<i64>();
    let corners = sum(&symbols.valences);
    let entries = symbols.valences.len() + symbols.degrees.iter().map(Vec::len).sum::<usize>();
    if corners != symbols.degrees.iter().map(|d| sum(d)).sum::<i64>() || !(0..(1 << 22) + 16 * entries as i64).contains(&corners) {
        return Err(BAD_MESH);
    }
    let mut builder = Builder {
        symbols,
        degrees: symbols.degrees.each_ref().map(symbol),
        valences: symbol(&symbols.valences),
        masks: symbols.masks.each_ref().map(symbol),
        long_masks: symbols.long_masks.iter(),
        huge_masks_used: 0,
        split_points: symbol(&symbols.split_points),
        split_positions: symbol(&symbols.split_positions),
        polygon_starts: Vec::with_capacity(symbols.valences.len() + 1),
        corners: Vec::with_capacity(corners as usize),
        points: Vec::with_capacity(entries - symbols.valences.len()),
        places: Vec::with_capacity(corners as usize),
        active: Vec::new(),
        attribute_count: 0,
    };
    builder.polygon_starts.push(0);
    builder.run()?;
    builder.finish()
}

impl Builder<'_> {
    fn run(&mut self) -> Result<()> {
        while !self.valences.0.as_slice().is_empty() {
            let first = self.new_polygon()?;
            self.complete(first)?;
            while let Some(point) = self.next_open_point() {
                let Point { start, size, .. } = self.points[point as usize];
                for place in 0..size {
                    if self.places[(start + place) as usize].0 == NONE {
                        let polygon = self.new_polygon()?;
                        self.attach(polygon, 0, point, place)?;
                        self.complete(polygon)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn new_polygon(&mut self) -> Result<u32> {
        let size = self.valences.next()?;
        if size == 0 || self.corners.len() + size > self.corners.capacity() {
            return Err(BAD_MESH);
        }
        self.corners.resize(self.corners.len() + size, (NONE, 0));
        self.polygon_starts.push(self.corners.len() as u32);
        Ok(self.polygon_starts.len() as u32 - 2)
    }

    #[inline]
    fn polygon(&self, polygon: u32) -> (u32, u32) {
        let start = self.polygon_starts[polygon as usize];
        (start, self.polygon_starts[polygon as usize + 1] - start)
    }

    /// Finds the point of every corner that has none yet.
    fn complete(&mut self, polygon: u32) -> Result<()> {
        let (start, size) = self.polygon(polygon);
        for corner in 0..size {
            if self.corners[(start + corner) as usize].0 == NONE {
                self.new_point(polygon, corner)?;
            }
        }
        Ok(())
    }

    fn new_point(&mut self, polygon: u32, corner: u32) -> Result<()> {
        let size = self.degrees[self.degree_context(polygon)].next()?;
        if size == 0 {
            // Back to a point that is still open.
            let offset = self.split_points.next()?;
            let place = self.split_positions.next()? as u32;
            let point = *self.active.len().checked_sub(offset).and_then(|i| self.active.get(i)).ok_or(BAD_MESH)?;
            return if place < self.points[point as usize].size { self.link(polygon, corner, point, place) } else { Err(BAD_MESH) };
        }
        let start = self.places.len();
        if start + size > self.places.capacity() {
            return Err(BAD_MESH);
        }
        self.places.resize(start + size, (NONE, 0));
        let (mask, changes) = self.mask(size)?;
        let point = self.points.len() as u32;
        self.points.push(Point {
            start: start as u32,
            size: size as u32,
            open: size as u32,
            mask,
            attributes: self.attribute_count,
            attribute_count: changes,
        });
        self.attribute_count += changes;
        self.active.push(point);
        self.link(polygon, corner, point, 0)
    }

    /// The degrees of the points around the polygon so far predict the next.
    fn degree_context(&self, polygon: u32) -> usize {
        let (start, size) = self.polygon(polygon);
        if !(3..=4).contains(&size) {
            return if size == 5 { 6 } else { 7 };
        }
        let (mut known, mut total) = (0, 0);
        for (point, _) in &self.corners[start as usize..(start + size) as usize] {
            if *point != NONE {
                known += 1;
                total += self.points[*point as usize].size;
            }
        }
        let (usual, first) = if size == 3 { (6, 0) } else { (4, 3) };
        first + match total.cmp(&(known * usual)) {
            Ordering::Less => 0,
            Ordering::Equal => 1,
            Ordering::Greater => 2,
        }
    }

    fn mask(&mut self, size: usize) -> Result<(u64, u32)> {
        if size > LONG_MASK {
            let place = self.huge_masks_used;
            self.huge_masks_used += size.div_ceil(32);
            let words = self.symbols.huge_masks.get(place..self.huge_masks_used).ok_or(BAD_MESH)?;
            return Ok((place as u64, words.iter().map(|w| w.count_ones()).sum()));
        }
        let mask = match size.saturating_sub(2) {
            context @ 0..=6 => u64::from(*self.masks[context].0.next().ok_or(BAD_MESH)? as u32),
            _ => *self.long_masks.next().ok_or(BAD_MESH)?,
        };
        Ok((mask, mask.count_ones()))
    }

    fn link(&mut self, polygon: u32, corner: u32, point: u32, place: u32) -> Result<()> {
        let at = self.polygon_starts[polygon as usize] + corner;
        let entry = &mut self.points[point as usize];
        let there = (entry.start + place) as usize;
        if self.corners[at as usize].0 != NONE || self.places[there].0 != NONE {
            return Err(BAD_MESH);
        }
        entry.open -= 1;
        self.corners[at as usize] = (point, place);
        self.places[there] = (polygon, corner);
        Ok(())
    }

    /// Puts a polygon at a place around a point, and glues it to the polygons
    /// it then shares an edge with, going around both ways.
    fn attach(&mut self, polygon: u32, corner: u32, point: u32, place: u32) -> Result<()> {
        self.link(polygon, corner, point, place)?;
        let (start, size) = self.polygon(polygon);
        for forward in [true, false] {
            let (mut corner, mut point, mut place) = (corner, point, place);
            loop {
                corner = step(corner, size, forward);
                if self.corners[(start + corner) as usize].0 != NONE {
                    break;
                }
                let around = &self.points[point as usize];
                let beside = step(place, around.size, !forward);
                let (neighbour, its_corner) = self.places[(around.start + beside) as usize];
                if neighbour == NONE {
                    break;
                }
                let (its_start, its_size) = self.polygon(neighbour);
                let (next, its_place) = self.corners[(its_start + step(its_corner, its_size, !forward)) as usize];
                if next == NONE {
                    break;
                }
                let around = &self.points[next as usize];
                let free = step(its_place, around.size, !forward);
                if self.places[(around.start + free) as usize].0 != NONE {
                    break;
                }
                self.link(polygon, corner, next, free)?;
                (point, place) = (next, free);
            }
        }
        Ok(())
    }

    /// Of the latest open points the one that is closest to being closed.
    fn next_open_point(&mut self) -> Option<u32> {
        while self.active.last().is_some_and(|p| self.points[*p as usize].open == 0) {
            self.active.pop();
        }
        let mut best = None;
        let mut fewest = u32::MAX;
        let mut i = self.active.len();
        while i > self.active.len().saturating_sub(WINDOW) {
            i -= 1;
            let point = self.active[i];
            match self.points[point as usize].open {
                0 => drop(self.active.remove(i)),
                open if open < fewest => (fewest, best) = (open, Some(point)),
                _ => {}
            }
        }
        best
    }

    fn finish(self) -> Result<Polygons> {
        let unused = self.degrees.iter().chain(&self.masks).any(|s| !s.0.as_slice().is_empty());
        if unused || self.corners.iter().any(|c| c.0 == NONE) {
            return Err(BAD_MESH);
        }
        let mut attribute_points = Vec::with_capacity(self.attribute_count as usize);
        for (index, point) in self.points.iter().enumerate() {
            attribute_points.resize(attribute_points.len() + point.attribute_count as usize, index as u32);
        }
        let attributes = self.corners.iter().map(|(point, place)| self.attribute(&self.points[*point as usize], *place)).collect();
        Ok(Polygons {
            starts: self.polygon_starts,
            points: self.corners.iter().map(|c| c.0).collect(),
            attributes,
            point_count: self.points.len(),
            attribute_count: self.attribute_count as usize,
            attribute_points,
        })
    }

    /// The attribute in use at a place around a point: the last one that
    /// started, where the ring has no beginning.
    #[inline]
    fn attribute(&self, point: &Point, place: u32) -> u32 {
        let started = if point.size as usize > LONG_MASK {
            let words = &self.symbols.huge_masks[point.mask as usize..];
            let (full, rest) = (place as usize / 32, place % 32);
            let before: u32 = words[..full].iter().map(|w| w.count_ones()).sum();
            before + (words[full] as u32 & (u32::MAX >> (31 - rest))).count_ones()
        } else {
            (point.mask & (u64::MAX >> (63 - place))).count_ones()
        };
        match (started, point.attribute_count) {
            (_, 0) => NONE,
            (0, count) => point.attributes + count - 1,
            _ => point.attributes + started - 1,
        }
    }
}
