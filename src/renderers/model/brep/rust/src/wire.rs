//! Shapes as plain bytes, so that several workers can mesh the bodies of one
//! file: each gets those it has to do, and nothing else of the file.

use std::collections::HashMap;
use std::rc::Rc;

use crate::curve::Curve;
use crate::math::Frame;
use crate::nurbs::{NurbsCurve, NurbsSurface};
use crate::shape::{Coedge, Edge, Shape, Trace, NONE};
use crate::surface::Surface;

/// A value as bytes. Both sides are the same engine, so that the form needs no
/// version; `get` gives `None` at the end of the data.
pub trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(data: &mut &[u8]) -> Option<Self>;
}

macro_rules! number {
    ($($kind:ty),*) => {$(
        impl Wire for $kind {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn get(data: &mut &[u8]) -> Option<Self> {
                let (value, rest) = data.split_first_chunk()?;
                *data = rest;
                Some(Self::from_le_bytes(*value))
            }
        }
    )*};
}
number!(u8, u32, f64);

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        u8::from(*self).put(out);
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        Some(u8::get(data)? != 0)
    }
}

impl<T: Wire, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        self.iter().for_each(|value| value.put(out));
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        let mut missing = false;
        let values = [(); N].map(|()| {
            let value = T::get(data);
            missing |= value.is_none();
            value
        });
        (!missing).then(|| values.map(|value| value.expect("checked above")))
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        self.iter().for_each(|value| value.put(out));
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        let count = u32::get(data)? as usize;
        // Every value has at least one byte.
        let mut values = Self::with_capacity(count.min(data.len()));
        for _ in 0..count {
            values.push(T::get(data)?);
        }
        Some(values)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(value) = self {
            value.put(out);
        }
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(data)? { Some(T::get(data)?) } else { None })
    }
}

impl<T: Wire> Wire for Box<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        T::get(data).map(Self::new)
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(data: &mut &[u8]) -> Option<Self> {
        Some((A::get(data)?, B::get(data)?))
    }
}

/// The fields of a struct, one after the other.
macro_rules! fields {
    ($kind:ident { $($field:ident),* }) => {
        impl $crate::wire::Wire for $kind {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn get(data: &mut &[u8]) -> Option<Self> {
                Some(Self { $($field: $crate::wire::Wire::get(data)?),* })
            }
        }
    };
}
pub(crate) use fields;

fields!(Frame { origin, x, y, z });
fields!(Edge { curve, ends, reversed, range });
fields!(Coedge { edge, reversed, trace });
fields!(Trace { curve, range });

impl Wire for Curve {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Self::Line { origin, direction } => (0u8, (*origin, *direction)).put(out),
            Self::Ellipse { frame, a, b } => {
                1u8.put(out);
                frame.put(out);
                [*a, *b].put(out);
            }
            Self::Parabola { frame, focal } => {
                2u8.put(out);
                frame.put(out);
                focal.put(out);
            }
            Self::Hyperbola { frame, a, b } => {
                3u8.put(out);
                frame.put(out);
                [*a, *b].put(out);
            }
            Self::Nurbs(curve) => {
                4u8.put(out);
                curve.put(out);
            }
            Self::Polyline(points) => {
                5u8.put(out);
                points.put(out);
            }
            Self::Composite(parts) => {
                6u8.put(out);
                parts.put(out);
            }
            Self::Offset { basis, distance, normal } => {
                7u8.put(out);
                basis.put(out);
                (*distance, *normal).put(out);
            }
            Self::OnSurface { surface, curve } => {
                8u8.put(out);
                surface.as_ref().put(out);
                curve.put(out);
            }
            // Kept out by `Shape::can_split`.
            Self::Custom(_) => u8::MAX.put(out),
        }
    }

    fn get(data: &mut &[u8]) -> Option<Self> {
        Some(match u8::get(data)? {
            0 => Self::Line { origin: Wire::get(data)?, direction: Wire::get(data)? },
            1 => Self::Ellipse { frame: Wire::get(data)?, a: Wire::get(data)?, b: Wire::get(data)? },
            2 => Self::Parabola { frame: Wire::get(data)?, focal: Wire::get(data)? },
            3 => Self::Hyperbola { frame: Wire::get(data)?, a: Wire::get(data)?, b: Wire::get(data)? },
            4 => Self::Nurbs(NurbsCurve::get(data)?),
            5 => Self::Polyline(Wire::get(data)?),
            6 => Self::Composite(Wire::get(data)?),
            7 => Self::Offset { basis: Wire::get(data)?, distance: Wire::get(data)?, normal: Wire::get(data)? },
            8 => Self::OnSurface { surface: Rc::new(Wire::get(data)?), curve: Wire::get(data)? },
            _ => return None,
        })
    }
}

