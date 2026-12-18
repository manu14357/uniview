//! B-spline curves and surfaces as ACIS writes them.

use uniview_brep::{NurbsCurve, NurbsSurface, MAX_DEGREE};

use crate::stream::{Cursor, Token};

/// More poles than this are a broken number.
const MOST: usize = 4_000_000;

const CLOSURE: [&[u8]; 3] = [b"open", b"closed", b"periodic"];
pub const SINGULARITY: [&[u8]; 6] = [b"none", b"low", b"high", b"both", b"u", b"v"];

/// Whether the next field begins a B-spline.
pub fn is_next(c: &Cursor) -> bool {
    matches!(c.peek(), Some(Token::Word(b"nubs" | b"nurbs")))
}

/// Whether a B-spline that begins here is a surface: it has two degrees.
pub fn is_surface(mut c: Cursor) -> bool {
    c.next();
    matches!((c.next(), c.next()), (Some(Token::Int(_)), Some(Token::Int(_))))
}

fn degree(c: &mut Cursor) -> Option<usize> {
    c.int().and_then(|degree| usize::try_from(degree).ok()).filter(|degree| (1..=MAX_DEGREE).contains(degree))
}

/// Reads pairs of a knot and how often it counts. The first and the last one
/// are written once less than they count.
fn knots(c: &mut Cursor, count: i64, degree: usize) -> Option<(Vec<f64>, usize)> {
    let count = usize::try_from(count).ok().filter(|count| (2..MOST).contains(count))?;
    let mut knots = Vec::with_capacity(count.min(1024) + 2 * degree);
    for i in 0..count {
        let (knot, times) = (c.real()?, c.int()?);
        let times = usize::try_from(times).ok().filter(|times| *times <= 2 * MAX_DEGREE)?;
        let ends = usize::from(i == 0) + usize::from(i + 1 == count);
        knots.resize(knots.len() + times + ends, knot);
    }
    let poles = knots.len().checked_sub(degree + 1).filter(|poles| *poles > degree)?;
    Some((knots, poles))
}

/// Reads a curve in space, or with `flat` one in the parameters of a surface.
pub fn curve(c: &mut Cursor, flat: bool, place: impl Fn([f64; 3]) -> [f64; 3]) -> Option<NurbsCurve> {
    let rational = match c.word()? {
        b"nubs" => false,
        b"nurbs" => true,
        _ => return None,
    };
    let degree = degree(c)?;
    c.choice(&CLOSURE)?;
    let count = c.int()?;
    let (knots, poles) = knots(c, count, degree)?;
    let mut points = Vec::with_capacity(poles);
    let mut weights = Vec::with_capacity(if rational { poles } else { 0 });
    for _ in 0..poles {
        points.push(place([c.real()?, c.real()?, if flat { 0.0 } else { c.real()? }]));
        if rational {
            weights.push(c.real()?);
        }
    }
    NurbsCurve::new(degree, knots, points, rational.then_some(&weights[..])).ok()
}

/// Goes past a curve in space.
pub fn pass_curve(c: &mut Cursor) -> Option<()> {
    let size = if c.word()? == b"nurbs" { 4 } else { 3 };
    let degree = degree(c)?;
    c.choice(&CLOSURE)?;
    let count = c.int()?;
    let (_, poles) = knots(c, count, degree)?;
    (0..poles * size).try_for_each(|_| c.real().map(drop))
}

pub fn surface(c: &mut Cursor) -> Option<NurbsSurface> {
    let rational = match c.word()? {
        b"nubs" => false,
        b"nurbs" => true,
        _ => return None,
    };
    let degrees = [degree(c)?, degree(c)?];
    // In which directions it has weights, how it closes and where it is
    // pointed, all of which the poles tell as well.
    while c
        .take(|token| match token {
            Token::Enum(_) => Some(()),
            Token::Word(word) => (CLOSURE.contains(&word) || SINGULARITY.contains(&word)).then_some(()),
            _ => None,
        })
        .is_some()
    {}
    let (mut count_u, mut count_v) = (c.int()?, c.int()?);
    if c.stream.version < 200 {
        // Those words were still numbers.
        for _ in 0..if rational { 5 } else { 4 } {
            (count_u, count_v) = (count_v, c.int()?);
        }
    }
    let (knots_u, nu) = knots(c, count_u, degrees[0])?;
    let (knots_v, nv) = knots(c, count_v, degrees[1])?;
    let count = nu.checked_mul(nv).filter(|count| *count < MOST)?;
    // Row by row with the same V, and wanted with the same U.
    let mut points = vec![[0.0; 3]; if has_room(c, count) { count } else { return None }];
    let mut weights = vec![0.0; if rational { count } else { 0 }];
    for iv in 0..nv {
        for iu in 0..nu {
            points[iu * nv + iv] = c.point()?;
            if rational {
                weights[iu * nv + iv] = c.real()?;
            }
        }
    }
    NurbsSurface::new(degrees, [knots_u, knots_v], points, rational.then_some(&weights[..])).ok()
}

/// Whether the file is long enough for this many poles.
fn has_room(c: &Cursor, poles: usize) -> bool {
    c.left() >= poles * 6
}
