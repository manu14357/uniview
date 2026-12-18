//! The surfaces of the nodes, in millimetres.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_brep::{NurbsSurface, Surface};

use crate::blend::Blend;
use crate::curves::{self, frame, knots, millimetres, poles, METRE};
use crate::layout::Name;
use crate::nodes::{kind, Node};

/// A surface that several faces and curves use, with the sense of
/// [`surface`].
pub type Shared = Option<(Rc<Surface>, bool)>;

/// Surfaces made so far, by the number of their node.
#[derive(Default)]
pub struct Stock {
    made: HashMap<u32, Shared>,
    /// The same in a simpler form, if there is one.
    simple: HashMap<u32, Shared>,
}

impl Stock {
    /// A surface with the parameters that curves on it refer to.
    pub fn surface(&mut self, node: Node, deep: u8) -> Shared {
        if let Some(done) = self.made.get(&node.index) {
            return done.clone();
        }
        let made = surface(node, self, deep).map(|(surface, is_turned)| (Rc::new(surface), is_turned));
        self.made.insert(node.index, made.clone());
        made
    }

    /// A surface whose parameters nobody asks for.
    pub fn simple_surface(&mut self, node: Node, deep: u8) -> Shared {
        if let Some(done) = self.simple.get(&node.index) {
            return done.clone();
        }
        let is_plain = matches!(node.kind(), kind::PLANE | kind::CYLINDER | kind::CONE | kind::SPHERE | kind::TORUS | kind::BLEND);
        let made = if is_plain {
            self.surface(node, deep)
        } else {
            surface(node, self, deep).map(|(surface, is_turned)| {
                let was_spline = matches!(surface, Surface::Nurbs(_));
                let (surface, is_other) = surface.simplified();
                let is_same = was_spline && matches!(surface, Surface::Nurbs(_));
                let made = (Rc::new(surface), is_turned != is_other);
                if is_same {
                    self.made.insert(node.index, Some(made.clone()));
                }
                made
            })
        };
        self.simple.insert(node.index, made.clone());
        made
    }
}

/// The surface of a node, and whether its front is at the back of what
/// [`Surface::eval`] gives.
fn surface(node: Node, stock: &mut Stock, deep: u8) -> Option<(Surface, bool)> {
    let deep = deep.checked_sub(1)?;
    let radius = |name| node.number(name) * METRE;
    let (surface, is_turned) = match node.kind() {
        kind::PLANE => (Surface::Plane(frame(node, Name::Position, Name::Normal)), false),
        kind::CYLINDER => {
            (Surface::Cylinder { frame: frame(node, Name::Position, Name::Axis), radius: radius(Name::Radius) }, false)
        }
        kind::CONE => {
            let slope = node.number(Name::Sin) / node.number(Name::Cos);
            let frame = frame(node, Name::Position, Name::Axis);
            (slope.is_finite().then_some(Surface::Cone { frame, radius: radius(Name::Radius), slope })?, false)
        }
        kind::SPHERE => (Surface::Sphere { frame: frame(node, Name::Centre, Name::Axis), radius: radius(Name::Radius) }, false),
        kind::TORUS => {
            let (major, minor) = (radius(Name::Major), radius(Name::Minor));
            (Surface::Torus { frame: frame(node, Name::Centre, Name::Axis), major, minor }, false)
        }
        kind::B_SURFACE => (Surface::Nurbs(spline(node)?), false),
        kind::OFFSET => {
            let (basis, is_turned) = surface(node.follow(Name::Surface)?, stock, deep)?;
            let distance = radius(Name::Offset);
            (Surface::Offset { basis: Box::new(basis), distance: if is_turned { -distance } else { distance } }, is_turned)
        }
        kind::SWEPT => {
            let section = curves::curve(node.follow(Name::Section)?, stock, deep)?.curve;
            (Surface::Extrusion { curve: Box::new(section), direction: millimetres(node.vector(Name::Sweep)) }, false)
        }
        kind::SPUN => {
            let profile = curves::curve(node.follow(Name::Profile)?, stock, deep)?.curve;
            let axis = node.vector(Name::Axis);
            // U goes along the profile there and around the axis here.
            (Surface::Revolution { curve: Box::new(profile), origin: millimetres(node.vector(Name::Base)), axis }, true)
        }
        kind::BLEND => (Surface::Custom(Box::new(Blend::new(node, stock, deep)?)), false),
        _ => return None,
    };
    Some((surface, is_turned != (node.letter(Name::Sense) == b'-')))
}

/// What the parameters of a file are multiplied by to be those of a surface:
/// some are lengths in metres.
pub fn units(surface: &Surface) -> [f64; 2] {
    match surface {
        Surface::Plane(_) => [METRE; 2],
        Surface::Cylinder { .. } | Surface::Cone { .. } => [1.0, METRE],
        Surface::Offset { basis, .. } => units(basis),
        _ => [1.0; 2],
    }
}

fn spline(node: Node) -> Option<NurbsSurface> {
    let data = node.follow_to(Name::Nurbs, kind::NURBS_SURFACE)?;
    let counts = [Name::UVertices, Name::VVertices].map(|name| data.whole(name));
    let degrees = [Name::UDegree, Name::VDegree].map(|name| data.whole(name));
    let list = data.follow(Name::Poles)?.list(Name::PoleValues);
    let dimension = data.whole(Name::Dimension);
    let (points, weights) = poles(list, counts[0].checked_mul(counts[1])?, dimension, 3, [METRE; 3])?;
    let names = [(Name::UKnots, Name::UMult, Name::UKnotCount), (Name::VKnots, Name::VMult, Name::VKnotCount)];
    let [u, v] = [0, 1].map(|k| {
        let (values, times, count) = names[k];
        knots(data.follow(values), data.follow(times), data.whole(count), counts[k].checked_add(degrees[k])? + 1)
    });
    NurbsSurface::new(degrees, [u?, v?], points, weights.as_deref()).ok()
}