impl Wire for Surface {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Self::Plane(frame) => {
                0u8.put(out);
                frame.put(out);
            }
            Self::Cylinder { frame, radius } => {
                1u8.put(out);
                frame.put(out);
                radius.put(out);
            }
            Self::Cone { frame, radius, slope } => {
                2u8.put(out);
                frame.put(out);
                [*radius, *slope].put(out);
            }
            Self::Sphere { frame, radius } => {
                3u8.put(out);
                frame.put(out);
                radius.put(out);
            }
            Self::Torus { frame, major, minor } => {
                4u8.put(out);
                frame.put(out);
                [*major, *minor].put(out);
            }
            Self::Nurbs(surface) => {
                5u8.put(out);
                surface.put(out);
            }
            Self::Extrusion { curve, direction } => {
                6u8.put(out);
                curve.put(out);
                direction.put(out);
            }
            Self::Revolution { curve, origin, axis } => {
                7u8.put(out);
                curve.put(out);
                [*origin, *axis].put(out);
            }
            Self::Ruled(curves) => {
                8u8.put(out);
                curves.put(out);
            }
            Self::Offset { basis, distance } => {
                9u8.put(out);
                basis.put(out);
                distance.put(out);
            }
            Self::Trimmed { basis, range } => {
                10u8.put(out);
                basis.put(out);
                range.put(out);
            }
            // Kept out by `Shape::can_split`.
            Self::Custom(_) => u8::MAX.put(out),
        }
    }

    fn get(data: &mut &[u8]) -> Option<Self> {
        Some(match u8::get(data)? {
            0 => Self::Plane(Wire::get(data)?),
            1 => Self::Cylinder { frame: Wire::get(data)?, radius: Wire::get(data)? },
            2 => Self::Cone { frame: Wire::get(data)?, radius: Wire::get(data)?, slope: Wire::get(data)? },
            3 => Self::Sphere { frame: Wire::get(data)?, radius: Wire::get(data)? },
            4 => Self::Torus { frame: Wire::get(data)?, major: Wire::get(data)?, minor: Wire::get(data)? },
            5 => Self::Nurbs(NurbsSurface::get(data)?),
            6 => Self::Extrusion { curve: Wire::get(data)?, direction: Wire::get(data)? },
            7 => Self::Revolution { curve: Wire::get(data)?, origin: Wire::get(data)?, axis: Wire::get(data)? },
            8 => Self::Ruled(Wire::get(data)?),
            9 => Self::Offset { basis: Wire::get(data)?, distance: Wire::get(data)? },
            10 => Self::Trimmed { basis: Wire::get(data)?, range: Wire::get(data)? },
            _ => return None,
        })
    }
}

fn is_plain(curve: &Curve) -> bool {
    match curve {
        Curve::Custom(_) => false,
        Curve::Composite(parts) => parts.iter().all(|(curve, _)| is_plain(curve)),
        Curve::Offset { basis, .. } => is_plain(basis),
        Curve::OnSurface { surface, curve } => is_plain_surface(surface) && is_plain(curve),
        _ => true,
    }
}

fn is_plain_surface(surface: &Surface) -> bool {
    match surface {
        Surface::Custom(_) => false,
        Surface::Extrusion { curve, .. } | Surface::Revolution { curve, .. } => is_plain(curve),
        Surface::Ruled(curves) => curves.iter().all(is_plain),
        Surface::Offset { basis, .. } | Surface::Trimmed { basis, .. } => is_plain_surface(basis),
        _ => true,
    }
}

/// Records as bytes, with new numbers in the order in which they were asked for.
#[derive(Default)]
struct Rows {
    numbers: HashMap<u32, u32>,
    count: u32,
    bytes: Vec<u8>,
}

