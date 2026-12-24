//! AIGDT, the font that comes with Inventor for the symbols of dimensions and
//! tolerances. A browser does not have it, so they are drawn here.
//!
//! Places are in heights of a capital letter, with y up.

pub const FONT: &str = "AIGDT";

pub enum Glyph {
    /// Lines as points, and circles as their middle and radius.
    Strokes { lines: &'static str, circles: &'static [[f64; 3]] },
    /// One that other fonts have.
    Letter(char),
}

/// A letter of the font and how wide it is. `None` for one that is not known.
pub fn glyph(letter: char) -> Option<(Glyph, f64)> {
    let lines = |lines, width| (Glyph::Strokes { lines, circles: &[] }, width);
    let circles = |lines, circles, width| (Glyph::Strokes { lines, circles }, width);
    let round = |letter| (Glyph::Letter(letter), 1.8);
    Some(match letter {
        'a' => lines("1.5,0 0.1,0 1.3,1", 1.7),
        'b' => lines("0.1,0 1.5,0; 0.8,0 0.8,1", 1.7),
        'c' => lines("0.1,0 1.1,0 1.6,1 0.6,1 0.1,0", 1.8),
        'd' => lines("0.1,0 0.15,0.35 0.35,0.7 0.8,0.9 1.25,0.7 1.45,0.35 1.5,0 0.1,0", 1.7),
        'e' => circles("", &[[0.6, 0.5, 0.5]], 1.3),
        'f' => lines("0.1,0 0.6,1; 0.6,0 1.1,1", 1.3),
        'g' => circles("0.1,0 0.55,1; 1.15,0 1.6,1", &[[0.85, 0.5, 0.36]], 1.8),
        'h' => lines("0.1,0 1,1 0.6,0.86; 1,1 0.88,0.6", 1.2),
        'i' => lines("0.35,0.9 1.15,0.9; 0.1,0.5 1.4,0.5; 0.35,0.1 1.15,0.1", 1.6),
        'j' => circles("0.1,0.5 1.3,0.5; 0.7,-0.1 0.7,1.1", &[[0.7, 0.5, 0.38]], 1.5),
        'k' => lines("0.1,0 0.15,0.35 0.35,0.7 0.8,0.9 1.25,0.7 1.45,0.35 1.5,0", 1.7),
        'l' => round('\u{24c1}'),
        'm' => round('\u{24c2}'),
        'n' => circles("0.18,-0.2 0.98,1.2", &[[0.58, 0.5, 0.46]], 1.11),
        'o' => lines("0.15,0.05 1,0.05 1,0.9 0.15,0.9 0.15,0.05", 1.16),
        'p' => round('\u{24c5}'),
        'q' => lines("0.75,0.7 0.6,0.85 0.25,0.85 0.1,0.7 0.1,0.2 0.25,0.05 0.6,0.05 0.75,0.2; 0.45,1 0.45,-0.15 1,-0.15", 1.1),
        'r' => circles("", &[[0.6, 0.5, 0.5], [0.6, 0.5, 0.28]], 1.3),
        's' => round('\u{24c8}'),
        't' => lines("0.1,0 1,1 0.6,0.86; 1,1 0.88,0.6; 0.1,0 0.9,0; 0.9,0 1.8,1 1.4,0.86; 1.8,1 1.68,0.6", 2.0),
        'u' => lines("0.1,0.5 1.5,0.5", 1.7),
        'v' => lines("0.19,0.95 0.19,0.05 2,0.05 2,0.95", 2.15),
        'w' => lines("0.06,0.97 1.05,0.1 2,0.97", 2.68),
        'x' => lines("0.12,0.93 1.08,0.93; 0.6,0.93 0.6,0.02; 0.3,0.6 0.6,0.02 0.93,0.6", 1.15),
        'y' => lines("0.1,0.5 1.4,0.5; 0.1,0.15 0.1,0.85 1.4,0.5 0.1,0.15", 1.6),
        'z' => lines("0.1,0.1 1.4,0.1; 0.1,0.1 1.4,0.6", 1.6),
        ' ' => lines("", 0.4),
        // The others are those of a usual font.
        other if !other.is_ascii_lowercase() => (Glyph::Letter(other), 0.8),
        _ => return None,
    })
}
