//! The symbols of dimensions, tolerances and welds. Files since SolidWorks
//! 2022 have their strokes; for older ones they are drawn here.
//!
//! Places are in heights of the symbol, with y up.

/// Lines as points, and circles as their centre and radius.
pub struct Symbol {
    pub lines: &'static str,
    pub circles: &'static [[f64; 3]],
}

const fn lines(lines: &'static str) -> Option<Symbol> {
    Some(Symbol { lines, circles: &[] })
}

const fn circles(lines: &'static str, circles: &'static [[f64; 3]]) -> Option<Symbol> {
    Some(Symbol { lines, circles })
}

/// `None` for a symbol that is not known.
pub fn symbol(library: &str, name: &str) -> Option<Symbol> {
    match (library.trim_start_matches(['A', 'I']), name) {
        (_, "DIAM") => circles("0.34,0.1 0.66,0.9", &[[0.5, 0.5, 0.28]]),
        (_, "DEG") => circles("", &[[0.26, 0.74, 0.08]]),
        (_, "PM") => lines("0.18,0.18 0.5,0.18; 0.34,0.34 0.34,0.66; 0.18,0.5 0.5,0.5"),
        (_, "CL") => lines("0.6,0.68 0.5,0.8 0.22,0.8 0.1,0.68 0.1,0.22 0.22,0.1 0.5,0.1 0.6,0.22; 0.36,0.9 0.36,-0.04 0.82,-0.04"),
        (_, "DEPTH") => lines("0.1,0.8 0.74,0.8; 0.42,0.8 0.42,0.16; 0.18,0.544 0.42,0.16 0.66,0.544"),
        (_, "SPOT" | "CBORE") => lines("0.1,0.8 0.1,0.16 1.38,0.16 1.38,0.8"),
        (_, "SINK" | "CSINK") => lines("0.1,0.8 0.74,0.16 1.38,0.8"),
        (_, "SQUARE" | "SQ") => lines("0.1,0.1 0.7,0.1 0.7,0.7 0.1,0.7 0.1,0.1"),
        ("GTOL", "PARA") => lines("0.08,-0.1 0.79,1.16; 0.59,-0.1 1.3,1.16"),
        ("GTOL", "PERP") => lines("0.04,-0.07 1.69,-0.07; 0.87,-0.07 0.87,1.14"),
        ("GTOL", "CONC") => circles("", &[[0.75, 0.5, 0.75], [0.75, 0.5, 0.5]]),
        ("GTOL", "STRAIGHT") => lines("0,0.5 1.4,0.5"),
        ("GTOL", "FLAT") => lines("0,0 1.2,0 1.6,1 0.4,1 0,0"),
        ("GTOL", "CIRC") => circles("", &[[0.5, 0.5, 0.5]]),
        ("GTOL", "CYL") => circles("0,0 0.45,1; 1.05,0 1.5,1", &[[0.75, 0.5, 0.4]]),
        ("GTOL", "ANG") => lines("1.4,0 0,0 1.2,1"),
        ("GTOL", "POSI") => circles("0,0.5 1.4,0.5; 0.7,-0.2 0.7,1.2", &[[0.7, 0.5, 0.45]]),
        ("GTOL", "SYMM") => lines("0.3,0.9 1.1,0.9; 0,0.5 1.4,0.5; 0.3,0.1 1.1,0.1"),
        ("GTOL", "LPROF") => lines("0,0.1 0.1,0.5 0.35,0.8 0.7,0.9 1.05,0.8 1.3,0.5 1.4,0.1"),
        ("GTOL", "SPROF") => lines("0,0.1 0.1,0.5 0.35,0.8 0.7,0.9 1.05,0.8 1.3,0.5 1.4,0.1 0,0.1"),
        ("GTOL", "SRUN") => lines("0,0 1,1 0.65,0.85; 1,1 0.85,0.65"),
        ("GTOL", "TRUN") => lines("0,0 1,0; 0,0 1,1 0.65,0.85; 1,1 0.85,0.65; 1,0 2,1 1.65,0.85; 2,1 1.85,0.65"),
        ("WELD" | "WLD" | "WLDSA", "FILL") => lines("0.168,0.1 0.808,0.1 0.168,0.82 0.168,0.1"),
        ("WELD" | "WLD" | "WLDSA", "GSQ") => lines("0.36,0.1 0.36,0.82; 0.62,0.1 0.62,0.82"),
        ("WELD" | "WLD" | "WLDSA", "GV") => lines("0.1,0.82 0.46,0.1 0.82,0.82"),
        ("WELD" | "WLD" | "WLDSA", "GB") => lines("0.36,0.1 0.36,0.82; 0.36,0.1 0.82,0.82"),
        ("WELD" | "WLD" | "WLDSA", "GFLB") => lines("0.36,0.1 0.36,0.82; 0.82,0.82 0.6,0.72 0.5,0.55 0.46,0.35 0.46,0.1"),
        ("WLDSA", "FLT") => lines("0.1,0.2 0.9,0.2"),
        _ if number_in_flag(library, name).is_some() => lines("0.08,-0.6 0.08,1.6 1.9,0.5 0.08,-0.6"),
        _ => None,
    }
}

/// A flag points to a note by the number in it.
pub fn number_in_flag<'a>(library: &str, name: &'a str) -> Option<&'a str> {
    name.strip_prefix("Flag-").filter(|_| library.starts_with("FlagNotes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::lines_of;

    #[test]
    fn knows_the_usual_ones() {
        for (library, name) in [("MOD", "PM"), ("IGTOL", "PERP"), ("AWLD", "FILL"), ("HOLE", "DEPTH")] {
            let symbol = symbol(library, name).expect(name);
            assert!(lines_of(symbol.lines).iter().all(|line| line.len() > 1), "{name}");
        }
        assert!(symbol("MOD", "OTHER").is_none());
        assert!(symbol("FlagNotes", "Flag-4").is_some() && symbol("MOD", "Flag-4").is_none());
    }
}