impl Rows {
    /// The new number of a record, which `put` writes when it is asked for
    /// first. [`NONE`] if there is no such record.
    fn number<T>(&mut self, old: u32, records: &[T], put: impl FnOnce(&T, &mut Vec<u8>)) -> u32 {
        let Some(record) = records.get(old as usize) else { return NONE };
        *self.numbers.entry(old).or_insert_with(|| {
            put(record, &mut self.bytes);
            self.count += 1;
            self.count - 1
        })
    }

    fn put(&self, out: &mut Vec<u8>) {
        self.count.put(out);
        out.extend_from_slice(&self.bytes);
    }
}

impl Shape {
    /// Whether [`Shape::write`] can write it: not with curves and surfaces that
    /// a format has of its own.
    pub fn can_split(&self) -> bool {
        self.surfaces.iter().all(|s| is_plain_surface(s))
            && self.curves.iter().all(is_plain)
            && self.traces.iter().all(|t| is_plain(&t.curve))
    }

    /// Writes some bodies with all they are made of, for [`Shape::read`]. There
    /// they have the numbers 0, 1 and so on.
    pub fn write(&self, bodies: &[u32], out: &mut Vec<u8>) {
        let (mut vertices, mut curves, mut surfaces) = (Rows::default(), Rows::default(), Rows::default());
        let (mut edges, mut traces) = (Rows::default(), Rows::default());
        let mut edge = |old: u32| {
            let Some(edge) = self.edges.get(old as usize) else { return NONE };
            if let Some(new) = edges.numbers.get(&old) {
                return *new;
            }
            let curve = curves.number(edge.curve, &self.curves, Wire::put);
            let ends = edge.ends.map(|end| vertices.number(end, &self.vertices, Wire::put));
            edges.number(old, &self.edges, |edge, out| Edge { curve, ends, ..*edge }.put(out))
        };
        let mut rest = Vec::new();
        for body in bodies {
            let faces = self.faces_of(*body);
            (faces.len() as u32).put(&mut rest);
            for number in faces {
                let face = &self.faces[number as usize];
                surfaces.number(face.surface, &self.surfaces, |surface, out| (**surface).put(out)).put(&mut rest);
                face.reversed.put(&mut rest);
                face.color.put(&mut rest);
                (self.loops_of(number).count() as u32).put(&mut rest);
                for one in self.loops_of(number) {
                    (one.len() as u32).put(&mut rest);
                    for coedge in one {
                        let trace = traces.number(coedge.trace, &self.traces, Wire::put);
                        Coedge { edge: edge(coedge.edge), trace, ..*coedge }.put(&mut rest);
                    }
                }
            }
            let wires = self.wires_of(*body);
            (wires.len() as u32).put(&mut rest);
            wires.iter().for_each(|wire| edge(*wire).put(&mut rest));
        }
        for rows in [&vertices, &curves, &surfaces, &edges, &traces] {
            rows.put(out);
        }
        (bodies.len() as u32).put(out);
        out.append(&mut rest);
    }

    pub fn read(data: &mut &[u8]) -> Option<Self> {
        let mut shape = Self::default();
        shape.vertices = Wire::get(data)?;
        shape.curves = Wire::get(data)?;
        shape.surfaces = Vec::<Surface>::get(data)?.into_iter().map(Rc::new).collect();
        shape.edges = Wire::get(data)?;
        shape.traces = Wire::get(data)?;
        for _ in 0..u32::get(data)? {
            shape.body();
            for _ in 0..u32::get(data)? {
                shape.face(Wire::get(data)?, Wire::get(data)?, Wire::get(data)?);
                for _ in 0..u32::get(data)? {
                    shape.add_loop(Vec::get(data)?);
                }
            }
            for _ in 0..u32::get(data)? {
                shape.wire(Wire::get(data)?);
            }
        }
        Some(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{limits, Mesher};

    /// Two discs of different size, the first with a wire.
    fn discs() -> Shape {
        let mut shape = Shape::default();
        for radius in [5.0, 2.0] {
            let start = shape.vertex([radius, 0.0, 0.0]);
            let circle = shape.curve(Curve::Ellipse { frame: Frame::WORLD, a: radius, b: radius });
            let rim = shape.edge(Edge { curve: circle, ends: [start, start], reversed: false, range: None });
            let plane = shape.surface(Surface::Plane(Frame::WORLD));
            shape.body();
            shape.face(plane, false, [radius as u8; 4]);
            shape.add_loop([Coedge::new(rim, false)]);
            if radius > 4.0 {
                let end = shape.vertex([0.0; 3]);
                let wire = shape.edge(Edge { curve: NONE, ends: [start, end], reversed: false, range: None });
                shape.wire(wire);
            }
        }
        shape
    }

    #[test]
    fn a_body_looks_the_same_after_the_way() {
        let shape = discs();
        assert!(shape.can_split());
        for bodies in [vec![0, 1], vec![1], vec![0]] {
            let mut bytes = Vec::new();
            shape.write(&bodies, &mut bytes);
            let mut data = &bytes[..];
            let copy = Shape::read(&mut data).unwrap();
            assert!(data.is_empty());
            assert_eq!(copy.body_count(), bodies.len());
            for (new, old) in bodies.iter().enumerate() {
                let limits = limits(10.0, 10.0);
                let (a, b) = (Mesher::new(&shape).body(*old, limits), Mesher::new(&copy).body(new as u32, limits));
                assert!(a.triangles.len() > 10);
                assert_eq!((a.positions, a.normals, a.colors), (b.positions, b.normals, b.colors));
                assert_eq!((a.triangles, a.edges), (b.triangles, b.edges));
            }
        }
    }

    #[test]
    fn cut_data_gives_nothing() {
        let mut bytes = Vec::new();
        discs().write(&[0, 1], &mut bytes);
        for end in 0..bytes.len() {
            assert!(Shape::read(&mut &bytes[..end]).is_none(), "{end}");
        }
    }

    #[test]
    fn every_kind_comes_back() {
        let line = || Curve::Line { origin: [1.0, 2.0, 3.0], direction: [0.0, 0.0, 1.0] };
        let frame = Frame::WORLD;
        let spline = NurbsCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![[0.0; 3], [1.0; 3]], None).unwrap();
        let curves = vec![
            line(),
            Curve::Ellipse { frame, a: 1.0, b: 2.0 },
            Curve::Parabola { frame, focal: 3.0 },
            Curve::Hyperbola { frame, a: 4.0, b: 5.0 },
            Curve::Nurbs(spline),
            Curve::Polyline(vec![[0.0; 3], [1.0; 3]]),
            Curve::Composite(vec![(line(), [0.0, 1.0])]),
            Curve::Offset { basis: Box::new(line()), distance: 1.0, normal: [1.0, 0.0, 0.0] },
            Curve::OnSurface { surface: Rc::new(Surface::Plane(frame)), curve: Box::new(line()) },
        ];
        let knots = || vec![0.0, 0.0, 1.0, 1.0];
        let corners = vec![[0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let patch = NurbsSurface::new([1, 1], [knots(), knots()], corners, None).unwrap();
        let surfaces = vec![
            Surface::Plane(frame),
            Surface::Cylinder { frame, radius: 1.0 },
            Surface::Cone { frame, radius: 1.0, slope: 2.0 },
            Surface::Sphere { frame, radius: 1.0 },
            Surface::Torus { frame, major: 2.0, minor: 1.0 },
            Surface::Nurbs(patch),
            Surface::Extrusion { curve: Box::new(line()), direction: [1.0, 0.0, 0.0] },
            Surface::Revolution { curve: Box::new(line()), origin: [0.0; 3], axis: [1.0, 0.0, 0.0] },
            Surface::Ruled(Box::new([line(), line()])),
            Surface::Offset { basis: Box::new(Surface::Plane(frame)), distance: 1.0 },
            Surface::Trimmed { basis: Box::new(Surface::Plane(frame)), range: [[0.0, 1.0], [2.0, 3.0]] },
        ];
        let mut bytes = Vec::new();
        (curves, surfaces).put(&mut bytes);
        let mut data = &bytes[..];
        let back = <(Vec<Curve>, Vec<Surface>)>::get(&mut data).unwrap();
        assert!(data.is_empty());
        let mut again = Vec::new();
        back.put(&mut again);
        assert_eq!(bytes, again);
    }
}
